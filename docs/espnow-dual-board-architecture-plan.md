# ESP-NOW 双板系统架构重构计划

## 1. 系统目标

系统由两块 ESP32 板组成：

- `PoseBoard`：姿态板，安装在云台侧，用于采集 IMU 并计算/上报实时姿态。
- `ControllerBoard`：主控板，用于接收姿态板数据，并执行上层控制、显示或转发逻辑。

本文后续也会使用“主机/从机”描述协议责任：

- 主机：`ControllerBoard`。负责发起数据流请求、维护远端姿态板状态、接收姿态数据、执行外部控制入口。
- 从机：`PoseBoard`。负责采集姿态、响应主机的数据流/配置/关机请求，并在允许条件满足时发送 IMU/姿态数据。

主机/从机只是协议责任划分，不代表硬件能力高低，也不代表从机只能被动通信。两块板都可以主动发送 ESP-NOW 数据帧、心跳、状态和关机事件。

目标是重构为更清晰、低功耗、可测试、可维护的双板系统：

- 通信主链路从 BLE 调整为 ESP-NOW。
- 不再以 motion 检测作为主开机逻辑。
- 用户长按各自电源键完成各自开机。
- 用户长按电源键支持各自关机。
- 电池电压低于配置阈值时自动关机。
- 已连接状态下收到对端关机指令时关机。
- 任意设备关机前，如果当前认为对端在线，则尽量向对端发送关机事件。
- 双向心跳维护连接状态。
- 连接稳定、无异常、主控板明确请求后，姿态板才发送 IMU/姿态数据。
- 任意设备出现无法处理的异常时进入异常状态，并通过板载指示灯报警。

## 2. 架构分层

系统不应把“电源管理层、连接管理层、应用层”设计成三个互相独立、都能随意改变设备状态的主状态机。更理想的结构是：

- 一个顶层设备状态机：统一决定设备当前生命周期、连接阶段、是否允许应用数据流、是否允许关机。
- 多个能力域：负责采集输入、执行动作、维护本领域的轻量上下文，但不绕过顶层状态机直接修改主状态。
- 一个 runtime/actor：串行接收事件、调用状态机、按顺序执行动作，并把动作结果再次转成事件。

因此，“三层”更准确地命名为三个能力域：

### 2.1 电源管理域

职责：

- 处理电源键输入。
- 识别开机长按、配对长按、关机长按。
- 采集 ADC 电池电压。
- 根据配置判断低电量、严重低电量。
- 控制电源锁或进入深睡/断电路径。
- 在关机前请求通信域发送关机事件。
- 在低电量或异常关机时产生事件。

电源管理域不直接决定顶层状态，只产生事件，例如：

- `PowerButtonPressed`
- `PowerButtonReleased`
- `PowerOnHoldSatisfied`
- `PairingHoldSatisfied`
- `ShutdownHoldSatisfied`
- `BatteryLow`
- `BatteryCritical`
- `PowerOffNoticeSent`
- `PowerOffReady`

关于“电源锁”：

- 电源锁通常是硬件自保持电源电路。
- 用户按下电源键时，硬件临时给 MCU 上电。
- MCU 启动后拉高某个 GPIO，让电源管理电路继续保持供电。
- MCU 需要关机时，先保存状态、发送必要通知，然后释放该 GPIO，整机断电。
- 如果硬件没有电源锁，则 BSP 可以退化为深度睡眠，但业务语义仍然应叫 `PowerOff`，不要让上层逻辑依赖具体硬件实现。

### 2.2 连接管理域

职责：

- 初始化 ESP-NOW。
- 进入配对窗口。
- 保存对端 MAC、设备 ID、角色、协议版本。
- 执行握手。
- 发送和接收心跳。
- 判断链路稳定、超时、恢复。
- 为可靠控制消息提供 ACK/重试机制。
- 把接收到的协议消息转换成顶层事件。

连接管理域不直接决定是否发送 IMU 数据，只产生事件或执行状态机下发的动作，例如：

