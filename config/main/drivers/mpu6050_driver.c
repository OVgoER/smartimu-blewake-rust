#include "smartimu.h"
#include "driver.h"
#include "esp_log.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"

static const char *TAG = "MPU6050_DRIVER";

// MPU6050寄存器值定义
#define MPU6050_DEVICE_ID           0x68
#define MPU6050_PWR_MGMT_1_RESET    0x80
#define MPU6050_PWR_MGMT_1_WAKE     0x00
#define MPU6050_ACCEL_CONFIG_4G     0x09  // ±4g量程 (AFS_SEL=1) + DHPF=5Hz 高通，用于相对加速度/忽略重力
#define MPU6050_INT_PIN_CFG_LOW     0x80  // 低电平有效
#define MPU6050_INT_ENABLE_MOT      0x40  // 运动中断使能
#define MPU6050_MOT_DETECT_CTRL_XYZ 0x15  // XYZ三轴检测
#define MPU6050_PWR_MGMT_2_GYRO_OFF 0x07  // 关闭陀螺仪
#define MPU6050_PWR_MGMT_1_TEMP_OFF 0x08  // 关闭温度传感器

// 默认传输参数
static const struct i2c_transfer_params mpu6050_transfer_params = {
    .timeout_ms = 1000,
    .max_retries = 3,
    .retry_delay_ms = 10
};

/**
 * @brief 写入MPU6050寄存器
 */
static int write_mpu6050_register(struct mpu6050_driver *driver, uint8_t reg, uint8_t value)
{
    uint8_t write_buffer[2] = {reg, value};
    return i2c_device_write_register(driver->i2c_dev, write_buffer, 2, &mpu6050_transfer_params);
}

/**
 * @brief 读取MPU6050寄存器
 */
static int read_mpu6050_register(struct mpu6050_driver *driver, uint8_t reg, uint8_t *value)
{
    return i2c_device_read_register(driver->i2c_dev, reg, value, 1, &mpu6050_transfer_params);
}

/**
 * @brief 配置MPU6050基础设置
 */
static int configure_mpu6050(struct mpu6050_driver *driver)
{
    int ret;

    // 复位设备
    ret = write_mpu6050_register(driver, MPU6050_PWR_MGMT_1, MPU6050_PWR_MGMT_1_RESET);
    if (ret != 0) {
        ESP_LOGE(TAG, "MPU6050复位失败");
        //return ret;
        abort();
    }
    vTaskDelay(pdMS_TO_TICKS(100)); // 等待复位完成

    // 唤醒设备
    ret = write_mpu6050_register(driver, MPU6050_PWR_MGMT_1, MPU6050_PWR_MGMT_1_WAKE);
    if (ret != 0) {
        ESP_LOGE(TAG, "MPU6050唤醒失败");
        //return ret;
        abort();
    }
    vTaskDelay(pdMS_TO_TICKS(10));

    // 配置加速度计量程为±4g
    ret = write_mpu6050_register(driver, MPU6050_ACCEL_CONFIG, MPU6050_ACCEL_CONFIG_4G);
    if (ret != 0) {
        ESP_LOGE(TAG, "配置加速度计量程失败");
        //return ret;
        abort();
    }

    // 关闭陀螺仪以节省功耗
    ret = write_mpu6050_register(driver, MPU6050_PWR_MGMT_2, MPU6050_PWR_MGMT_2_GYRO_OFF);
    if (ret != 0) {
        ESP_LOGE(TAG, "关闭陀螺仪失败");
        //return ret;
        abort();
    }

    // 关闭温度传感器以节省功耗
    ret = write_mpu6050_register(driver, MPU6050_PWR_MGMT_1, MPU6050_PWR_MGMT_1_TEMP_OFF);
    if (ret != 0) {
        ESP_LOGE(TAG, "关闭温度传感器失败");
        //return ret;
        abort();
    }

    ESP_LOGI(TAG, "MPU6050基础配置完成");
    return 0;
}

