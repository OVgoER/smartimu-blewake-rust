#include "smartimu.h"
#include "system_types.h"
#include "esp_err.h"
#include "esp_log.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include <string.h>

static const char *TAG = "I2C_DRIVER";

// ================ I2C总线驱动函数实现 ================

void i2c_bus_driver_init(struct i2c_bus_driver *driver)
{
    if (!driver) {
        ESP_LOGE(TAG, "总线驱动指针为空");
        abort();
    }

    if (driver->is_initialized) {
        ESP_LOGW(TAG, "I2C总线已初始化");
        return;
    }

    // 使用新的 I2C Master 驱动 API (ESP-IDF 5.2+)
    i2c_master_bus_config_t bus_config = {
        .i2c_port = driver->i2c_port,
        .sda_io_num = driver->sda_pin,
        .scl_io_num = driver->scl_pin,
        .clk_source = I2C_CLK_SRC_DEFAULT,
        .glitch_ignore_cnt = 7,
        .flags.enable_internal_pullup = false,  // 手动设计上拉电阻
    };

    ESP_ERROR_CHECK(i2c_new_master_bus(&bus_config, &driver->bus_handle));

    driver->is_initialized = true;
    ESP_LOGI(TAG, "I2C总线初始化成功 - 端口:%d, SDA:GPIO%d, SCL:GPIO%d",
             driver->i2c_port, driver->sda_pin, driver->scl_pin);
}

void i2c_bus_driver_destroy(struct i2c_bus_driver *driver)
{
    // 编程错误：空指针 - 不允许，直接终止
    if (!driver) {
        ESP_LOGE(TAG, "总线驱动指针为空");
        abort();
    }

    // 允许重复调用 destroy
    if (!driver->is_initialized) {
        ESP_LOGW(TAG, "I2C总线未初始化");
        return;
    }

    // 使用新的 I2C Master API：删除总线
    ESP_ERROR_CHECK(i2c_del_master_bus(driver->bus_handle));

    driver->bus_handle = NULL;
    driver->is_initialized = false;
    ESP_LOGI(TAG, "I2C总线销毁成功");
}

// ================ I2C设备函数实现 ================

void i2c_device_init(struct i2c_device *device, struct i2c_bus_driver *bus_driver)
{
    if (!device) {
        ESP_LOGE(TAG, "设备指针为空");
        abort();
    }

    if (!bus_driver) {
        ESP_LOGE(TAG, "总线驱动指针为空");
        abort();
    }

    if (device->is_initialized) {
        ESP_LOGW(TAG, "I2C设备已初始化");
        return;
    }

    // 验证配置参数
    if (!bus_driver->is_initialized) {
        ESP_LOGE(TAG, "I2C总线未初始化");
        abort();
    }
    if (device->device_addr == 0) {
        ESP_LOGE(TAG, "I2C设备地址未设置");
        abort();
    }
    if (device->scl_speed_hz == 0) {
        ESP_LOGE(TAG, "I2C设备时钟频率未设置");
        abort();
    }

    // 设置总线驱动
    device->bus_driver = bus_driver;

    // 添加I2C设备到总线
    i2c_device_config_t dev_cfg = {
        .dev_addr_length = I2C_ADDR_BIT_LEN_7,
        .device_address = device->device_addr,
        .scl_speed_hz = device->scl_speed_hz,
        .scl_wait_us = device->scl_wait_us,
    };

    ESP_ERROR_CHECK(i2c_master_bus_add_device(device->bus_driver->bus_handle, &dev_cfg, &device->dev_handle));

    device->is_initialized = true;
    ESP_LOGI(TAG, "I2C设备初始化成功 - 地址:0x%02X, 时钟:%luHz, SCL等待:%luus",
             device->device_addr, device->scl_speed_hz, device->scl_wait_us);
}

void i2c_device_destroy(struct i2c_device *device)
{
    // 编程错误：空指针 - 不允许，直接终止
    if (!device) {
        ESP_LOGE(TAG, "设备指针为空");
        abort();
    }

    // 允许重复调用 destroy
    if (!device->is_initialized) {
        ESP_LOGW(TAG, "I2C设备未初始化");
        return;
    }

    // 从总线移除设备
    esp_err_t ret = i2c_master_bus_rm_device(device->dev_handle);
    if (ret != ESP_OK) {
        // 设备删除失败 - 系统错误，直接终止
        ESP_LOGE(TAG, "I2C设备删除失败: %s", esp_err_to_name(ret));
        abort();
    }

    device->dev_handle = NULL;
    device->is_initialized = false;
    ESP_LOGI(TAG, "I2C设备销毁成功");
}

