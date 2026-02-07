#ifndef DRIVER_H
#define DRIVER_H

#include <driver/gpio.h>
#include <driver/i2c_master.h>
#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>
#include "esp_timer.h"
#include "system_types.h"

// ================ I2C 默认传输参数（原 include/config.h） ================
// 如需在项目级覆盖，可在编译选项中 -D 重定义，或在包含本头之前先 #define。
#ifndef I2C_DEFAULT_TIMEOUT_MS
#define I2C_DEFAULT_TIMEOUT_MS 1000 // 默认超时时间：1秒
#endif

#ifndef I2C_DEFAULT_MAX_RETRIES
#define I2C_DEFAULT_MAX_RETRIES 0 // 默认重试次数：0（不重试）
#endif

#ifndef I2C_DEFAULT_RETRY_DELAY_MS
#define I2C_DEFAULT_RETRY_DELAY_MS 10 // 默认重试延迟：10毫秒
#endif

struct gpio_driver {
    bool is_initialized;
};

void gpio_driver_init(struct gpio_driver *driver);
void gpio_driver_configure_pin(struct gpio_driver *driver, const gpio_config_t *config);
void gpio_driver_set_level(struct gpio_driver *driver, gpio_num_t pin, bool level);
bool gpio_driver_get_level(struct gpio_driver *driver, gpio_num_t pin);
void gpio_driver_enable_interrupt(struct gpio_driver *driver, gpio_num_t pin, gpio_isr_t isr_handler);
void gpio_driver_disable_interrupt(struct gpio_driver *driver, gpio_num_t pin);

// ================ I2C总线驱动结构 ================
struct i2c_bus_driver {
    bool is_initialized;
    i2c_master_bus_handle_t bus_handle;      // I2C总线句柄（新API）
    i2c_port_num_t i2c_port;                 // I2C端口号（仅用于初始化和日志）
    gpio_num_t sda_pin;
    gpio_num_t scl_pin;
};

// ================ I2C设备结构 ================
struct i2c_device {
    bool is_initialized;
    i2c_master_dev_handle_t dev_handle;      // I2C设备句柄（新API）
    struct i2c_bus_driver *bus_driver;       // 所属的I2C总线驱动
    uint8_t device_addr;                     // I2C设备地址（7位）
    uint32_t scl_speed_hz;                   // 设备SCL时钟频率
    uint32_t scl_wait_us;                    // SCL等待时间（微秒）
};

// ================ I2C传输参数结构 ================
struct i2c_transfer_params {
    int timeout_ms;                          // 超时时间（毫秒），-1表示永久等待
    uint8_t max_retries;                     // 最大重试次数
    uint16_t retry_delay_ms;                 // 重试延迟时间（毫秒）
};

void i2c_bus_driver_init(struct i2c_bus_driver *driver);
void i2c_bus_driver_destroy(struct i2c_bus_driver *driver);
void i2c_device_init(struct i2c_device *device, struct i2c_bus_driver *bus_driver);
void i2c_device_destroy(struct i2c_device *device);
int i2c_device_write_register(struct i2c_device *device,
                               const uint8_t *write_buffer, size_t length,
                               const struct i2c_transfer_params *params);
int i2c_device_read_register(struct i2c_device *device, uint8_t reg_addr,
                              uint8_t *data, size_t length,
                              const struct i2c_transfer_params *params);

// ================ MPU6050配置结构 ================
struct mpu6050_config {
    uint8_t accel_range;        // 加速度计量程 (±4g)
    uint8_t motion_threshold;   // 运动阈值 (动态调整)
    uint8_t motion_duration;    // 运动持续时间 (15ms)
    bool gyro_enabled;          // 陀螺仪使能状态
    bool temp_enabled;          // 温度传感器使能状态
};

struct mpu6050_driver {
    struct i2c_device *i2c_dev;
    struct mpu6050_config current_config;
    bool is_initialized;
};

int mpu6050_driver_init(struct mpu6050_driver *driver, struct i2c_device *i2c_dev);
bool mpu6050_driver_verify_device(struct mpu6050_driver *driver);
int mpu6050_driver_configure_basic(struct mpu6050_driver *driver);
int mpu6050_driver_configure_motion_detection(struct mpu6050_driver *driver, 
                                               uint8_t threshold, uint8_t duration);
int mpu6050_driver_enable_motion_interrupt(struct mpu6050_driver *driver);
int mpu6050_driver_disable_motion_interrupt(struct mpu6050_driver *driver);
bool mpu6050_driver_is_motion_detected(struct mpu6050_driver *driver);
int mpu6050_driver_clear_interrupt_flag(struct mpu6050_driver *driver);
int mpu6050_driver_read_acceleration(struct mpu6050_driver *driver, int16_t accel_data[3]);
int mpu6050_driver_set_threshold_for_state(struct mpu6050_driver *driver, enum system_state state);

#endif // DRIVER_H