- `PeerPaired`
- `PeerPersisted`
- `PeerHandshakeOk`
- `PeerHandshakeFailed`
- `HeartbeatReceived`
- `HeartbeatTimeout`
- `LinkStable`
- `PeerPowerOffNoticeReceived`
- `ControlAckReceived`
- `ControlAckTimeout`

### 2.3 应用业务域

职责：

- 姿态板侧：初始化 IMU、采样、姿态解算、打包 telemetry。
- 主控板侧：请求/停止姿态数据流、接收姿态数据、判断数据新鲜度、执行控制业务。
- 根据顶层状态机允许或禁止数据流。
- 应用异常转成顶层事件。

应用业务域不直接决定是否进入 `Streaming`，只响应动作或上报事件，例如：

- `ImuReady`
- `ImuInitFailed`
- `ImuSampleReady`
- `TelemetrySent`
- `TelemetrySendFailed`
- `PoseTelemetryReceived`
- `PoseTelemetryStale`
- `StreamLeaseExpired`

## 3. 配置原则

所有时间、阈值、频率、重试次数都必须来自配置，不允许在业务逻辑或状态机中硬编码具体秒数。

示例配置项：

### 3.1 按键时间配置

- `power_on_hold_ms`
- `pairing_hold_ms`
- `shutdown_hold_ms`
- `debounce_ms`

### 3.2 电池策略配置

- `low_battery_mv`
- `critical_battery_mv`
- `battery_sample_interval_ms`
- `shutdown_confirm_samples`

### 3.3 链路配置

- `heartbeat_interval_ms`
- `heartbeat_timeout_ms`
- `stable_heartbeat_count`
- `pairing_window_ms`
- `reconnect_interval_ms`
- `control_ack_timeout_ms`
- `control_retry_count`

### 3.4 IMU 数据流配置

- `default_rate_hz`
- `stream_lease_ms`
- `telemetry_stale_timeout_ms`
- `include_quaternion`
- `include_raw_accel`
- `include_raw_gyro`

配置结构可以在 Rust 中定义强类型，例如：

```rust
pub struct DeviceProfile {
    pub button: ButtonTimingConfig,
    pub battery: BatteryPolicyConfig,
    pub link: LinkTimingConfig,
    pub imu_stream: ImuStreamConfig,
}
```

## 4. 配置存储与手机配置

### 4.1 TOML 的定位

TOML 适合作为开发期、出厂配置、PC 工具配置、人工可读配置文件，但不建议作为 ESP32 固件运行时直接解析和保存的配置格式。

推荐设计：

- 仓库中保留 TOML 配置文件，方便人工编辑和版本管理。
- 构建或工具阶段把 TOML 转成强类型默认配置。
- 固件运行时使用强类型结构体。
- Flash 中保存二进制配置快照，而不是 TOML 文本。

### 4.2 Flash 配置格式

Flash 中建议保存：

- magic
- schema version
- profile version
- payload length
- CRC
- postcard 编码后的 `ProfileSnapshot`

启动流程：

1. 从固件内置默认配置创建 `DeviceProfile`。
2. 读取 Flash 中的配置快照。
3. 校验 magic、schema version、length、CRC。
4. 使用 postcard 解码为强类型配置。
5. 对字段做范围校验。
6. 校验通过则使用 Flash 配置。
7. 校验失败则回退默认配置，并上报配置损坏事件。

### 4.3 `toml_edit` 的使用边界

`toml_edit` 不应进入 ESP32 no_std 固件运行路径。

原因：

- `toml_edit` 面向可编辑 TOML 文档，保留格式、注释、空白，能力偏重 PC 工具场景。
- 对 MCU 固件来说，运行时解析 TOML 文本成本高、内存占用不可控。
- 即使某些版本或特性可以裁剪，也不适合作为低功耗固件的配置核心。

可使用位置：

- PC 配置工具。
- host 侧模拟器。
- build.rs。
- 出厂配置生成脚本。
- 配置迁移工具。

ESP32 固件中推荐：

- `serde`
- `postcard`
- `heapless`
- 自定义校验逻辑

