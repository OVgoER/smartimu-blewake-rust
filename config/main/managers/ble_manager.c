// LEGACY BLUEDROID IMPLEMENTATION (archived). Not built; project uses NimBLE implementation.
// If this file gets compiled, check CMakeLists.txt and ensure the NimBLE implementation is used instead.
#if 0 // LEGACY_BLUEDROID_ARCHIVE

#include "managers.h"
#include "system_types.h"
#include "esp_log.h"
#include "esp_bt.h"
#include "esp_gap_ble_api.h"
#include "esp_gatts_api.h"
#include "esp_bt_main.h"
#include "esp_gatt_common_api.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include <string.h>

static const char *TAG = "BLE_MANAGER";

// BLE设备名称 - 使用system_types.h中的定义

// 错误代码定义
#define ERROR_BLE_INIT_FAILED 1
#define ERROR_MEMORY_ALLOCATION_FAILED 2
#define ERROR_CONFIG_INVALID 3

// 全局BLE管理器实例指针
static struct ble_manager *g_ble_manager = NULL;

// 广播调度配置
static const struct advertising_schedule adv_schedule[] = {
    {3000, 100},   // 0-3秒: 100ms间隔
    {3000, 200},   // 3-6秒: 200ms间隔
    {3000, 500},   // 6-9秒: 500ms间隔
    {3000, 1000},  // 9-12秒: 1000ms间隔
};

static const int adv_schedule_count = sizeof(adv_schedule) / sizeof(adv_schedule[0]);

// GATT服务和特征UUID
static uint8_t service_uuid[16] = {
    0x9E, 0xCA, 0xDC, 0x24, 0x0E, 0xE5, 0xA9, 0xE0,
    0x93, 0xF3, 0xA3, 0xB5, 0x01, 0x00, 0x40, 0x6E
};

// 广播数据结构
static esp_ble_adv_data_t adv_data = {
    .set_scan_rsp = false,
    .include_name = true,
    .include_txpower = true,
    .min_interval = 0x0006,
    .max_interval = 0x0010,
    .appearance = ESP_BLE_APPEARANCE_GENERIC_TAG,
    .manufacturer_len = 0,
    .p_manufacturer_data = NULL,
    .service_data_len = 0,
    .p_service_data = NULL,
    .service_uuid_len = 16,
    .p_service_uuid = service_uuid,
    .flag = (ESP_BLE_ADV_FLAG_GEN_DISC | ESP_BLE_ADV_FLAG_BREDR_NOT_SPT),
};

// 扫描响应数据
static esp_ble_adv_data_t scan_rsp_data = {
    .set_scan_rsp = true,
    .include_name = false,
    .include_txpower = false,
    .appearance = 0x00,
    .manufacturer_len = 0,
    .p_manufacturer_data = NULL,
    .service_data_len = 0,
    .p_service_data = NULL,
    .service_uuid_len = 0,
    .p_service_uuid = NULL,
    .flag = 0,
};

// 广播参数
static esp_ble_adv_params_t adv_params = {
    .adv_int_min = 0x20,
    .adv_int_max = 0x40,
    .adv_type = ADV_TYPE_IND,
    .own_addr_type = BLE_ADDR_TYPE_PUBLIC,
    .channel_map = ADV_CHNL_ALL,
    .adv_filter_policy = ADV_FILTER_ALLOW_SCAN_ANY_CON_ANY,
};

static uint8_t __attribute__((unused)) imu_data_char_uuid[16] = {
    0x9E, 0xCA, 0xDC, 0x24, 0x0E, 0xE5, 0xA9, 0xE0,
    0x93, 0xF3, 0xA3, 0xB5, 0x02, 0x00, 0x40, 0x6E
};

// 前向声明
static void gap_event_handler(esp_gap_ble_cb_event_t event, esp_ble_gap_cb_param_t *param);
static void gatts_event_handler(esp_gatts_cb_event_t event, esp_gatt_if_t gatts_if, esp_ble_gatts_cb_param_t *param);
static void advertising_timer_callback(void *arg);
static int create_gatt_service_internal(struct ble_manager *ble_mgr);

