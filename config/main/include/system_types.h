#ifndef SYSTEM_TYPES_H
#define SYSTEM_TYPES_H

#include <stdint.h>
#include <stdbool.h>
#include "esp_sleep.h"
#include "driver/gpio.h"
#include "nvs_flash.h"

// ================ 系统状态定义 ================
enum system_state {
    STATE_DEEP_SLEEP,     // 超低功耗静止状态
    STATE_ACTIVE,         // 活跃广播状态  
    STATE_CONNECTED,      // 蓝牙连接状态
    STATE_ERROR           // 错误状态
};

enum state_event {
    EVENT_MOTION_DETECTED,    // 运动检测事件
    EVENT_BLE_CONNECTED,      // BLE连接事件
    EVENT_BLE_DISCONNECTED,   // BLE断开事件
    EVENT_TIMEOUT,            // 超时事件
    EVENT_ERROR_OCCURRED      // 错误事件
};

// 为了兼容性，添加别名
typedef enum state_event system_event;

// ================ 硬件配置定义 ================
// GPIO引脚定义
#define MPU6050_INT_PIN        4    // MPU6050 中断引脚（普通 GPIO，需支持 GPIO 唤醒）
#define LED_STATUS_PIN         15   // 状态LED (绿色)
#define LED_BLE_PIN            16   // BLE LED (黄色)  
#define LED_ERROR_PIN          17   // 错误LED (红色)

// I2C配置
#define I2C_SDA_PIN            8
#define I2C_SCL_PIN            9
#define I2C_FREQ_HZ            400000
#define I2C_PORT_NUM           I2C_NUM_0



// MPU6050寄存器定义
#define MPU6050_ADDR           0x68
#define MPU6050_WHO_AM_I       0x75
#define MPU6050_PWR_MGMT_1     0x6B
#define MPU6050_PWR_MGMT_2     0x6C
#define MPU6050_ACCEL_CONFIG   0x1C
#define MPU6050_MOT_THR        0x1F
#define MPU6050_MOT_DUR        0x20
#define MPU6050_INT_PIN_CFG    0x37
#define MPU6050_INT_ENABLE     0x38
#define MPU6050_INT_STATUS     0x3A
#define MPU6050_MOT_DETECT_CTRL 0x69

// 运动检测阈值（抽象单位，用于归一化后比较，不直接写入硬件寄存器）
#define DEEP_SLEEP_THRESHOLD    30  // 抽象阈值: normalized_motion = mag_lsb / 800，与此比较
#define ACTIVE_THRESHOLD        10  // 抽象阈值
#define MOTION_DURATION_MS      15  // 运动持续时间

// 硬件阈值（LSB，写入MPU6050寄存器用）
#define HW_DEEP_SLEEP_MOT_THR_LSB 255 // 约~1.0G（硬件上限）
#define HW_ACTIVE_MOT_THR_LSB     3   // 约~0.012G（较高灵敏度）

// ================ 错误代码定义 ================
enum system_error {
    ERROR_NO_ERROR = 0x00,
    ERROR_I2C_INIT_FAILED = 0x01,
    ERROR_I2C_TIMEOUT = 0x02,
    ERROR_I2C_COMMUNICATION_FAILED = 0x03,
    ERROR_MPU6050_NOT_FOUND = 0x04,
    ERROR_BLE_INIT_FAILED = 0x05,
    ERROR_NVS_INIT_FAILED = 0x06,
    ERROR_CONFIG_INVALID = 0x07,
    ERROR_MEMORY_ALLOCATION_FAILED = 0x08,
    ERROR_INTERRUPT_CONFIG_FAILED = 0x09,
    ERROR_POWER_MANAGEMENT_FAILED = 0x0A
};

// 为了兼容性，添加别名
typedef enum system_error error_code;

// ================ 数据结构定义 ================
// IMU数据包结构
struct imu_data_packet {
    uint32_t timestamp;      // 时间戳
    int16_t accel_x;        // X轴加速度
    int16_t accel_y;        // Y轴加速度  
    int16_t accel_z;        // Z轴加速度
    uint8_t motion_status;   // 运动状态
    uint8_t battery_level;   // 电池电量
    uint16_t checksum;       // 数据校验
} __attribute__((packed));



// 前向声明（避免循环依赖）
struct i2c_bus_driver;
struct i2c_device;
struct mpu6050_driver;
struct gpio_driver;
struct power_manager;
struct motion_detector;
struct led_indicator;
struct state_machine;
struct ble_manager;
struct debug_service;
struct error_handler;

