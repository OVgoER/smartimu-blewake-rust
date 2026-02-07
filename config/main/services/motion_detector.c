#include "services.h"
#include "esp_log.h"
#include "freertos/FreeRTOS.h"
#include <math.h>
#include "freertos/task.h"

static const char *TAG = "MOTION_DETECTOR";

int motion_detector_init(struct motion_detector *detector, struct mpu6050_driver *mpu_drv)
{
    if (!detector || !mpu_drv) {
        ESP_LOGE(TAG, "检测器或MPU驱动指针为空");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    if (!mpu_drv->is_initialized) {
        ESP_LOGE(TAG, "MPU6050驱动未初始化");
        return -ERROR_MPU6050_NOT_FOUND;
    }

    if (detector->is_initialized) {
        ESP_LOGW(TAG, "运动检测器已初始化");
        return 0;
    }

    detector->mpu_drv = mpu_drv;

    // 初始化配置（硬件阈值采用LSB，抽象阈值在服务/应用层比较）
    detector->current_config.accel_range = 4; // ±4g
    detector->current_config.motion_threshold = HW_DEEP_SLEEP_MOT_THR_LSB; // hardware LSB threshold
    detector->current_config.motion_duration = MOTION_DURATION_MS;
    detector->current_config.gyro_enabled = false;
    detector->current_config.temp_enabled = false;

    // 配置MPU6050运动检测参数（使用硬件阈值LSB）
    int ret = mpu6050_driver_configure_motion_detection(detector->mpu_drv,
                                                        detector->current_config.motion_threshold,
                                                        detector->current_config.motion_duration);
    if (ret != 0) {
        ESP_LOGE(TAG, "配置MPU6050运动检测失败");
        return ret;
    }

    detector->is_initialized = true;
    ESP_LOGI(TAG, "运动检测器初始化成功 - 阈值:%d, 持续时间:%dms",
             detector->current_config.motion_threshold,
             detector->current_config.motion_duration);

    return 0;
}

int motion_detector_set_threshold(struct motion_detector *detector, enum system_state state)
{
    if (!detector || !detector->is_initialized) {
        ESP_LOGE(TAG, "运动检测器未初始化");
        return -ERROR_MPU6050_NOT_FOUND;
    }

    uint8_t new_threshold;
    const char *state_name;

    switch (state) {
        case STATE_DEEP_SLEEP:
            new_threshold = HW_DEEP_SLEEP_MOT_THR_LSB; // 硬件LSB阈值
            state_name = "DEEP_SLEEP";
            break;
        case STATE_ACTIVE:
        case STATE_CONNECTED:
            new_threshold = HW_ACTIVE_MOT_THR_LSB; // 硬件LSB阈值
            state_name = (state == STATE_ACTIVE) ? "ACTIVE" : "CONNECTED";
            break;
        default:
            ESP_LOGE(TAG, "无效的系统状态: %d", state);
            return -ERROR_CONFIG_INVALID;
    }

    // 如果阈值没有变化，直接返回
    if (detector->current_config.motion_threshold == new_threshold) {
        ESP_LOGD(TAG, "阈值未变化，跳过设置");
        return 0;
    }

    // 使用MPU6050驱动设置阈值
    int ret = mpu6050_driver_set_threshold_for_state(detector->mpu_drv, state);
    if (ret != 0) {
        ESP_LOGE(TAG, "设置MPU6050阈值失败");
        return ret;
    }

    // 更新本地配置
    detector->current_config.motion_threshold = new_threshold;

    ESP_LOGI(TAG, "运动检测阈值已更新 - 状态:%s, 阈值:%d LSB (%.3fG@±4g)",
             state_name, new_threshold, (float)new_threshold / 256.0f);

    return 0;
}

int motion_detector_enable_interrupt(struct motion_detector *detector)
{
    if (!detector || !detector->is_initialized) {
        ESP_LOGE(TAG, "运动检测器未初始化");
        return -ERROR_MPU6050_NOT_FOUND;
    }

    int ret = mpu6050_driver_enable_motion_interrupt(detector->mpu_drv);
    if (ret != 0) {
        ESP_LOGE(TAG, "启用运动中断失败");
        return ret;
    }

    ESP_LOGI(TAG, "运动中断已启用");
    return 0;
}

int motion_detector_disable_interrupt(struct motion_detector *detector)
{
    if (!detector || !detector->is_initialized) {
        ESP_LOGE(TAG, "运动检测器未初始化");
        return -ERROR_MPU6050_NOT_FOUND;
    }

    int ret = mpu6050_driver_disable_motion_interrupt(detector->mpu_drv);
    if (ret != 0) {
        ESP_LOGE(TAG, "禁用运动中断失败");
        return ret;
    }

    ESP_LOGI(TAG, "运动中断已禁用");
    return 0;
}

bool motion_detector_is_motion_detected(struct motion_detector *detector)
{
    if (!detector || !detector->is_initialized) {
        ESP_LOGE(TAG, "运动检测器未初始化");
        return false;
    }

    bool motion_detected = mpu6050_driver_is_motion_detected(detector->mpu_drv);

    if (motion_detected) {
        ESP_LOGI(TAG, "检测到运动 - 当前阈值:%d LSB", detector->current_config.motion_threshold);
    }

    return motion_detected;
}

int motion_detector_clear_interrupt_flag(struct motion_detector *detector)
{
    if (!detector || !detector->is_initialized) {
        ESP_LOGE(TAG, "运动检测器未初始化");
        return -ERROR_MPU6050_NOT_FOUND;
    }

    int ret = mpu6050_driver_clear_interrupt_flag(detector->mpu_drv);
    if (ret != 0) {
        ESP_LOGE(TAG, "清除中断标志失败");
        return ret;
    }

    ESP_LOGD(TAG, "运动中断标志已清除");
    return 0;
}

int motion_detector_configure_parameters(struct motion_detector *detector,
                                          uint8_t threshold, uint8_t duration)
{
    if (!detector || !detector->is_initialized) {
        ESP_LOGE(TAG, "运动检测器未初始化");
        return -ERROR_MPU6050_NOT_FOUND;
    }

    // 验证参数范围
    if (threshold == 0) {
        ESP_LOGE(TAG, "无效的运动阈值: %d", threshold);
        return -ERROR_CONFIG_INVALID;
    }

    if (duration == 0) {
        ESP_LOGE(TAG, "无效的运动持续时间: %d", duration);
        return -ERROR_CONFIG_INVALID;
    }

    // 配置MPU6050
    int ret = mpu6050_driver_configure_motion_detection(detector->mpu_drv, threshold, duration);
    if (ret != 0) {
        ESP_LOGE(TAG, "配置MPU6050运动检测参数失败");
        return ret;
    }

    // 更新本地配置
    detector->current_config.motion_threshold = threshold;
    detector->current_config.motion_duration = duration;

    ESP_LOGI(TAG, "运动检测参数已更新 - 阈值:%d LSB (%.3fG@±4g), 持续时间:%dms",
             threshold, (float)threshold / 256.0f, duration);

    return 0;
}

// 归一化辅助：由模值(LSB)得到normalized_motion（抽象单位）
float motion_detector_normalize_magnitude_lsb(float mag_lsb)
{
    return mag_lsb / 800.0f;
}


int motion_detector_get_motion_data(struct motion_detector *detector, int16_t accel_data[3])
{
    if (!detector || !detector->is_initialized) {
        ESP_LOGE(TAG, "运动检测器未初始化");
        return -ERROR_MPU6050_NOT_FOUND;
    }

    if (!accel_data) {
        ESP_LOGE(TAG, "加速度数据指针为空");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    int ret = mpu6050_driver_read_acceleration(detector->mpu_drv, accel_data);
    if (ret != 0) {
        ESP_LOGE(TAG, "读取运动数据失败");
        return ret;
    }

    // 计算运动幅度（简单的向量长度）
    float magnitude = sqrtf((float)(accel_data[0] * accel_data[0] +
                                   accel_data[1] * accel_data[1] +
                                   accel_data[2] * accel_data[2]));

    ESP_LOGD(TAG, "运动数据 - X:%d, Y:%d, Z:%d, 幅度:%.2f",
             accel_data[0], accel_data[1], accel_data[2], magnitude);

    return 0;
}