/**
 * @brief 初始化蓝牙控制器
 */
static int init_bluetooth_controller(void)
{
    esp_err_t ret;

    // 检查蓝牙控制器状态
    esp_bt_controller_status_t status = esp_bt_controller_get_status();
    if (status == ESP_BT_CONTROLLER_STATUS_ENABLED) {
        ESP_LOGI(TAG, "蓝牙控制器已启用");
        return 0;
    }

    // 释放经典蓝牙内存
    ret = esp_bt_controller_mem_release(ESP_BT_MODE_CLASSIC_BT);
    if (ret != ESP_OK && ret != ESP_ERR_INVALID_STATE) {
        ESP_LOGE(TAG, "释放经典蓝牙内存失败: %s", esp_err_to_name(ret));
        return -ERROR_BLE_INIT_FAILED;
    }

    // 初始化蓝牙控制器配置
    esp_bt_controller_config_t bt_cfg = BT_CONTROLLER_INIT_CONFIG_DEFAULT();

    // 针对ESP32C3优化配置 - 使用默认配置即可

    ret = esp_bt_controller_init(&bt_cfg);
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "初始化蓝牙控制器失败: %s", esp_err_to_name(ret));
        return -ERROR_BLE_INIT_FAILED;
    }

    // 启用BLE模式
    ret = esp_bt_controller_enable(ESP_BT_MODE_BLE);
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "启用BLE模式失败: %s", esp_err_to_name(ret));
        return -ERROR_BLE_INIT_FAILED;
    }

    ESP_LOGI(TAG, "蓝牙控制器初始化成功");
    return 0;
}

/**
 * @brief 初始化蓝牙协议栈
 */
static int init_bluetooth_stack(void)
{
    esp_err_t ret;

    // 初始化蓝牙协议栈
    ret = esp_bluedroid_init();
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "初始化蓝牙协议栈失败: %s", esp_err_to_name(ret));
        return -ERROR_BLE_INIT_FAILED;
    }

    // 启用蓝牙协议栈
    ret = esp_bluedroid_enable();
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "启用蓝牙协议栈失败: %s", esp_err_to_name(ret));
        return -ERROR_BLE_INIT_FAILED;
    }

    // 注册GAP回调
    ret = esp_ble_gap_register_callback(gap_event_handler);
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "注册GAP回调失败: %s", esp_err_to_name(ret));
        return -ERROR_BLE_INIT_FAILED;
    }

    // 注册GATTS回调
    ret = esp_ble_gatts_register_callback(gatts_event_handler);
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "注册GATTS回调失败: %s", esp_err_to_name(ret));
        return -ERROR_BLE_INIT_FAILED;
    }

    // 注册应用程序
    ret = esp_ble_gatts_app_register(0);
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "注册GATTS应用失败: %s", esp_err_to_name(ret));
        return -ERROR_BLE_INIT_FAILED;
    }

    // 设置MTU大小
    ret = esp_ble_gatt_set_local_mtu(500);
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "设置MTU失败: %s", esp_err_to_name(ret));
        return -ERROR_BLE_INIT_FAILED;
    }

    ESP_LOGI(TAG, "蓝牙协议栈初始化成功");
    return 0;
}

