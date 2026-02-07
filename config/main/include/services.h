#ifndef SERVICES_H
#define SERVICES_H

#include <stdbool.h>
#include <stdint.h>

#include "system_types.h"
#include "driver.h"

#include "esp_timer.h"
#include "esp_sleep.h"
#include "esp_pm.h"

// ================ LED Indicator ================

enum led_pattern {
    LED_PATTERN_OFF,              // 关闭
    LED_PATTERN_ON,               // 常亮
    LED_PATTERN_BLINK_SLOW,       // 慢闪烁 (1秒周期)
    LED_PATTERN_BLINK_FAST,       // 快闪烁 (0.5秒周期)
    LED_PATTERN_PULSE,            // 脉冲 (单次闪烁)
    LED_PATTERN_TRIPLE_BLINK      // 三次闪烁
};

struct led_indicator {
    struct gpio_driver *gpio_drv;
    esp_timer_handle_t blink_timer;
    gpio_num_t current_led;
    enum led_pattern current_pattern;
    uint32_t blink_count;
    uint32_t max_blinks;
    bool is_initialized;
};

void led_indicator_init(struct led_indicator *indicator, struct gpio_driver *gpio_drv);
int led_indicator_show_init_success(struct led_indicator *indicator);
int led_indicator_show_motion_detected(struct led_indicator *indicator);
int led_indicator_show_active_state(struct led_indicator *indicator);
int led_indicator_show_connected_state(struct led_indicator *indicator);
int led_indicator_show_error(struct led_indicator *indicator, enum system_error error_code);
int led_indicator_show_deep_sleep_state(struct led_indicator *indicator);
int led_indicator_stop_all(struct led_indicator *indicator);
int led_indicator_set_pattern(struct led_indicator *indicator, gpio_num_t led_pin,
                              enum led_pattern pattern, uint32_t duration_ms);
int led_indicator_sync_blink_all(struct led_indicator *indicator, uint32_t duration_ms);

// ================ Motion Detector ================

struct motion_detector {
    struct mpu6050_driver *mpu_drv;
    struct mpu6050_config current_config;
    bool is_initialized;
};

int motion_detector_init(struct motion_detector *detector, struct mpu6050_driver *mpu_drv);
int motion_detector_set_threshold(struct motion_detector *detector, enum system_state state);
int motion_detector_enable_interrupt(struct motion_detector *detector);
int motion_detector_disable_interrupt(struct motion_detector *detector);
bool motion_detector_is_motion_detected(struct motion_detector *detector);
int motion_detector_clear_interrupt_flag(struct motion_detector *detector);
int motion_detector_configure_parameters(struct motion_detector *detector, uint8_t threshold, uint8_t duration);
float motion_detector_normalize_magnitude_lsb(float mag_lsb);
int motion_detector_get_motion_data(struct motion_detector *detector, int16_t accel_data[3]);

// ================ Power Manager ================

struct sleep_config {
    esp_sleep_pd_option_t rtc_periph;
    esp_sleep_pd_option_t rtc_slow_mem;
    esp_sleep_pd_option_t rtc_fast_mem;
    esp_sleep_pd_option_t xtal;
};

struct power_manager {
    struct sleep_config deep_sleep_config;
    bool is_initialized;
};

int power_manager_init(struct power_manager *pm);
int power_manager_enter_deep_sleep(struct power_manager *pm);
int power_manager_configure_wakeup_source(struct power_manager *pm);
int power_manager_optimize_power_domains(struct power_manager *pm);
esp_sleep_wakeup_cause_t power_manager_get_wakeup_cause(void);
int power_manager_configure_ultra_low_power(struct power_manager *pm);
int power_manager_isolate_unused_gpios(void);
int power_manager_disable_unused_peripherals(void);

#endif // SERVICES_H
