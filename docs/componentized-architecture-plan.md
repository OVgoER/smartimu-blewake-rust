# SmartIMU 组件化架构重构方案

## 摘要
当前项目采用的是偏通用后端风格的 `domain/usecase/ports/infra` 分层架构。
这种架构对嵌入式智能 IoT 固件并不理想，因为它会弱化以下关键事实：

- 设备生命周期和状态机是系统主轴
- 唤醒链路、广播链路、回睡链路是核心业务
- 板级约束和功耗策略是设计边界
- 配置来源、配置装配和配置持久化需要严格分层

本方案将项目重构为“按设备能力拆分”的组件化架构，目标如下：

- 让架构更贴合嵌入式智能设备业务
- 让模块边界更清晰，便于维护和替换
- 抽出真正稳定、可复用的组件
- 取消统一大配置对象对各模块的强耦合
- 使用“默认配置文件 + 持久化完整快照”的方式实现配置管理
- 将系统明确拆成“云台节点 / 主机控制器 / PC 模拟主机”三个角色

---

## 设计原则

### 1. 按能力拆分，而不是按层拆分
新架构优先按以下业务能力组织：

- 设备生命周期与状态机
- 运动检测
- BLE 广播与连接
- 配置装配与持久化
- 对外协议
- 传感器驱动
- 板级支持包

不再以 `domain/usecase/ports/infra` 这类偏抽象层次的方式组织核心逻辑。

### 2. 上游模块不依赖统一大配置
`motion`、`ble`、`power`、`led` 等模块不再直接依赖一个统一的 `SystemConfig`。
它们只接收自己所需的小配置结构，例如：

- `MotionConfig`
- `BleConfig`
- `LedConfig`
- `SleepPolicy`

完整配置只存在于顶层装配边界，由设备编排层统一拆分并下发。

### 3. 配置所有权必须收口
配置的真源由顶层设备编排层持有，而不是由各模块共享并自由修改。

推荐配置流：

1. 下游模块提出配置更新请求
2. 顶层配置拥有者负责校验
3. 顶层配置拥有者负责持久化
4. 顶层配置拥有者生成最新完整快照
5. 顶层重新拆分并分发小配置到各模块

### 4. 复用能力组件，不复用整条业务流程
应重点做成通用组件的内容：

- 核心共享类型
- 配置模型和快照
- 主机协议
- BLE 栈适配
- 传感器驱动
- 运行时基础设施

不应强行做成通用库的内容：

- “唤醒 -> 广播 -> 失败回睡眠”这一产品流程
- 板级 BSP
- 具体 LED 体验策略
- 某一代产品的业务时序

---

### 5. 先按系统角色拆分：节点、主机、模拟主机
最终系统不是单一设备，而是一个双端协同系统：

- 云台节点：安装在摄像机所在的云台侧，体积和电池都非常受限，负责本地 IMU 采样、云台姿态估计、自动运动唤醒和对外上报
- 主机控制器：安装在机身主板侧，空间和供电更宽松，负责本地 IMU 采样、接收云台姿态、计算机身与云台的相对姿态，并控制探照灯舵机
- PC 模拟主机：开发阶段复用主机控制逻辑，用于调试通信、协议、控制算法和日志可视化

这意味着架构不能只围绕“单个 SmartIMU 节点”设计，必须明确区分：

- 云台节点侧业务编排
- 机身主机侧控制编排
- 双端共享协议与姿态数学
- 可替换的传输层与执行层

### 6. 节点与主机的电源策略必须非对称设计
云台节点和主机控制器不能套用同一套上电/唤醒策略。

- 云台节点安装位置狭小，电池容量小，不适合依赖独立按键开机
- 云台节点应以 IMU 检测到用户拿起无人机时的运动加速度作为主要唤醒入口
- 主机控制器位于机身主板侧，空间与供电更宽松，可优先支持按键开机，也可选配运动唤醒
- 因此节点侧必须围绕低功耗、自动唤醒设计；主机侧则允许更灵活的上电与唤醒方案

### 7. 节点与主机电源/唤醒策略对照
节点和主机在电源与唤醒策略上必须明确区分，避免设计时错误复用同一套流程。

| 维度 | 云台节点 | 主机控制器 |
| --- | --- | --- |
| 安装位置 | 摄像机所在云台 | 机身主板 |
| 体积/电池 | 极小、强受限 | 相对宽松 |
| 默认上电方式 | 自动运动唤醒优先 | 按键开机优先，可选自动唤醒 |
| 主要唤醒源 | IMU 运动加速度中断 | 按键、外部供电、可选运动唤醒 |
| 待机策略 | 深睡优先 | 待机、浅睡或常开都可接受 |
| 设计重点 | 极低功耗、免按键、快速恢复 | 稳定控制、交互灵活、执行可靠 |

由此得到的实现约束：

- 节点侧必须支持“用户拿起无人机 -> IMU 检测运动 -> 自动唤醒 -> 进入链路上报”
- 主机侧不能假设自己也必须采用同样的无按钮模型
- 节点链路应允许“节点晚于主机上线”，主机应能容忍节点后接入
- 主机侧的控制循环不能依赖节点始终在线，要定义节点离线时的舵机保持/回中/冻结策略

## 关键角色边界

### 设备编排层是什么
设备编排层就是系统总控层，是系统启动后真正负责“整机行为决策”的部分。

它负责：

- 持有当前整机状态
- 持有当前完整配置快照
- 接收 `motion`、`ble`、`power` 等模块上报的事件
- 根据状态机决定整机行为
- 将完整配置拆成小配置并下发到各模块
- 处理配置更新请求并负责持久化

它不负责：

- GPIO/I2C/RTC 等硬件细节
- 具体 BLE 栈实现细节
- 传感器寄存器访问细节
- 板级 pin map 选择

在当前项目里，最接近这个角色的是 `SmartImuApp`，但在双端系统中，节点侧会将它明确收敛到 `smartimu-node`。

### 主机控制层是什么
主机控制层是主机侧的业务运行核心，它与节点侧的设备编排层平级，但职责不同。

它负责：

- 读取主机本地 IMU 并估计机身姿态
- 接收远端节点上传的云台姿态或姿态相关遥测
- 计算“机身姿态 vs 云台姿态”的相对姿态差
- 生成舵机控制目标并下发给执行层
- 处理主机自身配置、链路状态和控制模式切换

它不负责：

- 具体 BLE central/peripheral 栈细节
- 具体 PWM/GPIO 舵机输出细节
- 板级 pin map 和外设选型

新架构中，这一层应明确落在 `smartimu-host`。

### 设备编排层和 `apps` 的区别
`apps/node-esp32`、`apps/host-esp32` 和 `apps/host-pc-sim` 是最终应用入口，负责“把系统拼起来”；节点侧编排层和主机侧控制层负责“系统启动后如何运行”。

`apps` 负责：

- 选择默认配置文件
- 初始化板级资源
- 组装 BSP 与各组件实现
- 启动 executor / main loop

节点侧编排层负责：

- 唤醒 / 广播 / 连接 / 回睡的业务决策
- 节点配置所有权与配置下发
- 协调 `motion`、`pose`、`link`、`power`、`led`

主机侧控制层负责：

- 本地姿态估计
- 远端姿态接收
- 相对姿态计算
- 舵机控制输出
- 主机自身配置与控制状态管理