### 4.4 手机配置入口

未来手机 App 支持普通配置和高级配置时，推荐只连接 `ControllerBoard`：

- 手机通过 BLE 连接 `ControllerBoard`。
- `ControllerBoard` 作为唯一外部控制入口。
- `ControllerBoard` 负责校验、保存自己的配置。
- 如果配置包含姿态板参数，`ControllerBoard` 通过 ESP-NOW 转发给 `PoseBoard`。
- `PoseBoard` 校验、保存并 ACK。

不推荐手机同时连接 `ControllerBoard` 和 `PoseBoard`：

- 会形成双控制入口。
- 配置一致性更难保证。
- 手机需要处理两个 BLE 连接、两个设备状态、两个错误恢复流程。
- 姿态板可能在低功耗或数据流工作状态，额外 BLE 控制会增加功耗和复杂度。
- 主控板无法完整掌握系统配置变更历史。

### 4.5 配置更新 DTO

手机下发配置时，v1 推荐发送完整 typed DTO，而不是字段级 patch。

推荐流程：

1. 手机读取当前完整配置。
2. 用户修改普通配置或高级配置。
3. 手机生成完整 `ControllerBoardConfigDto`。
4. 手机通过 BLE 发送完整 DTO 给 `ControllerBoard`。
5. `ControllerBoard` 校验 DTO。
6. 校验通过后转换为内部 `ProfileSnapshot`。
7. 写入 Flash。
8. 如果 DTO 中包含姿态板配置，则生成完整 `PoseBoardConfigDto`。
9. `ControllerBoard` 通过 ESP-NOW 转发完整姿态板 DTO。
10. `PoseBoard` 校验、保存、ACK。

完整 DTO 的优势：

- 语义简单。
- 手机端和固件端都容易测试。
- 不需要实现字段路径、删除语义、合并语义、冲突解决。
- 与配置版本迁移更好配合。
- 适合当前参数规模。

字段级 patch 可以作为后续扩展，但不作为 v1 主方案。

需要区分两个结构：

- `ConfigDto`：面向手机 App 和协议，字段可带 UI 语义、单位、版本。
- `ProfileSnapshot`：面向固件运行时和 Flash，字段紧凑、强类型、可快速校验。

## 5. 顶层状态机设计

两个设备的状态机是整个系统最关键的部分。推荐使用“一个顶层层级状态机 + 多个能力域 tracker”的设计。

- 姿态板：`PoseBoardMachine`
- 主控板：`ControllerBoardMachine`

状态机应满足：

- 状态改变只能通过事件进入状态机完成。
- runtime、driver、link、battery、button、IMU 任务不能直接修改顶层状态。
- 状态机 handler 只做纯决策：根据当前状态和事件，产出新状态和 action 列表。
- handler 不执行外部副作用，例如发包、写 Flash、启动 IMU、释放电源锁。
- action 由 runtime/actor 顺序执行。
- action 的结果如果影响状态，必须转换成新的事件，再进入状态机。

这样做的原因：

- 状态迁移是可追踪的。
- 状态机单元测试不需要硬件。
- 可以避免在状态机里 `await`。
- 可以避免动作执行过程中又重入状态机导致递归和顺序混乱。
- 可以把错误统一转成 `ActionFailed` 或更具体的失败事件。

### 5.1 姿态板状态

建议状态：

- `Booting`
- `Pairing`
- `Linking`
- `ConnectedIdle`
- `Streaming`
- `ShuttingDown`
- `Fault`

核心规则：

- `Booting` 完成硬件初始化和配置加载。
- `Pairing` 只处理配对相关消息。
- `Linking` 处理已知对端的握手和链路恢复。
- `ConnectedIdle` 表示链路可用但不发送 IMU 数据。
- 只有收到合法主控板的 `ImuStreamStartRequest`，且链路稳定、电量允许、IMU 正常，才进入 `Streaming`。
- `Streaming` 中如果心跳超时、stream lease 过期、收到停止请求、低电量、IMU 异常，则停止发送并退出。
- 任意状态收到本机关机事件或对端合法关机请求，进入 `ShuttingDown`。
- 无法恢复的硬件、配置、协议异常进入 `Fault`。

