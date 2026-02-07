#include "managers.h"
#include "esp_log.h"
#include "string.h"

static const char *TAG = "CONFIG_MANAGER";

/**
 * @brief 设置默认配置
 */
static void set_default_configuration(struct system_config *config)
{
    if (!config) {
        ESP_LOGE(TAG, "配置指针为空");
        return;
    }

    // 运动检测参数
    config->deep_sleep_threshold = DEFAULT_DEEP_SLEEP_THRESHOLD;
    config->active_threshold = DEFAULT_ACTIVE_THRESHOLD;
    config->motion_duration = DEFAULT_MOTION_DURATION;
    
    // 时间参数
    config->active_timeout = DEFAULT_ACTIVE_TIMEOUT;
    config->reconnect_window = DEFAULT_RECONNECT_WINDOW;
    
    // 广播参数
    config->advertising_intervals[0] = DEFAULT_ADV_INTERVAL_1;
    config->advertising_intervals[1] = DEFAULT_ADV_INTERVAL_2;
    config->advertising_intervals[2] = DEFAULT_ADV_INTERVAL_3;
    config->advertising_intervals[3] = DEFAULT_ADV_INTERVAL_4;
    
    config->advertising_durations[0] = DEFAULT_ADV_DURATION_1;
    config->advertising_durations[1] = DEFAULT_ADV_DURATION_2;
    config->advertising_durations[2] = DEFAULT_ADV_DURATION_3;
    config->advertising_durations[3] = DEFAULT_ADV_DURATION_4;
    
    // LED参数
    config->led_enabled = true;
    config->led_durations[0] = 2000;  // 初始化成功指示
    config->led_durations[1] = 1000;  // 运动检测指示
    config->led_durations[2] = 500;   // 活跃状态指示
    config->led_durations[3] = 1000;  // 连接状态指示
    
    // 系统参数
    config->config_version = 1;
    config->checksum = 0;  // 将在保存时计算

    ESP_LOGI(TAG, "默认配置已设置");
}

/**
 * @brief 计算配置校验和
 */
static uint32_t calculate_checksum(const struct system_config *config)
{
    if (!config) {
        return 0;
    }

    uint32_t checksum = 0;
    const uint8_t *data = (const uint8_t *)config;
    size_t size = sizeof(struct system_config) - sizeof(config->checksum);

    for (size_t i = 0; i < size; i++) {
        checksum += data[i];
    }

    return checksum;
}

int config_manager_init(struct config_manager *cm)
{
    if (!cm) {
        ESP_LOGE(TAG, "配置管理器指针为空");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    if (cm->is_initialized) {
        ESP_LOGW(TAG, "配置管理器已初始化");
        return 0;
    }

    // 初始化NVS
    esp_err_t ret = nvs_open(NVS_NAMESPACE, NVS_READWRITE, &cm->nvs_handle);
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "打开NVS命名空间失败: %s", esp_err_to_name(ret));
        return -ERROR_NVS_INIT_FAILED;
    }

    // 设置默认配置
    set_default_configuration(&cm->current_config);

    // 尝试加载保存的配置
    int load_result = config_manager_load_configuration(cm);
    if (load_result != 0) {
        ESP_LOGW(TAG, "加载配置失败，使用默认配置");
        // 保存默认配置
        config_manager_save_configuration(cm);
    }

    cm->is_initialized = true;
    ESP_LOGI(TAG, "配置管理器初始化成功");
    
    return 0;
}

int config_manager_load_configuration(struct config_manager *cm)
{
    if (!cm || !cm->is_initialized) {
        ESP_LOGE(TAG, "配置管理器未初始化");
        return -ERROR_NVS_INIT_FAILED;
    }

    size_t required_size = sizeof(struct system_config);
    esp_err_t ret = nvs_get_blob(cm->nvs_handle, CONFIG_KEY, &cm->current_config, &required_size);
    
    if (ret == ESP_ERR_NVS_NOT_FOUND) {
        ESP_LOGW(TAG, "配置不存在，使用默认配置");
        return -ERROR_CONFIG_INVALID;
    } else if (ret != ESP_OK) {
        ESP_LOGE(TAG, "读取配置失败: %s", esp_err_to_name(ret));
        return -ERROR_NVS_INIT_FAILED;
    }

    // 验证配置完整性
    if (!config_manager_validate_configuration(&cm->current_config)) {
        ESP_LOGE(TAG, "配置验证失败，使用默认配置");
        set_default_configuration(&cm->current_config);
        return -ERROR_CONFIG_INVALID;
    }

    ESP_LOGI(TAG, "配置加载成功 - 版本:%lu", cm->current_config.config_version);
    return 0;
}