简化理解：

- `app` 是装配入口
- `node orchestration` 是云台节点启动后真正管事的总控层
- `host controller` 是机身主机或 PC 模拟主机启动后真正管事的控制层

### 编排层和板级层的关系
节点侧编排层和主机侧控制层都不应直接依赖板级细节，只应依赖板级提供出来的能力接口。

节点侧编排层和主机侧控制层可以依赖：

- `MotionSource`
- `PowerControl`
- `NodeLink`
- `SnapshotStore`
- `ServoOutput`

节点侧编排层和主机侧控制层不应依赖：

- `GPIO2`
- `Rtc<'static>`
- `I2c0`
- pin map
- RTC 唤醒模式细节

一句话：

- 节点侧编排层和主机侧控制层依赖“能力接口”
- 板级层实现“能力接口”
- 节点侧编排层和主机侧控制层都不碰板级实现细节

---

## 系统角色与数据流

### 云台节点
云台节点安装在摄像机所在的云台侧，体积和电池容量都非常受限，负责：

- 本地 IMU 采样
- 节点姿态估计或姿态相关遥测生成
- 基于 IMU 运动加速度的自动唤醒与低功耗休眠控制
- 通过链路向主机上报数据
- 接收主机下发的节点配置更新

### 主机控制器
主机控制器安装在机身主板侧，空间、供电和交互条件更宽松，负责：

- 本地主机 IMU 采样
- 主机姿态估计
- 接收远端节点遥测
- 计算相对姿态差
- 将姿态差映射为舵机角度或控制指令
- 根据产品形态选择按键开机、自动唤醒或二者并存的策略

### PC 模拟主机
PC 模拟主机是开发阶段的主机实现，用于：

- 模拟主机控制逻辑
- 验证协议和链路行为
- 回放或生成姿态数据
- 观察控制输出和调试日志

### 系统数据流
推荐数据流如下：

1. 云台节点读取本地 IMU，生成节点姿态或遥测数据
2. 主机控制器读取本地主机 IMU，生成机身姿态
3. 主机通过共享链路接收节点姿态数据
4. 主机使用共享姿态数学组件计算相对姿态差
5. 主机将结果转换为舵机命令，驱动机身上的探照灯朝向云台摄像机的朝向

## 状态机设计

### 设计原则
节点和主机不应共用同一个状态机。它们面对的问题完全不同：

- 节点优先解决“自动唤醒、低功耗、快速建链、姿态上报、再次休眠”
- 主机优先解决“本地姿态可用、远端节点是否在线、是否允许舵机继续控制”

推荐实现方式：

- 状态机框架首选 `statig`
- `smartimu-node` 持有一个主状态机 `NodeStateMachine`
- `smartimu-host` 持有两个协作状态机：`HostSessionStateMachine` 和 `HostControlStateMachine`
- 状态机本身只做纯逻辑，不直接访问 HAL、不直接 `await`、不直接读写 flash
- 状态机输入统一是事件，输出统一是动作；由编排层执行动作

选择 `statig` 的原因：

- 适合事件驱动状态机
- 支持 `no_std`
- 支持层级状态与清晰的状态分派
- 能承载后续 `node` 和 `host` 的复杂分支，而不需要手写大量样板代码

推荐接口形态：

```rust
struct FsmContext<Action, const N: usize> {
    now_ms: u64,
    actions: heapless::Vec<Action, N>,
}

fn step(&mut self, event: Event, now_ms: u64) -> heapless::Vec<Action, N> {
    let mut context = FsmContext {
        now_ms,
        actions: heapless::Vec::new(),
    };

    self.state_machine.handle_with_context(&event, &mut context);
    context.actions
}
```

其中：

- `Event` 由 IMU、链路、计时器、配置服务、低电量检测等来源产生
- `FsmContext` 只携带状态机纯逻辑需要的轻量输入和 `Action` 收集器
- `Action` 由编排层解释执行，例如建链、发消息、持久化、进入深睡、设置舵机目标

与 `statig` 的对应关系：

- `State` 对应 `statig` 的状态枚举
- `Event` 对应状态机输入事件
- `handle_with_context()` 用于把事件送入状态机
- `Action` 仍由项目自行定义，不直接把副作用塞进状态处理函数
- 状态处理函数只负责转移和向 `context.actions` 追加动作，编排层执行动作

### 动作执行时机
建议明确采用“先完成状态转换，再执行副作用动作”的规则。

推荐语义：

- guard、条件判断、分支选择发生在状态机内部，属于状态转移决策的一部分
- 一旦状态机决定转移，新状态立即在状态机内部生效
- 所有外部副作用动作在状态转移完成后，由编排层按顺序执行
- 如果某个动作的成败会反过来影响状态，则不要把它当作同步阻塞动作，而应拆成“中间状态 + 完成事件”

例如：

- `Reporting -> ApplyingConfig` 时，先进入 `ApplyingConfig`
- 然后编排层执行 `PersistNodeProfile`、`ApplyNodeConfig`
- 成功后再回送 `ConfigApplied` 事件，驱动 `ApplyingConfig -> Reporting`

这个规则的好处：

- 状态机保持纯逻辑
- 副作用失败有明确回路，不会把状态机卡在“半转换”状态
- 更适合 `statig` 和嵌入式异步编排

### Node 状态机
节点状态机围绕“超小电池 + 基于运动加速度自动唤醒”设计。

建议状态：

- `DeepSleep`
  - 默认休眠态，最低功耗
- `Waking`
  - 被 IMU 运动中断唤醒后，进行最小初始化与恢复
- `LinkStandby`
  - 节点已可工作，正在等待主机接入或建立会话
- `Reporting`
  - 节点与主机会话已建立，持续上报姿态与状态
- `ApplyingConfig`
  - 正在处理节点配置 patch
- `Fault`
  - 不可恢复错误或需要停机保护的状态

建议事件：

- `MotionWakeDetected`
- `BootRestored`
- `LinkSessionOpened`
- `LinkSessionClosed`
- `TelemetryTick`
- `IdleTimeout`
- `NodeConfigPatchReceived`
- `ConfigApplied`
- `BatteryCritical`
- `FatalError`

建议动作：

- `RestoreImuFast`
- `StartLinkAdvertising`
- `SendNodeHello`
- `StartTelemetryLoop`
- `StopTelemetryLoop`
- `PersistNodeProfile`
- `ApplyNodeConfig`
- `EnterDeepSleep`
- `RaiseFault`

### Node 状态与动作说明
为避免评审时对状态名和动作名产生歧义，先明确以下语义：

- `Reporting`
  - 表示节点已经与主机建立可用会话，正在持续上报姿态、状态或电量等遥测
  - 它不是“只发送一包数据”，而是一个持续会话阶段
- `RestoreImuFast`
  - 表示节点从深睡被运动中断唤醒后，对 IMU 做快速恢复，而不是完整冷启动初始化
  - 目标是尽快恢复到“可读、可采样、可继续上报”的工作状态
- `StartLinkAdvertising`
  - 表示启动节点对主机可见的链路接入流程
  - 如果底层是 BLE，通常对应开始广播和等待主机建立会话
- `SendNodeHello`
  - 表示节点向主机发送首次上线握手消息
  - 典型内容包括节点 ID、协议版本、固件版本和能力位
