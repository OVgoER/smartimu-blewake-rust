#include <stdio.h>
#include "smartimu.h"
#include "services.h"



#include "esp_log.h"
#include "nvs_flash.h"
#include "esp_system.h"
#include "esp_chip_info.h"
#include "esp_partition.h"
#include <esp_task_wdt.h>

#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include <string.h>
#include <math.h>

static const char *TAG = "MAIN";

// RTC保存的系统睡眠状态（深度睡眠后保留）
RTC_DATA_ATTR struct system_sleep_state sys_sleep_state = {
    .boot_count = 0,
    .motion_count = 0
};

// 系统组件实例（栈上分配）
static struct i2c_bus_driver i2c_bus = {
    .bus_handle = NULL,     // 将在初始化时创建
    .i2c_port = I2C_PORT_NUM,
    .sda_pin = I2C_SDA_PIN,
    .scl_pin = I2C_SCL_PIN,
    .is_initialized = false
};
static struct i2c_device mpu6050_dev = {
    .dev_handle = NULL,
    .bus_driver = NULL,     // 将在 i2c_device_init 中设置
    .device_addr = 0x68,    // MPU6050 I2C地址
    .scl_speed_hz = I2C_FREQ_HZ,
    .scl_wait_us = 0,       // 0表示使用默认值
    .is_initialized = false
};
static struct mpu6050_driver mpu_drv = {0};
static struct gpio_driver gpio_drv = {0};
static struct power_manager pm = {0};
static struct motion_detector detector = {0};
static struct led_indicator indicator = {0};
static struct state_machine sm = {0};
static struct ble_manager ble_mgr = {0};

// 系统上下文（指向上述组件实例）
static struct system_context sys_ctx = {
    .i2c_bus = &i2c_bus,
    .mpu6050_dev = &mpu6050_dev,
    .mpu_drv = &mpu_drv,
    .gpio_drv = &gpio_drv,
    .pm = &pm,
    .detector = &detector,
    .indicator = &indicator,
    .debug_svc = NULL,  // 运行时初始化
    .error_hdl = NULL,  // 运行时初始化
    .sm = &sm,
    .ble_mgr = &ble_mgr
};

// 系统配置
static struct system_config config = {
    .deep_sleep_threshold = DEFAULT_DEEP_SLEEP_THRESHOLD,
    .active_threshold = DEFAULT_ACTIVE_THRESHOLD,
    .motion_duration = DEFAULT_MOTION_DURATION,
    .active_timeout = DEFAULT_ACTIVE_TIMEOUT,
    .reconnect_window = DEFAULT_RECONNECT_WINDOW,
    .advertising_intervals = {DEFAULT_ADV_INTERVAL_1, DEFAULT_ADV_INTERVAL_2,
                             DEFAULT_ADV_INTERVAL_3, DEFAULT_ADV_INTERVAL_4},
    .advertising_durations = {DEFAULT_ADV_DURATION_1, DEFAULT_ADV_DURATION_2,
                             DEFAULT_ADV_DURATION_3, DEFAULT_ADV_DURATION_4},
    .led_enabled = true,
    .led_durations = {2000, 1000, 500, 1000},
    .config_version = 1,
    .checksum = 0
};
// ========== LED调度辅助：用于在运动指示(绿色1秒)后再切换到ACTIVE红色闪烁 ==========
static esp_timer_handle_t s_active_led_delay_timer = NULL;

static void active_led_delay_cb(void *arg)
{
    // 开启ACTIVE状态红色LED闪烁
    led_indicator_show_active_state(&indicator);
}

static void schedule_active_led_after(uint32_t delay_ms)
{
    if (s_active_led_delay_timer == NULL) {
        esp_timer_create_args_t targs = {
            .callback = active_led_delay_cb,
            .arg = NULL,
            .name = "active_led_delay"
        };
        if (esp_timer_create(&targs, &s_active_led_delay_timer) != ESP_OK) {
            // 回退：若定时器创建失败，则立即显示ACTIVE指示
            led_indicator_show_active_state(&indicator);
            return;
        }
    } else {
        // 若已有在计时，先停止，重新计时
        esp_timer_stop(s_active_led_delay_timer);
    }
    // 启动一次性定时器
    esp_timer_start_once(s_active_led_delay_timer, delay_ms * 1000);
}
static void cancel_active_led_schedule(void)
{
    if (s_active_led_delay_timer) {
        esp_timer_stop(s_active_led_delay_timer);
    }
}

