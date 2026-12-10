mod content;
mod timing;
mod token_stream;

pub use content::*;
pub use timing::*;
pub use token_stream::*;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum GeneratorError {
    #[error("Stream aborted at token {tokens_sent}")]
    StreamAborted { tokens_sent: u32 },
    #[error("Rate limit error")]
    RateLimit,
    #[error("Server error")]
    ServerError,
    #[error("Timeout")]
    Timeout,
    #[error("Quality degraded: {mode}")]
    QualityDegraded { mode: String },
    #[error("Refusal")]
    Refusal,
}