- `StartTelemetryLoop`
  - 表示开始周期性上报节点遥测，而不是一次性发送数据
- `StopTelemetryLoop`
  - 表示停止周期上报，通常发生在链路断开、回睡或切换到配置更新阶段
- `PersistNodeProfile`
  - 表示将新的节点完整配置快照落盘到持久化存储
  - 它只负责保存，不代表运行中已经完成配置切换
- `ApplyNodeConfig`
  - 表示把新的节点配置真正下发到各模块，使其在运行时生效
- `EnterDeepSleep`
  - 表示节点执行进入深睡前的最终收尾动作并真正进入低功耗休眠
- `RaiseFault`
  - 表示节点进入故障处理路径，而不只是记录日志

关键转移：

- `DeepSleep -> Waking`
  - 事件：`MotionWakeDetected`
  - 动作：`RestoreImuFast`
- `Waking -> LinkStandby`
  - 事件：`BootRestored`
  - 动作：`StartLinkAdvertising`、`SendNodeHello`
- `LinkStandby -> Reporting`
  - 事件：`LinkSessionOpened`
  - 动作：`StartTelemetryLoop`
- `Reporting -> LinkStandby`
  - 事件：`LinkSessionClosed`
  - 动作：`StopTelemetryLoop`
- `LinkStandby -> DeepSleep`
  - 事件：`IdleTimeout`
  - 动作：`EnterDeepSleep`
- `Reporting -> ApplyingConfig`
  - 事件：`NodeConfigPatchReceived`
  - 动作：`PersistNodeProfile`、`ApplyNodeConfig`
- `ApplyingConfig -> Reporting`
  - 事件：`ConfigApplied`
- `* -> DeepSleep`
  - 事件：`BatteryCritical`
  - 动作：`EnterDeepSleep`
- `* -> Fault`
  - 事件：`FatalError`
  - 动作：`RaiseFault`

节点状态机实现约束：

- 节点唤醒只能依赖 IMU 运动事件，不依赖按钮为主路径
- 链路建立失败必须能超时回睡，不能无限耗电等待
- 配置更新期间如果链路中断，不应破坏已持久化快照的一致性
- 节点离开 `Reporting` 后应尽快回到低功耗路径

### Host 状态机
主机建议拆成两个协作状态机，而不是一个巨大枚举。

#### 1. `HostSessionStateMachine`
负责“主机本地是否 ready、节点是否在线、远端数据是否新鲜”。

建议状态：

- `Booting`
- `WaitingNode`
- `NodeOnline`
- `NodeStale`
- `Fault`

建议事件：

- `HostBootCompleted`
- `LocalImuReady`
- `NodeHelloReceived`
- `NodeTelemetryReceived`
- `NodeTelemetryTimeout`
- `NodeDisconnected`
- `FatalError`

建议动作：

- `StartLocalPose`
- `StartNodeDiscovery`
- `MarkNodeOnline`
- `MarkNodeStale`
- `RaiseFault`

#### Host 状态与动作说明
为避免评审时对主机侧会话状态与控制状态产生歧义，先明确以下语义：

- `NodeHelloReceived`
  - 表示主机收到了节点首次上线握手消息
  - 它说明“有节点上线了”，但不等于“节点遥测已经连续稳定可用”
- `NodeOnline`
  - 表示主机已经确认有节点在线，且最近收到过有效节点消息
- `NodeStale`
  - 表示主机曾经见过节点，但节点遥测在超时时间内没有更新，当前数据可能过期
  - 它不同于彻底断链，属于“会话存在但数据不新鲜”的中间退化态
- `HostBootCompleted`
  - 表示主机自身启动流程完成，主机可以进入等待节点或控制待命阶段
- `StartLocalPose`
  - 表示启动主机本地姿态估计链路，而不是立即开始控制舵机
- `StartNodeDiscovery`
  - 表示启动主机对远端节点的发现、扫描或会话建立流程
- `MarkNodeOnline`
  - 表示会话状态机把节点状态更新为“在线且数据可用”
- `MarkNodeStale`
  - 表示会话状态机把节点状态更新为“暂时失新鲜度，需要控制侧决定是否保持输出或退化”

关键转移：

- `Booting -> WaitingNode`
  - 事件：`HostBootCompleted`
  - 动作：`StartLocalPose`、`StartNodeDiscovery`
- `WaitingNode -> NodeOnline`
  - 事件：`NodeHelloReceived`
  - 动作：`MarkNodeOnline`
- `NodeOnline -> NodeStale`
  - 事件：`NodeTelemetryTimeout`
  - 动作：`MarkNodeStale`
- `NodeStale -> NodeOnline`
  - 事件：`NodeTelemetryReceived`
  - 动作：`MarkNodeOnline`
- `NodeOnline|NodeStale -> WaitingNode`
  - 事件：`NodeDisconnected`
- `* -> Fault`
  - 事件：`FatalError`

#### 2. `HostControlStateMachine`
负责“探照灯控制是否允许输出，以及失联时如何退化”。

建议状态：

- `Idle`
- `Tracking`
- `HoldLastTarget`
- `Failsafe`

建议事件：

- `ControlEnabled`
- `FreshPoseAvailable`
- `NodeLost`
- `PoseInvalid`
- `OperatorStop`
- `EmergencyStop`
- `RecoveryRequested`

建议动作：

- `ComputeRelativePose`
- `PublishServoTarget`
- `HoldServoTarget`
- `CenterServo`
- `DisableServoOutput`

#### HostControl 状态与动作说明
主机控制状态机负责决定探照灯是否继续运动，以及节点失联时如何退化。

- `Tracking`
  - 表示主机正在使用“本地姿态 + 远端节点姿态”持续计算新的舵机目标
- `HoldLastTarget`
  - 表示节点暂时失联或数据变旧时，先保持最近一次有效舵机目标，而不是立刻回中
- `Failsafe`
  - 表示进入保护态，通常由于姿态异常、紧急停止或控制条件不可信
- `FreshPoseAvailable`
  - 表示主机当前同时拥有有效本地姿态和新鲜的节点姿态，可以继续正常控制
- `NodeLost`
  - 表示主机确认远端节点已离线或数据不再满足控制条件
- `ComputeRelativePose`
  - 表示根据机身姿态和云台姿态计算相对姿态差，生成控制前目标
- `PublishServoTarget`
  - 表示把新的控制目标发布给舵机执行层
- `HoldServoTarget`
  - 表示保持最近一次有效目标，不再继续更新新目标
- `CenterServo`
  - 表示驱动舵机回到安全中心位或预设角度
- `DisableServoOutput`
  - 表示关闭舵机输出或进入执行层保护模式

关键转移：

- `Idle -> Tracking`
  - 事件：`FreshPoseAvailable`
  - 前提：主机本地姿态有效且节点数据新鲜
  - 动作：`ComputeRelativePose`、`PublishServoTarget`
- `Tracking -> HoldLastTarget`
  - 事件：`NodeLost`
  - 动作：`HoldServoTarget`
- `HoldLastTarget -> Tracking`
  - 事件：`FreshPoseAvailable`
  - 动作：`ComputeRelativePose`、`PublishServoTarget`