// 系统配置结构
struct system_config {
    // 运动检测参数
    uint8_t deep_sleep_threshold;    // Deep-sleep阈值 (默认77)
    uint8_t active_threshold;        // Active阈值 (默认4)
    uint8_t motion_duration;         // 运动持续时间 (默认15ms)

    // 时间参数
    uint32_t active_timeout;         // ACTIVE超时时间 (默认12秒)
    uint32_t reconnect_window;       // 快速重连窗口 (默认5秒)

    // 广播参数
    uint32_t advertising_intervals[4];  // 广播间隔序列
    uint32_t advertising_durations[4];  // 广播持续时间

    // LED参数
    bool led_enabled;                // LED指示使能
    uint32_t led_durations[4];       // LED持续时间

    // 系统参数
    uint32_t config_version;         // 配置版本号
    uint32_t checksum;               // 配置校验和
};

// 系统上下文结构（包含所有组件实例）
struct system_context {
    // 驱动层
    struct i2c_bus_driver *i2c_bus;
    struct i2c_device *mpu6050_dev;  // MPU6050 I2C设备
    struct mpu6050_driver *mpu_drv;
    struct gpio_driver *gpio_drv;

    // 服务层
    struct power_manager *pm;
    struct motion_detector *detector;
    struct led_indicator *indicator;
    struct debug_service *debug_svc;
    struct error_handler *error_hdl;

    // 管理层
    struct state_machine *sm;
    struct ble_manager *ble_mgr;
};

// 系统状态数据
struct system_status {
    enum system_state current_state;    // 当前状态
    uint32_t uptime_seconds;            // 运行时间
    uint32_t deep_sleep_count;          // 深度睡眠次数
    uint32_t motion_detect_count;       // 运动检测次数
    uint32_t ble_connect_count;         // BLE连接次数
    uint8_t battery_percentage;         // 电池电量百分比
    uint16_t battery_voltage_mv;        // 电池电压(mV)
    esp_sleep_wakeup_cause_t last_wakeup_cause;  // 最后唤醒原因
};

// ================ BLE配置定义 ================
// 服务和特征UUID
#define IMU_SERVICE_UUID "6E400001-B5A3-F393-E0A9-E50E24DCCA9E"
#define IMU_DATA_CHAR_UUID    "6E400002-B5A3-F393-E0A9-E50E24DCCA9E"
#define CONFIG_CHAR_UUID      "6E400003-B5A3-F393-E0A9-E50E24DCCA9E"
#define STATUS_CHAR_UUID      "6E400004-B5A3-F393-E0A9-E50E24DCCA9E"
#define CONTROL_CHAR_UUID     "6E400005-B5A3-F393-E0A9-E50E24DCCA9E"

#define BLE_DEVICE_NAME "ESP32C3_IMU_SENSOR"

// BLE命令类型
enum ble_command {
    BLE_CMD_READ_CONFIG = 0x01,      // 读取配置
    BLE_CMD_WRITE_CONFIG = 0x02,     // 写入配置
    BLE_CMD_RESET_CONFIG = 0x03,     // 重置配置
    BLE_CMD_GET_STATUS = 0x04,       // 获取状态
    BLE_CMD_START_STREAM = 0x05,     // 开始数据流
    BLE_CMD_STOP_STREAM = 0x06       // 停止数据流
};

// ================ 默认配置值 ================
#define DEFAULT_DEEP_SLEEP_THRESHOLD    30   // 抽象单位
#define DEFAULT_ACTIVE_THRESHOLD        10   // 抽象单位
#define DEFAULT_MOTION_DURATION         15
#define DEFAULT_ACTIVE_TIMEOUT          12000  // 12秒
#define DEFAULT_RECONNECT_WINDOW        5000   // 5秒

// 默认广播间隔序列 (ms)
#define DEFAULT_ADV_INTERVAL_1          100
#define DEFAULT_ADV_INTERVAL_2          200
#define DEFAULT_ADV_INTERVAL_3          500
#define DEFAULT_ADV_INTERVAL_4          1000

// 默认广播持续时间 (ms)
#define DEFAULT_ADV_DURATION_1          3000
#define DEFAULT_ADV_DURATION_2          3000
#define DEFAULT_ADV_DURATION_3          3000
#define DEFAULT_ADV_DURATION_4          3000

#endif // SYSTEM_TYPES_H