// 状态变化回调：在进入新状态时立即应用IMU阈值（相对加速度阈值）
static void on_state_changed_apply_motion_threshold(enum system_state new_state)
{
    // 使用硬件运动检测中断，依据状态切换阈值：
    // - DEEP_SLEEP: 高阈值（硬件上限约~1.0G，原需求2G受限于MPU6050寄存器范围，已夹紧至最大）
    // - ACTIVE/CONNECTED: 低阈值（~0.01G，四舍五入至最近的LSB）
    motion_detector_set_threshold(&detector, new_state);
}

/**
 * @brief 硬件连接验证
 */
static __attribute__((unused)) int verify_hardware_connections(void)
{
    ESP_LOGI(TAG, "验证硬件连接...");

    // 验证GPIO配置（最基础的，必须成功）
    gpio_driver_init(&gpio_drv);

    // 验证I2C总线连接（必须成功）
    i2c_bus_driver_init(&i2c_bus);

    // 初始化MPU6050 I2C设备（必须成功）
    i2c_device_init(&mpu6050_dev, &i2c_bus);

    // 验证MPU6050连接（允许失败）
    int ret = mpu6050_driver_init(&mpu_drv, &mpu6050_dev);
    if (ret != 0) {
        ESP_LOGW(TAG, "⚠️  MPU6050设备未找到，将在模拟模式下运行");
        LOG_ERROR(ERROR_MPU6050_NOT_FOUND, "MPU6050设备未找到");
        // 不返回错误，继续运行
    }

    ESP_LOGI(TAG, "硬件连接验证完成（允许部分硬件缺失）");
    return 0;
}

/**
 * @brief 中断事件处理
 */
static void handle_interrupt_events(struct system_sleep_state *sleep_state)
{
    // 检查MPU6050运动中断
    if (motion_detector_is_motion_detected(&detector)) {
        sleep_state->motion_count++;

        // 清除中断状态
        motion_detector_clear_interrupt_flag(&detector);

        // 处理运动检测事件
        enum system_state current_state = state_machine_get_current_state(&sm);
        LOG_STATE_CHANGE(current_state, STATE_ACTIVE, "运动中断触发");
        state_machine_process_event(&sm, EVENT_MOTION_DETECTED);

        // 显示运动检测LED指示
        led_indicator_show_motion_detected(&indicator);
    }
}

/**
 * @brief 定时器事件处理
 * @param ctx 系统上下文指针
 */
static void handle_timer_events(struct system_context *ctx)
{
    static uint32_t last_health_check = 0;
    static uint32_t last_watchdog_feed = 0;
    static uint32_t last_state_update = 0;

    uint32_t current_time = esp_timer_get_time() / 1000;  // 转换为毫秒

    // 每5秒执行一次系统健康检查
    if (current_time - last_health_check > 5000) {
        system_health_check(ctx);
        last_health_check = current_time;
    }

    // 每2秒喂一次看门狗
    if (current_time - last_watchdog_feed > 2000) {
        esp_task_wdt_reset();
        last_watchdog_feed = current_time;
    }

    // 每1秒更新状态机
    if (current_time - last_state_update > 1000) {
        state_machine_process_event(&sm, EVENT_TIMEOUT);
        last_state_update = current_time;
    }
}

/**
 * @brief BLE事件处理
 */
static void handle_ble_events(void)
{
    enum system_state current_state = state_machine_get_current_state(&sm);
    static bool ble_advertising_started = false;
    static bool ble_was_connected = false;
    static uint32_t last_debug_time = 0;

    // 每5秒输出一次调试信息
    uint32_t current_time = esp_timer_get_time() / 1000000;  // 转换为秒
    if (current_time - last_debug_time > 5) {
        ESP_LOGD(TAG, "BLE事件处理 - 状态:%d, 广播已启动:%s, BLE已连接:%s",
                   current_state,
                   ble_advertising_started ? "是" : "否",
                   ble_manager_is_connected(&ble_mgr) ? "是" : "否");
        last_debug_time = current_time;
    }

    // 根据状态管理BLE
    switch (current_state) {
        case STATE_ACTIVE:
            // 在活跃状态下启动BLE广播
            if (!ble_advertising_started && !ble_manager_is_connected(&ble_mgr)) {
                int ret = ble_manager_start_advertising(&ble_mgr);
                if (ret == 0) {
                    ble_advertising_started = true;
                    ESP_LOGI(TAG, "✅ BLE广播已启动");
                } else {
                    ESP_LOGW(TAG, "❌ BLE广播启动失败: %d", ret);
                }
            }
            break;

        case STATE_CONNECTED:
            // 在连接状态下停止广播
            if (ble_advertising_started) {
                ble_manager_stop_advertising(&ble_mgr);
                ble_advertising_started = false;
                ESP_LOGI(TAG, "BLE广播已停止（已连接）");
            }
            break;

        case STATE_DEEP_SLEEP:
            // 在深度睡眠状态下停止所有BLE活动
            if (ble_advertising_started) {
                ble_manager_stop_advertising(&ble_mgr);
                ble_advertising_started = false;
                ESP_LOGI(TAG, "BLE广播已停止（进入睡眠）");
            }
            break;

        default:
            break;
    }

    // 检查BLE连接状态变化
    bool is_connected = ble_manager_is_connected(&ble_mgr);
    if (is_connected && !ble_was_connected) {
        // BLE连接建立
        state_machine_process_event(&sm, EVENT_BLE_CONNECTED);
        ESP_LOGI(TAG, "BLE连接已建立");
        ble_was_connected = true;
    } else if (!is_connected && ble_was_connected) {
        // BLE连接断开
        state_machine_process_event(&sm, EVENT_BLE_DISCONNECTED);
        ESP_LOGI(TAG, "BLE连接已断开");
        ble_was_connected = false;

        // 启动快速重连模式
        if (current_state == STATE_ACTIVE) {
            ble_manager_start_fast_reconnect(&ble_mgr);
            ble_advertising_started = true;
        }
    }
}