- `Tracking|HoldLastTarget -> Failsafe`
  - 事件：`PoseInvalid` 或 `EmergencyStop`
  - 动作：`CenterServo` 或 `DisableServoOutput`
- `Failsafe -> Idle`
  - 事件：`RecoveryRequested`

主机状态机协作规则：

- `HostSessionStateMachine` 负责判定节点在线性和数据新鲜度
- `HostControlStateMachine` 不直接感知底层链路，只消费会话状态机转换出的高层事件，例如 `FreshPoseAvailable`、`NodeLost`
- 节点离线时主机必须有清晰策略：保持最后目标、回中、冻结输出，最终由 `HostControlProfile` 决定
- `apps/host-pc-sim` 必须复用同一套主机状态机，不允许复制一套 PC 专用控制流程

### 状态机动作归属
为了避免状态机和编排层互相污染，动作归属应固定：

- `smartimu-node`
  - 解释执行节点动作，如建链、上报、落盘、休眠
- `smartimu-host`
  - 解释执行主机会话动作和控制动作
- `smartimu-link`
  - 只产生链路事件，不直接改变业务状态
- `smartimu-pose`
  - 只提供姿态差计算，不直接改变状态
- `smartimu-servo`
  - 只执行舵机输出，不决定何时输出

### 评审重点
状态机设计评审时，优先检查以下问题：

- 节点是否能在任何失败路径上回到低功耗状态
- 主机是否明确区分“节点在线性”和“控制是否允许输出”
- 节点配置更新和主机配置更新是否都通过事件驱动生效
- 节点离线、姿态异常、低电量时是否都有确定的退化路径

## 目标架构

### `smartimu-core`
职责：

- 提供跨组件共享的稳定基础类型
- 不承载大配置对象
- 不承载板级实现
- 不承载运行时平台封装杂项

建议放入的内容：

- `SystemState`
- `DeviceEvent`
- `DeviceError`
- `WakeReason`
- `ConnectionState`
- 与设备行为有关的稳定值对象

明确不放入：

- `SystemConfig`
- GPIO / I2C / RTC / Flash 细节
- 存储层 `checksum` / `magic` / `slot`
- 业务编排逻辑

---

### `smartimu-profile`
职责：

- 承载设备级完整运行配置快照
- 提供配置校验和版本迁移
- 提供从完整配置拆成多个子配置的能力
- 仅供顶层装配层和设备编排层使用

建议内容：

- `ProfileSnapshot`
- `MotionProfile`
- `BleProfile`
- `LedProfile`
- `PowerProfile`
- `ProfileVersion`
- `validate()`
- `to_motion_config()`
- `to_ble_config()`
- `to_led_config()`

设计要求：

- 只保存业务“源参数”
- 不保存派生值
- 不保存存储层元数据
- 不绑定具体硬件平台

---

### `smartimu-motion`
职责：

- 管理运动检测能力
- 持有并应用 `MotionConfig`
- 将底层 IMU 原始能力变为运动事件

建议接口：

- `MotionConfig`
- `MotionEvent`
- `MotionSource`
- `MotionService`
- `apply_config(MotionConfig)`
- `poll()`
- `clear_interrupt()`

边界要求：

- 不依赖统一大配置
- 不关心 BLE
- 不关心存储
- 不直接理解完整配置快照

---

### `smartimu-pose`
职责：

- 作为节点、主机、PC 模拟主机三方复用的项目姿态语义层
- 基于外部姿态数学库提供 SmartIMU 项目专用的坐标系、安装补偿和相对姿态差定义
- 为主机控制器提供“机身姿态 vs 云台姿态”的项目级数学语义基础

建议内容：

- `OrientationSample`
- `AttitudeEstimate`
- `RelativePose`
- `PoseDelta`
- 节点坐标系、主机坐标系、探照灯坐标系约定
- 安装方向补偿和相对姿态差计算函数

边界要求：

- 与具体 IMU 驱动无关
- 与具体链路无关
- 与具体舵机控制实现无关
- 不重复实现底层四元数/欧拉角数学，底层数学优先复用外部 crate
- 尽量不依赖 `smartimu-core`，保持可被 `node/host/pc-sim` 轻量复用

实现建议：

- 纯四元数、旋转和姿态变换数学优先复用外部库，例如 `quaternion-core`
- `smartimu-pose` 只保留 SmartIMU 项目专有部分：坐标系约定、安装补偿、相对姿态差定义、控制前目标变换

---

### `smartimu-link`
职责：

- 定义节点和主机之间的通用通信抽象
- 承载遥测上报、命令下发、配置更新和链路状态
- 允许 BLE、模拟链路、PC 调试链路复用同一套上层逻辑

建议接口：

- `NodeTelemetry`
- `NodeCommand`
- `NodeLink`
- `LinkEvent`
- `LinkState`

边界要求：

- 不直接绑定 BLE 细节
- 不持有业务状态机
- 不直接操作运动模块或舵机模块

---

### `smartimu-protocol`
职责：

- 定义节点、主机、PC 模拟器之间共享的协议
- 提供链路消息、姿态数据、状态包、配置更新 DTO

建议内容：

- 消息类型定义
- 节点姿态/遥测 payload
- 主机控制状态 payload
- 配置 patch DTO
- 编解码函数

边界要求：

- 与具体链路实现无关
- 与板级实现无关
- 可被节点、主机和 PC 工具共同复用

---

### `smartimu-node`
职责：

- 云台节点侧业务编排组件
- 持有节点侧完整配置快照
- 管理基于运动加速度的自动唤醒、广播/链路、节点姿态上报、休眠和节点配置更新

建议能力：

- 冷启动装配
- 默认节点配置和持久化快照加载
- 子配置拆分和节点模块初始化
- 节点配置更新处理
- 节点侧状态切换与行为编排
- 面向超小电池节点的深睡/自动唤醒路径控制

核心原则：

- 只有节点侧编排层认识完整节点配置快照
- 只有这个层持有节点配置所有权
- 只有这个层负责协调 `motion`、`pose`、`link`、`power`、`led`

---

### `smartimu-host`
职责：

- 机身主机侧控制编排组件
- 持有主机侧完整配置快照
- 管理本地主机姿态估计、远端节点数据接收、相对姿态计算、控制输出以及主机上电/唤醒策略

建议能力：

- 主机冷启动装配
- 默认主机配置和持久化快照加载
- 本地主机 IMU 采样与姿态估计
- 远端节点遥测接收
- 相对姿态差计算
- 舵机目标计算、控制状态管理以及主机按键/唤醒模式管理

核心原则：

- 只有主机控制层认识完整主机配置快照
- 同一套主机逻辑应能复用于 ESP32 主机和 PC 模拟主机
- 只通过 `smartimu-link` 接收远端节点信息，不直接依赖 BLE 细节

---

### `smartimu-servo`
职责：

- 提供舵机控制抽象与输出约束
- 管理角度范围、平滑、限幅和控制输出表达

建议接口：

- `ServoConfig`
- `ServoCommand`
- `ServoOutput`
- `apply_servo_target()`

边界要求：

- 不负责计算相对姿态
- 不依赖具体通信链路
- 不依赖具体板级 PWM 实现

---

### `smartimu-driver-mpu6050`
职责：

- 提供纯 MPU6050 驱动
- 负责寄存器、I2C、中断、原始数据读取

边界要求：

