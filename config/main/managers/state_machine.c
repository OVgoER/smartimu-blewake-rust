#include "managers.h"
#include "services.h"
#include "esp_log.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"

static const char *TAG = "STATE_MACHINE";

// 前向声明状态动作函数
static void action_start_ble_advertising(void);
static void action_stop_advertising(void);
static void action_enter_deep_sleep(void);
static void action_start_fast_reconnect(void);
static void action_reset_active_timer(void);

// 前向声明内部函数
static int update_hardware_configuration(const struct state_machine *sm);

// 全局状态机实例指针（用于定时器回调）
static struct state_machine *g_state_machine = NULL;

// 状态转换表
static const struct state_transition transitions[] = {
    // 从DEEP_SLEEP状态的转换
    {STATE_DEEP_SLEEP, EVENT_MOTION_DETECTED, STATE_ACTIVE, action_start_ble_advertising},

    // 从ACTIVE状态的转换
    {STATE_ACTIVE, EVENT_BLE_CONNECTED, STATE_CONNECTED, action_stop_advertising},
    {STATE_ACTIVE, EVENT_TIMEOUT, STATE_DEEP_SLEEP, action_enter_deep_sleep},
    {STATE_ACTIVE, EVENT_MOTION_DETECTED, STATE_ACTIVE, action_reset_active_timer},

    // 从CONNECTED状态的转换
    {STATE_CONNECTED, EVENT_BLE_DISCONNECTED, STATE_DEEP_SLEEP, action_enter_deep_sleep},

    // 错误状态转换
    {STATE_ACTIVE, EVENT_ERROR_OCCURRED, STATE_ERROR, NULL},
    {STATE_CONNECTED, EVENT_ERROR_OCCURRED, STATE_ERROR, NULL},
    {STATE_DEEP_SLEEP, EVENT_ERROR_OCCURRED, STATE_ERROR, NULL},
};

static const int transition_count = sizeof(transitions) / sizeof(transitions[0]);

// 定时器回调函数
static void active_timer_callback(void *arg);
static void reconnect_timer_callback(void *arg);

/**
 * @brief 获取状态名称字符串
 */
static const char *get_state_name(enum system_state state)
{
    switch (state) {
        case STATE_DEEP_SLEEP: return "DEEP_SLEEP";
        case STATE_ACTIVE: return "ACTIVE";
        case STATE_CONNECTED: return "CONNECTED";
        case STATE_ERROR: return "ERROR";
        default: return "UNKNOWN";
    }
}

/**
 * @brief 获取事件名称字符串
 */
static const char *get_event_name(enum state_event event)
{
    switch (event) {
        case EVENT_MOTION_DETECTED: return "MOTION_DETECTED";
        case EVENT_BLE_CONNECTED: return "BLE_CONNECTED";
        case EVENT_BLE_DISCONNECTED: return "BLE_DISCONNECTED";
        case EVENT_TIMEOUT: return "TIMEOUT";
        case EVENT_ERROR_OCCURRED: return "ERROR_OCCURRED";
        default: return "UNKNOWN";
    }
}

/**
 * @brief 执行状态转换
 */
