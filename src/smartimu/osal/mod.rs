//! 系统抽象层（OSAL）
//!
//! 切换运行时环境（Embassy / 裸机 / FreeRTOS）只需替换此模块的实现。
//! 上层代码一律从 `osal` 导入时间和同步原语，不直接 `use embassy_*`。

mod embassy_impl;
pub mod message_bus;

// Re-export 当前平台的类型，上层只 use osal::*
pub use embassy_impl::*;