- 不理解业务状态
- 不包含阈值策略
- 不包含运行时配置语义
- 不包含产品流程

---

### `smartimu-link-ble`
职责：

- 为 `smartimu-link` 提供 BLE 链路实现
- 同时覆盖节点侧 peripheral 角色和主机侧 central 角色

内容：

- `trouble-host` 适配
- `bt-hci` 控制器封装
- 节点侧 GATT server 驱动
- 主机侧 central/client 会话封装
- 链路消息与协议映射

边界要求：

- 不承载节点或主机业务状态机
- 不承载统一大配置
- 只实现链路能力

---

### `smartimu-bsp-node-esp32`
职责：

- 作为云台节点的 ESP32 系列板级支持包，通过 feature 选择 `esp32c3` 或 `esp32c6`
- 提供引脚、RTC、I2C、Flash、LED、电源控制等具体实现

建议内容：

- pin map
- 面向 IMU 运动唤醒的 RTC deep sleep 接线
- IMU 中断唤醒 pin 配置
- I2C 初始化
- Flash 读写
- LED GPIO 控制
- 对 `MotionSource` / `SnapshotStore` / `PowerControl` 的具体实现

边界要求：

- 不放产品流程
- 不放完整运行配置
- 不放主机协议模型

---

### `smartimu-bsp-host-esp32`
职责：

- 作为机身主机控制器的 ESP32 系列板级支持包，通过 feature 选择 `esp32c3` 或 `esp32c6`
- 提供主机本地 IMU、链路硬件、PWM 舵机输出、电源、按键输入和日志等实现

建议内容：

- 主机 IMU 初始化
- BLE central 或其它链路硬件配置
- PWM/舵机输出实现
- 主机 Flash 存储
- 主机板级 pin map 与可选开机键

边界要求：

- 不放主机控制业务逻辑
- 不放相对姿态算法
- 不放共享协议模型

---

### `apps/node-esp32`
职责：

- 云台节点固件入口
- 持有节点默认配置文件
- 选择节点 BSP 与组件实现
- 完成节点系统 wiring 和启动

建议只保留：

- `build.rs`
- `config/default.toml`
- 节点板级实例化
- 节点组件组装
- executor 启动

---

### `apps/host-esp32`
职责：

- 机身主机控制器固件入口
- 持有主机默认配置文件
- 选择主机 BSP、链路实现和控制组件
- 完成主机系统 wiring 和启动

建议只保留：

- `build.rs`
- `config/default.toml`
- 主机板级实例化
- 主机组件组装
- executor 启动

---

### `apps/host-pc-sim`
职责：

- PC 模拟主机入口
- 复用主机控制逻辑进行开发、调试和仿真
- 可接真实 BLE 链路，也可接 mock/sim 链路

建议只保留：

- 默认配置加载
- 链路适配选择
- 日志/可视化/录制回放入口
- 主机控制组件组装

---

## 配置体系设计
### 节点配置与主机配置应分离
节点和主机虽然共享协议与部分基础组件，但不应共享同一个完整配置快照。

建议拆成两类：

- `NodeProfileSnapshot`：节点侧配置，包含唤醒策略、节点姿态上报策略、链路 peripheral 行为、LED 和低功耗策略
- `HostProfileSnapshot`：主机侧配置，包含本地姿态估计参数、链路 client 行为、舵机控制参数、控制模式和保护策略

原则：

- 节点配置只由 `smartimu-node` 持有
- 主机配置只由 `smartimu-host` 持有
- 协议 patch 必须明确目标角色，不能混淆节点配置和主机配置

### 配置快照草案
建议先按下面的结构组织配置，而不是继续使用一个统一的 `SystemConfig`。

```rust
pub struct NodeProfileSnapshot {
    pub power: NodePowerProfile,
    pub motion: NodeMotionProfile,
    pub link: NodeLinkProfile,
    pub telemetry: NodeTelemetryProfile,
    pub led: NodeLedProfile,
}

pub struct HostProfileSnapshot {
    pub power: HostPowerProfile,
    pub motion: HostMotionProfile,
    pub link: HostLinkProfile,
    pub pose: HostPoseProfile,
    pub servo: ServoProfile,
    pub control: HostControlProfile,
}
```

建议字段职责如下：

- `NodePowerProfile`：深睡策略、自动唤醒阈值、唤醒确认窗口、休眠超时
- `NodeMotionProfile`：节点运动检测阈值、去抖参数、姿态采样策略
- `NodeLinkProfile`：节点侧广播/上报间隔、会话超时、重连窗口
- `NodeTelemetryProfile`：节点姿态上报频率、数据压缩级别、上报内容开关
- `HostPowerProfile`：主机按键开机策略、待机策略、可选自动唤醒开关
- `HostMotionProfile`：主机本地 IMU 采样和姿态估计参数
- `HostLinkProfile`：主机侧链路扫描、连接、会话保持和失联超时策略
- `HostPoseProfile`：相对姿态差计算、滤波、坐标系转换和补偿参数
- `ServoProfile`：舵机角度范围、限幅、回中策略、平滑参数
- `HostControlProfile`：节点离线策略、控制模式、故障保护行为

### 为什么不能继续保留统一全局 `SystemConfig`
当前 `SystemConfig` 实际上混合了三类内容：

- 业务源配置
- 派生运行值
- 存储元数据

这会带来以下问题：

- 模块边界模糊
- 热更新不清晰
- 派生值容易失真
- 存储层和业务层耦合
- 上游模块复用性差

因此，新架构中不再让上游模块直接依赖统一全局配置对象。

### 配置中应该存什么
完整配置快照应只包含“业务源参数”，例如：

- motion 阈值
- motion 验证时长
- active timeout
- reconnect window
- advertising phases
- LED 开关和时长

不应进入业务配置快照的内容：

- `*_sq_lsb` 之类派生字段
- `checksum`
- flash slot
- `magic`
- GPIO 编号
- flash offset
- I2C 口号
- RTC 唤醒脚

### 常量、配置、派生值的归属规则
需要明确区分四类不同性质的数据，避免重新落回“大一统配置对象”。

#### 1. 业务配置
描述“设备希望如何工作”，属于业务真源，应进入 `ProfileSnapshot`。

例如：

- motion 阈值
- active timeout
- reconnect window
- advertising phases
- LED 行为策略

特点：

- 允许通过默认配置文件定义
- 允许运行时更新
- 需要被持久化为完整快照
- 会被拆分并下发到各模块

#### 2. 板级常量
描述“这块板子如何接线和初始化”，不属于业务配置。

例如：

- GPIO 编号
- I2C 口号
- RTC 唤醒脚
- 默认 flash 分区偏移
- 外设实例选择

建议归属：

- `smartimu-bsp-node-esp32`
- `apps/node-esp32`

特点：

- 通常只在换板子或换产品时变化
- 不应通过运行时配置修改
- 不应进入完整业务快照

#### 3. 存储元数据
描述“配置如何被存储和恢复”，不属于业务配置。

例如：

- `magic`
- `schema_version`
- `sequence`
- `crc32`
- `flash slot`
- `payload_len`
- `flash offset`

建议归属：

- snapshot store / storage 实现
- BSP 中与 flash wiring 相关的部分

特点：

- 只影响持久化格式和恢复流程
- 不应暴露给业务模块
- 不应进入 `ProfileSnapshot`

