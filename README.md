# SmartIMU 双板 ESP-NOW 系统

这是一个面向双 ESP32-C6 的 IMU 姿态采集与控制项目。系统由姿态板（`PoseBoard`）和主控板（`ControllerBoard`）组成：姿态板读取 MPU6050 并通过 ESP-NOW 发送遥测数据，主控板维护链路、请求数据流并为后续手机/BLE 控制提供入口。

仓库已包含可在 PC 上运行的状态机仿真、共享协议与状态机，以及两块板的固件入口。当前固件仍处于硬件集成阶段，电源按键、电源自锁和电池 ADC 尚未接入。

- Rust 版本：`1.88` 以上（仓库使用 `stable`，并要求 `rust-src`）。
- 硬件目标：ESP32-C6，Rust target 为 `riscv32imac-unknown-none-elf`。
- 主链路：ESP-NOW，当前固定在信道 `6`。
- 姿态板：MPU6050，I2C SDA=GPIO6、SCL=GPIO7，默认地址 `0x68`；INT 预留 GPIO3。
- 两板都使用 GPIO22/GPIO21 驱动双色状态灯；实际电路为共阴极时使用当前实现。
- 当前已登记设备的串口、MAC 和硬件清单在 [tools/hil-config.json](tools/hil-config.json)；换板时必须同步更新其中内容及 [apps/esp32c6-common/src/lib.rs](apps/esp32c6-common/src/lib.rs) 的 MAC/设备 ID 常量。

## 架构

```text
PoseBoard (ESP32-C6)                         ControllerBoard (ESP32-C6)
MPU6050 -- I2C --> PoseBoardApp -- ESP-NOW --> ControllerBoardApp
                      |                         |
                 PoseBoardActor           ControllerBoardActor
                      \                         /
                 smartimu-state / smartimu-protocol / smartimu-core
                                      |
                              host-pc-sim（无硬件仿真）
```

状态机采用“事件 -> 纯决策 -> Action -> runtime 执行 -> 新事件”的模型。顶层生命周期包括启动、配对、建链、空闲、数据流、关机与故障状态。主控板只有在链路稳定后才请求姿态数据流；姿态板仅在收到合法请求且 stream lease 有效时发送遥测数据。

更完整的设计决策、状态机规则和后续演进方案见 [docs/espnow-dual-board-architecture-plan.md](docs/espnow-dual-board-architecture-plan.md)。该文档是设计计划，实际已实现行为应以代码和测试为准。

## 目录说明

| 路径 | 职责 |
| --- | --- |
| `crates/smartimu-core` | 共享领域模型、配置、设备状态和错误码。 |
| `crates/smartimu-protocol` | ESP-NOW 帧的 `Envelope`/`Payload` 及 postcard 编解码。 |
| `crates/smartimu-link` | 通用数据报链路抽象、对端信息与内存链路实现。 |
| `crates/smartimu-link-espnow` | ESP-NOW 驱动适配与数据报链路实现。 |
| `crates/smartimu-state` | 两块板共用的顶层状态机、事件、动作和 actor。 |
| `crates/smartimu-pose-board` | 姿态板应用编排，连接 IMU、状态机与链路。 |
| `crates/smartimu-controller-board` | 主控板应用编排、手机命令网关与维护命令。 |
| `apps/host-pc-sim` | Windows x64 PC 仿真程序与场景文件。 |
| `apps/esp32c6-common` | 两个固件共享的 BSP、Flash 存储、MPU6050 和 ESP-NOW 驱动。 |
| `apps/pose-esp32c6` | 姿态板固件入口及 LED/GPIO 自检程序。 |
| `apps/controller-esp32c6` | 主控板固件入口。 |
| `tools` | 双板 HIL 预检、LED 自检及硬件清单。 |

根 `Cargo.toml` 的 workspace 只纳入共享 crate 与 PC 仿真程序。两个 ESP32-C6 app 为独立 Cargo manifest，需通过各自的 `--manifest-path` 构建。

## 环境准备

在 Windows PowerShell 中安装 Rust 工具链和嵌入式 target：

```powershell
rustup toolchain install stable --component rust-src
rustup target add riscv32imac-unknown-none-elf
cargo install espflash
cargo install just
```

`cargo install just` 仅在系统未安装 `just` 时需要。构建 ESP32-C6 固件还需要能使用 `rust-lld` 的标准 Rust 安装；项目的 `.cargo/config.toml` 已配置 `build-std = ["alloc", "core"]`。