int mpu6050_driver_init(struct mpu6050_driver *driver, struct i2c_device *i2c_dev)
{
    if (!driver || !i2c_dev) {
        ESP_LOGE(TAG, "驱动指针为空");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    if (!i2c_dev->is_initialized) {
        ESP_LOGE(TAG, "I2C设备未初始化");
        return -ERROR_I2C_INIT_FAILED;
    }

    if (driver->is_initialized) {
        ESP_LOGW(TAG, "MPU6050驱动已初始化");
        return 0;
    }

    driver->i2c_dev = i2c_dev;
    
    // 验证设备连接
    if (!mpu6050_driver_verify_device(driver)) {
        ESP_LOGE(TAG, "MPU6050设备验证失败");
        return -ERROR_MPU6050_NOT_FOUND;
    }

    // 配置基础设置
    int ret = configure_mpu6050(driver);
    if (ret != 0) {
        ESP_LOGE(TAG, "MPU6050配置失败");
        return ret;
    }

    // 初始化配置结构
    driver->current_config.accel_range = 4; // ±4g
    driver->current_config.motion_threshold = HW_DEEP_SLEEP_MOT_THR_LSB; // hardware LSB threshold for deep sleep
    driver->current_config.motion_duration = MOTION_DURATION_MS;
    driver->current_config.gyro_enabled = false;
    driver->current_config.temp_enabled = false;

    driver->is_initialized = true;
    ESP_LOGI(TAG, "MPU6050驱动初始化成功");
    
    return 0;
}

bool mpu6050_driver_verify_device(struct mpu6050_driver *driver)
{
    if (!driver || !driver->i2c_dev) {
        ESP_LOGE(TAG, "驱动指针为空");
        return false;
    }

    uint8_t device_id;
    int ret = read_mpu6050_register(driver, MPU6050_WHO_AM_I, &device_id);
    
    if (ret != 0) {
        ESP_LOGE(TAG, "读取WHO_AM_I寄存器失败");
        return false;
    }

    if (device_id != MPU6050_DEVICE_ID) {
        ESP_LOGE(TAG, "设备ID不匹配 - 期望:0x%02X, 实际:0x%02X", MPU6050_DEVICE_ID, device_id);
        return false;
    }

    ESP_LOGI(TAG, "MPU6050设备验证成功 - 设备ID:0x%02X", device_id);
    return true;
}

int mpu6050_driver_configure_basic(struct mpu6050_driver *driver)
{
    if (!driver || !driver->is_initialized) {
        ESP_LOGE(TAG, "MPU6050驱动未初始化");
        return -ERROR_MPU6050_NOT_FOUND;
    }

    return configure_mpu6050(driver);
}

int mpu6050_driver_configure_motion_detection(struct mpu6050_driver *driver, 
                                               uint8_t threshold, uint8_t duration)
{
    if (!driver || !driver->is_initialized) {
        ESP_LOGE(TAG, "MPU6050驱动未初始化");
        return -ERROR_MPU6050_NOT_FOUND;
    }

    int ret;

    // 设置运动阈值
    ret = write_mpu6050_register(driver, MPU6050_MOT_THR, threshold);
    if (ret != 0) {
        ESP_LOGE(TAG, "设置运动阈值失败");
        return ret;
    }

    // 设置运动持续时间
    ret = write_mpu6050_register(driver, MPU6050_MOT_DUR, duration);
    if (ret != 0) {
        ESP_LOGE(TAG, "设置运动持续时间失败");
        return ret;
    }

    // 配置中断引脚为低电平有效
    ret = write_mpu6050_register(driver, MPU6050_INT_PIN_CFG, MPU6050_INT_PIN_CFG_LOW);
    if (ret != 0) {
        ESP_LOGE(TAG, "配置中断引脚失败");
        return ret;
    }

    // 启用XYZ三轴运动检测
    ret = write_mpu6050_register(driver, MPU6050_MOT_DETECT_CTRL, MPU6050_MOT_DETECT_CTRL_XYZ);
    if (ret != 0) {
        ESP_LOGE(TAG, "启用三轴运动检测失败");
        return ret;
    }

    // 更新配置
    driver->current_config.motion_threshold = threshold;
    driver->current_config.motion_duration = duration;

    ESP_LOGI(TAG, "运动检测配置完成 - 阈值:%d, 持续时间:%dms", threshold, duration);
    return 0;
}

int mpu6050_driver_enable_motion_interrupt(struct mpu6050_driver *driver)
{
    if (!driver || !driver->is_initialized) {
        ESP_LOGE(TAG, "MPU6050驱动未初始化");
        return -ERROR_MPU6050_NOT_FOUND;
    }

    int ret = write_mpu6050_register(driver, MPU6050_INT_ENABLE, MPU6050_INT_ENABLE_MOT);
    if (ret != 0) {
        ESP_LOGE(TAG, "启用运动中断失败");
        return ret;
    }

    ESP_LOGI(TAG, "运动中断已启用");
    return 0;
}

int mpu6050_driver_disable_motion_interrupt(struct mpu6050_driver *driver)
{
    if (!driver || !driver->is_initialized) {
        ESP_LOGE(TAG, "MPU6050驱动未初始化");
        return -ERROR_MPU6050_NOT_FOUND;
    }

    int ret = write_mpu6050_register(driver, MPU6050_INT_ENABLE, 0x00);
    if (ret != 0) {
        ESP_LOGE(TAG, "禁用运动中断失败");
        return ret;
    }

    ESP_LOGI(TAG, "运动中断已禁用");
    return 0;
}

bool mpu6050_driver_is_motion_detected(struct mpu6050_driver *driver)
{
    if (!driver || !driver->is_initialized) {
        ESP_LOGE(TAG, "MPU6050驱动未初始化");
        return false;
    }

    uint8_t int_status;
    int ret = read_mpu6050_register(driver, MPU6050_INT_STATUS, &int_status);
    
    if (ret != 0) {
        ESP_LOGE(TAG, "读取中断状态失败");
        return false;
    }

    // 检查运动中断位 (bit 6)
    bool motion_detected = (int_status & 0x40) != 0;
    
    if (motion_detected) {
        ESP_LOGD(TAG, "检测到运动 - 中断状态:0x%02X", int_status);
    }

    return motion_detected;
}

int mpu6050_driver_clear_interrupt_flag(struct mpu6050_driver *driver)
{
    if (!driver || !driver->is_initialized) {
        ESP_LOGE(TAG, "MPU6050驱动未初始化");
        return -ERROR_MPU6050_NOT_FOUND;
    }

    uint8_t int_status;
    int ret = read_mpu6050_register(driver, MPU6050_INT_STATUS, &int_status);
    
    if (ret != 0) {
        ESP_LOGE(TAG, "清除中断标志失败");
        return ret;
    }

    ESP_LOGD(TAG, "中断标志已清除 - 状态:0x%02X", int_status);
    return 0;
}

int mpu6050_driver_read_acceleration(struct mpu6050_driver *driver, int16_t accel_data[3])
{
    if (!driver || !driver->is_initialized) {
        ESP_LOGE(TAG, "MPU6050驱动未初始化");
        return -ERROR_MPU6050_NOT_FOUND;
    }

    if (!accel_data) {
        ESP_LOGE(TAG, "加速度数据指针为空");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    uint8_t raw_data[6];
    int ret = i2c_device_read_register(driver->i2c_dev, 0x3B, raw_data, 6,
                                       &mpu6050_transfer_params); // ACCEL_XOUT_H开始

    if (ret != 0) {
        ESP_LOGE(TAG, "读取加速度数据失败");
        return ret;
    }

    // 组合高低字节
    accel_data[0] = (int16_t)((raw_data[0] << 8) | raw_data[1]); // X轴
    accel_data[1] = (int16_t)((raw_data[2] << 8) | raw_data[3]); // Y轴
    accel_data[2] = (int16_t)((raw_data[4] << 8) | raw_data[5]); // Z轴

    ESP_LOGD(TAG, "加速度数据 - X:%d, Y:%d, Z:%d", accel_data[0], accel_data[1], accel_data[2]);
    return 0;
}

int mpu6050_driver_set_threshold_for_state(struct mpu6050_driver *driver, enum system_state state)
{
    if (!driver || !driver->is_initialized) {
        ESP_LOGE(TAG, "MPU6050驱动未初始化");
        return -ERROR_MPU6050_NOT_FOUND;
    }

    uint8_t threshold;
    
    switch (state) {
        case STATE_DEEP_SLEEP:
            threshold = HW_DEEP_SLEEP_MOT_THR_LSB; // hardware LSB
            break;
        case STATE_ACTIVE:
        case STATE_CONNECTED:
            threshold = HW_ACTIVE_MOT_THR_LSB; // hardware LSB
            break;
        default:
            ESP_LOGE(TAG, "无效的系统状态: %d", state);
            return -ERROR_CONFIG_INVALID;
    }

    int ret = write_mpu6050_register(driver, MPU6050_MOT_THR, threshold);
    if (ret != 0) {
        ESP_LOGE(TAG, "设置状态阈值失败");
        return ret;
    }

    driver->current_config.motion_threshold = threshold;
    ESP_LOGI(TAG, "状态阈值已更新 - 状态:%d, 阈值:%d", state, threshold);
    
    return 0;
}