### 5.2 主控板状态

建议状态：

- `Booting`
- `Pairing`
- `Linking`
- `ConnectedIdle`
- `RequestingStream`
- `ReceivingStream`
- `ShuttingDown`
- `Fault`

核心规则：

- `Booting` 完成硬件初始化和配置加载。
- `Pairing` 发现并绑定姿态板。
- `Linking` 完成握手和心跳稳定判断。
- `ConnectedIdle` 表示已连接但未请求姿态数据。
- `RequestingStream` 发送 `ImuStreamStartRequest` 并等待 ACK。
- `ReceivingStream` 接收姿态数据并监测数据新鲜度。
- 收到姿态板关机事件后，更新 `RemotePoseBoardSnapshot`，将远端标记为 `PoweringOff` 或 `Offline`，停止使用远端姿态数据，并退出 `ReceivingStream`。这不是主控板自身的顶层状态。
- 心跳超时或数据超时后，停止使用远端姿态并进入安全降级。
- 任意状态收到本机关机事件，进入 `ShuttingDown`。
- 无法恢复的异常进入 `Fault`。

## 6. Actor/Runtime 模型

推荐使用 actor-like 单所有者模型，但不建议在 ESP32 固件中引入通用 actor 框架。

每块板一个核心 actor：

- `PoseBoardActor`
- `ControllerBoardActor`

Actor 拥有：

- 顶层状态机。
- 当前配置。
- 远端状态快照或会话。
- pending 请求。
- 运行时上下文。

其他任务只发送事件：

- `ButtonTask`
- `BatteryTask`
- `EspNowRxTask`
- `PhoneBleTask`
- `HeartbeatTask`
- `ImuTask`

推荐事件循环：

```rust
loop {
    let event = if let Some(event) = internal_queue.pop_front() {
        event
    } else {
        inbox.receive().await
    };

    let actions = machine.handle(event);

    for action in actions {
        match runtime.execute(action).await {
            Ok(Some(result_event)) => {
                internal_queue.push_back(result_event);
            }
            Ok(None) => {}
            Err(error) => {
                internal_queue.push_back(BoardEvent::ActionFailed(error));
            }
        }
    }
}
```

这里有两个队列概念：

- `external_inbox`：外部任务投递的事件。
- `internal_queue`：runtime 执行动作后产生的完成/失败事件。

`internal_queue` 应优先处理。这样可以保证一个动作链条的完成事件按顺序收敛，同时避免递归调用状态机。

需要设置单轮最大内部派生事件数量，例如 `max_internal_events_per_turn`。如果超过上限，应进入 `Fault` 或产生 `ActionLoopDetected`，避免 action-event-action 无限循环。

### 6.1 为什么不直接在状态机里执行 action

状态机 handler 中只记录 action 列表，而不直接执行 action，主要是为了把“决策”和“副作用”分开。

例如，状态机可以决定：

- 发送关机通知。
- 保存 peer。
- 启动 IMU。
- 停止数据流。
- 写 Flash。
- 释放电源锁。

但这些动作涉及硬件、IO、无线通信、Flash 写入、异步等待，可能失败，也可能很慢。如果在 handler 中直接执行，会带来几个问题：

- 状态机测试必须依赖硬件或 mock 复杂外设。
- handler 里可能需要 `await`，状态机变得难以保证原子性。
- 动作失败后容易在半迁移状态中卡住。
- 动作执行过程中如果又产生事件，容易重入状态机，形成递归。
- 状态变化和副作用顺序很难审计。

更好的方式是：

- 状态机同步处理一个事件。
- 状态机立即完成状态迁移。
- 状态机返回一组 action。
- runtime 顺序执行 action。
- action 结果变成新的事件进入队列。

这样状态机始终是一个可测试、可回放、可审计的决策核心。

### 6.2 第三方 actor 库

不建议在 ESP32 固件主路径中使用：

