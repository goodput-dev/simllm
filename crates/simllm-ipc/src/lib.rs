mod messages;
mod worker_pool;

pub use messages::*;
pub use worker_pool::*;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum IpcError {
    #[error("Serialization error: {0}")]
    Serialization(String),
    #[error("Channel closed")]
    ChannelClosed,
    #[error("Timeout")]
    Timeout,
}