#### 4. 运行时派生值
描述“为了运行时效率而计算出来的缓存值”，不是配置真源。

例如：

- `*_sq_lsb`
- 预计算阈值
- 广播阶段调度缓存
- 已编译的运行时策略表

建议归属：

- 各模块内部的 `AppliedConfig` 或 runtime state

特点：

- 可从业务配置推导得出
- 不需要持久化
- 应在模块初始化或 `apply_config()` 时重新计算

结论：

- 业务配置进入 `ProfileSnapshot`
- 板级常量进入 `bsp/app`
- 存储元数据进入 storage/snapshot store
- 派生值进入模块内部 runtime state
### 默认配置来源
默认配置文件放在 `apps` 层，例如：

- `apps/node-esp32/config/default.toml`

这样做的原因：

- 默认值属于产品装配知识，而不是通用业务组件
- 不同板型/不同 SKU 可以独立维护默认 profile
- 文本配置更便于团队维护和 review

### 为什么选择 TOML
默认配置文件推荐使用 `TOML`，而不是 `JSON`。

原因：

- 更适合手工维护
- 结构分节更清晰
- 适合配置型文件
- 对嵌入式产品默认参数更友好

适合的表达方式例如：

- `[motion]`
- `[ble]`
- `[led]`

相比之下，`JSON` 更适合数据交换，不适合作为长期维护的默认配置入口。

### 运行时是否解析配置文件
设备运行时不建议直接解析 TOML。

推荐方式：

1. `build.rs` 在主机侧读取 `default.toml`
2. 将其解析为默认 profile
3. 生成嵌入固件的二进制快照或 Rust 常量
4. 固件运行时直接加载该默认快照

这样可以：

- 避免设备端文本解析开销
- 让启动路径更稳定
- 保持固件侧逻辑简单

### 持久化策略：完整快照
运行时更新后的持久化内容采用“完整快照”策略。

定义：

- Flash 中始终保存一份完整的当前生效配置
- 而不是只保存“被修改的字段”

例如运行时只改了一个运动阈值，落盘时也保存：

- 全部 motion 配置
- 全部 ble 配置
- 全部 led 配置
- 全部 power 相关配置

这样做的优点：

- 启动恢复最简单
- 无需复杂 merge
- 嵌入式设备端实现更稳
- 故障恢复路径更容易验证

### 启动配置优先级
启动时配置加载优先级如下：

1. 有效 persisted snapshot
2. 内嵌默认 snapshot

如果 persisted snapshot 损坏、版本不匹配或校验失败，则自动回退默认配置。

### 存储记录设计
持久化记录不直接等于业务配置对象，而是一个存储层包装。

建议记录头：

- `magic`
- `schema_version`
- `payload_len`
- `sequence`
- `crc32`

记录体：

- `postcard` 编码后的 `ProfileSnapshot`

建议策略：

- 双 slot 或滚动写入
- 启动时选择最新有效记录
- 写入时先写新记录，再切换当前生效记录

注意：

- `crc32`、`magic`、`slot` 都属于存储层概念
- 它们不进入 profile 业务结构体

### 运行时配置更新流
下面流程描述“主机向节点下发节点配置更新”的链路；主机自身配置更新采用相同模式，但由 `smartimu-host` 本地持有和生效。

推荐节点配置更新链路如下：

1. 主机通过 `smartimu-link` 向节点发送配置 patch
2. `smartimu-protocol` 将其解码为节点 patch DTO
3. `smartimu-link` 的节点侧实现上报配置更新请求给 `smartimu-node`
4. `smartimu-node` 获取当前节点完整快照
5. 将 patch 合并成候选节点完整快照
6. 校验候选节点完整快照
7. 持久化节点完整快照
8. 将节点完整快照拆分成节点侧各模块小配置
9. 调用各模块 `apply_config()`
10. 发布节点配置已生效事件或状态更新

主机自身配置更新链路：

- 不经过远端节点
- 由 `smartimu-host` 本地持有完整快照
- 按同样的“patch -> 合并 -> 校验 -> 持久化 -> apply_config()`”模式执行

关键原则：

- patch 只作为更新输入
- 完整快照才是系统真源
- 节点快照和主机快照彼此独立

---

### 节点-主机协议消息草案
节点与主机之间的协议应围绕“节点遥测上报 + 主机请求/配置下发”设计，不应把主机本地舵机控制也塞进链路协议。

建议消息分为三类：

- 节点上报类：节点主动发给主机
- 主机请求类：主机主动发给节点
- 控制面类：用于握手、状态同步和错误反馈

建议消息草案：

```rust
pub enum LinkMessage {
    NodeHello(NodeHello),
    NodeTelemetry(NodeTelemetry),
    NodeStatus(NodeStatus),
    NodeBattery(NodeBattery),
    HostRequest(HostRequest),
    SetNodeConfig(NodeConfigPatch),
    Ack(Ack),
    Error(LinkErrorFrame),
}
```

建议最小消息集合：

- `NodeHello`
  - 节点启动后首次上线消息
  - 包含节点固件版本、协议版本、节点能力位
- `NodeTelemetry`
  - 节点姿态或姿态相关遥测
  - 包含时间戳、姿态估计、可选的加速度/角速度摘要
- `NodeStatus`
  - 节点当前状态
  - 包含睡眠状态、链路状态、错误码、当前 profile revision
- `NodeBattery`
  - 节点电量、电压、充电状态
- `HostRequest`
  - 主机主动请求节点立即回传状态、姿态或进入特定模式
- `SetNodeConfig`
  - 主机向节点下发配置 patch
  - 只用于节点配置，不用于主机自身配置
- `Ack`
  - 对请求或配置更新的确认
- `Error`
  - 链路级错误、校验失败、版本不兼容等反馈

协议边界：

- 主机本地 IMU 数据和舵机输出不需要通过该链路协议回传给节点
- 节点无需理解主机的控制算法和舵机状态机
- PC 模拟主机应复用同一组消息定义，不允许单独发明另一套调试协议

## 模块间配置关系
### 配置所有权
节点和主机各自的顶层编排层持有各自的配置真源。

### 模块使用方式
节点和主机侧的业务模块都只接收自己的小配置：

- `motion` 接收 `MotionConfig`
- `ble` 接收 `BleConfig`
- `led` 接收 `LedConfig`

### 模块更新方式
模块不直接改上游配置，也不共享一个全局可变配置对象。

正确关系应为：

- 下游模块提出更新请求
- 上游配置拥有者统一修改
- 上游再重新分发小配置

这种模式的结果是：

- 各模块更解耦
- 所有权更清晰
- 配置热更新更安全
- 上游模块通用性更强

---

### 8. ESP32 芯片型号通过 feature 选择，而不是写死在 crate 名里
节点和主机的硬件都应视为“ESP32 系列平台”，而不是在架构层假设只能是某一个固定型号。

约束如下：

- 节点与主机都可能使用 `esp32c3` 或 `esp32c6`
- crate 名和 app 名不应硬编码具体芯片型号
- 具体芯片型号通过 Cargo feature 选择
- BSP crate 内部根据 feature 选择对应的 `esp-hal` feature、引脚定义和外设 wiring

建议命名：

- `apps/node-esp32`
- `apps/host-esp32`
- `smartimu-bsp-node-esp32`
- `smartimu-bsp-host-esp32`

建议 feature 示例：

- `chip-esp32c3`
- `chip-esp32c6`

建议原则：

- app 名表达“角色 + 平台系列”
- 具体芯片型号放在 feature 中控制
- 文档、crate 名和目录结构不与单一芯片型号绑定

### 9. Cargo feature 约定
为了避免后续各 crate 各自随意定义 feature，建议在架构层统一约定：

- `apps/node-esp32` 和 `apps/host-esp32` 必须暴露同名芯片 feature
- `smartimu-bsp-node-esp32` 和 `smartimu-bsp-host-esp32` 必须暴露同名芯片 feature
- `host-pc-sim` 不暴露任何芯片 feature

推荐最小 feature 集：

- `chip-esp32c3`
- `chip-esp32c6`

推荐规则：

- 任一 ESP32 固件 app 在构建时必须且只能启用一个芯片 feature
- app crate 只负责向下转发芯片 feature，不在 app 自己内部复制芯片差异逻辑
- BSP crate 负责根据 feature 选择对应的 `esp-hal` feature、外设 wiring、pin map 和唤醒实现
- 非 BSP 业务 crate 如 `smartimu-node`、`smartimu-host`、`smartimu-motion`、`smartimu-pose` 不应感知具体芯片 feature

推荐实现方式：

- 在 `apps/node-esp32` 中定义 feature，并转发给 `smartimu-bsp-node-esp32`
- 在 `apps/host-esp32` 中定义 feature，并转发给 `smartimu-bsp-host-esp32`
- 在对应 BSP crate 中使用 `compile_error!` 防止“未选芯片”或“同时选多个芯片”

推荐示例：

```toml
[features]
default = []
chip-esp32c3 = ["smartimu-bsp-node-esp32/chip-esp32c3"]
chip-esp32c6 = ["smartimu-bsp-node-esp32/chip-esp32c6"]
```

验收要求：

- `apps/node-esp32` 能分别在 `chip-esp32c3` 和 `chip-esp32c6` 下通过构建
- `apps/host-esp32` 能分别在 `chip-esp32c3` 和 `chip-esp32c6` 下通过构建
- `apps/host-pc-sim` 不依赖任何 `esp-hal` 或芯片 feature

## 新 workspace 目标结构

```text
apps/
  node-esp32/
    build.rs
    config/
      default.toml
    src/
      main.rs
  host-esp32/
    build.rs
    config/
      default.toml
    src/
      main.rs
  host-pc-sim/
    src/
      main.rs

