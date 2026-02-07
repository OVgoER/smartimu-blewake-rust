#include "managers.h"
#include "system_types.h"
#include "esp_log.h"
#include "esp_timer.h"
#include "esp_bt.h"
#include <assert.h>



// NimBLE (ESP-IDF)
#include "esp_nimble_hci.h"
#include "nimble/nimble_port.h"
#include "nimble/nimble_port_freertos.h"
#include "host/ble_hs.h"
#include "host/ble_gap.h"
#include "services/gap/ble_svc_gap.h"
#include "services/gatt/ble_svc_gatt.h"

#include <string.h>

static const char *TAG = "BLE_MANAGER";

// Global BLE manager pointer
static struct ble_manager *g_ble_manager = NULL;

// NimBLE state
static uint8_t s_own_addr_type = BLE_OWN_ADDR_PUBLIC;
static volatile bool s_nimble_synced = false;

// 128-bit Service UUID used in previous Bluedroid advertising
// Bytes preserved in the same order as original service_uuid[]
static const ble_uuid128_t SVC_UUID128 = BLE_UUID128_INIT(
    0x9e, 0xca, 0xdc, 0x24, 0x0e, 0xe5, 0xa9, 0xe0,
    0x93, 0xf3, 0xa3, 0xb5, 0x01, 0x00, 0x40, 0x6e);

// Minimal primary service definition (no characteristics yet; parity with previous code)
static const struct ble_gatt_svc_def gatt_svcs[] = {
    {
        .type = BLE_GATT_SVC_TYPE_PRIMARY,
        .uuid = BLE_UUID128_DECLARE(
            0x9e, 0xca, 0xdc, 0x24, 0x0e, 0xe5, 0xa9, 0xe0,
            0x93, 0xf3, 0xa3, 0xb5, 0x01, 0x00, 0x40, 0x6e),
        .characteristics = (struct ble_gatt_chr_def[]){ {0} },
    },
    {0}
};

// Forward declarations
static void nimble_host_task(void *param);
static void ble_on_reset(int reason);
static void ble_on_sync(void);
static int nimble_gap_event(struct ble_gap_event *event, void *arg);
static void advertising_timer_callback(void *arg);

// Validate and clamp ms->0.625ms units (<= NimBLE range)
static uint16_t adv_interval_ms_to_units(uint32_t interval_ms)
{
    if (interval_ms < 20) interval_ms = 20;         // BLE spec min for connectable undirected
    if (interval_ms > 10240) interval_ms = 10240;   // BLE spec max
    return (uint16_t)((interval_ms * 1000) / 625);
}

int ble_manager_init(struct ble_manager *ble_mgr)
{
    if (!ble_mgr) {
        ESP_LOGE(TAG, "BLE管理器指针为空");
        return -1;
    }
    if (ble_mgr->is_initialized) {
        ESP_LOGW(TAG, "BLE管理器已初始化");
        return 0;
    }

    g_ble_manager = ble_mgr;

    // Init struct
    memset(ble_mgr, 0, sizeof(*ble_mgr));
    ble_mgr->conn_handle = 0xFFFF; // invalid handle
    ble_mgr->is_initialized = true; // mark early to allow subsequent calls

    // Release Classic BT memory (safe even if already released)
    esp_bt_controller_mem_release(ESP_BT_MODE_CLASSIC_BT);

    // Initialize NimBLE host (controller/HCI handled by nimble_port_init in IDF >=5.0)
    nimble_port_init();

    // Register default GAP/GATT services and set device name
    ble_svc_gap_init();
    ble_svc_gatt_init();
    ble_svc_gap_device_name_set(BLE_DEVICE_NAME);

    // Configure host callbacks
    ble_hs_cfg.reset_cb = ble_on_reset;
    ble_hs_cfg.sync_cb = ble_on_sync;

    // Register our (minimal) custom service
    int rc = ble_gatts_count_cfg(gatt_svcs);
    if (rc != 0) {
        ESP_LOGE(TAG, "ble_gatts_count_cfg failed: %d", rc);
        ble_mgr->is_initialized = false;
        return -1;
    }
    rc = ble_gatts_add_svcs(gatt_svcs);
    if (rc != 0) {
        ESP_LOGE(TAG, "ble_gatts_add_svcs failed: %d", rc);
        ble_mgr->is_initialized = false;
        return -1;
    }
    ble_mgr->gatt_service_created = true;

    // Create advertising timer used for staged intervals
    esp_timer_create_args_t timer_args = {
        .callback = advertising_timer_callback,
        .arg = ble_mgr,
        .name = "ble_adv_timer"
    };
    esp_err_t er;

    er = esp_timer_create(&timer_args, &ble_mgr->advertising_timer);
    if (er != ESP_OK) {
        ESP_LOGE(TAG, "创建广播定时器失败: %s", esp_err_to_name(er));
        ble_mgr->is_initialized = false;
        return -1;
    }

    // Start NimBLE host task (runs until shutdown)
    nimble_port_freertos_init(nimble_host_task);

    ESP_LOGI(TAG, "🎉 NimBLE 初始化完成");
    return 0;
}

