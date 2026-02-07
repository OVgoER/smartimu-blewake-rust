#include "smartimu.h"

#include "esp_err.h"
#include "esp_log.h"
#include <driver/gpio.h>

static const char *TAG = "GPIO_DRIVER";

void gpio_driver_init(struct gpio_driver *driver)
{
    if (!driver) {
        ESP_LOGE(TAG, "GPIO驱动指针为空，程序终止");
        abort();
    }

    if (driver->is_initialized) {
        ESP_LOGW(TAG, "GPIO驱动已初始化");
        return;
    }

    // 安装 GPIO ISR 服务（如果尚未安装）
    esp_err_t ret = gpio_install_isr_service(0);
    if (ret != ESP_OK && ret != ESP_ERR_INVALID_STATE) {
        ESP_LOGE(TAG, "安装GPIO ISR服务失败: %s，程序终止", esp_err_to_name(ret));
        abort();
    }

    driver->is_initialized = true;
    ESP_LOGI(TAG, "GPIO驱动初始化完成（未配置任何引脚）");
}

void gpio_driver_configure_pin(struct gpio_driver *driver, const gpio_config_t *config)
{
    if (!driver || !config) {
        ESP_LOGE(TAG, "GPIO配置参数为空，程序终止");
        abort();
    }

    ESP_ERROR_CHECK(gpio_config(config));

    ESP_LOGD(TAG, "GPIO配置成功");
}

void gpio_driver_set_level(struct gpio_driver *driver, gpio_num_t pin, bool level)
{
    if (!driver || !driver->is_initialized) {
        ESP_LOGE(TAG, "GPIO驱动未初始化，程序终止");
        abort();
    }

    ESP_ERROR_CHECK(gpio_set_level(pin, level));

    ESP_LOGD(TAG, "GPIO%d电平设置为%lu", pin, level);
}

bool gpio_driver_get_level(struct gpio_driver *driver, gpio_num_t pin)
{
    if (!driver || !driver->is_initialized) {
        ESP_LOGE(TAG, "GPIO驱动未初始化，程序终止");
        abort();
    }

    int level = gpio_get_level(pin);
    ESP_LOGD(TAG, "GPIO%d电平为%d", pin, level);
    return level != 0;
}

void gpio_driver_enable_interrupt(struct gpio_driver *driver, gpio_num_t pin, gpio_isr_t isr_handler)
{
    if (!driver || !driver->is_initialized) {
        ESP_LOGE(TAG, "GPIO驱动未初始化，程序终止");
        abort();
    }

    if (!isr_handler) {
        ESP_LOGE(TAG, "中断处理函数为空，程序终止");
        abort();
    }

    ESP_ERROR_CHECK(gpio_isr_handler_add(pin, isr_handler, (void *)pin));

    ESP_LOGI(TAG, "GPIO%d中断已启用", pin);
}

void gpio_driver_disable_interrupt(struct gpio_driver *driver, gpio_num_t pin)
{
    if (!driver || !driver->is_initialized) {
        ESP_LOGE(TAG, "GPIO驱动未初始化，程序终止");
        abort();
    }

    ESP_ERROR_CHECK(gpio_isr_handler_remove(pin));

    ESP_LOGI(TAG, "GPIO%d中断已禁用", pin);
}