crates/
  smartimu-core/
  smartimu-profile/
  smartimu-motion/
  smartimu-pose/
  smartimu-link/
  smartimu-protocol/
  smartimu-node/
  smartimu-host/
  smartimu-servo/
  smartimu-driver-mpu6050/
  smartimu-link-ble/
  smartimu-bsp-node-esp32/
  smartimu-bsp-host-esp32/
```

---

## 依赖方向

推荐依赖方向如下：

- `apps/node-esp32`
  - 依赖 `smartimu-node`
  - 依赖 `smartimu-bsp-node-esp32`
  - 依赖 `smartimu-link-ble`
  - 依赖 `smartimu-profile`
  - 依赖 `smartimu-pose`

- `apps/host-esp32`
  - 依赖 `smartimu-host`
  - 依赖 `smartimu-bsp-host-esp32`
  - 依赖 `smartimu-link-ble`
  - 依赖 `smartimu-profile`
  - 依赖 `smartimu-pose`
  - 依赖 `smartimu-servo`

- `apps/host-pc-sim`
  - 依赖 `smartimu-host`
  - 依赖 `smartimu-link`
  - 依赖 `smartimu-protocol`
  - 依赖 `smartimu-pose`
  - 依赖 `smartimu-servo`

- `smartimu-node`
  - 依赖 `smartimu-core`
  - 依赖 `smartimu-profile`
  - 依赖 `smartimu-motion`
  - 依赖 `smartimu-pose`
  - 依赖 `smartimu-link`
  - 依赖 `smartimu-protocol`

- `smartimu-host`
  - 依赖 `smartimu-core`
  - 依赖 `smartimu-profile`
  - 依赖 `smartimu-pose`
  - 依赖 `smartimu-link`
  - 依赖 `smartimu-protocol`
  - 依赖 `smartimu-servo`

- `smartimu-motion`
  - 依赖 `smartimu-core`

- `smartimu-pose`
  - 依赖外部姿态数学库，例如 `quaternion-core`

- `smartimu-link`
  - 依赖 `smartimu-core`
  - 依赖 `smartimu-protocol`

- `smartimu-link-ble`
  - 依赖 `smartimu-link`
  - 依赖 `smartimu-core`
  - 依赖 `smartimu-protocol`

- `smartimu-servo`
  - 依赖 `smartimu-core`

- `smartimu-driver-mpu6050`
  - 尽量只依赖 `embedded-hal`

- `smartimu-bsp-node-esp32`
  - 依赖 `smartimu-core`
  - 依赖 `smartimu-driver-mpu6050`

- `smartimu-bsp-host-esp32`
  - 依赖 `smartimu-core`
  - 依赖 `smartimu-driver-mpu6050`
  - 依赖 `smartimu-servo`

依赖约束：

- `node` 和 `host` 共享 `protocol` / `link` / `pose` / `core`，但不共享彼此的业务编排
- `motion`、`pose`、`driver`、`servo` 不应反向依赖 `app`
- `bsp` 不应承载产品流程
- `core` 不应成为“大杂烩仓库”
- `apps/host-pc-sim` 必须尽量复用 `smartimu-host`，而不是复制一套主机逻辑

---

## 建议采用的生态 crate 组合
### Build-time 与主机侧
用于默认配置文件解析、配置装配和开发期工具，不进入设备运行时主路径。

建议使用：

- `figment` 或 `config`
  - 用于读取 `TOML` 默认配置文件
  - 用于多来源配置合并
  - 用于提取 typed config

建议原则：

- 只用于 `build.rs`、host tool、开发期验证
- 不建议放到固件设备运行时主链路中

### 设备端配置编解码
用于运行时快照存储、BLE 二进制配置 DTO、持久化恢复。

建议使用：

- `serde`
- `postcard`

建议用途：

- `ProfileSnapshot` 的二进制编码和解码
- 配置 patch DTO 的二进制传输格式
- persisted snapshot 的 payload 编解码

选择原因：

- 适合 `no_std`
- 编码体积小
- 适合嵌入式 flash 和 BLE 传输

### 姿态数学与四元数运算
用于姿态表示、旋转变换和相对姿态差的底层数学实现。

建议使用：

- `quaternion-core`

建议用途：

- 四元数与欧拉角互转
- 相对旋转计算
- 旋转向量/坐标系基础变换

建议原则：

- 不要在 `smartimu-pose` 中重复造基础四元数轮子
- `smartimu-pose` 只保留项目语义层，底层数学尽量复用外部库

### 运行时 patch 合并
用于将主机下发的 patch 合并到当前完整快照中。

建议使用：

- `merge`

建议用途：

- `PatchProfile` 合并进 `ProfileSnapshot`
- 小粒度模块配置 patch 合并

选择原因：

- 比手写 patch 合并更规整
- 适合 typed config 合并语义
- 可用于避免大量手写字段覆盖逻辑

### 配置变更分发
用于运行时配置更新后的通知和模块间同步。

建议使用：

- `embassy-sync`

建议用途：

- `Watch`
- `Signal`
- 模块配置热更新通知

选择原因：

- 已符合当前运行时技术栈
- 适合嵌入式异步任务间同步

### 状态机框架
用于节点与主机的事件驱动状态机实现。

建议使用：

- `statig`

建议用途：

- 实现 `NodeStateMachine`
- 实现 `HostSessionStateMachine`
- 实现 `HostControlStateMachine`

建议原则：

- 使用 `statig` 管理状态转移与层级状态
- 副作用仍通过项目自定义 `Action` 列表交给编排层执行
- 不让状态机 crate 直接读写 HAL、flash 或链路实现

### 配置完整性校验
用于 persisted snapshot 的完整性验证。

建议使用：

- `crc32fast`

建议用途：

- 记录头中的 `crc32`
- payload 完整性校验

选择原因：

- 适合做轻量完整性校验
- 可放在存储层使用

### 可选的文本/交换格式支持
仅在确实需要文本配置下发或调试接口时使用，不作为设备内部主格式。

可选：

- `serde-json-core`
- `minicbor`

建议原则：

- 设备内部 snapshot 持久化仍优先使用 `postcard`
- JSON/CBOR 只作为对外交换格式，而不是内部真源格式

### 不建议依赖生态 crate 解决的部分
以下内容建议分别保留在 `smartimu-node` 和 `smartimu-host` 中自行实现：

- 配置更新后的业务生效顺序
- 持久化和 `apply_config()` 的先后策略
- 配置失败时的回滚和错误传播
- 配置更新与状态机/睡眠流程之间的协调

结论：

- 配置运行时更新流没有单个全包 crate 可直接复用
- 应采用“局部能力组合”的方式搭建
- 推荐组合为：
  - host/build 侧：`figment` 或 `config`
  - 设备端编码：`serde + postcard`
  - patch 合并：`merge`
  - 变更分发：`embassy-sync`
  - 完整性校验：`crc32fast`

---

## 一次性重排迁移步骤

### 阶段 1：建立目标 crate 结构
新建目标 crate，并固定依赖方向。
从这一刻起，不再向旧的分层架构添加新能力。

### 阶段 2：提取稳定共享能力
将以下内容迁入可复用模块：

- 状态类型和错误类型 -> `smartimu-core`
- 主机协议和 payload -> `smartimu-protocol`
- 纯传感器驱动 -> `smartimu-driver-mpu6050`

要求：

- 只迁稳定能力
- 不把整段业务流程一起搬进通用 crate

### 阶段 3：建立 profile 体系
从当前 `SystemConfig` 中提取业务源参数，形成 `ProfileSnapshot`。

迁移要求：

- 删除 `*_sq_lsb`
- 删除 `checksum`
- 删除存储层元数据概念
- 保留 profile 校验与版本迁移能力

### 阶段 4：引入默认 TOML 配置
在 `apps/node-esp32` 和 `apps/host-esp32` 中分别加入默认配置文件，并通过 `build.rs` 完成 build-time 装配。

目标：

- 默认配置由装配层控制
- 设备运行时不解析文本配置

### 阶段 5：重组核心业务模块
将旧逻辑重组为：

- `smartimu-motion`
- `smartimu-pose`
- `smartimu-link`
- `smartimu-node`
- `smartimu-host`
- `smartimu-servo`

要求：

- 各模块只面向自己的小配置
- 节点配置所有权只存在于 `smartimu-node`
- 主机配置所有权只存在于 `smartimu-host`
- `smartimu-node` 负责节点流程编排与配置下发
- `smartimu-host` 负责主机控制编排、相对姿态计算与舵机目标输出

### 阶段 6：接入 snapshot store
用新的完整快照存储模型替换旧的配置管理逻辑。

能力要求：

- 加载默认快照
- 加载持久化快照
- 存储完整快照
- 校验失败时回退默认值
- 支持运行时更新

### 阶段 7：切换固件入口
让 `node-esp32`、`host-esp32` 和 `host-pc-sim` 按新模式装配：

- 加载默认快照
- 加载 persisted snapshot
- 初始化 BSP
- 初始化组件
- 启动主循环

完成后：

- 移除旧的 `smartimu-params`
- 移除旧的 `smartimu-domain`
- 移除旧的 `smartimu-ports`
- 移除旧的 `smartimu-usecase`
- 移除旧的 `smartimu-platform`
- 移除旧式 `infra` 组织方式

---

## 测试计划

### 单元测试
需要覆盖：

- `ProfileSnapshot` 的 `postcard` roundtrip
- profile 校验逻辑
- profile 拆分为子配置逻辑
- 默认 TOML 的解析正确性
- patch 合并逻辑
- motion 阈值派生与验证逻辑
- 节点与主机的姿态差计算逻辑
- 舵机目标映射与限幅逻辑
- 节点链路上报与主机链路接收调度逻辑
- feature 选择守卫逻辑，例如“未选芯片”或“同时选两个芯片”时报错

### 集成测试
需要覆盖：

- 无 persisted snapshot 时使用默认配置
- 有 persisted snapshot 时优先恢复
- persisted snapshot 损坏时回退默认配置
- 节点配置更新后即时生效
- 主机配置更新后即时生效
- 配置更新后重启仍保留
- 主机接收节点姿态后生成稳定舵机命令

### HIL 测试
需要覆盖：

- 节点 IMU 唤醒后进入广播/链路上报
- 节点链路失败后回深睡
- 节点配置下发后立即生效
- 主机接收节点姿态后驱动舵机输出
- 重启后配置仍保持
- 深睡唤醒后恢复路径正确
---

## 验收标准
重构完成后必须满足以下条件：

- `node`、`host`、`motion`、`pose`、`driver`、`servo` 不依赖统一大配置对象
- 只有 `smartimu-node` 和 `smartimu-host` 各自认识自己的完整 profile
- profile 业务结构中没有 `checksum`、GPIO、flash 偏移、派生阈值字段
- 设备运行时不解析 TOML 或 JSON
- 默认配置由 `apps` 层控制
- 运行时更新仍支持持久化
- 节点侧唤醒/链路行为符合既定目标
- 主机侧相对姿态控制链路完整可验证
- `apps/node-esp32` 与 `apps/host-esp32` 都可通过 feature 切换 `esp32c3/esp32c6`
- `apps/host-pc-sim` 不依赖任何 ESP 芯片 feature

---

## 默认决策
本方案采用以下默认决策：

- 架构采用组件化能力拆分
- 迁移采用一次性重排
- 默认配置文件格式采用 `TOML`
- 运行时仍支持配置更新
- 持久化采用完整快照
- 顶层装配层负责 profile 拆分
- 上游模块不依赖统一全局 `SystemConfig`
- 板级参数留在 `bsp/app`，不进入通用 profile

---

## 后续可继续补充的内容
后续建议继续补以下文档内容：

- 节点与主机 profile 示例
- `default.toml` 示例文件
- patch DTO 示例
- 旧 crate 到新 crate 的迁移映射表
- 状态机迁移表
- 事件流和配置流时序图









