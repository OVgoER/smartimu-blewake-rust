# Hardware Fixture

Required physical setup for the real hardware loop:

- 1 x node ESP32 board flashed with `apps/node-esp32`
- 1 x host ESP32 board flashed with `apps/host-esp32`
- 1 x MPU6050 connected to the node on GPIO6/GPIO7 I2C
- 1 x MPU6050 connected to the host on GPIO6/GPIO7 I2C
- 1 x servo connected to the host PWM output on GPIO4
- 1 x power button connected to the host button input on GPIO9
- BLE radio enabled on both boards
- Two UART monitor sessions capturing node and host logs into files

Suggested capture files:

- `captures/node.log`
- `captures/host.log`