- `kameo`
- `ractor`
- `xtra`
- 其他依赖 Tokio、std、动态任务模型的 actor 框架

原因：

- ESP32 固件更适合 Embassy 的静态任务模型。
- no_std/alloc 环境下通用 actor 框架适配成本高。
- 业务核心只需要单所有者事件循环，不需要分布式 actor、监督树、远程 actor 等能力。
- 引入框架会让功耗、内存、调试边界更难控制。

推荐使用：

- `embassy-executor`
- `embassy-sync::channel`
- `embassy-sync::signal`
- `heapless::Deque`
- 自定义 `BoardActor`

## 7. Typestate 使用边界

Rust typestate 模式适合表达局部资源的合法使用顺序，不适合表达整个设备的运行生命周期。

适合使用 typestate 的环节：

- `PowerLatch<Unheld>` / `PowerLatch<Held>`
- `EspNowLink<Unpaired>` / `EspNowLink<Pairing>` / `EspNowLink<Paired>`
- `Imu<Uninit>` / `Imu<Ready>` / `Imu<Streaming>`
- `BatteryAdc<Uncalibrated>` / `BatteryAdc<Ready>`

不建议使用 typestate 的环节：

- 顶层设备状态。
- 心跳在线/离线/稳定/超时。
- 电池电量连续变化。
- 远端状态快照。
- IMU 数据新鲜度。
- 故障恢复流程。

这些状态通常由运行时事件驱动，频繁变化，并且需要持久化、调试、日志和状态恢复。使用 enum + 状态机更直接。

## 8. 远端状态与会话设计

### 8.1 主控板维护姿态板状态

主控板需要维护姿态板的远端状态快照，建议命名为：

- `RemotePoseBoardSnapshot`

它不是姿态板真实状态的绝对真相，而是主控板根据通信观察到的影子状态。

建议字段：

- `role`
- `device_id`
- `link_state`
- `app_state`
- `power_state`
- `battery_mv`
- `stream_state`
- `last_heartbeat_ms`
- `last_telemetry_ms`
- `last_sequence`
- `last_error`

更新来源：

- `Heartbeat`
- `ImuTelemetry`
- `PowerOffNotice`
- `Error`
- `Ack`
- heartbeat timeout
- telemetry stale timeout

主控板不应每次需要姿态板状态时都通过通信 API 查询。ESP-NOW 是轻量数据报通信，不适合作为同步 RPC 查询模型。主控板应基于本地快照做实时决策，通信查询只作为调试、恢复或低频同步手段。

### 8.2 姿态板维护主控板会话

姿态板也需要维护主控板的远端会话，但不需要维护完整业务状态快照。

建议命名：

- `RemoteControllerBoardSession`

建议字段：

- `device_id`
- `mac`
- `protocol_version`
- `session_id`
- `last_heartbeat_ms`
- `last_command_sequence`
- `stream_requested`
- `stream_lease_until_ms`
- `power_state`
- `last_error`

用途：

- 判断当前主控板是否是已绑定合法对端。
- 判断主控板心跳是否新鲜。
- 判断数据流请求是否仍然有效。
- 防止旧命令、重放命令、错误主机命令导致姿态板持续发数据。
- 在主控板关机或超时时停止数据流。

姿态板发送 telemetry 的必要条件：

- 已绑定合法 `ControllerBoard`。
- 当前 session 匹配。
- 主控板 heartbeat 未超时。
- 收到合法 `ImuStreamStartRequest`。
- stream lease 未过期。
- 本机电量、IMU、状态机均允许发送。

## 9. ESP-NOW 与 TCP/Wi-Fi 选择

ESP-NOW 更像 UDP/数据报模型：

- 无连接或弱连接。
- 按帧发送。
- 不提供 TCP 那种字节流可靠性。
- 需要应用层自己处理 ACK、重试、序号、超时、去重。

本系统推荐 ESP-NOW 作为主链路，不推荐 TCP/Wi-Fi 作为姿态板与主控板之间的实时主链路。

### 9.1 TCP/Wi-Fi 不适合作主链路的原因

