use smartimu_domain::SystemMessage;

use crate::{OsalChannel, OsalRawMutex};

const MSG_QUEUE_LEN: usize = 16;

pub struct MessageBus {
    channel: OsalChannel<OsalRawMutex, SystemMessage, MSG_QUEUE_LEN>,
}

impl MessageBus {
    pub const fn new() -> Self {
        Self {
            channel: OsalChannel::new(),
        }
    }

    pub async fn publish(&self, msg: SystemMessage) {
        self.channel.send(msg).await;
    }

    pub fn try_publish(&self, msg: SystemMessage) -> bool {
        self.channel.try_send(msg).is_ok()
    }

    pub async fn receive(&self) -> SystemMessage {
        self.channel.receive().await
    }

    pub fn try_receive(&self) -> Option<SystemMessage> {
        self.channel.try_receive().ok()
    }
}
