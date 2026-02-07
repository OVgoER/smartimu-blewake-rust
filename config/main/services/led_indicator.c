#include "services.h"
#include "esp_err.h"
#include "esp_log.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"

static const char *TAG = "LED_INDICATOR";

// LED闪烁定时器回调函数
static void blink_timer_callback(void *arg);
static void sync_blink_timer_callback(void *arg);

// 全局变量用于同步闪烁
static struct led_indicator *g_sync_indicator = NULL;
static esp_timer_handle_t g_sync_timer = NULL;
static uint32_t g_sync_blink_count = 0;
static uint32_t g_sync_max_blinks = 0;
// 运动检测绿色LED一次性定时器（独立于红灯闪烁）
static esp_timer_handle_t g_motion_green_timer = NULL;
static void motion_green_timer_cb(void *arg);


void led_indicator_init(struct led_indicator *indicator, struct gpio_driver *gpio_drv)
{
    if (!indicator || !gpio_drv) {
        ESP_LOGE(TAG, "指示器或GPIO驱动指针为空");
        abort();
    }

    if (!gpio_drv->is_initialized) {
        ESP_LOGE(TAG, "GPIO驱动未初始化");
        abort();
    }

    if (indicator->is_initialized) {
        ESP_LOGW(TAG, "LED指示器已初始化");
        return;
    }

    indicator->gpio_drv = gpio_drv;
    indicator->blink_timer = NULL;
    indicator->current_led = GPIO_NUM_NC;
    indicator->current_pattern = LED_PATTERN_OFF;
    indicator->blink_count = 0;
    indicator->max_blinks = 0;

    // 创建闪烁定时器
    esp_timer_create_args_t timer_args = {
        .callback = blink_timer_callback,
        .arg = indicator,
        .name = "led_blink_timer"
    };

    ESP_ERROR_CHECK(esp_timer_create(&timer_args, &indicator->blink_timer));

    // 创建同步闪烁定时器（全局）
    if (g_sync_timer == NULL) {
        esp_timer_create_args_t sync_timer_args = {
            .callback = sync_blink_timer_callback,
            .arg = NULL,
            .name = "led_sync_timer"
        };

        esp_err_t ret = esp_timer_create(&sync_timer_args, &g_sync_timer);
        if (ret != ESP_OK) {
            ESP_LOGE(TAG, "创建同步闪烁定时器失败: %s", esp_err_to_name(ret));
            ESP_ERROR_CHECK(esp_timer_delete(indicator->blink_timer));
            abort();
        }
    }

    indicator->is_initialized = true;
    ESP_LOGI(TAG, "LED指示器初始化成功");
}