int ble_manager_init(struct ble_manager *ble_mgr)
{
    if (!ble_mgr) {
        ESP_LOGE(TAG, "BLE管理器指针为空");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    if (ble_mgr->is_initialized) {
        ESP_LOGW(TAG, "BLE管理器已初始化");
        return 0;
    }

    ESP_LOGI(TAG, "开始BLE管理器初始化...");

    // 设置全局指针
    g_ble_manager = ble_mgr;

    // 初始化结构体
    ble_mgr->gatts_if = ESP_GATT_IF_NONE;
    ble_mgr->service_handle = 0;
    memset(ble_mgr->char_handles, 0, sizeof(ble_mgr->char_handles));
    ble_mgr->conn_id = 0;
    ble_mgr->current_advertising_phase = 0;
    ble_mgr->advertising_timer = NULL;
    ble_mgr->is_connected = false;
    ble_mgr->is_advertising = false;
    ble_mgr->gatt_service_created = false;

    // 先设置为已初始化，避免后续函数调用检查失败
    ble_mgr->is_initialized = true;

    // 初始化蓝牙控制器
    ESP_LOGI(TAG, "步骤1: 初始化蓝牙控制器");
    int ret = init_bluetooth_controller();
    if (ret != 0) {
        ESP_LOGE(TAG, "蓝牙控制器初始化失败，错误代码: %d", ret);
        ble_mgr->is_initialized = false;  // 重置标志
        return ret;
    }
    ESP_LOGI(TAG, "✅ 蓝牙控制器初始化成功");

    // 初始化蓝牙协议栈
    ESP_LOGI(TAG, "步骤2: 初始化蓝牙协议栈");
    ret = init_bluetooth_stack();
    if (ret != 0) {
        ESP_LOGE(TAG, "蓝牙协议栈初始化失败，错误代码: %d", ret);
        ble_mgr->is_initialized = false;  // 重置标志
        return ret;
    }
    ESP_LOGI(TAG, "✅ 蓝牙协议栈初始化成功");

    // 创建广播定时器
    ESP_LOGI(TAG, "步骤3: 创建广播定时器");
    esp_timer_create_args_t timer_args = {
        .callback = advertising_timer_callback,
        .arg = ble_mgr,
        .name = "ble_adv_timer"
    };

    esp_err_t esp_ret = esp_timer_create(&timer_args, &ble_mgr->advertising_timer);
    if (esp_ret != ESP_OK) {
        ESP_LOGE(TAG, "创建广播定时器失败: %s", esp_err_to_name(esp_ret));
        ble_mgr->is_initialized = false;  // 重置标志
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }
    ESP_LOGI(TAG, "✅ 广播定时器创建成功");

    ESP_LOGI(TAG, "🎉 BLE管理器初始化完全成功");

    return 0;
}

int ble_manager_start_advertising(struct ble_manager *ble_mgr)
{
    if (!ble_mgr || !ble_mgr->is_initialized) {
        ESP_LOGE(TAG, "BLE管理器未初始化");
        return -ERROR_BLE_INIT_FAILED;
    }

    if (ble_mgr->is_advertising) {
        ESP_LOGW(TAG, "BLE广播已在运行");
        return 0;
    }

    ESP_LOGI(TAG, "开始启动BLE广播...");

    // 重置广播阶段
    ble_mgr->current_advertising_phase = 0;

    // 确保初始阶段使用100ms广播间隔（adv_schedule[0]），满足0-3秒高频广播需求
    ble_manager_update_advertising_interval(ble_mgr, adv_schedule[0].interval_ms);

    // 步骤1: 设置设备名称
    ESP_LOGI(TAG, "步骤1: 设置设备名称为 %s", BLE_DEVICE_NAME);
    esp_err_t ret = esp_ble_gap_set_device_name(BLE_DEVICE_NAME);
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "设置设备名称失败: %s", esp_err_to_name(ret));
        return -ERROR_BLE_INIT_FAILED;
    }

    // 步骤2: 配置广播数据
    ESP_LOGI(TAG, "步骤2: 配置广播数据");
    ret = esp_ble_gap_config_adv_data(&adv_data);
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "配置广播数据失败: %s", esp_err_to_name(ret));
        return -ERROR_BLE_INIT_FAILED;
    }

    // 步骤3: 配置扫描响应数据
    ESP_LOGI(TAG, "步骤3: 配置扫描响应数据");
    ret = esp_ble_gap_config_adv_data(&scan_rsp_data);
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "配置扫描响应数据失败: %s", esp_err_to_name(ret));
        return -ERROR_BLE_INIT_FAILED;
    }

    ESP_LOGI(TAG, "✅ BLE广播配置完成，等待GAP事件启动广播");
    return 0;
}