1. Wi-Fi 连接成本更高。

   TCP 必须建立在 Wi-Fi 网络之上。两块 ESP32 之间要么一个开 AP、另一个做 STA，要么都接入外部路由器。这会引入 SSID、密码、IP、DHCP、网络重连、AP 启停等问题。对于双板近距离点对点通信，这些都属于额外系统复杂度。

2. TCP 的可靠有序语义不适合高频姿态数据。

   IMU/姿态数据是实时流。旧数据一旦过期，通常应该丢弃，而不是排队补发。TCP 会保证有序字节流，如果某段丢包，后面的新数据可能被阻塞，造成延迟堆积。对姿态控制来说，低延迟和数据新鲜度通常比补齐旧数据更重要。

3. TCP 连接存活不等于业务健康。

   TCP socket 还在，不代表对端状态机健康、IMU 正常、电量正常、姿态数据新鲜。即使用 TCP，仍然需要 heartbeat、业务状态、数据新鲜度、超时处理。因此 TCP 不能替代应用层连接管理。

4. 控制消息和 telemetry 的可靠性需求不同。

   关机、配对、配置、启动数据流这类控制消息需要 ACK 和重试。IMU telemetry 不应该重传旧数据。ESP-NOW 允许我们按消息类型定制可靠性策略；TCP 则把所有字节都塞进同一种可靠有序模型。

5. 功耗和唤醒路径不理想。

   维持 Wi-Fi/TCP 连接通常比短帧 ESP-NOW 更重。姿态板是低功耗敏感设备，主链路不应依赖完整 Wi-Fi 网络栈的长期连接。

6. 配网和现场维护复杂。

   TCP/Wi-Fi 需要处理网络名、密码、连接失败、IP 地址变化、路由器不可用等问题。双板产品如果只是近距离点对点，ESP-NOW 更贴近产品形态。

结论：

- ESP-NOW 用于主链路：心跳、控制、姿态 telemetry。
- 应用层协议负责序号、ACK、重试、超时、去重。
- TCP/Wi-Fi 可以作为可选维护、调试、日志或 OTA 通道，但不作为实时姿态主链路。

## 10. ESP-NOW 配对设计

推荐配对流程：

1. 用户分别长按两块板的按键进入配对窗口。
2. 两块板在配对窗口内广播 `PairingHello`。
3. 收到合法角色的 `PairingHello` 后，交换设备信息。
4. 双方校验角色、协议版本、产品 ID。
5. 双方保存 peer 信息：MAC、device_id、role、protocol_version。
6. 进入 `Linking`。
7. 双方发送 `Hello`。
8. 心跳稳定后进入 `ConnectedIdle`。

配对窗口时间、长按时间、重试间隔都必须来自配置。

## 11. 协议消息设计

消息名称不需要全部写死方向。方向应由协议 envelope 明确表达：

- `protocol_version`
- `sequence`
- `session_id`
- `from_role`
- `to_role`
- `message_type`
- `payload`

角色：

- `PoseBoard`
- `ControllerBoard`

推荐消息：

| 消息 | 方向 | 可靠性 | 说明 |
| --- | --- | --- | --- |
| `PairingHello` | both -> broadcast/peer | no ack | 配对发现 |
| `PairingAccept` | both -> peer | ack | 配对确认 |
| `Hello` | both -> peer | ack | 正常启动握手 |
| `Heartbeat` | both -> peer | no ack | 心跳和状态摘要 |
| `ImuStreamStartRequest` | `ControllerBoard` -> `PoseBoard` | ack | 请求姿态板启动数据流 |
| `ImuStreamStopRequest` | `ControllerBoard` -> `PoseBoard` | ack | 请求姿态板停止数据流 |
| `ImuTelemetry` | `PoseBoard` -> `ControllerBoard` | no ack | 姿态/IMU 数据 |
| `PowerOffRequest` | both -> peer | ack | 请求对端关机 |
| `PowerOffNotice` | both -> peer | best effort | 通知自己即将关机 |
| `ConfigUpdateRequest` | `ControllerBoard` -> `PoseBoard` | ack | 下发姿态板完整配置 DTO |
| `ConfigUpdateResult` | `PoseBoard` -> `ControllerBoard` | ack/no ack | 返回配置应用结果 |
| `Ack` | both -> original sender | no ack | 确认可靠消息 |
| `Error` | both -> peer | no ack | 协议或业务错误 |