static void ble_on_reset(int reason)
{
    ESP_LOGW(TAG, "NimBLE reset, reason=%d", reason);
}

static void ble_on_sync(void)
{
    // Determine best address type to use (public or random static)
    int rc = ble_hs_id_infer_auto(0, &s_own_addr_type);
    assert(rc == 0);

    uint8_t addr_val[6] = {0};
    ble_hs_id_copy_addr(s_own_addr_type, addr_val, NULL);
    ESP_LOGI(TAG, "NimBLE synced, addr_type=%u, addr=%02X:%02X:%02X:%02X:%02X:%02X",
             s_own_addr_type, addr_val[5], addr_val[4], addr_val[3], addr_val[2], addr_val[1], addr_val[0]);
    s_nimble_synced = true;
}

static void nimble_host_task(void *param)
{
    (void)param;
    nimble_port_run();
    nimble_port_freertos_deinit();
    vTaskDelete(NULL);
}

static void fill_adv_fields(struct ble_hs_adv_fields *fields)
{
    memset(fields, 0, sizeof(*fields));
    fields->flags = BLE_HS_ADV_F_DISC_GEN | BLE_HS_ADV_F_BREDR_UNSUP;

    // Include device name
    const char *name = ble_svc_gap_device_name();
    fields->name = (uint8_t *)name;
    fields->name_len = (uint8_t)strlen(name);
    fields->name_is_complete = 1;

    // Include 128-bit service UUID
    fields->uuids128 = &SVC_UUID128;
    fields->num_uuids128 = 1;
    fields->uuids128_is_complete = 1;

    // TX power in advertising (let NimBLE fill automatically)
    fields->tx_pwr_lvl_is_present = 1;
    fields->tx_pwr_lvl = BLE_HS_ADV_TX_PWR_LVL_AUTO;
}

