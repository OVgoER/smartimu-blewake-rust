#include "smartimu.h"

#include <string.h>
#include <stdlib.h>
#include <esp_log.h>
#include <esp_flash.h>
#include <esp_chip_info.h>
#include "esp_private/esp_clk.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "esp_timer.h"
#include "esp_heap_caps.h"

static const char *TAG = "HARDWARE";

static struct debug_service g_debug_service = {0};
static struct error_handler g_error_handler = {0};

static const char *state_strings[] = {
    "DEEP_SLEEP",
    "ACTIVE",
    "CONNECTED",
    "ERROR",
};

static const char *error_strings[] = {
    "NO_ERROR",
    "I2C_INIT_FAILED",
    "I2C_TIMEOUT",
    "I2C_COMMUNICATION_FAILED",
    "MPU6050_NOT_FOUND",
    "BLE_INIT_FAILED",
    "NVS_INIT_FAILED",
    "CONFIG_INVALID",
    "MEMORY_ALLOCATION_FAILED",
    "INTERRUPT_CONFIG_FAILED",
    "POWER_MANAGEMENT_FAILED",
};

void verify_esp_hardware(void)
{
    if (strcmp(CONFIG_IDF_TARGET, "esp32c3") != 0)
        abort();

    esp_chip_info_t chip_info;
    esp_chip_info(&chip_info);

    ESP_LOGI(TAG, "芯片信息:");
    ESP_LOGI(TAG, "  - 型号: %s", CONFIG_IDF_TARGET);
    ESP_LOGI(TAG, "  - 核心数: %d", chip_info.cores);
    ESP_LOGI(TAG, "  - WiFi: %s", (chip_info.features & CHIP_FEATURE_WIFI_BGN) ? "支持" : "不支持");
    ESP_LOGI(TAG, "  - 蓝牙: %s", (chip_info.features & CHIP_FEATURE_BT) ? "支持" : "不支持");

    uint32_t flash_size;
    ESP_ERROR_CHECK(esp_flash_get_size(NULL, &flash_size));
    ESP_LOGI(TAG, "  - Flash: %dMB %s", (int)(flash_size / (1024 * 1024)),
               (chip_info.features & CHIP_FEATURE_EMB_FLASH) ? "内置" : "外置");

    if (!(chip_info.features & CHIP_FEATURE_BT))
        ESP_LOGW(TAG, "ℹ️  不支持蓝牙");
}

// ================ 日志辅助（原 debug_service.*） ================

void debug_log_state_change(enum system_state from_state, enum system_state to_state, const char *reason)
{
    const char *from_str = (from_state >= 0 && (size_t)from_state < (sizeof(state_strings) / sizeof(state_strings[0])))
                                ? state_strings[from_state]
                                : "UNKNOWN";
    const char *to_str = (to_state >= 0 && (size_t)to_state < (sizeof(state_strings) / sizeof(state_strings[0])))
                              ? state_strings[to_state]
                              : "UNKNOWN";

    ESP_LOGI("STATE_MACHINE", "状态变化: %s -> %s (原因: %s)", from_str, to_str, reason ? reason : "未知");
}

const char *error_handler_get_error_string(enum system_error error)
{
    if (error >= 0 && (size_t)error < (sizeof(error_strings) / sizeof(error_strings[0]))) {
        return error_strings[error];
    }
    return "UNKNOWN_ERROR";
}

void debug_log_error_code(enum system_error error, const char *context)
{
    ESP_LOGE("ERROR", "错误发生: %s (0x%02X) - Context: %s",
             error_handler_get_error_string(error),
             (unsigned)error,
             context ? context : "none");
}

// ================ 错误处理器实现 ================

int error_handler_init(struct error_handler *handler)
{
    if (handler == NULL) {
        return -1;
    }

    handler->last_error = ERROR_NO_ERROR;
    handler->error_count = 0;
    handler->error_history_index = 0;
    handler->is_in_safe_mode = false;
    
    // 清空错误历史
    memset(handler->error_history, 0, sizeof(handler->error_history));

    ESP_LOGI("ERROR_HANDLER", "Error handler initialized");
    return 0;
}

bool error_handler_is_in_safe_mode(const struct error_handler *handler)
{
    return handler ? handler->is_in_safe_mode : false;
}

// ================ 监控/健康检查（原 debug_service.*） ================