命名原则：

- 带 `Request` 的消息表示对端必须由状态机判断是否接受。
- 不因为收到 `ImuStreamStartRequest` 就直接开始发送数据。
- `PoseBoardMachine` 仍然是是否进入 `Streaming` 的唯一决策者。
- telemetry 不做重传，接收端按 `sequence`、时间戳和新鲜度处理。

## 12. 手机 BLE 与维护/救援

### 12.1 手机连接策略

手机 App 正常使用时只连接 `ControllerBoard`。

推荐链路：

```text
Phone App -> BLE -> ControllerBoard -> ESP-NOW -> PoseBoard
```

这样系统只有一个外部控制入口：

- 用户控制入口清晰。
- 配置一致性更容易保证。
- 主控板始终知道姿态板配置、状态和数据流请求。
- 姿态板可以保持更简单、更低功耗的职责。

### 12.2 USB 维护/救援

两块板都保留 USB 烧录通道，因此维护和救援优先走 USB。

USB 适合：

- 固件烧录。
- 工厂产测。
- 恢复损坏配置。
- 读取底层日志。
- 单板诊断。
- IMU 独立测试。
- 控制输出独立测试。
- 恢复出厂设置。

不建议为了救援维护而让手机同时直连姿态板。因为这会把正常产品控制路径变复杂，并且需要额外处理两套 BLE 服务、权限、配置一致性和异常状态。

可以保留一个极简本地救援模式：

- 通过 USB 触发。
- 或通过特殊按键组合触发。
- 只提供恢复出厂配置、清除配对、读取版本、进入烧录等最小能力。

## 13. Crate 重构方向

理想目标是不考虑向后兼容性，按职责拆分：

### 13.1 `smartimu-core`

包含纯业务模型：

- role
- device id
- power state
- link state
- app state
- board event
- board action
- error type
- config type

要求：

- no_std 友好。
- 不依赖 ESP-IDF。
- 可在 PC 单元测试中直接运行。

### 13.2 `smartimu-protocol`

包含 ESP-NOW 协议：

- message envelope
- payload enum
- sequence
- session id
- ACK/retry support type
- postcard encode/decode

要求：

- no_std + alloc 或 no_std + heapless 优先。
- 不包含 BLE 概念。
- 不包含 TCP socket 概念。

### 13.3 `smartimu-state`

包含：

- `PoseBoardMachine`
- `ControllerBoardMachine`
- 状态机事件映射。
- action 输出。

推荐使用 `statig`。

使用原则：

- 只用于顶层状态机。
- 状态机 handler 不执行外部副作用。
- 状态改变只能通过事件完成。
- 不用状态机库表达所有底层 driver 状态。

### 13.4 `smartimu-link`

定义通信抽象：

- `start_pairing`
- `stop_pairing`
- `bind_peer`
- `send_frame`
- `poll_frame`
- `peer_info`

这里表达的是 peer/datagram，不再表达 BLE central/peripheral。

### 13.5 `smartimu-link-espnow`

ESP-NOW 具体实现：

- ESP-NOW 初始化。
- peer 管理。
- broadcast/unicast。
- send callback。
- receive callback。
- channel 配置。

### 13.6 `smartimu-pose-board`

姿态板固件主逻辑：

- BSP 初始化。
- 电源键。
- 电池 ADC。
- IMU。
- ESP-NOW。
- `PoseBoardActor`。
- `PoseBoardMachine`。

### 13.7 `smartimu-controller-board`

主控板固件主逻辑：

- BSP 初始化。
- 电源键。
- 电池 ADC。
- ESP-NOW。
- BLE phone gateway。
- `ControllerBoardActor`。
- `ControllerBoardMachine`。
- `RemotePoseBoardSnapshot`。