int ble_manager_start_advertising(struct ble_manager *ble_mgr)
{
    if (!ble_mgr || !ble_mgr->is_initialized) {
        ESP_LOGE(TAG, "BLE管理器未初始化");
        return -1;
    }
    if (!s_nimble_synced) {
        // Host not ready yet; caller will retry from main loop
        ESP_LOGW(TAG, "NimBLE未同步，稍后重试启动广播");
        return -1;
    }
    if (ble_mgr->is_advertising) {
        ESP_LOGW(TAG, "BLE广播已在运行");
        return 0;
    }

    // Reset staged advertising plan
    ble_mgr->current_advertising_phase = 0;

    // Prepare advertising fields
    struct ble_hs_adv_fields fields;
    fill_adv_fields(&fields);
    int rc = ble_gap_adv_set_fields(&fields);
    if (rc != 0) {
        ESP_LOGE(TAG, "ble_gap_adv_set_fields failed: %d", rc);
        return -1;
    }

    // Initial interval 100ms (adv_schedule[0])
    uint16_t itvl = adv_interval_ms_to_units(DEFAULT_ADV_INTERVAL_1);

    // Start advertising
    struct ble_gap_adv_params advp;
    memset(&advp, 0, sizeof(advp));
    advp.conn_mode = BLE_GAP_CONN_MODE_UND;
    advp.disc_mode = BLE_GAP_DISC_MODE_GEN;
    advp.itvl_min = itvl;
    advp.itvl_max = itvl;

    rc = ble_gap_adv_start(s_own_addr_type, NULL, BLE_HS_FOREVER, &advp, nimble_gap_event, ble_mgr);
    if (rc != 0) {
        ESP_LOGE(TAG, "ble_gap_adv_start failed: %d", rc);
        return -1;
    }

    ble_mgr->is_advertising = true;

    // Start phase timer
    if (ble_mgr->advertising_timer) {
        esp_timer_stop(ble_mgr->advertising_timer);
        esp_timer_start_once(ble_mgr->advertising_timer, DEFAULT_ADV_DURATION_1 * 1000);
    }

    ESP_LOGI(TAG, "✅ BLE广播已启动");
    return 0;
}

int ble_manager_stop_advertising(struct ble_manager *ble_mgr)
{
    if (!ble_mgr || !ble_mgr->is_initialized) return -1;
    if (!ble_mgr->is_advertising) return 0;

    if (ble_mgr->advertising_timer) {
        esp_timer_stop(ble_mgr->advertising_timer);
    }

    int rc = ble_gap_adv_stop();
    if (rc != 0) {
        ESP_LOGE(TAG, "ble_gap_adv_stop failed: %d", rc);
        return -1;
    }

    ble_mgr->is_advertising = false;
    ESP_LOGI(TAG, "BLE广播已停止");
    return 0;
}

int ble_manager_update_advertising_interval(struct ble_manager *ble_mgr, uint32_t interval_ms)
{
    if (!ble_mgr || !ble_mgr->is_initialized) return -1;
    if (!s_nimble_synced) return -1;

    uint16_t itvl = adv_interval_ms_to_units(interval_ms);

    // Reapply fields (safe) and restart with new params
    struct ble_hs_adv_fields fields;
    fill_adv_fields(&fields);
    int rc = ble_gap_adv_set_fields(&fields);
    if (rc != 0) {
        ESP_LOGE(TAG, "ble_gap_adv_set_fields failed: %d", rc);
        return -1;
    }

    struct ble_gap_adv_params advp;
    memset(&advp, 0, sizeof(advp));
    advp.conn_mode = BLE_GAP_CONN_MODE_UND;
    advp.disc_mode = BLE_GAP_DISC_MODE_GEN;
    advp.itvl_min = itvl;
    advp.itvl_max = itvl;

    // If already advertising, NimBLE requires restart to change params
    if (ble_mgr->is_advertising) {
        ble_gap_adv_stop();
    }

    rc = ble_gap_adv_start(s_own_addr_type, NULL, BLE_HS_FOREVER, &advp, nimble_gap_event, ble_mgr);
    if (rc != 0) {
        ESP_LOGE(TAG, "ble_gap_adv_start (update) failed: %d", rc);
        return -1;
    }

    ble_mgr->is_advertising = true;
    ESP_LOGI(TAG, "广播间隔已更新为 %lums", interval_ms);
    return 0;
}

int ble_manager_handle_connection(struct ble_manager *ble_mgr)
{
    if (!ble_mgr || !ble_mgr->is_initialized) return -1;
    ble_mgr->is_connected = true;
    ble_manager_stop_advertising(ble_mgr);
    ESP_LOGI(TAG, "BLE连接已建立");
    return 0;
}