int i2c_device_write_register(struct i2c_device *device,
                               const uint8_t *write_buffer, size_t length,
                               const struct i2c_transfer_params *params)
{
    // 编程错误：空指针 - 不允许，直接终止
    if (!device) {
        ESP_LOGE(TAG, "设备指针为空");
        abort();
    }

    // 编程错误：设备未初始化 - 不允许，直接终止
    if (!device->is_initialized) {
        ESP_LOGE(TAG, "I2C设备未初始化");
        abort();
    }

    // 编程错误：数据指针为空或长度为0 - 不允许，直接终止
    if (!write_buffer || length == 0) {
        ESP_LOGE(TAG, "写缓冲区指针为空或长度为0");
        abort();
    }

    // 如果传输参数为空，使用默认值
    int timeout_ms = params ? params->timeout_ms : I2C_DEFAULT_TIMEOUT_MS;
    uint8_t max_retries = params ? params->max_retries : I2C_DEFAULT_MAX_RETRIES;
    uint16_t retry_delay_ms = params ? params->retry_delay_ms : I2C_DEFAULT_RETRY_DELAY_MS;

    int retry_count = 0;
    esp_err_t ret;

    do {
        // 使用新的 I2C Master API：直接写入缓冲区（第一个字节是寄存器地址）
        ret = i2c_master_transmit(device->dev_handle, write_buffer, length, timeout_ms);

        if (ret == ESP_OK) {
            ESP_LOGD(TAG, "写入寄存器成功 - 设备:0x%02X, 寄存器:0x%02X, 长度:%d",
                     device->device_addr, write_buffer[0], length - 1);
            return 0;
        }

        // 编程错误：参数无效 - 不允许，直接终止
        if (ret == ESP_ERR_INVALID_ARG) {
            ESP_LOGE(TAG, "I2C传输参数无效（编程错误）- 设备:0x%02X, 寄存器:0x%02X",
                     device->device_addr, write_buffer[0]);
            abort();
        }

        // 允许的错误（超时、总线忙等）- 可以重试
        retry_count++;
        ESP_LOGW(TAG, "写入寄存器失败，重试 %d/%d - 错误: %s",
                 retry_count, max_retries, esp_err_to_name(ret));

        if (retry_count < max_retries) {
            vTaskDelay(pdMS_TO_TICKS(retry_delay_ms)); // 延迟后重试
        }

    } while (retry_count < max_retries);

    // I2C通信失败 - 允许的错误，返回对应的错误码
    ESP_LOGE(TAG, "写入寄存器最终失败 - 设备:0x%02X, 寄存器:0x%02X, 错误: %s",
             device->device_addr, write_buffer[0], esp_err_to_name(ret));

    // 根据错误类型返回不同的错误码
    if (ret == ESP_ERR_TIMEOUT) {
        return -ERROR_I2C_TIMEOUT;
    }
    return -ERROR_I2C_COMMUNICATION_FAILED;
}

int i2c_device_read_register(struct i2c_device *device, uint8_t reg_addr,
                              uint8_t *data, size_t length,
                              const struct i2c_transfer_params *params)
{
    // 编程错误：空指针 - 不允许，直接终止
    if (!device) {
        ESP_LOGE(TAG, "设备指针为空");
        abort();
    }

    // 编程错误：设备未初始化 - 不允许，直接终止
    if (!device->is_initialized) {
        ESP_LOGE(TAG, "I2C设备未初始化");
        abort();
    }

    // 编程错误：数据指针为空或长度为0 - 不允许，直接终止
    if (!data || length == 0) {
        ESP_LOGE(TAG, "数据指针为空或长度为0");
        abort();
    }

    // 如果传输参数为空，使用默认值
    int timeout_ms = params ? params->timeout_ms : I2C_DEFAULT_TIMEOUT_MS;
    uint8_t max_retries = params ? params->max_retries : I2C_DEFAULT_MAX_RETRIES;
    uint16_t retry_delay_ms = params ? params->retry_delay_ms : I2C_DEFAULT_RETRY_DELAY_MS;

    int retry_count = 0;
    esp_err_t ret;

    do {
        // 使用新的 I2C Master API：先写寄存器地址，再读数据
        ret = i2c_master_transmit_receive(device->dev_handle, &reg_addr, 1, data, length, timeout_ms);

        if (ret == ESP_OK) {
            ESP_LOGD(TAG, "读取寄存器成功 - 设备:0x%02X, 寄存器:0x%02X, 长度:%d",
                     device->device_addr, reg_addr, length);
            return 0;
        }

        // 编程错误：参数无效 - 不允许，直接终止
        if (ret == ESP_ERR_INVALID_ARG) {
            ESP_LOGE(TAG, "I2C传输参数无效（编程错误）- 设备:0x%02X, 寄存器:0x%02X",
                     device->device_addr, reg_addr);
            abort();
        }

        // 允许的错误（超时、总线忙等）- 可以重试
        retry_count++;
        ESP_LOGW(TAG, "读取寄存器失败，重试 %d/%d - 错误: %s",
                 retry_count, max_retries, esp_err_to_name(ret));

        if (retry_count < max_retries) {
            vTaskDelay(pdMS_TO_TICKS(retry_delay_ms)); // 延迟后重试
        }

    } while (retry_count < max_retries);

    // I2C通信失败 - 允许的错误，返回对应的错误码
    ESP_LOGE(TAG, "读取寄存器最终失败 - 设备:0x%02X, 寄存器:0x%02X, 错误: %s",
             device->device_addr, reg_addr, esp_err_to_name(ret));

    // 根据错误类型返回不同的错误码
    if (ret == ESP_ERR_TIMEOUT) {
        return -ERROR_I2C_TIMEOUT;
    }
    return -ERROR_I2C_COMMUNICATION_FAILED;
}