int ble_manager_stop_advertising(struct ble_manager *ble_mgr)
{
    if (!ble_mgr || !ble_mgr->is_initialized) {
        ESP_LOGE(TAG, "BLE管理器未初始化");
        return -ERROR_BLE_INIT_FAILED;
    }

    if (!ble_mgr->is_advertising) {
        ESP_LOGW(TAG, "BLE广播未在运行");
        return 0;
    }

    // 停止广播定时器
    if (ble_mgr->advertising_timer) {
        esp_timer_stop(ble_mgr->advertising_timer);
    }

    // 停止广播
    esp_err_t ret = esp_ble_gap_stop_advertising();
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "停止广播失败: %s", esp_err_to_name(ret));
        return -ERROR_BLE_INIT_FAILED;
    }

    ble_mgr->is_advertising = false;
    ESP_LOGI(TAG, "BLE广播已停止");

    return 0;
}

int ble_manager_update_advertising_interval(struct ble_manager *ble_mgr, uint32_t interval_ms)
{
    if (!ble_mgr || !ble_mgr->is_initialized) {
        ESP_LOGE(TAG, "BLE管理器未初始化");
        return -ERROR_BLE_INIT_FAILED;
    }

    if (interval_ms < 20 || interval_ms > 10240) {
        ESP_LOGE(TAG, "无效的广播间隔: %lums", interval_ms);
        return -ERROR_CONFIG_INVALID;
    }

    // 转换为BLE单位 (0.625ms单位)
    uint16_t interval_units = (uint16_t)(interval_ms * 1000 / 625);

    adv_params.adv_int_min = interval_units;
    adv_params.adv_int_max = interval_units;

    // 如果正在广播，重新启动广播以应用新参数
    if (ble_mgr->is_advertising) {
        ESP_LOGI(TAG, "重新启动广播以应用新的间隔参数");
        // 停止当前广播
        esp_ble_gap_stop_advertising();
        // 启动新广播（会在GAP事件中处理）
        esp_ble_gap_start_advertising(&adv_params);
    }

    ESP_LOGI(TAG, "广播间隔已更新为 %lums", interval_ms);
    return 0;
}

int ble_manager_handle_connection(struct ble_manager *ble_mgr)
{
    if (!ble_mgr || !ble_mgr->is_initialized) {
        ESP_LOGE(TAG, "BLE管理器未初始化");
        return -ERROR_BLE_INIT_FAILED;
    }

    ble_mgr->is_connected = true;

    // 停止广播
    ble_manager_stop_advertising(ble_mgr);

    ESP_LOGI(TAG, "BLE连接已建立");
    return 0;
}

int ble_manager_handle_disconnection(struct ble_manager *ble_mgr)
{
    if (!ble_mgr || !ble_mgr->is_initialized) {
        ESP_LOGE(TAG, "BLE管理器未初始化");
        return -ERROR_BLE_INIT_FAILED;
    }

    ble_mgr->is_connected = false;

    ESP_LOGI(TAG, "BLE连接已断开");
    return 0;
}

bool ble_manager_is_connected(const struct ble_manager *ble_mgr)
{
    if (!ble_mgr || !ble_mgr->is_initialized) {
        ESP_LOGE(TAG, "BLE管理器未初始化");
        return false;
    }

    return ble_mgr->is_connected;
}

int ble_manager_reset_advertising_phase(struct ble_manager *ble_mgr)
{
    if (!ble_mgr || !ble_mgr->is_initialized) {
        ESP_LOGE(TAG, "BLE管理器未初始化");
        return -ERROR_BLE_INIT_FAILED;
    }

    ble_mgr->current_advertising_phase = 0;

    // 重新启动广播定时器
    if (ble_mgr->advertising_timer && ble_mgr->is_advertising) {
        esp_timer_stop(ble_mgr->advertising_timer);

        uint32_t duration_ms = adv_schedule[0].duration_ms;
        esp_timer_start_once(ble_mgr->advertising_timer, duration_ms * 1000);

        // 更新广播间隔
        ble_manager_update_advertising_interval(ble_mgr, adv_schedule[0].interval_ms);
    }

    ESP_LOGI(TAG, "广播阶段已重置");
    return 0;
}

