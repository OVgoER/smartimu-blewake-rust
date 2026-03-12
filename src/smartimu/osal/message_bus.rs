//! 统一消息总线
//!
//! 采用中央事件队列模式，适合嵌入式资源受限环境。
//! 所有组件通过 `publish` / `try_publish` 发布消息，
//! App 层通过 `receive` / `try_receive` 接收并分发。

use crate::smartimu::osal::{OsalChannel, OsalRawMutex};
use crate::smartimu::types::SystemMessage;

const MSG_QUEUE_LEN: usize = 16;

/// 统一消息总线
pub struct MessageBus {
    channel: OsalChannel<OsalRawMutex, SystemMessage, MSG_QUEUE_LEN>,
}

impl MessageBus {
    pub const fn new() -> Self {
        Self {
            channel: OsalChannel::new(),
        }
    }

    /// 发布消息（异步，队列满时等待）
    pub async fn publish(&self, msg: SystemMessage) {
        self.channel.send(msg).await;
    }

    /// 尝试发布（非阻塞，队列满时丢弃，返回是否成功）
    pub fn try_publish(&self, msg: SystemMessage) -> bool {
        self.channel.try_send(msg).is_ok()
    }

    /// 接收下一条消息（异步，队列空时等待）
    pub async fn receive(&self) -> SystemMessage {
        self.channel.receive().await
    }

    /// 尝试接收（非阻塞，队列空时返回 None）
    pub fn try_receive(&self) -> Option<SystemMessage> {
        self.channel.try_receive().ok()
    }
}