int ble_manager_handle_disconnection(struct ble_manager *ble_mgr)
{
    if (!ble_mgr || !ble_mgr->is_initialized) return -1;
    ble_mgr->is_connected = false;
    ESP_LOGI(TAG, "BLE连接已断开");
    return 0;
}

bool ble_manager_is_connected(const struct ble_manager *ble_mgr)
{
    return ble_mgr && ble_mgr->is_initialized ? ble_mgr->is_connected : false;
}

int ble_manager_reset_advertising_phase(struct ble_manager *ble_mgr)
{
    if (!ble_mgr || !ble_mgr->is_initialized) return -1;
    ble_mgr->current_advertising_phase = 0;

    if (ble_mgr->advertising_timer && ble_mgr->is_advertising) {
        esp_timer_stop(ble_mgr->advertising_timer);
        esp_timer_start_once(ble_mgr->advertising_timer, DEFAULT_ADV_DURATION_1 * 1000);
        ble_manager_update_advertising_interval(ble_mgr, DEFAULT_ADV_INTERVAL_1);
    }

    ESP_LOGI(TAG, "广播阶段已重置");
    return 0;
}

int ble_manager_start_fast_reconnect(struct ble_manager *ble_mgr)
{
    if (!ble_mgr || !ble_mgr->is_initialized) return -1;
    int rc = ble_manager_update_advertising_interval(ble_mgr, 200);
    if (rc == 0) {
        ESP_LOGI(TAG, "快速重连模式已启动 - 200ms广播间隔");
    }
    return rc;
}

int ble_manager_create_gatt_service(struct ble_manager *ble_mgr)
{
    if (!ble_mgr || !ble_mgr->is_initialized) return -1;
    if (ble_mgr->gatt_service_created) return 0;

    int rc = ble_gatts_count_cfg(gatt_svcs);
    if (rc != 0) {
        ESP_LOGE(TAG, "ble_gatts_count_cfg failed: %d", rc);
        return -1;
    }
    rc = ble_gatts_add_svcs(gatt_svcs);
    if (rc != 0) {
        ESP_LOGE(TAG, "ble_gatts_add_svcs failed: %d", rc);
        return -1;
    }
    ble_mgr->gatt_service_created = true;
    ESP_LOGI(TAG, "GATT服务注册成功");
    return 0;
}

int ble_manager_send_imu_data(struct ble_manager *ble_mgr, const struct imu_data_packet *data)
{
    if (!ble_mgr || !ble_mgr->is_initialized) return -1;
    if (!ble_mgr->is_connected) return -1;
    if (!data) return -1;
    ESP_LOGD(TAG, "IMU数据发送请求 - X:%d, Y:%d, Z:%d", data->accel_x, data->accel_y, data->accel_z);
    // TODO: Implement characteristic-based notifications when characteristics are defined.
    return 0;
}

int ble_manager_send_imu_data_from_raw(struct ble_manager *ble_mgr, int16_t ax, int16_t ay, int16_t az,
                                       uint8_t motion_status, uint8_t battery_level)
{
    if (!ble_mgr || !ble_mgr->is_initialized) return -1;
    ESP_LOGD(TAG, "原始IMU数据 - X:%d, Y:%d, Z:%d, 状态:%d, 电量:%d%%", ax, ay, az, motion_status, battery_level);
    // TODO: Implement notifications
    return 0;
}

int ble_manager_send_config_response(struct ble_manager *ble_mgr, const uint8_t *response, uint16_t length)
{
    if (!ble_mgr || !ble_mgr->is_initialized) return -1;
    (void)response; (void)length;
    ESP_LOGD(TAG, "配置响应发送 - 长度:%d", length);
    return 0;
}

int ble_manager_send_status_info(struct ble_manager *ble_mgr, const struct system_status *status)
{
    if (!ble_mgr || !ble_mgr->is_initialized) return -1;
    if (!status) return -1;
    ESP_LOGD(TAG, "状态信息发送 - 状态:%d", status->current_state);
    return 0;
}