/**
 * @brief 数据传输处理
 */
static void handle_data_transmission(void)
{
    static uint32_t last_imu_data_send = 0;
    uint32_t current_time = esp_timer_get_time() / 1000;  // 转换为毫秒

    // 如果BLE已连接，定期发送IMU数据
    if (ble_manager_is_connected(&ble_mgr)) {
        // 每100ms发送一次IMU数据
        if (current_time - last_imu_data_send > 100) {
            int16_t accel_data[3];
            int ret = motion_detector_get_motion_data(&detector, accel_data);
            if (ret == 0) {
                // 获取当前系统状态作为运动状态
                enum system_state current_state = state_machine_get_current_state(&sm);
                uint8_t motion_status = (current_state == STATE_ACTIVE) ? 1 : 0;

                // 模拟电池电量（实际项目中应该从ADC读取）
                uint8_t battery_level = 85;

                // 发送IMU数据
                ret = ble_manager_send_imu_data_from_raw(&ble_mgr,
                    accel_data[0], accel_data[1], accel_data[2],
                    motion_status, battery_level);

                if (ret == 0) {
                    ESP_LOGD(TAG, "IMU数据已发送: X=%d, Y=%d, Z=%d",
                               accel_data[0], accel_data[1], accel_data[2]);
                } else {
                    ESP_LOGW(TAG, "IMU数据发送失败: %d", ret);
                }
            }
            last_imu_data_send = current_time;
        }
    }
}

/**
 * @brief 状态机事件处理
 */
static void handle_state_machine_events(void)
{
    enum system_state current_state = state_machine_get_current_state(&sm);
    static enum system_state last_state = STATE_ERROR;

    // 检查状态变化
    if (current_state != last_state) {
        LOG_STATE_CHANGE(last_state, current_state, "状态机事件处理");

        switch (current_state) {
            case STATE_DEEP_SLEEP:
                ESP_LOGI(TAG, "进入深度睡眠状态");
                // 配置高灵敏度运动检测
                motion_detector_configure_parameters(&detector,
                    config.deep_sleep_threshold, config.motion_duration);
                // 停止所有LED指示
                led_indicator_stop_all(&indicator);
                // 停止BLE广播
                ble_manager_stop_advertising(&ble_mgr);
                break;

            case STATE_ACTIVE:
                ESP_LOGI(TAG, "进入活跃状态");
                // 配置低灵敏度运动检测
                motion_detector_configure_parameters(&detector,
                    config.active_threshold, config.motion_duration);
                // 显示活跃状态LED指示
                led_indicator_show_active_state(&indicator);
                break;

            case STATE_CONNECTED:
                ESP_LOGI(TAG, "进入连接状态");
                // 显示连接状态LED指示
                led_indicator_show_connected_state(&indicator);
                break;

            case STATE_ERROR:
                ESP_LOGE(TAG, "进入错误状态");
                // 显示错误LED指示
                led_indicator_show_error(&indicator, ERROR_CONFIG_INVALID);
                // 停止BLE活动
                ble_manager_stop_advertising(&ble_mgr);
                break;
        }

        last_state = current_state;
    }
}

/**
 * @brief 主事件循环
 * @param sleep_state 系统睡眠状态指针
 * @param ctx 系统上下文指针
 */