int config_manager_save_configuration(struct config_manager *cm)
{
    if (!cm || !cm->is_initialized) {
        ESP_LOGE(TAG, "配置管理器未初始化");
        return -ERROR_NVS_INIT_FAILED;
    }

    // 计算并设置校验和
    cm->current_config.checksum = calculate_checksum(&cm->current_config);

    // 保存配置到NVS
    esp_err_t ret = nvs_set_blob(cm->nvs_handle, CONFIG_KEY, &cm->current_config, sizeof(struct system_config));
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "保存配置失败: %s", esp_err_to_name(ret));
        return -ERROR_NVS_INIT_FAILED;
    }

    // 提交更改
    ret = nvs_commit(cm->nvs_handle);
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "提交配置失败: %s", esp_err_to_name(ret));
        return -ERROR_NVS_INIT_FAILED;
    }

    ESP_LOGI(TAG, "配置保存成功 - 校验和:0x%08lX", cm->current_config.checksum);
    return 0;
}

int config_manager_reset_to_defaults(struct config_manager *cm)
{
    if (!cm || !cm->is_initialized) {
        ESP_LOGE(TAG, "配置管理器未初始化");
        return -ERROR_NVS_INIT_FAILED;
    }

    // 清除NVS中的配置
    esp_err_t ret = nvs_erase_key(cm->nvs_handle, CONFIG_KEY);
    if (ret != ESP_OK && ret != ESP_ERR_NVS_NOT_FOUND) {
        ESP_LOGE(TAG, "清除配置失败: %s", esp_err_to_name(ret));
        return -ERROR_NVS_INIT_FAILED;
    }

    // 设置默认配置
    set_default_configuration(&cm->current_config);

    // 保存默认配置
    int save_result = config_manager_save_configuration(cm);
    if (save_result != 0) {
        ESP_LOGE(TAG, "保存默认配置失败");
        return save_result;
    }

    ESP_LOGI(TAG, "配置已重置为默认值");
    return 0;
}

bool config_manager_validate_configuration(const struct system_config *config)
{
    if (!config) {
        ESP_LOGE(TAG, "配置指针为空");
        return false;
    }

    // 验证校验和
    uint32_t calculated_checksum = calculate_checksum(config);
    if (calculated_checksum != config->checksum) {
        ESP_LOGE(TAG, "配置校验和不匹配 - 计算值:0x%08lX, 存储值:0x%08lX", 
                 calculated_checksum, config->checksum);
        return false;
    }

    // 验证运动检测参数
    if (config->deep_sleep_threshold == 0 || config->deep_sleep_threshold > 255) {
        ESP_LOGE(TAG, "无效的深度睡眠阈值: %d", config->deep_sleep_threshold);
        return false;
    }

    if (config->active_threshold == 0 || config->active_threshold > 255) {
        ESP_LOGE(TAG, "无效的活跃阈值: %d", config->active_threshold);
        return false;
    }

    if (config->motion_duration == 0 || config->motion_duration > 255) {
        ESP_LOGE(TAG, "无效的运动持续时间: %d", config->motion_duration);
        return false;
    }

    // 验证时间参数
    if (config->active_timeout < 1000 || config->active_timeout > 60000) {
        ESP_LOGE(TAG, "无效的活跃超时时间: %lu", config->active_timeout);
        return false;
    }

    if (config->reconnect_window < 1000 || config->reconnect_window > 30000) {
        ESP_LOGE(TAG, "无效的重连窗口时间: %lu", config->reconnect_window);
        return false;
    }

    // 验证广播参数
    for (int i = 0; i < 4; i++) {
        if (config->advertising_intervals[i] < 20 || config->advertising_intervals[i] > 10240) {
            ESP_LOGE(TAG, "无效的广播间隔[%d]: %lu", i, config->advertising_intervals[i]);
            return false;
        }
        
        if (config->advertising_durations[i] < 1000 || config->advertising_durations[i] > 30000) {
            ESP_LOGE(TAG, "无效的广播持续时间[%d]: %lu", i, config->advertising_durations[i]);
            return false;
        }
    }

    // 验证LED参数
    for (int i = 0; i < 4; i++) {
        if (config->led_durations[i] > 10000) {
            ESP_LOGE(TAG, "无效的LED持续时间[%d]: %lu", i, config->led_durations[i]);
            return false;
        }
    }

    // 验证版本号
    if (config->config_version == 0) {
        ESP_LOGE(TAG, "无效的配置版本号: %lu", config->config_version);
        return false;
    }

    ESP_LOGD(TAG, "配置验证通过");
    return true;
}

const struct system_config *config_manager_get_config(const struct config_manager *cm)
{
    if (!cm || !cm->is_initialized) {
        ESP_LOGE(TAG, "配置管理器未初始化");
        return NULL;
    }

    return &cm->current_config;
}