static int execute_transition(struct state_machine *sm, const struct state_transition *transition)
{
    if (!sm || !transition) {
        ESP_LOGE(TAG, "状态机或转换指针为空");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    ESP_LOGI(TAG, "状态转换: %s -> %s (事件: %s)",
             get_state_name(transition->from_state),
             get_state_name(transition->to_state),
             get_event_name(EVENT_MOTION_DETECTED)); // 这里应该传入实际事件

    // 更新状态
    enum system_state old_state = sm->current_state;
    sm->current_state = transition->to_state;

    // 执行转换动作
    if (transition->action) {
        transition->action();
    }

    // 立即应用状态相关的硬件配置（例如IMU阈值）
    if (sm->on_state_changed) {
        sm->on_state_changed(sm->current_state);
    }

    // 更新硬件配置
    int ret = update_hardware_configuration(sm);
    if (ret != 0) {
        ESP_LOGE(TAG, "更新硬件配置失败");
        // 回滚状态
        sm->current_state = old_state;
        return ret;
    }

    ESP_LOGI(TAG, "状态转换完成: %s", get_state_name(sm->current_state));
    return 0;
}

/**
 * @brief 更新硬件配置
 */
static int update_hardware_configuration(const struct state_machine *sm)
{
    if (!sm || !sm->config) {
        ESP_LOGE(TAG, "状态机或配置指针为空");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    // 根据当前状态更新硬件配置
    switch (sm->current_state) {
        case STATE_DEEP_SLEEP:
            ESP_LOGD(TAG, "配置DEEP_SLEEP状态硬件");
            // 这里会调用运动检测器设置高灵敏度阈值
            // motion_detector_set_threshold(detector, STATE_DEEP_SLEEP);
            break;

        case STATE_ACTIVE:
            ESP_LOGD(TAG, "配置ACTIVE状态硬件");
            // 这里会调用运动检测器设置低灵敏度阈值
            // motion_detector_set_threshold(detector, STATE_ACTIVE);
            break;

        case STATE_CONNECTED:
            ESP_LOGD(TAG, "配置CONNECTED状态硬件");
            // 连接状态下保持低灵敏度阈值
            break;

        case STATE_ERROR:
            ESP_LOGD(TAG, "配置ERROR状态硬件");
            // 错误状态下的硬件配置
            break;

        default:
            ESP_LOGE(TAG, "未知状态: %d", sm->current_state);
            return -ERROR_CONFIG_INVALID;
    }

    return 0;
}

// 状态动作函数实现
static void action_start_ble_advertising(void)
{
    ESP_LOGI(TAG, "动作: 启动BLE广播");
    // 注意：实际的BLE广播启动由主事件循环中的handle_ble_events()处理
    // 这里只记录状态转换动作，避免重复调用
    ESP_LOGI(TAG, "状态机已触发BLE广播启动动作");
}

static void action_stop_advertising(void)
{
    ESP_LOGI(TAG, "动作: 停止BLE广播");
    // 这里会调用BLE管理器停止广播
    // ble_manager_stop_advertising(ble_mgr);
}

static void action_enter_deep_sleep(void)
{
    ESP_LOGI(TAG, "动作: 进入深度睡眠");
    // 这里会调用电源管理器进入深度睡眠
    // power_manager_enter_deep_sleep(pm);
    // 注意：LED关闭将在主程序中处理
}

static void action_start_fast_reconnect(void)
{
    ESP_LOGI(TAG, "动作: 启动快速重连");
    // 这里会调用BLE管理器启动快速重连模式
    // ble_manager_start_fast_reconnect(ble_mgr);
}

static void action_reset_active_timer(void)
{
    ESP_LOGI(TAG, "动作: 重置活动计时器");
    if (g_state_machine) {
        state_machine_reset_active_timer(g_state_machine);
    }
}

int state_machine_init(struct state_machine *sm, struct system_config *config)
{
    if (!sm || !config) {
        ESP_LOGE(TAG, "状态机或配置指针为空");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    if (sm->is_initialized) {
        ESP_LOGW(TAG, "状态机已初始化");
        return 0;
    }

    sm->config = config;
    sm->current_state = STATE_DEEP_SLEEP; // 初始状态
    sm->active_timer = NULL;
    sm->reconnect_timer = NULL;
    sm->motion_count = 0;
    sm->on_state_changed = NULL;

    // 创建活动计时器
    esp_timer_create_args_t active_timer_args = {
        .callback = active_timer_callback,
        .arg = sm,
        .name = "active_timer"
    };

    esp_err_t ret = esp_timer_create(&active_timer_args, &sm->active_timer);
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "创建活动计时器失败: %s", esp_err_to_name(ret));
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    // 创建重连计时器
    esp_timer_create_args_t reconnect_timer_args = {
        .callback = reconnect_timer_callback,
        .arg = sm,
        .name = "reconnect_timer"
    };

    ret = esp_timer_create(&reconnect_timer_args, &sm->reconnect_timer);
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "创建重连计时器失败: %s", esp_err_to_name(ret));
        esp_timer_delete(sm->active_timer);
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    // 设置全局状态机指针
    g_state_machine = sm;

    sm->is_initialized = true;
    ESP_LOGI(TAG, "状态机初始化成功 - 初始状态: %s", get_state_name(sm->current_state));

    return 0;
}

int state_machine_process_event(struct state_machine *sm, enum state_event event)
{
    if (!sm || !sm->is_initialized) {
        ESP_LOGE(TAG, "状态机未初始化");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    ESP_LOGI(TAG, "处理事件: %s (当前状态: %s)",
             get_event_name(event), get_state_name(sm->current_state));

    // 查找匹配的状态转换
    for (int i = 0; i < transition_count; i++) {
        const struct state_transition *transition = &transitions[i];

        if (transition->from_state == sm->current_state &&
            transition->event == event) {

            // 执行状态转换
            int ret = execute_transition(sm, transition);
            if (ret != 0) {
                ESP_LOGE(TAG, "状态转换执行失败");
                return ret;
            }

            return 0;
        }
    }

    // 没有找到匹配的转换
    ESP_LOGW(TAG, "未找到匹配的状态转换 - 状态: %s, 事件: %s",
             get_state_name(sm->current_state), get_event_name(event));

    return 0; // 不是错误，只是没有转换
}

enum system_state state_machine_get_current_state(const struct state_machine *sm)
{
    if (!sm || !sm->is_initialized) {
        ESP_LOGE(TAG, "状态机未初始化");
        return STATE_ERROR;
    }

    return sm->current_state;
}

int state_machine_set_config(struct state_machine *sm, const struct system_config *config)
{
    if (!sm || !sm->is_initialized) {
        ESP_LOGE(TAG, "状态机未初始化");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    if (!config) {
        ESP_LOGE(TAG, "配置指针为空");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    sm->config = (struct system_config *)config;
    ESP_LOGI(TAG, "状态机配置已更新");

    return 0;
}

int state_machine_set_state_change_callback(struct state_machine *sm, void (*cb)(enum system_state new_state))
{
    if (!sm || !sm->is_initialized) {
        ESP_LOGE(TAG, "状态机未初始化");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }
    sm->on_state_changed = cb;
    ESP_LOGI(TAG, "状态机状态变更回调已设置");
    return 0;
}


int state_machine_force_state(struct state_machine *sm, enum system_state new_state)
{
    if (!sm || !sm->is_initialized) {
        ESP_LOGE(TAG, "状态机未初始化");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    enum system_state old_state = sm->current_state;
    sm->current_state = new_state;

    ESP_LOGI(TAG, "强制状态转换: %s -> %s",
             get_state_name(old_state), get_state_name(new_state));

    // 立即调用状态变化回调（用于硬件阈值等的即时重配置）
    if (sm->on_state_changed) {
        sm->on_state_changed(sm->current_state);
    }

    // 更新硬件配置
    int ret = update_hardware_configuration(sm);
    if (ret != 0) {
        ESP_LOGE(TAG, "更新硬件配置失败");
        sm->current_state = old_state; // 回滚
        return ret;
    }

    return 0;
}

int state_machine_reset_active_timer(struct state_machine *sm)
{
    if (!sm || !sm->is_initialized) {
        ESP_LOGE(TAG, "状态机未初始化");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    if (!sm->active_timer) {
        ESP_LOGE(TAG, "活动计时器未创建");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    // 停止当前计时器
    esp_timer_stop(sm->active_timer);

    // 重新启动计时器
    uint32_t timeout_ms = sm->config ? sm->config->active_timeout : DEFAULT_ACTIVE_TIMEOUT;
    esp_err_t ret = esp_timer_start_once(sm->active_timer, timeout_ms * 1000);
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "启动活动计时器失败: %s", esp_err_to_name(ret));
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    ESP_LOGI(TAG, "活动计时器已重置 - 超时时间: %lums", timeout_ms);
    return 0;
}

int state_machine_start_reconnect_timer(struct state_machine *sm)
{
    if (!sm || !sm->is_initialized) {
        ESP_LOGE(TAG, "状态机未初始化");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    if (!sm->reconnect_timer) {
        ESP_LOGE(TAG, "重连计时器未创建");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    uint32_t reconnect_window_ms = sm->config ? sm->config->reconnect_window : DEFAULT_RECONNECT_WINDOW;
    esp_err_t ret = esp_timer_start_once(sm->reconnect_timer, reconnect_window_ms * 1000);
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "启动重连计时器失败: %s", esp_err_to_name(ret));
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    ESP_LOGI(TAG, "重连计时器已启动 - 窗口时间: %lums", reconnect_window_ms);
    return 0;
}

int state_machine_stop_all_timers(struct state_machine *sm)
{
    if (!sm || !sm->is_initialized) {
        ESP_LOGE(TAG, "状态机未初始化");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    if (sm->active_timer) {
        esp_timer_stop(sm->active_timer);
    }

    if (sm->reconnect_timer) {
        esp_timer_stop(sm->reconnect_timer);
    }

    ESP_LOGI(TAG, "所有计时器已停止");
    return 0;
}

int state_machine_get_active_remaining_time(const struct state_machine *sm)
{
    if (!sm || !sm->is_initialized) {
        ESP_LOGE(TAG, "状态机未初始化");
        return -1;
    }

    // 只有在ACTIVE状态下才返回剩余时间
    if (sm->current_state != STATE_ACTIVE) {
        return -1;
    }

    if (!sm->active_timer) {
        ESP_LOGE(TAG, "活动计时器未创建");
        return -1;
    }

    // 获取计时器剩余时间（微秒）
    uint64_t remaining_us = 0;
    esp_err_t ret = esp_timer_get_expiry_time(sm->active_timer, &remaining_us);
    if (ret != ESP_OK) {
        ESP_LOGW(TAG, "获取计时器剩余时间失败: %s", esp_err_to_name(ret));
        return -1;
    }

    // 获取当前时间
    uint64_t current_time_us = esp_timer_get_time();

    // 计算剩余时间（秒）
    if (remaining_us > current_time_us) {
        uint64_t remaining_seconds = (remaining_us - current_time_us) / 1000000;
        return (int)remaining_seconds;
    } else {
        // 计时器已过期或即将过期
        return 0;
    }
}

// 定时器回调函数实现
static void active_timer_callback(void *arg)
{
    struct state_machine *sm = (struct state_machine *)arg;

    if (!sm || !sm->is_initialized) {
        ESP_LOGE(TAG, "活动计时器回调: 状态机无效");
        return;
    }

    ESP_LOGI(TAG, "活动计时器超时 - 当前状态: %s", get_state_name(sm->current_state));

    // 如果当前在ACTIVE状态，触发超时事件
    if (sm->current_state == STATE_ACTIVE) {
        state_machine_process_event(sm, EVENT_TIMEOUT);
    }
}

static void reconnect_timer_callback(void *arg)
{
    struct state_machine *sm = (struct state_machine *)arg;

    if (!sm || !sm->is_initialized) {
        ESP_LOGE(TAG, "重连计时器回调: 状态机无效");
        return;
    }

    ESP_LOGI(TAG, "重连计时器超时 - 当前状态: %s", get_state_name(sm->current_state));

    // 重连窗口超时，返回深度睡眠
    if (sm->current_state == STATE_ACTIVE) {
        state_machine_process_event(sm, EVENT_TIMEOUT);
    }
}