## 14. LED 状态建议

LED 不应成为业务逻辑的一部分，而应订阅状态机输出的状态摘要。

建议模式：

| 状态 | IO22 状态灯 | IO21 红灯 |
| --- | --- | --- |
| `Booting` | 1 秒亮 / 1 秒灭 | 灭 |
| `Pairing` | 快速连续闪 | 灭 |
| `Linking` / `RequestingStream` | 双闪 + 长停顿 | 灭 |
| `ConnectedIdle` | 每 2 秒单短闪 | 灭 |
| `Streaming` / `ReceivingStream` | 常亮，每 1 秒短暂灭一下 | 灭 |
| `LowBattery` | 灭 | 慢闪 |
| `CriticalBattery` | 灭 | 快闪 |
| `ShuttingDown` | 快速连续闪后熄灭 | 同 IO22 |
| `Fault` | 灭 | 错误码闪烁 |

具体颜色、频率、错误码都来自配置或 LED policy，不写死在业务状态机中。

## 15. 测试计划

### 15.1 单元测试

重点测试：

- 长按事件转状态。
- 低电量事件转关机。
- 关机前生成 `SendPowerOffNotice` action。
- `HeartbeatTimeout` 后退出 `ReceivingStream` 或 `Streaming`。
- `ImuStreamStartRequest` 只有在合法状态下才进入 `Streaming`。
- `ImuStreamStopRequest` 能停止数据流。
- `ActionFailed` 能进入可控错误或重试路径。
- 配置校验失败会回退默认配置。

### 15.2 集成测试

使用 host-pc-sim 或纯 Rust 模拟：

- 两个状态机互相发消息。
- 模拟 ESP-NOW 丢包。
- 模拟 ACK 丢失。
- 模拟 heartbeat 超时。
- 模拟姿态板低电量自动关机。
- 模拟主控板请求姿态板关机。
- 模拟手机下发主控板配置。
- 模拟手机通过主控板下发姿态板配置。
- 验证 `RemotePoseBoardSnapshot` 更新。
- 验证 `RemoteControllerBoardSession` lease 过期停止 telemetry。

### 15.3 HIL 测试

真实硬件测试：

- 按键开机。
- 按键关机。
- 配对。
- 断电重启后 peer 信息恢复。
- 心跳断开恢复。
- 姿态板上电后不主动发送 IMU，直到主控板请求。
- 主控板关机前姿态板收到通知。
- 姿态板低电量关机前主控板收到通知。
- USB 恢复出厂设置。
- USB 清除配对。
- USB 重新烧录后重新配对。

## 16. 默认假设

- 两块板都有独立电源键。
- 两块板都有 ADC 电池电压采集。
- 两块板都有状态 LED。
- 两块板都有 USB 烧录/维护通道。
- 姿态板有 IMU。
- 主控板可以作为手机 BLE 入口。
- ESP-NOW 是主链路。
- TCP/Wi-Fi 不作为实时主链路。
- BLE 不再作为两板之间的主通信方式。
- motion wake 不再作为主开机方式。
- 所有可变参数来自配置。
- 业务语义使用 `PowerOff`，底层可由电源锁断电或深睡实现。

## 17. 下一步落地顺序
建议顺序：

1. 先冻结 role、状态、事件、action、协议消息命名。
2. 建立 `smartimu-core` 和 `smartimu-protocol`。
3. 写纯 Rust 状态机单元测试。
4. 写 host-pc-sim 双板模拟。
5. 实现 ESP-NOW link 抽象。
6. 改姿态板为 `PoseBoardActor`。
7. 改主控板为 `ControllerBoardActor`。
8. 加 BLE phone gateway。
9. 加 USB 维护命令。
10. 做 HIL 测试。
最关键的不是先写驱动，而是先把两个设备的状态机、事件、动作、协议方向定清楚。驱动和通信实现可以替换，但状态机边界一旦混乱，后续低功耗、异常恢复、配置更新都会变得难以控制。