int monitor_task_status(void)
{
    UBaseType_t task_count = uxTaskGetNumberOfTasks();
    ESP_LOGI("TASK_MONITOR", "总任务数: %u", (unsigned)task_count);

    UBaseType_t stack_high_water_mark = uxTaskGetStackHighWaterMark(NULL);
    ESP_LOGI("TASK_MONITOR", "当前任务栈剩余: %u 字节", (unsigned)(stack_high_water_mark * sizeof(StackType_t)));

    if (stack_high_water_mark < 128) {
        ESP_LOGW("TASK_MONITOR", "栈空间不足警告!");
        return -1;
    }
    return 0;
}

int monitor_cpu_usage(void)
{
    uint32_t cpu_freq_hz = esp_clk_cpu_freq();
    ESP_LOGI("CPU_MONITOR", "CPU频率: %lu MHz", (unsigned long)(cpu_freq_hz / 1000000UL));

    uint64_t uptime_us = esp_timer_get_time();
    uint32_t uptime_seconds = (uint32_t)(uptime_us / 1000000ULL);
    ESP_LOGI("CPU_MONITOR", "系统运行时间: %lu 秒", (unsigned long)uptime_seconds);
    return 0;
}

int system_health_check(struct system_context *ctx)
{
    (void)ctx;  // 当前未使用，保留用于未来扩展

    ESP_LOGI("HEALTH_CHECK", "开始系统健康检查");

    int health_score = 0;
    int issues = 0;

    // 检查内存状态
    int memory_status = monitor_memory_usage();
    if (memory_status < 0) {
        issues++;
        ESP_LOGW("HEALTH_CHECK", "内存状态: 严重");
    } else if (memory_status > 0) {
        ESP_LOGW("HEALTH_CHECK", "内存状态: 警告");
    } else {
        health_score += 25;
    }

    // 检查任务状态
    int task_status = monitor_task_status();
    if (task_status < 0) {
        issues++;
        ESP_LOGW("HEALTH_CHECK", "任务状态: 警告");
    } else {
        health_score += 25;
    }

    // 检查CPU状态
    int cpu_status = monitor_cpu_usage();
    if (cpu_status < 0) {
        issues++;
        ESP_LOGW("HEALTH_CHECK", "CPU状态: 警告");
    } else {
        health_score += 25;
    }
    
    // 检查错误处理器状态
    struct error_handler *handler = error_handler_get_instance();
    if (handler && handler->is_in_safe_mode) {
        issues++;
        ESP_LOGW("HEALTH_CHECK", "系统处于安全模式");
    } else {
        health_score += 25;
    }
    
    ESP_LOGI("HEALTH_CHECK", "健康检查完成 - 评分: %d/100, 问题数: %d", health_score, issues);
    
    return (issues > 0) ? -issues : health_score;
}

int monitor_memory_usage(void)
{
    // 检查堆内存
    size_t free_heap = esp_get_free_heap_size();
    size_t min_free_heap = esp_get_minimum_free_heap_size();
    size_t largest_free_block = heap_caps_get_largest_free_block(MALLOC_CAP_DEFAULT);
    
    // 输出内存信息
    ESP_LOGI("MEMORY", "内存使用情况 - 空闲: %lu字节, 最小空闲: %lu字节, 最大块: %lu字节", 
             (unsigned long)free_heap, 
             (unsigned long)min_free_heap, 
             (unsigned long)largest_free_block);
    
    // 检查内存碎片化程度
    float fragmentation = (free_heap > 0) ? (1.0f - ((float)largest_free_block / (float)free_heap)) : 0.0f;
    ESP_LOGI("MEMORY", "内存碎片率: %.1f%%", fragmentation * 100.0f);
    
    // 内存不足警告
    if (free_heap < 2048) {  // 少于2KB空闲内存
        ESP_LOGW("MEMORY", "⚠️ 内存严重不足: 仅剩 %lu 字节", (unsigned long)free_heap);
        return -1;
    } else if (free_heap < 4096) {  // 少于4KB空闲内存
        ESP_LOGW("MEMORY", "⚠️ 内存不足警告: 剩余 %lu 字节", (unsigned long)free_heap);
        return 1;
    }else{
        return 0;
    }
        
}

// ================ 全局访问函数 ================

struct debug_service *debug_service_get_instance(void)
{
    return &g_debug_service;
}

struct error_handler *error_handler_get_instance(void)
{
    return &g_error_handler;
}