int ble_manager_process_config_command(struct ble_manager *ble_mgr, uint8_t command,
                                      const uint8_t *data, uint16_t length,
                                      struct system_config *config)
{
    if (!ble_mgr || !ble_mgr->is_initialized) return -1;
    (void)command; (void)data; (void)length; (void)config;
    ESP_LOGI(TAG, "处理配置命令: %d, 长度: %d", command, length);
    // TODO: parse and apply config when GATT characteristics are added
    return 0;
}


static void advertising_timer_callback(void *arg)
{
    struct ble_manager *ble_mgr = (struct ble_manager *)arg;
    if (!ble_mgr || !ble_mgr->is_initialized || !ble_mgr->is_advertising) return;

    // Staged advertising profile: 3s@100ms, 3s@200ms, 3s@500ms, 3s@1000ms
    ble_mgr->current_advertising_phase++;

    switch (ble_mgr->current_advertising_phase) {
        case 1:
            ble_manager_update_advertising_interval(ble_mgr, DEFAULT_ADV_INTERVAL_2);
            esp_timer_start_once(ble_mgr->advertising_timer, DEFAULT_ADV_DURATION_2 * 1000);
            break;
        case 2:
            ble_manager_update_advertising_interval(ble_mgr, DEFAULT_ADV_INTERVAL_3);
            esp_timer_start_once(ble_mgr->advertising_timer, DEFAULT_ADV_DURATION_3 * 1000);
            break;
        case 3:
            ble_manager_update_advertising_interval(ble_mgr, DEFAULT_ADV_INTERVAL_4);
            esp_timer_start_once(ble_mgr->advertising_timer, DEFAULT_ADV_DURATION_4 * 1000);
            break;
        default:
            ESP_LOGI(TAG, "广播阶段完成，停止广播");
            ble_manager_stop_advertising(ble_mgr);
            break;
    }
}

static int nimble_gap_event(struct ble_gap_event *event, void *arg)
{
    struct ble_manager *ble_mgr = (struct ble_manager *)arg;

    switch (event->type) {
        case BLE_GAP_EVENT_CONNECT:
            ESP_LOGI(TAG, "GAP CONNECT: status=%d", event->connect.status);
            if (event->connect.status == 0) {
                if (ble_mgr) {
                    ble_mgr->conn_handle = event->connect.conn_handle;
                    ble_manager_handle_connection(ble_mgr);
                }
            } else {
                // Failed to connect; resume advertising
                if (ble_mgr) {
                    ble_mgr->is_connected = false;
                    ble_mgr->is_advertising = false;
                    ble_manager_start_advertising(ble_mgr);
                }
            }
            return 0;

        case BLE_GAP_EVENT_DISCONNECT:
            ESP_LOGI(TAG, "GAP DISCONNECT: reason=%d", event->disconnect.reason);
            if (ble_mgr) {
                ble_mgr->conn_handle = 0xFFFF;
                ble_manager_handle_disconnection(ble_mgr);
            }
            return 0;

        case BLE_GAP_EVENT_ADV_COMPLETE:
            ESP_LOGI(TAG, "GAP ADV COMPLETE: reason=%d", event->adv_complete.reason);
            if (ble_mgr) ble_mgr->is_advertising = false;
            return 0;

        case BLE_GAP_EVENT_SUBSCRIBE:
            ESP_LOGD(TAG, "GAP SUBSCRIBE: conn=%d val_handle=%d notify=%d indicate=%d",
                     event->subscribe.conn_handle,
                     event->subscribe.attr_handle,
                     event->subscribe.cur_notify,
                     event->subscribe.cur_indicate);
            return 0;

        case BLE_GAP_EVENT_MTU:
            ESP_LOGI(TAG, "GAP MTU: conn=%d mtu=%d", event->mtu.conn_handle, event->mtu.value);
            return 0;

        default:
            return 0;
    }
}

