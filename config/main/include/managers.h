#ifndef MANAGERS_H
#define MANAGERS_H

#include <stdbool.h>
#include <stdint.h>

#include "esp_timer.h"
#include "nvs.h"
#include "nvs_flash.h"

#include "system_types.h"

// ================ 状态机（原 managers/state_machine.h） ================

// 状态转换函数类型
typedef void (*state_action_func)(void);

// 状态转换表结构
struct state_transition {
	enum system_state from_state;
	enum state_event event;
	enum system_state to_state;
	state_action_func action;
};

// 状态机结构
struct state_machine {
	enum system_state current_state;
	struct system_config *config;
	esp_timer_handle_t active_timer;
	esp_timer_handle_t reconnect_timer;
	uint32_t motion_count;
	// Callback invoked immediately on state entry for hardware reconfiguration (e.g., IMU thresholds)
	void (*on_state_changed)(enum system_state new_state);
	bool is_initialized;
};

int state_machine_init(struct state_machine *sm, struct system_config *config);
int state_machine_process_event(struct state_machine *sm, enum state_event event);
enum system_state state_machine_get_current_state(const struct state_machine *sm);
int state_machine_set_config(struct state_machine *sm, const struct system_config *config);
int state_machine_set_state_change_callback(struct state_machine *sm, void (*cb)(enum system_state new_state));
int state_machine_force_state(struct state_machine *sm, enum system_state new_state);
int state_machine_reset_active_timer(struct state_machine *sm);
int state_machine_start_reconnect_timer(struct state_machine *sm);
int state_machine_stop_all_timers(struct state_machine *sm);
int state_machine_get_active_remaining_time(const struct state_machine *sm);

// ================ 配置管理（原 managers/config_manager.h） ================

// NVS配置
#define NVS_NAMESPACE "imu_config"
#define CONFIG_KEY "system_cfg"

// 配置管理器结构
struct config_manager {
	struct system_config current_config;
	nvs_handle_t nvs_handle;
	bool is_initialized;
};

int config_manager_init(struct config_manager *cm);
int config_manager_load_configuration(struct config_manager *cm);
int config_manager_save_configuration(struct config_manager *cm);
int config_manager_reset_to_defaults(struct config_manager *cm);
bool config_manager_validate_configuration(const struct system_config *config);
const struct system_config *config_manager_get_config(const struct config_manager *cm);
int config_manager_update_config(struct config_manager *cm, const struct system_config *new_config);
int config_manager_get_parameter(const struct config_manager *cm, uint8_t param_id, uint32_t *value);
int config_manager_set_parameter(struct config_manager *cm, uint8_t param_id, uint32_t value);

// ================ BLE 管理（原 managers/ble_manager.h） ================

// 广播调度结构
struct advertising_schedule {
	uint32_t duration_ms; // 持续时间
	uint32_t interval_ms; // 广播间隔
};

// BLE管理器结构
struct ble_manager {
	uint16_t conn_handle; // NimBLE连接句柄（0xFFFF=无效）
	uint32_t current_advertising_phase;
	esp_timer_handle_t advertising_timer;
	bool is_connected;
	bool is_advertising;
	bool is_initialized;
	bool gatt_service_created;
};

int ble_manager_init(struct ble_manager *ble_mgr);
int ble_manager_start_advertising(struct ble_manager *ble_mgr);
int ble_manager_stop_advertising(struct ble_manager *ble_mgr);
int ble_manager_update_advertising_interval(struct ble_manager *ble_mgr, uint32_t interval_ms);
int ble_manager_handle_connection(struct ble_manager *ble_mgr);
int ble_manager_handle_disconnection(struct ble_manager *ble_mgr);
int ble_manager_send_imu_data(struct ble_manager *ble_mgr, const struct imu_data_packet *data);
int ble_manager_send_imu_data_from_raw(struct ble_manager *ble_mgr,
									   int16_t accel_x,
									   int16_t accel_y,
									   int16_t accel_z,
									   uint8_t motion_status,
									   uint8_t battery_level);
bool ble_manager_is_connected(const struct ble_manager *ble_mgr);
int ble_manager_create_gatt_service(struct ble_manager *ble_mgr);
int ble_manager_send_config_response(struct ble_manager *ble_mgr, const uint8_t *response, uint16_t length);
int ble_manager_send_status_info(struct ble_manager *ble_mgr, const struct system_status *status);
int ble_manager_reset_advertising_phase(struct ble_manager *ble_mgr);
int ble_manager_start_fast_reconnect(struct ble_manager *ble_mgr);
int ble_manager_process_config_command(struct ble_manager *ble_mgr,
									  uint8_t command,
									  const uint8_t *data,
									  uint16_t length,
									  struct system_config *config);

#endif // MANAGERS_H