static __attribute__((unused)) void main_event_loop(struct system_sleep_state *sleep_state, struct system_context *ctx)
{
    ESP_LOGI(TAG, "🔄 启动主事件循环");

    uint32_t loop_count = 0;

    while (1) {
        loop_count++;

        // 1. 处理中断事件
        handle_interrupt_events(sleep_state);

        // 2. 处理状态机事件
        handle_state_machine_events();

        // 3. 处理BLE事件
        handle_ble_events();

        // 4. 处理数据传输
        handle_data_transmission();

        // 5. 处理定时器事件
        handle_timer_events(ctx);

        // 6. 检查是否需要进入深度睡眠
        enum system_state current_state = state_machine_get_current_state(&sm);
        if (current_state == STATE_DEEP_SLEEP) {
            ESP_LOGI(TAG, "准备进入深度睡眠模式...");
            ESP_LOGI(TAG, "主事件循环执行了 %lu 次", loop_count);

            // 运动检测次数已保存在RTC内存的sys_sleep_state中

            // 进入深度睡眠
            power_manager_enter_deep_sleep(&pm);

            // 注意：这里不会返回，系统会重启
            break;
        }

        // 7. 短暂延时，避免CPU占用过高
        vTaskDelay(pdMS_TO_TICKS(100));  // 100ms延时

        // 8. 每1000次循环输出一次调试信息
        if (loop_count % 1000 == 0) {
            ESP_LOGD(TAG, "主事件循环运行中... (第%lu次)", loop_count);
            monitor_memory_usage();
        }
    }
}

/**
 * @brief 设置初始状态
 */
static void set_initial_state(void)
{
    esp_sleep_wakeup_cause_t wakeup_cause = esp_sleep_get_wakeup_cause();
    enum system_state initial_state;

    ESP_LOGI(TAG, "设置系统初始状态...");

    switch (wakeup_cause) {
        case ESP_SLEEP_WAKEUP_UNDEFINED:
            // 首次上电，进入ACTIVE状态以启动BLE广播进行测试
            initial_state = STATE_ACTIVE;
            ESP_LOGI(TAG, "初始状态: ACTIVE (首次上电，启动BLE广播)");
            break;

        case ESP_SLEEP_WAKEUP_EXT0:
            // 运动中断唤醒，进入ACTIVE状态
            initial_state = STATE_ACTIVE;
            ESP_LOGI(TAG, "初始状态: ACTIVE (运动中断唤醒)");
            break;

        default:
            // 其他唤醒原因，进入ACTIVE状态
            initial_state = STATE_ACTIVE;
            ESP_LOGI(TAG, "初始状态: ACTIVE (其他唤醒原因)");
            break;
    }

    // 设置状态机初始状态
    // 注意：这里需要在状态机初始化之后调用
    int ret = state_machine_force_state(&sm, initial_state);
    if (ret != 0) {
        ESP_LOGW(TAG, "设置初始状态失败: %d，使用默认状态", ret);
    } else {
        ESP_LOGI(TAG, "初始状态设置成功: %d", initial_state);

        // 如果设置为ACTIVE状态，启动活动计时器
        if (initial_state == STATE_ACTIVE) {
            ret = state_machine_reset_active_timer(&sm);
            if (ret == 0) {
                ESP_LOGI(TAG, "ACTIVE状态计时器已启动");
            } else {
                ESP_LOGW(TAG, "ACTIVE状态计时器启动失败: %d", ret);
            }
        }
    }

    ESP_LOGI(TAG, "初始状态设置完成");
}

static __attribute__((unused)) void setup_led_pins(struct gpio_driver *driver)
{
    // LED引脚配置
    gpio_num_t led_pins[] = {LED_STATUS_PIN, LED_BLE_PIN, LED_ERROR_PIN};
    int num_leds = sizeof(led_pins) / sizeof(led_pins[0]);

    for (int i = 0; i < num_leds; i++) {
        gpio_config_t led_config = {
            .pin_bit_mask = (1ULL << led_pins[i]),
            .mode = GPIO_MODE_OUTPUT,
            .pull_up_en = GPIO_PULLUP_DISABLE,
            .pull_down_en = GPIO_PULLDOWN_DISABLE,
            .intr_type = GPIO_INTR_DISABLE
        };

        gpio_driver_configure_pin(driver, &led_config);

        // 初始化LED为关闭状态
        gpio_set_level(led_pins[i], 0);
    }

    ESP_LOGI(TAG, "LED引脚配置完成 - 绿色:GPIO%d, 黄色:GPIO%d, 红色:GPIO%d",
             LED_STATUS_PIN, LED_BLE_PIN, LED_ERROR_PIN);
}