int ble_manager_start_fast_reconnect(struct ble_manager *ble_mgr)
{
    if (!ble_mgr || !ble_mgr->is_initialized) {
        ESP_LOGE(TAG, "BLE管理器未初始化");
        return -ERROR_BLE_INIT_FAILED;
    }

    // 启动快速重连模式(200ms间隔)
    int ret = ble_manager_update_advertising_interval(ble_mgr, 200);
    if (ret != 0) {
        ESP_LOGE(TAG, "设置快速重连间隔失败");
        return ret;
    }

    ESP_LOGI(TAG, "快速重连模式已启动 - 200ms广播间隔");
    return 0;
}

// GAP事件处理器
static void gap_event_handler(esp_gap_ble_cb_event_t event, esp_ble_gap_cb_param_t *param)
{
    ESP_LOGI(TAG, "GAP事件: %d", event);

    switch (event) {
        case ESP_GAP_BLE_ADV_DATA_SET_COMPLETE_EVT:
            ESP_LOGI(TAG, "广播数据设置完成，状态: %d", param->adv_data_cmpl.status);
            if (param->adv_data_cmpl.status == ESP_BT_STATUS_SUCCESS) {
                // 广播数据设置成功，现在启动广播
                if (g_ble_manager) {
                    esp_err_t ret = esp_ble_gap_start_advertising(&adv_params);
                    if (ret != ESP_OK) {
                        ESP_LOGE(TAG, "启动广播失败: %s", esp_err_to_name(ret));
                    } else {
                        ESP_LOGI(TAG, "广播启动请求已发送");
                    }
                }
            } else {
                ESP_LOGE(TAG, "广播数据设置失败，状态: %d", param->adv_data_cmpl.status);
            }
            break;

        case ESP_GAP_BLE_SCAN_RSP_DATA_SET_COMPLETE_EVT:
            ESP_LOGI(TAG, "扫描响应数据设置完成，状态: %d", param->scan_rsp_data_cmpl.status);
            break;

        case ESP_GAP_BLE_ADV_START_COMPLETE_EVT:
            ESP_LOGI(TAG, "广播启动完成，状态: %d", param->adv_start_cmpl.status);
            if (param->adv_start_cmpl.status != ESP_BT_STATUS_SUCCESS) {
                ESP_LOGE(TAG, "广播启动失败，状态: %d", param->adv_start_cmpl.status);
            } else {
                ESP_LOGI(TAG, "✅ 广播启动成功！设备名称: %s", BLE_DEVICE_NAME);
                if (g_ble_manager) {
                    g_ble_manager->is_advertising = true;

                    // 启动广播定时器
                    if (g_ble_manager->advertising_timer) {
                        uint32_t duration_ms = adv_schedule[0].duration_ms;
                        esp_timer_start_once(g_ble_manager->advertising_timer, duration_ms * 1000);
                        ESP_LOGI(TAG, "广播定时器已启动，持续时间: %lums", duration_ms);
                    }
                }
            }
            break;

        case ESP_GAP_BLE_ADV_STOP_COMPLETE_EVT:
            ESP_LOGI(TAG, "广播停止完成，状态: %d", param->adv_stop_cmpl.status);
            if (param->adv_stop_cmpl.status != ESP_BT_STATUS_SUCCESS) {
                ESP_LOGE(TAG, "广播停止失败，状态: %d", param->adv_stop_cmpl.status);
            } else {
                ESP_LOGI(TAG, "广播停止成功");
                if (g_ble_manager) {
                    g_ble_manager->is_advertising = false;
                }
            }
            break;

        default:
            ESP_LOGD(TAG, "未处理的GAP事件: %d", event);
            break;
    }
}

