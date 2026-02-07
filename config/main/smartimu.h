#ifndef SMARTIMU_H
#define SMARTIMU_H

#include <stdint.h>
#include <stdbool.h>
#include "system_types.h"
#include "driver.h"
#include "managers.h"
#include "services.h"

// 前向声明（避免循环依赖；system_types.h 中已给出完整定义，这里仅用于可读性）
struct system_context;

// ================ 调试/错误处理/健康检查公共接口（原 debug_service.h） ================

typedef enum {
    DEBUG_LEVEL_ERROR = 0,
    DEBUG_LEVEL_WARN = 1,
    DEBUG_LEVEL_INFO = 2,
    DEBUG_LEVEL_DEBUG = 3,
    DEBUG_LEVEL_VERBOSE = 4
} debug_level_t;

struct debug_service {
    bool is_initialized;
    debug_level_t current_level;
    uint32_t log_count;
    bool timestamp_enabled;
};

struct error_handler {
    enum system_error last_error;
    uint32_t error_count;
    uint32_t error_history[10];
    uint8_t error_history_index;
    bool is_in_safe_mode;
};

// 日志输出（基于 ESP_LOG）
void debug_log_state_change(enum system_state from_state, enum system_state to_state, const char *reason);
void debug_log_error_code(enum system_error error, const char *context);

// 错误处理器
int error_handler_init(struct error_handler *handler);
const char *error_handler_get_error_string(enum system_error error);
bool error_handler_is_in_safe_mode(const struct error_handler *handler);
struct error_handler *error_handler_get_instance(void);

// 健康检查/监控工具
int monitor_task_status(void);
int monitor_memory_usage(void);
int monitor_cpu_usage(void);
int system_health_check(struct system_context *ctx);

// 兼容：保留 debug_service_get_instance 供 main.c 设置 ctx->debug_svc
struct debug_service *debug_service_get_instance(void);

// 便利宏定义（与旧 debug_service.h 保持一致）
#define LOG_STATE_CHANGE(from, to, reason) debug_log_state_change(from, to, reason)
#define LOG_ERROR(error, context) debug_log_error_code(error, context)


// 系统睡眠状态结构（保存在RTC内存中，深度睡眠后保留）
struct system_sleep_state {
    uint32_t boot_count;             // 启动次数（包括深度睡眠唤醒）
    uint32_t motion_count;           // 运动检测次数
};

void system_init(struct system_sleep_state *sleep_state, struct system_context *ctx);
void verify_esp_hardware(void);

                              
#endif // SMARTIMU_H