/*  */
void app_main(void)
{
    system_init(&sys_sleep_state, &sys_ctx);

    esp_err_t ret = 0;
    // TODO debug_service必要性存疑
    // 调试服务初始化
    ESP_LOGI(TAG, "调试服务初始化");
    sys_ctx.debug_svc = debug_service_get_instance();
    sys_ctx.error_hdl = error_handler_get_instance();

    if (!sys_ctx.debug_svc) {
        ESP_LOGE(TAG, "调试服务初始化失败");
        return;
    }

    ret = error_handler_init(sys_ctx.error_hdl);
    if (ret != 0) {
        ESP_LOGE(TAG, "错误处理器初始化失败: %d", ret);
        return;
    }

    // TODO: 此处喂狗是否合适
    ESP_ERROR_CHECK(esp_task_wdt_reset());

    // GPIO初始化测试
    ESP_LOGI(TAG, "GPIO驱动初始化");
    gpio_driver_init(&gpio_drv);

    //显示初始化成功LED
    led_indicator_show_init_success(&indicator);
    vTaskDelay(pdMS_TO_TICKS(2000));

    //运动检测器初始化
    ret = motion_detector_init(&detector, &mpu_drv);
    if (ret != 0) {
        ESP_LOGW(TAG, "⚠️  运动检测器初始化失败，将在模拟模式下运行");
    }

    //状态机初始化
    ESP_ERROR_CHECK(state_machine_init(&sm, &config));
    // 设置状态机回调：在进入新状态时立即更新IMU硬件阈值
    state_machine_set_state_change_callback(&sm, on_state_changed_apply_motion_threshold);

    //BLE管理器初始化
    ret = ble_manager_init(&ble_mgr);
    if (ret != 0) {
        ESP_LOGW(TAG, "⚠️  BLE管理器初始化失败，将在无BLE模式下运行");
    }

    //设置初始状态
    set_initial_state();

    //系统健康检查
    int health_score = system_health_check(&sys_ctx);
    ESP_LOGI(TAG, "系统健康评分: %d/100", health_score);

    //系统信息输出
    ESP_LOGI(TAG, "");
    ESP_LOGI(TAG, "🎯 ESP32C3智能IMU传感器诊断完成！");
    ESP_LOGI(TAG, "");
    ESP_LOGI(TAG, "系统信息:");
    ESP_LOGI(TAG, "  • 启动次数: %lu", sys_sleep_state.boot_count);
    ESP_LOGI(TAG, "  • 运动检测次数: %lu", sys_sleep_state.motion_count);
    ESP_LOGI(TAG, "  • 系统运行时间: %llu秒", esp_timer_get_time() / 1000000);
    ESP_LOGI(TAG, "  • 空闲堆内存: %lu字节", (unsigned long)esp_get_free_heap_size());
    ESP_LOGI(TAG, "");

    uint32_t loop_count = 0;
    uint32_t last_watchdog_feed = 0;
    uint32_t last_status_report = 0;
    uint32_t last_motion_check = 0;
    uint32_t last_countdown_output = 0;

    // 启用运动检测中断
    motion_detector_enable_interrupt(&detector);

    // 获取唤醒原因
    esp_sleep_wakeup_cause_t wakeup_cause = esp_sleep_get_wakeup_cause();
    const char *wakeup_reason_str = "";
    switch (wakeup_cause) {
        case ESP_SLEEP_WAKEUP_UNDEFINED: wakeup_reason_str = "首次上电/软件重启"; break;
        case ESP_SLEEP_WAKEUP_EXT0: wakeup_reason_str = "运动中断唤醒"; break;
        case ESP_SLEEP_WAKEUP_EXT1: wakeup_reason_str = "EXT1中断"; break;
        case ESP_SLEEP_WAKEUP_TIMER: wakeup_reason_str = "定时器唤醒"; break;
        case ESP_SLEEP_WAKEUP_TOUCHPAD: wakeup_reason_str = "触摸唤醒"; break;
        case ESP_SLEEP_WAKEUP_ULP: wakeup_reason_str = "ULP唤醒"; break;
        case ESP_SLEEP_WAKEUP_GPIO: wakeup_reason_str = "GPIO唤醒"; break;
        case ESP_SLEEP_WAKEUP_UART: wakeup_reason_str = "UART唤醒"; break;
        default: wakeup_reason_str = "未知唤醒原因"; break;
    }

    while (1) {
        loop_count++;
        uint32_t current_time = esp_timer_get_time() / 1000;  // 转换为毫秒
        uint32_t uptime_seconds = current_time / 1000;

        // 处理BLE事件（确保ACTIVE状态能及时启动广播）
        handle_ble_events();

        // 每10秒输出一次BLE状态调试信息
        static uint32_t last_ble_debug = 0;
        if (current_time - last_ble_debug > 10000) {
            enum system_state current_state = state_machine_get_current_state(&sm);
            if (current_state == STATE_ACTIVE) {
                bool is_advertising = ble_mgr.is_advertising;
                bool is_connected = ble_manager_is_connected(&ble_mgr);
                ESP_LOGI(TAG, "🔵 [%02lu:%02lu:%02lu] BLE状态 - 广播:%s | 连接:%s",
                         uptime_seconds / 3600, (uptime_seconds % 3600) / 60, uptime_seconds % 60,
                         is_advertising ? "是" : "否", is_connected ? "是" : "否");
            }
            last_ble_debug = current_time;
        }

        // 每1秒喂一次看门狗
        if (current_time - last_watchdog_feed > 1000) {
            esp_task_wdt_reset();
            last_watchdog_feed = current_time;
        }

        // 获取当前状态
        enum system_state current_state = state_machine_get_current_state(&sm);

        // 在DEEP_SLEEP状态下停止串口输出以节省功耗
        if (current_state != STATE_DEEP_SLEEP) {
            // 每1秒输出ACTIVE状态倒计时和系统状态
            if (current_time - last_countdown_output > 1000) {
                const char *state_name = "";
                switch (current_state) {
                    case STATE_DEEP_SLEEP: state_name = "DEEP_SLEEP"; break;
                    case STATE_ACTIVE: state_name = "ACTIVE"; break;
                    case STATE_CONNECTED: state_name = "CONNECTED"; break;
                    case STATE_ERROR: state_name = "ERROR"; break;
                    default: state_name = "UNKNOWN"; break;
                }

                // 获取电池电量（模拟）
                uint8_t battery_level = 85;

                if (current_state == STATE_ACTIVE) {
                    // ACTIVE状态倒计时
                    int remaining_time = state_machine_get_active_remaining_time(&sm);
                    if (remaining_time >= 0) {
                        ESP_LOGI(TAG, "[%02lu:%02lu:%02lu] 状态:%s | 倒计时:%ds | 唤醒:%s | 启动次数:%lu | 运动次数:%lu | 电池:%d%%",
                                 uptime_seconds / 3600, (uptime_seconds % 3600) / 60, uptime_seconds % 60,
                                 state_name, remaining_time, wakeup_reason_str, sys_sleep_state.boot_count, sys_sleep_state.motion_count, battery_level);
                    } else {
                        ESP_LOGI(TAG, "[%02lu:%02lu:%02lu] 状态:%s | 倒计时:-- | 唤醒:%s | 启动次数:%lu | 运动次数:%lu | 电池:%d%%",
                                 uptime_seconds / 3600, (uptime_seconds % 3600) / 60, uptime_seconds % 60,
                                 state_name, wakeup_reason_str, sys_sleep_state.boot_count, sys_sleep_state.motion_count, battery_level);
                    }
                } else {
                    // 其他状态的常规输出
                    ESP_LOGI(TAG, "[%02lu:%02lu:%02lu] 状态:%s | 唤醒:%s | 启动次数:%lu | 运动次数:%lu | 电池:%d%%",
                             uptime_seconds / 3600, (uptime_seconds % 3600) / 60, uptime_seconds % 60,
                             state_name, wakeup_reason_str, sys_sleep_state.boot_count, sys_sleep_state.motion_count, battery_level);
                }

                last_countdown_output = current_time;
            }

            // 每30秒输出一次详细状态报告
            if (current_time - last_status_report > 30000) {
                ESP_LOGI(TAG, "📊 详细状态报告 (循环次数:%lu, 运行时间:%lu秒)",
                         loop_count, uptime_seconds);
                monitor_memory_usage();

                // 显示当前加速度数据
                int16_t accel_data[3];
                int ret = motion_detector_get_motion_data(&detector, accel_data);
                if (ret == 0) {
                    ESP_LOGI(TAG, "📈 当前加速度数据 - X:%d, Y:%d, Z:%d",
                             accel_data[0], accel_data[1], accel_data[2]);
                    float ax = (float)accel_data[0];
                    float ay = (float)accel_data[1];
                    float az = (float)accel_data[2];
                    float mag_lsb = sqrtf(ax * ax + ay * ay + az * az);
                    float mag_g = mag_lsb / 8192.0f; // ±4g -> 8192 LSB/g
                    ESP_LOGI(TAG, "📊 当前加速度模值 - LSB: %.2f, G值: %.3f", mag_lsb, mag_g);
                }


                last_status_report = current_time;
            }
        }

        // 每500ms检查一次运动检测
        if (current_time - last_motion_check > 500) {
            static int16_t last_accel_data[3] = {0, 0, 0};
            static bool first_reading = true;
            bool motion_detected = false;

            // 检查MPU6050硬件运动中断
            if (motion_detector_is_motion_detected(&detector)) {
                // 在DEEP_SLEEP状态下不输出串口信息以节省功耗
                if (current_state != STATE_DEEP_SLEEP) {
                    ESP_LOGI(TAG, "🏃 [%02lu:%02lu:%02lu] 硬件运动检测触发！",
                             uptime_seconds / 3600, (uptime_seconds % 3600) / 60, uptime_seconds % 60);
                }
                motion_detected = true;
                sys_sleep_state.motion_count++;

                // 清除中断状态
                motion_detector_clear_interrupt_flag(&detector);
            }

            // 软件运动检测作为备用方案
            int16_t accel_data[3];
            int ret = motion_detector_get_motion_data(&detector, accel_data);
            if (ret == 0) {
                if (!first_reading) {
                    // 计算加速度变化量
                    int16_t delta_x = abs(accel_data[0] - last_accel_data[0]);
                    int16_t delta_y = abs(accel_data[1] - last_accel_data[1]);
                    int16_t delta_z = abs(accel_data[2] - last_accel_data[2]);


                    // 软件运动检测阈值（更敏感）
                    const int16_t software_threshold = 500; // 约0.12G变化

                    if (delta_x > software_threshold || delta_y > software_threshold || delta_z > software_threshold) {
                        // 在DEEP_SLEEP状态下不输出串口信息以节省功耗
                        if (current_state != STATE_DEEP_SLEEP) {
                            ESP_LOGI(TAG, "🏃 [%02lu:%02lu:%02lu] 软件运动检测触发！变化量 - ΔX:%d, ΔY:%d, ΔZ:%d",
                                     uptime_seconds / 3600, (uptime_seconds % 3600) / 60, uptime_seconds % 60,
                                     delta_x, delta_y, delta_z);
                        }
                            {
                                float ax = (float)accel_data[0];
                                float ay = (float)accel_data[1];
                                float az = (float)accel_data[2];
                                float mag_lsb = sqrtf(ax * ax + ay * ay + az * az);
                                float mag_g = mag_lsb / 8192.0f; // ±4g -> 8192 LSB/g
                                ESP_LOGI(TAG, "📊 软件运动检测加速度模值 - LSB: %.2f, G值: %.3f", mag_lsb, mag_g);
                            }

                        motion_detected = true;
                        sys_sleep_state.motion_count++;
                    }
                }

                // 更新上次读数
                last_accel_data[0] = accel_data[0];
                last_accel_data[1] = accel_data[1];
                last_accel_data[2] = accel_data[2];
                first_reading = false;
            }

            // 处理运动检测事件
            if (motion_detected) {
                // 显示运动检测LED指示（绿色LED 1秒）
                led_indicator_show_motion_detected(&indicator);

                // 处理状态机事件
                const char *state_name = (current_state == STATE_DEEP_SLEEP) ? "DEEP_SLEEP" :
                                        (current_state == STATE_ACTIVE) ? "ACTIVE" :
                                        (current_state == STATE_CONNECTED) ? "CONNECTED" : "ERROR";

                // 计算当前模值（使用刚刚读取的accel_data），并在非DEEP_SLEEP时打印
                if (ret == 0) {
                    float ax = (float)accel_data[0];
                    float ay = (float)accel_data[1];
                    float az = (float)accel_data[2];
                    float mag_lsb = sqrtf(ax * ax + ay * ay + az * az);
                    float mag_g = mag_lsb / 8192.0f; // ±4g -> 8192 LSB/g
                    if (current_state != STATE_DEEP_SLEEP) {
                        ESP_LOGI(TAG, "� [%02lu:%02lu:%02lu] 运动时加速度数据 - X:%d, Y:%d, Z:%d",
                                 uptime_seconds / 3600, (uptime_seconds % 3600) / 60, uptime_seconds % 60,
                                 accel_data[0], accel_data[1], accel_data[2]);
                        ESP_LOGI(TAG, "📊 运动时加速度模值 - LSB: %.2f, G值: %.3f", mag_lsb, mag_g);
                    }

                    // 使用服务层归一化公式：normalized_motion = mag_lsb / 800
                    float normalized_motion = motion_detector_normalize_magnitude_lsb(mag_lsb);

                    // 基于抽象阈值的比较逻辑
                    if (current_state == STATE_DEEP_SLEEP) {
                        if (normalized_motion > DEEP_SLEEP_THRESHOLD) {
                            ESP_LOGI(TAG, "🔄 [%02lu:%02lu:%02lu] 状态转换: %s -> ACTIVE | 归一化%.2f>阈值(%d)",
                                     uptime_seconds / 3600, (uptime_seconds % 3600) / 60, uptime_seconds % 60,
                                     state_name, normalized_motion, DEEP_SLEEP_THRESHOLD);
                            state_machine_process_event(&sm, EVENT_MOTION_DETECTED);
                            state_machine_reset_active_timer(&sm);
                            schedule_active_led_after(1000);
                        }
                    } else if (current_state == STATE_ACTIVE) {
                        if (normalized_motion > ACTIVE_THRESHOLD && normalized_motion < DEEP_SLEEP_THRESHOLD) {
                            ESP_LOGI(TAG, "� [%02lu:%02lu:%02lu] ACTIVE状态运动检测 | 10<归一化(%.2f)<30 -> 重置计时器并恢复100ms广播",
                                     uptime_seconds / 3600, (uptime_seconds % 3600) / 60, uptime_seconds % 60,
                                     normalized_motion);
                            state_machine_process_event(&sm, EVENT_MOTION_DETECTED);
                            ble_manager_update_advertising_interval(&ble_mgr, DEFAULT_ADV_INTERVAL_1);
                            ble_manager_reset_advertising_phase(&ble_mgr);
                        }
                    }
                }
            }

            last_motion_check = current_time;
        }

        // 检查状态变化并更新LED指示
        static enum system_state last_state = STATE_ERROR;  // 初始化为不同的状态

        if (current_state != last_state) {
            const char *last_state_name = (last_state == STATE_DEEP_SLEEP) ? "DEEP_SLEEP" :
                                         (last_state == STATE_ACTIVE) ? "ACTIVE" :
                                         (last_state == STATE_CONNECTED) ? "CONNECTED" :
                                         (last_state == STATE_ERROR) ? "ERROR" : "UNKNOWN";
            const char *current_state_name = (current_state == STATE_DEEP_SLEEP) ? "DEEP_SLEEP" :
                                            (current_state == STATE_ACTIVE) ? "ACTIVE" :
                                            (current_state == STATE_CONNECTED) ? "CONNECTED" :
                                            (current_state == STATE_ERROR) ? "ERROR" : "UNKNOWN";

            ESP_LOGI(TAG, "🔄 [%02lu:%02lu:%02lu] 状态变化: %s -> %s",
                     uptime_seconds / 3600, (uptime_seconds % 3600) / 60, uptime_seconds % 60,
                     last_state_name, current_state_name);

            switch (current_state) {
                case STATE_DEEP_SLEEP:
                    // 进入深度睡眠状态，先取消可能存在的红灯延时调度，熄灭所有LED
                    cancel_active_led_schedule();
                    led_indicator_show_deep_sleep_state(&indicator);
                    ESP_LOGI(TAG, "💤 [%02lu:%02lu:%02lu] 已进入DEEP_SLEEP状态，所有LED已熄灭",
                             uptime_seconds / 3600, (uptime_seconds % 3600) / 60, uptime_seconds % 60);
                    break;

                case STATE_ACTIVE:
                    // 进入活跃状态，红色LED闪烁：若从DEEP_SLEEP进入，延迟1秒以保留绿色提示
                    if (last_state == STATE_DEEP_SLEEP) {
                        schedule_active_led_after(1000);
                    } else {
                        led_indicator_show_active_state(&indicator);
                    }
                    ESP_LOGI(TAG, "🔴 [%02lu:%02lu:%02lu] 已进入ACTIVE状态，红色LED闪烁 (0.5秒周期)",
                             uptime_seconds / 3600, (uptime_seconds % 3600) / 60, uptime_seconds % 60);
                    break;

                case STATE_CONNECTED:
                    // 进入连接状态，取消可能存在的红灯延时调度，显示三色LED同步闪烁
                    cancel_active_led_schedule();
                    led_indicator_show_connected_state(&indicator);
                    ESP_LOGI(TAG, "🔵 [%02lu:%02lu:%02lu] 已进入CONNECTED状态，三色LED同步闪烁 (1秒周期)",
                             uptime_seconds / 3600, (uptime_seconds % 3600) / 60, uptime_seconds % 60);
                    break;

                case STATE_ERROR:
                    // 进入错误状态
                    led_indicator_show_error(&indicator, ERROR_CONFIG_INVALID);
                    ESP_LOGE(TAG, "❌ [%02lu:%02lu:%02lu] 已进入ERROR状态",
                             uptime_seconds / 3600, (uptime_seconds % 3600) / 60, uptime_seconds % 60);
                    break;
            }

            last_state = current_state;
        }

        // 短暂延时，避免CPU占用过高
        vTaskDelay(pdMS_TO_TICKS(50));  // 50ms延时，提高响应性
    }

#if !CONFIG_ESP_TASK_WDT_INIT
    // If we manually initialized the TWDT, deintialize it now
    ESP_ERROR_CHECK(esp_task_wdt_deinit());
#endif // CONFIG_ESP_TASK_WDT_INIT
}