int led_indicator_show_init_success(struct led_indicator *indicator)
{
    if (!indicator || !indicator->is_initialized) {
        ESP_LOGE(TAG, "LED指示器未初始化");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    ESP_LOGI(TAG, "显示初始化成功指示 - 黄色LED 2秒");
    return led_indicator_set_pattern(indicator, LED_BLE_PIN, LED_PATTERN_ON, 2000);
}

int led_indicator_show_motion_detected(struct led_indicator *indicator)
{
    if (!indicator || !indicator->is_initialized) {
        ESP_LOGE(TAG, "LED指示器未初始化");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    // 覆盖式绿色指示：不影响红色闪烁/同步闪烁，只控制绿色LED自身
    if (g_motion_green_timer == NULL) {
        esp_timer_create_args_t args = {
            .callback = motion_green_timer_cb,
            .arg = indicator,
            .name = "motion_green_off"
        };
        esp_err_t ret = esp_timer_create(&args, &g_motion_green_timer);
        if (ret != ESP_OK) {
            ESP_LOGE(TAG, "创建绿色LED定时器失败: %s", esp_err_to_name(ret));
            return -ERROR_MEMORY_ALLOCATION_FAILED;
        }
    } else {
        esp_timer_stop(g_motion_green_timer);
    }

    // 立即点亮绿色LED，并在1秒后自动熄灭
    gpio_driver_set_level(indicator->gpio_drv, LED_STATUS_PIN, true);
    ESP_LOGI(TAG, "显示运动检测指示 - 绿色LED 1秒");
    esp_timer_start_once(g_motion_green_timer, 1000 * 1000);
    return 0;
}

int led_indicator_show_active_state(struct led_indicator *indicator)
{
    if (!indicator || !indicator->is_initialized) {
        ESP_LOGE(TAG, "LED指示器未初始化");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    ESP_LOGI(TAG, "显示活跃状态指示 - 红色LED闪烁 0.5秒周期");
    return led_indicator_set_pattern(indicator, LED_ERROR_PIN, LED_PATTERN_BLINK_FAST, 0); // 持续闪烁
}

int led_indicator_show_connected_state(struct led_indicator *indicator)
{
    if (!indicator || !indicator->is_initialized) {
        ESP_LOGE(TAG, "LED指示器未初始化");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    ESP_LOGI(TAG, "显示连接状态指示 - 三色LED同步闪烁");
    return led_indicator_sync_blink_all(indicator, 0); // 持续闪烁
}

int led_indicator_show_error(struct led_indicator *indicator, enum system_error error_code)
{
    if (!indicator || !indicator->is_initialized) {
        ESP_LOGE(TAG, "LED指示器未初始化");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    ESP_LOGI(TAG, "显示错误状态指示 - 错误代码:0x%02X", error_code);

    // 根据错误代码显示不同的闪烁模式
    switch (error_code) {
        case ERROR_I2C_INIT_FAILED:
        case ERROR_MPU6050_NOT_FOUND:
            // 硬件错误：红色LED快速闪烁3次
            return led_indicator_set_pattern(indicator, LED_ERROR_PIN, LED_PATTERN_TRIPLE_BLINK, 3000);

        case ERROR_BLE_INIT_FAILED:
            // BLE错误：黄色LED快速闪烁3次
            return led_indicator_set_pattern(indicator, LED_BLE_PIN, LED_PATTERN_TRIPLE_BLINK, 3000);

        case ERROR_CONFIG_INVALID:
        case ERROR_NVS_INIT_FAILED:
            // 配置错误：绿色LED快速闪烁3次
            return led_indicator_set_pattern(indicator, LED_STATUS_PIN, LED_PATTERN_TRIPLE_BLINK, 3000);

        default:
            // 通用错误：红色LED常亮
            return led_indicator_set_pattern(indicator, LED_ERROR_PIN, LED_PATTERN_ON, 5000);
    }
}

int led_indicator_show_deep_sleep_state(struct led_indicator *indicator)
{
    if (!indicator || !indicator->is_initialized) {
        ESP_LOGE(TAG, "LED指示器未初始化");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    ESP_LOGI(TAG, "进入深度睡眠状态 - 熄灭所有LED");
    return led_indicator_stop_all(indicator);
}

int led_indicator_stop_all(struct led_indicator *indicator)
{
    if (!indicator || !indicator->is_initialized) {
        ESP_LOGE(TAG, "LED指示器未初始化");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    // 停止单个LED定时器
    if (indicator->blink_timer) {
        esp_timer_stop(indicator->blink_timer);
    }

    // 停止同步闪烁定时器
    if (g_sync_timer) {
        esp_timer_stop(g_sync_timer);
    }
    // 停止绿色一次性定时器（如在1秒内切到其它状态）
    if (g_motion_green_timer) {
        esp_timer_stop(g_motion_green_timer);
    }

    // 关闭所有LED
    gpio_driver_set_level(indicator->gpio_drv, LED_STATUS_PIN, false);
    gpio_driver_set_level(indicator->gpio_drv, LED_BLE_PIN, false);
    gpio_driver_set_level(indicator->gpio_drv, LED_ERROR_PIN, false);

    indicator->current_pattern = LED_PATTERN_OFF;
    indicator->current_led = GPIO_NUM_NC;

    ESP_LOGI(TAG, "所有LED指示已停止");
    return 0;
}

int led_indicator_set_pattern(struct led_indicator *indicator, gpio_num_t led_pin,
                              enum led_pattern pattern, uint32_t duration_ms)
{
    if (!indicator || !indicator->is_initialized) {
        ESP_LOGE(TAG, "LED指示器未初始化");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    // 停止当前模式
    if (indicator->blink_timer) {
        esp_timer_stop(indicator->blink_timer);
    }
    // 停止同步闪烁定时器，避免并发影响
    if (g_sync_timer) {
        esp_timer_stop(g_sync_timer);
    }

    indicator->current_led = led_pin;
    indicator->current_pattern = pattern;
    indicator->blink_count = 0;

    switch (pattern) {
        case LED_PATTERN_OFF:
            gpio_driver_set_level(indicator->gpio_drv, led_pin, false);
            break;

        case LED_PATTERN_ON:
            gpio_driver_set_level(indicator->gpio_drv, led_pin, true);
            if (duration_ms > 0) {
                // 设置定时器在指定时间后关闭LED
                esp_timer_start_once(indicator->blink_timer, duration_ms * 1000);
            }
            break;

        case LED_PATTERN_BLINK_SLOW:
            indicator->max_blinks = (duration_ms > 0) ? (duration_ms / 1000) * 2 : 0; // 每秒2次切换
            esp_timer_start_periodic(indicator->blink_timer, 500 * 1000); // 500ms周期
            break;

        case LED_PATTERN_BLINK_FAST:
            // 需求：0.5秒周期（亮0.25秒，灭0.25秒）=> 每250ms切换一次
            indicator->max_blinks = (duration_ms > 0) ? (duration_ms / 250) : 0; // 每250ms切换
            esp_timer_start_periodic(indicator->blink_timer, 250 * 1000); // 250ms切换 => 0.5秒完整周期
            break;

        case LED_PATTERN_PULSE:
            // 100ms脉冲：点亮LED，然后设置定时器在100ms后关闭
            gpio_driver_set_level(indicator->gpio_drv, led_pin, true);
            esp_timer_start_once(indicator->blink_timer, 100 * 1000);
            indicator->max_blinks = 1; // 只闪一次
            break;

        case LED_PATTERN_TRIPLE_BLINK:
            indicator->max_blinks = 6; // 3次闪烁 = 6次切换
            esp_timer_start_periodic(indicator->blink_timer, 200 * 1000); // 200ms周期
            break;

        default:
            ESP_LOGE(TAG, "无效的LED模式: %d", pattern);
            return -ERROR_CONFIG_INVALID;
    }

    ESP_LOGD(TAG, "LED GPIO%d模式设置为%d，持续时间%lums", led_pin, pattern, duration_ms);
    return 0;
}

int led_indicator_sync_blink_all(struct led_indicator *indicator, uint32_t duration_ms)
{
    if (!indicator || !indicator->is_initialized) {
        ESP_LOGE(TAG, "LED指示器未初始化");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    // 停止当前所有模式
    led_indicator_stop_all(indicator);

    // 设置全局变量
    g_sync_indicator = indicator;
    g_sync_blink_count = 0;
    g_sync_max_blinks = (duration_ms > 0) ? (duration_ms / 500) : 0; // 每500ms切换一次，形成1秒完整周期

    // 启动同步闪烁定时器 - 500ms切换，形成1秒周期（亮0.5s/灭0.5s）
    esp_timer_start_periodic(g_sync_timer, 500 * 1000); // 500ms周期

    ESP_LOGD(TAG, "同步闪烁已启动，持续时间%lums", duration_ms);

    return 0;
}

// 单个LED闪烁定时器回调
static void blink_timer_callback(void *arg)
{
    struct led_indicator *indicator = (struct led_indicator *)arg;

    if (!indicator || !indicator->is_initialized) {
        return;
    }

    // 检查是否达到最大闪烁次数
    if (indicator->max_blinks > 0 && indicator->blink_count >= indicator->max_blinks) {
        esp_timer_stop(indicator->blink_timer);
        gpio_driver_set_level(indicator->gpio_drv, indicator->current_led, false);
        indicator->current_pattern = LED_PATTERN_OFF;
        return;
    }

    // 切换LED状态
    bool current_level = gpio_driver_get_level(indicator->gpio_drv, indicator->current_led);
    gpio_driver_set_level(indicator->gpio_drv, indicator->current_led, !current_level);

    indicator->blink_count++;

    // 对于LED_PATTERN_ON模式的定时关闭
    if (indicator->current_pattern == LED_PATTERN_ON && indicator->blink_count == 1) {
        esp_timer_stop(indicator->blink_timer);
        gpio_driver_set_level(indicator->gpio_drv, indicator->current_led, false);
        indicator->current_pattern = LED_PATTERN_OFF;
    }
}

// 同步闪烁定时器回调
static void sync_blink_timer_callback(void *arg)
{
    if (!g_sync_indicator || !g_sync_indicator->is_initialized) {
        return;
    }

    // 检查是否达到最大闪烁次数
    if (g_sync_max_blinks > 0 && g_sync_blink_count >= g_sync_max_blinks) {
        esp_timer_stop(g_sync_timer);
        gpio_driver_set_level(g_sync_indicator->gpio_drv, LED_STATUS_PIN, false);
        gpio_driver_set_level(g_sync_indicator->gpio_drv, LED_BLE_PIN, false);
        gpio_driver_set_level(g_sync_indicator->gpio_drv, LED_ERROR_PIN, false);
        return;
    }

    // 同步切换所有LED状态
    bool current_level = gpio_driver_get_level(g_sync_indicator->gpio_drv, LED_STATUS_PIN);
    bool new_state = !current_level;

    gpio_driver_set_level(g_sync_indicator->gpio_drv, LED_STATUS_PIN, new_state);
    gpio_driver_set_level(g_sync_indicator->gpio_drv, LED_BLE_PIN, new_state);
    gpio_driver_set_level(g_sync_indicator->gpio_drv, LED_ERROR_PIN, new_state);

    g_sync_blink_count++;
}

// 绿色LED一次性关闭回调
static void motion_green_timer_cb(void *arg)
{
    struct led_indicator *indicator = (struct led_indicator *)arg;
    if (!indicator || !indicator->is_initialized) return;
    gpio_driver_set_level(indicator->gpio_drv, LED_STATUS_PIN, false);
}
