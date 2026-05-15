mod token_stream;
mod content;
mod timing;

pub use token_stream::*;
pub use content::*;
pub use timing::*;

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