int config_manager_update_config(struct config_manager *cm, const struct system_config *new_config)
{
    if (!cm || !cm->is_initialized) {
        ESP_LOGE(TAG, "配置管理器未初始化");
        return -ERROR_NVS_INIT_FAILED;
    }

    if (!new_config) {
        ESP_LOGE(TAG, "新配置指针为空");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    // 创建临时配置进行验证
    struct system_config temp_config = *new_config;
    temp_config.checksum = calculate_checksum(&temp_config);

    // 验证新配置
    if (!config_manager_validate_configuration(&temp_config)) {
        ESP_LOGE(TAG, "新配置验证失败");
        return -ERROR_CONFIG_INVALID;
    }

    // 更新当前配置
    cm->current_config = temp_config;

    // 保存配置
    int save_result = config_manager_save_configuration(cm);
    if (save_result != 0) {
        ESP_LOGE(TAG, "保存新配置失败");
        return save_result;
    }

    ESP_LOGI(TAG, "配置更新成功");
    return 0;
}

int config_manager_get_parameter(const struct config_manager *cm, uint8_t param_id, uint32_t *value)
{
    if (!cm || !cm->is_initialized) {
        ESP_LOGE(TAG, "配置管理器未初始化");
        return -ERROR_NVS_INIT_FAILED;
    }

    if (!value) {
        ESP_LOGE(TAG, "参数值指针为空");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    const struct system_config *config = &cm->current_config;

    switch (param_id) {
        case 0x01: // PARAM_DEEP_SLEEP_THRESHOLD
            *value = config->deep_sleep_threshold;
            break;
        case 0x02: // PARAM_ACTIVE_THRESHOLD
            *value = config->active_threshold;
            break;
        case 0x03: // PARAM_MOTION_DURATION
            *value = config->motion_duration;
            break;
        case 0x04: // PARAM_ACTIVE_TIMEOUT
            *value = config->active_timeout;
            break;
        case 0x05: // PARAM_RECONNECT_WINDOW
            *value = config->reconnect_window;
            break;
        case 0x06: // PARAM_LED_ENABLED
            *value = config->led_enabled ? 1 : 0;
            break;
        default:
            ESP_LOGE(TAG, "无效的参数ID: 0x%02X", param_id);
            return -ERROR_CONFIG_INVALID;
    }

    ESP_LOGD(TAG, "获取参数 0x%02X = %lu", param_id, *value);
    return 0;
}

int config_manager_set_parameter(struct config_manager *cm, uint8_t param_id, uint32_t value)
{
    if (!cm || !cm->is_initialized) {
        ESP_LOGE(TAG, "配置管理器未初始化");
        return -ERROR_NVS_INIT_FAILED;
    }

    struct system_config *config = &cm->current_config;
    bool config_changed = false;

    switch (param_id) {
        case 0x01: // PARAM_DEEP_SLEEP_THRESHOLD
            if (value > 0 && value <= 255) {
                config->deep_sleep_threshold = (uint8_t)value;
                config_changed = true;
            } else {
                ESP_LOGE(TAG, "无效的深度睡眠阈值: %lu", value);
                return -ERROR_CONFIG_INVALID;
            }
            break;
        case 0x02: // PARAM_ACTIVE_THRESHOLD
            if (value > 0 && value <= 255) {
                config->active_threshold = (uint8_t)value;
                config_changed = true;
            } else {
                ESP_LOGE(TAG, "无效的活跃阈值: %lu", value);
                return -ERROR_CONFIG_INVALID;
            }
            break;
        case 0x03: // PARAM_MOTION_DURATION
            if (value > 0 && value <= 255) {
                config->motion_duration = (uint8_t)value;
                config_changed = true;
            } else {
                ESP_LOGE(TAG, "无效的运动持续时间: %lu", value);
                return -ERROR_CONFIG_INVALID;
            }
            break;
        case 0x04: // PARAM_ACTIVE_TIMEOUT
            if (value >= 1000 && value <= 60000) {
                config->active_timeout = value;
                config_changed = true;
            } else {
                ESP_LOGE(TAG, "无效的活跃超时时间: %lu", value);
                return -ERROR_CONFIG_INVALID;
            }
            break;
        case 0x05: // PARAM_RECONNECT_WINDOW
            if (value >= 1000 && value <= 30000) {
                config->reconnect_window = value;
                config_changed = true;
            } else {
                ESP_LOGE(TAG, "无效的重连窗口时间: %lu", value);
                return -ERROR_CONFIG_INVALID;
            }
            break;
        case 0x06: // PARAM_LED_ENABLED
            config->led_enabled = (value != 0);
            config_changed = true;
            break;
        default:
            ESP_LOGE(TAG, "无效的参数ID: 0x%02X", param_id);
            return -ERROR_CONFIG_INVALID;
    }

    if (config_changed) {
        // 保存配置
        int save_result = config_manager_save_configuration(cm);
        if (save_result != 0) {
            ESP_LOGE(TAG, "保存参数更改失败");
            return save_result;
        }

        ESP_LOGI(TAG, "参数 0x%02X 已更新为 %lu", param_id, value);
    }

    return 0;
}