// GATTS事件处理器
static void gatts_event_handler(esp_gatts_cb_event_t event, esp_gatt_if_t gatts_if, esp_ble_gatts_cb_param_t *param)
{
    switch (event) {
        case ESP_GATTS_REG_EVT:
            ESP_LOGI(TAG, "GATTS注册成功 - app_id: %d", param->reg.app_id);
            if (g_ble_manager) {
                g_ble_manager->gatts_if = gatts_if;
                // 直接调用内部函数，避免初始化状态检查
                create_gatt_service_internal(g_ble_manager);
            }
            break;

        case ESP_GATTS_CREATE_EVT:
            ESP_LOGI(TAG, "GATT服务创建成功 - service_handle: %d", param->create.service_handle);
            if (g_ble_manager) {
                g_ble_manager->service_handle = param->create.service_handle;
                g_ble_manager->gatt_service_created = true;

                // 启动服务
                esp_ble_gatts_start_service(param->create.service_handle);
            }
            break;

        case ESP_GATTS_START_EVT:
            ESP_LOGI(TAG, "GATT服务启动成功");
            break;

        case ESP_GATTS_CONNECT_EVT:
            ESP_LOGI(TAG, "客户端连接 - conn_id: %d", param->connect.conn_id);
            if (g_ble_manager) {
                g_ble_manager->conn_id = param->connect.conn_id;
                ble_manager_handle_connection(g_ble_manager);
            }
            break;

        case ESP_GATTS_DISCONNECT_EVT:
            ESP_LOGI(TAG, "客户端断开 - conn_id: %d", param->disconnect.conn_id);
            if (g_ble_manager) {
                ble_manager_handle_disconnection(g_ble_manager);
            }
            break;

        case ESP_GATTS_WRITE_EVT:
            ESP_LOGI(TAG, "收到写入请求 - handle: %d, len: %d", param->write.handle, param->write.len);
            // 这里可以处理配置写入和控制命令
            break;

        case ESP_GATTS_READ_EVT:
            ESP_LOGI(TAG, "收到读取请求 - handle: %d", param->read.handle);
            // 这里可以处理状态信息读取
            break;

        default:
            ESP_LOGD(TAG, "GATTS事件: %d", event);
            break;
    }
}

// 广播定时器回调
static void advertising_timer_callback(void *arg)
{
    struct ble_manager *ble_mgr = (struct ble_manager *)arg;

    if (!ble_mgr || !ble_mgr->is_initialized || !ble_mgr->is_advertising) {
        return;
    }

    // 切换到下一个广播阶段
    ble_mgr->current_advertising_phase++;

    if (ble_mgr->current_advertising_phase >= adv_schedule_count) {
        // 所有阶段完成，停止广播
        ESP_LOGI(TAG, "广播阶段完成，停止广播");
        ble_manager_stop_advertising(ble_mgr);
        return;
    }

    // 更新广播间隔
    uint32_t new_interval = adv_schedule[ble_mgr->current_advertising_phase].interval_ms;
    ble_manager_update_advertising_interval(ble_mgr, new_interval);

    // 启动下一阶段的定时器
    uint32_t duration_ms = adv_schedule[ble_mgr->current_advertising_phase].duration_ms;
    esp_timer_start_once(ble_mgr->advertising_timer, duration_ms * 1000);

    ESP_LOGI(TAG, "广播阶段 %lu: 间隔 %lums, 持续 %lums",
             ble_mgr->current_advertising_phase, new_interval, duration_ms);
}

// GATT服务创建和管理函数
int ble_manager_create_gatt_service(struct ble_manager *ble_mgr)
{
    if (!ble_mgr || !ble_mgr->is_initialized) {
        ESP_LOGE(TAG, "BLE管理器未初始化");
        return -ERROR_BLE_INIT_FAILED;
    }

    if (ble_mgr->gatt_service_created) {
        ESP_LOGW(TAG, "GATT服务已创建");
        return 0;
    }

    return create_gatt_service_internal(ble_mgr);
}

