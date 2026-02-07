#include "smartimu.h"
#include "services.h"

#include <string.h>

#include <esp_log.h>
#include <esp_sleep.h>
#include <esp_task_wdt.h>
#include <esp_flash.h>
#include <esp_chip_info.h>
#include <nvs_flash.h>
#include <driver/gpio.h>

static const char *TAG = "INIT";

static void handle_wakeup_reason(struct system_sleep_state *sleep_state)
{
    esp_sleep_wakeup_cause_t wakeup_cause = esp_sleep_get_wakeup_cause();

    ESP_LOGI(TAG, "分析唤醒原因...");

    switch (wakeup_cause) {
        case ESP_SLEEP_WAKEUP_UNDEFINED:
            ESP_LOGI(TAG, "唤醒原因: 首次上电或软件重启");
            sleep_state->boot_count = 1;
            sleep_state->motion_count = 0;
            break;

        case ESP_SLEEP_WAKEUP_EXT0: // c6, s3
            // ESP_LOGI(TAG, "唤醒原因: EXT0中断 (GPIO%d)", MPU6050_INT_PIN);
            sleep_state->motion_count++;
            break;

        case ESP_SLEEP_WAKEUP_EXT1:
            ESP_LOGI(TAG, "唤醒原因: EXT1中断");
            break;

        case ESP_SLEEP_WAKEUP_TIMER:
            ESP_LOGI(TAG, "唤醒原因: 定时器唤醒");
            break;

        case ESP_SLEEP_WAKEUP_TOUCHPAD:
            ESP_LOGI(TAG, "唤醒原因: 触摸唤醒");
            break;

        case ESP_SLEEP_WAKEUP_ULP:
            ESP_LOGI(TAG, "唤醒原因: ULP唤醒");
            break;

        case ESP_SLEEP_WAKEUP_GPIO: // esp32c3, RTC powered IO only
            ESP_LOGI(TAG, "唤醒原因: GPIO唤醒");
            sleep_state->motion_count++;
            break;

        case ESP_SLEEP_WAKEUP_UART:
            ESP_LOGI(TAG, "唤醒原因: UART唤醒");
            break;

        default:
            ESP_LOGE(TAG, "唤醒原因: 未知 (%d)", wakeup_cause);
            abort();
            break;
    }
}

void system_init(struct system_sleep_state *sleep_state, struct system_context *ctx)
{
    if (!sleep_state) {
        ESP_LOGE(TAG, "睡眠状态指针为空");
        abort();
    }

    if (!ctx) {
        ESP_LOGE(TAG, "系统上下文指针为空");
        abort();
    }

    ESP_LOGI(TAG, "🌟 ESP32C3智能IMU传感器启动 - 诊断模式");
    ESP_LOGI(TAG, "启动次数: %lu", sleep_state->boot_count++);
    ESP_LOGI(TAG, "运动检测次数: %lu", sleep_state->motion_count);

    ESP_LOGI(TAG, "唤醒原因判断");
    handle_wakeup_reason(sleep_state);

    if (sleep_state->boot_count == 1) {
        ESP_LOGI(TAG, "硬件环境验证");
        verify_esp_hardware();
    }

    // NVS初始化
    ESP_LOGI(TAG, "NVS初始化");
    esp_err_t ret = nvs_flash_init();
    if (ret == ESP_ERR_NVS_NO_FREE_PAGES || ret == ESP_ERR_NVS_NEW_VERSION_FOUND) {
        ESP_LOGW(TAG, "NVS分区空间不足或版本不匹配，擦除并重新初始化");
        ESP_ERROR_CHECK(nvs_flash_erase());
        ret = nvs_flash_init();
    }
    ESP_ERROR_CHECK(ret);

    gpio_driver_init(ctx->gpio_drv);

    led_indicator_init(ctx->indicator, ctx->gpio_drv);

    ESP_ERROR_CHECK(power_manager_init(ctx->pm));

    // I2C总线初始化
    i2c_bus_driver_init(ctx->i2c_bus);

    // MPU6050 I2C设备初始化
    i2c_device_init(ctx->mpu6050_dev, ctx->i2c_bus);

    // MPU6050驱动初始化（允许失败）
    int ret2 = mpu6050_driver_init(ctx->mpu_drv, ctx->mpu6050_dev);
    if (ret2 != 0) {
        ESP_LOGW(TAG, "⚠️  MPU6050设备未找到，将在模拟模式下运行");
    }

    // 看门狗初始化
    ESP_LOGI(TAG, "看门狗初始化");
    int timeout_ms = 30000;

//     // TODO: is this check needed?
//     esp_err_t ret = esp_task_wdt_status(NULL);
//     if (ret == ESP_OK)
//         return;

// #if !CONFIG_ESP_TASK_WDT_INIT
    esp_task_wdt_config_t wdt_config = {
        .timeout_ms = timeout_ms,
        .idle_core_mask = (1 << portNUM_PROCESSORS) - 1,  // 监控所有核心
        .trigger_panic = true
    };
    ESP_ERROR_CHECK(esp_task_wdt_init(&wdt_config));
// #endif // CONFIG_ESP_TASK_WDT_INIT

    ESP_ERROR_CHECK(esp_task_wdt_add(NULL));
    // ESP_ERROR_CHECK(esp_task_wdt_status(NULL));

}