#![no_std]

mod state_machine;
mod types;

pub use state_machine::{StateMachine, TransitionAction, TransitionResult};
pub use types::{ImuDataPacket, StateEvent, SystemError, SystemMessage, SystemState, SystemStatus};