static int create_gatt_service_internal(struct ble_manager *ble_mgr)
{
    esp_err_t ret;

    // 创建服务 - 使用ESP-IDF v5.4.2的正确API
    esp_gatt_srvc_id_t service_id = {
        .is_primary = true,
        .id = {
            .inst_id = 0,
            .uuid = {
                .len = ESP_UUID_LEN_128,
                .uuid = {.uuid128 = {0}},
            },
        },
    };

    // 复制服务UUID
    memcpy(service_id.id.uuid.uuid.uuid128, service_uuid, 16);

    ret = esp_ble_gatts_create_service(ble_mgr->gatts_if, &service_id, 10);
    if (ret != ESP_OK) {
        ESP_LOGE(TAG, "创建GATT服务失败: %s", esp_err_to_name(ret));
        return -ERROR_BLE_INIT_FAILED;
    }

    ESP_LOGI(TAG, "GATT服务创建请求已发送");
    return 0;
}

// 简化的数据发送函数
int ble_manager_send_imu_data(struct ble_manager *ble_mgr, const struct imu_data_packet *data)
{
    if (!ble_mgr || !ble_mgr->is_initialized) {
        ESP_LOGE(TAG, "BLE管理器未初始化");
        return -ERROR_BLE_INIT_FAILED;
    }

    if (!ble_mgr->is_connected) {
        ESP_LOGW(TAG, "BLE未连接，无法发送IMU数据");
        return -ERROR_BLE_INIT_FAILED;
    }

    if (!data) {
        ESP_LOGE(TAG, "IMU数据指针为空");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    ESP_LOGD(TAG, "IMU数据发送请求 - X:%d, Y:%d, Z:%d",
             data->accel_x, data->accel_y, data->accel_z);
    return 0;
}

int ble_manager_send_imu_data_from_raw(struct ble_manager *ble_mgr, int16_t accel_x, int16_t accel_y, int16_t accel_z,
                                       uint8_t motion_status, uint8_t battery_level)
{
    if (!ble_mgr || !ble_mgr->is_initialized) {
        ESP_LOGE(TAG, "BLE管理器未初始化");
        return -ERROR_BLE_INIT_FAILED;
    }

    ESP_LOGD(TAG, "原始IMU数据 - X:%d, Y:%d, Z:%d, 状态:%d, 电量:%d%%",
             accel_x, accel_y, accel_z, motion_status, battery_level);
    return 0;
}

// 简化的配置和状态函数
int ble_manager_process_config_command(struct ble_manager *ble_mgr, uint8_t command,
                                      const uint8_t *data, uint16_t length,
                                      struct system_config *config)
{
    if (!ble_mgr || !ble_mgr->is_initialized) {
        ESP_LOGE(TAG, "BLE管理器未初始化");
        return -ERROR_BLE_INIT_FAILED;
    }

    ESP_LOGI(TAG, "处理配置命令: %d, 长度: %d", command, length);
    return 0;
}

int ble_manager_send_config_response(struct ble_manager *ble_mgr, const uint8_t *response, uint16_t length)
{
    if (!ble_mgr || !ble_mgr->is_initialized) {
        ESP_LOGE(TAG, "BLE管理器未初始化");
        return -ERROR_BLE_INIT_FAILED;
    }

    ESP_LOGD(TAG, "配置响应发送 - 长度:%d", length);
    return 0;
}

int ble_manager_send_status_info(struct ble_manager *ble_mgr, const struct system_status *status)
{
    if (!ble_mgr || !ble_mgr->is_initialized) {
        ESP_LOGE(TAG, "BLE管理器未初始化");
        return -ERROR_BLE_INIT_FAILED;
    }

    if (!status) {
        ESP_LOGE(TAG, "状态数据指针为空");
        return -ERROR_MEMORY_ALLOCATION_FAILED;
    }

    ESP_LOGD(TAG, "状态信息发送 - 状态:%d", status->current_state);
    return 0;
}

#endif // LEGACY_BLUEDROID_ARCHIVE