## 常用命令

先在仓库根目录执行：

```powershell
just --list
```

### PC 仿真与测试

```powershell
# 检查 workspace（Windows x64）
just check

# 运行全部单元测试
just test

# 启动双板内存链路仿真
just run-sim
```

仿真场景位于 `apps/host-pc-sim/scenarios/`，包含健康、故障和时间线故障样例。仿真程序的命令行参数与可选场景加载方式以 `apps/host-pc-sim/src/main.rs` 中的帮助输出为准。

### 固件检查与构建

```powershell
# 检查两份 ESP32-C6 固件
just check-firmware

# 单独构建姿态板
cargo build --release --manifest-path apps/pose-esp32c6/Cargo.toml --target riscv32imac-unknown-none-elf

# 单独构建主控板
cargo build --release --manifest-path apps/controller-esp32c6/Cargo.toml --target riscv32imac-unknown-none-elf
```

### 烧录与硬件在环预检

默认硬件清单使用姿态板 `COM3`、主控板 `COM7`。在串口与 `tools/hil-config.json` 一致时：

```powershell
# 核对两个串口是否为不同的 ESP32-C6，且 MAC 与硬件清单一致
just hil-preflight-default

# 编译并烧录两块板（命令会使用 COM3 / COM7）
just flash-pose
just flash-controller
```

串口不同但不修改清单时，可显式传入：

```powershell
just hil-preflight COMx COMy
```

姿态板还有两个独立诊断 binary：`led-selftest` 与 `gpio21-hold`。需要时从 `apps/pose-esp32c6` manifest 指定 `--bin` 构建或使用 `tools/hil-led-selftest.ps1`。

## 当前完成度

已实现：

- 共享状态机、协议帧、序列号、心跳、数据流请求/停止、超时和故障处理。
- 主控与姿态板应用层，以及 PC 内存链路仿真和状态机单元测试。
- ESP-NOW 驱动接入，固件可初始化无线栈、添加 peer、收发 postcard 帧。
- MPU6050 初始化与遥测读取；姿态板按配置频率发送原始加速度、角速度和电压字段。
- 配置和 peer 的 Flash 存储记录，包含 magic、版本、长度和 CRC 校验。
- 双 GPIO 状态灯策略和固件日志。

待实现：

1. 实现真实硬件 BSP：`OptionalBoardHardware::stub()` 当前不会产生按键事件、不会释放实际电源锁，也不会读取 ADC 电压。接线确认后替换为 GPIO/ADC 实现，并补充板级验证。
2. 处理设备身份与配对：MAC、`DeviceId`、`SESSION_ID`、ESP-NOW 信道目前固定在 `apps/esp32c6-common/src/lib.rs`。现有启动流程会预置固定 peer，尚未完成动态配对和安全绑定。
3. 完善连接握手：状态机包含相关 action，但 `StartHandshake` 和 `SendHello` 在两个应用 runtime 中仍是空分支；需要与协议行为、ACK/重试策略一并补齐。
4. 接入真实的主控业务与 BLE 手机入口。目前主控固件用内部 `PhoneCommand::StartPoseStream` 自动请求姿态流，BLE 传输层尚未实现。
5. 完成低功耗策略：数据流、LED 与轮询目前使用同步循环；需要结合电源锁、实际电流测量和睡眠策略设计。
6. 扩充 HIL 测试：至少覆盖双板首次绑定、重启恢复、链路丢失、低电量关机、遥测超时、配置持久化和升级后的兼容性。

## 开发约定

- 领域逻辑和状态迁移应保留在 `smartimu-state`，不应在固件循环中绕过状态机直接更改生命周期状态。
- 协议字段变化同时影响 `smartimu-core`、`smartimu-protocol`、两端 app 和仿真测试；修改前先确定版本兼容策略。
- Flash 中保存的是 postcard 二进制快照，不要在 `no_std` 固件运行路径中引入 TOML 文本解析。
- 新增外设先定义端口 trait，再由 `apps/esp32c6-common` 提供实现，保持 core/state crate 可在 host 测试。
- 修改板卡接线、串口或 MAC 时，同步更新 `tools/hil-config.json`、`apps/esp32c6-common/src/lib.rs` 与本 README。

## 验收建议

至少执行以下检查：

```powershell
just check
just test
just check-firmware
just hil-preflight-default
```

最后一项需要连接两块目标板和安装 `espflash`；其余命令不需要硬件。
