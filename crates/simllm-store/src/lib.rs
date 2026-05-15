mod schema;
mod session;
mod metrics;
mod config_cache;

pub use schema::*;
pub use session::*;
pub use metrics::*;
pub use config_cache::*;

use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("Sled error: {0}")]
    Sled(#[from] sled::Error),
    #[error("Serialization error: {0}")]
    Serialization(String),
    #[error("Deserialization error: {0}")]
    Deserialization(String),
    #[error("Not found: {0}")]
    NotFound(String),
}

/// Main store handle wrapping sled database
#[derive(Clone)]
pub struct Store {
    db: sled::Db,
    sessions: sled::Tree,
    metrics: sled::Tree,
    config: sled::Tree,
    load_stats: sled::Tree,
}

impl Store {
    /// Open or create a store at the given path
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let db = sled::Config::new()
            .path(path)
            .cache_capacity(64 * 1024 * 1024) // 64MB cache
            .mode(sled::Mode::HighThroughput)
            .open()?;

        let sessions = db.open_tree("sessions")?;
        let metrics = db.open_tree("metrics")?;
        let config = db.open_tree("config")?;
        let load_stats = db.open_tree("load_stats")?;

        Ok(Self {
            db,
            sessions,
            metrics,
            config,
            load_stats,
        })
    }

    /// Open an in-memory store (for testing)
    pub fn open_temporary() -> Result<Self, StoreError> {
        let db = sled::Config::new()
            .temporary(true)
            .open()?;

        let sessions = db.open_tree("sessions")?;
        let metrics = db.open_tree("metrics")?;
        let config = db.open_tree("config")?;
        let load_stats = db.open_tree("load_stats")?;

        Ok(Self {
            db,
            sessions,
            metrics,
            config,
            load_stats,
        })
    }

    /// Get the sessions tree
    pub fn sessions(&self) -> &sled::Tree {
        &self.sessions
    }

    /// Get the metrics tree
    pub fn metrics(&self) -> &sled::Tree {
        &self.metrics
    }

    /// Get the config tree
    pub fn config(&self) -> &sled::Tree {
        &self.config
    }

    /// Get the load_stats tree
    pub fn load_stats(&self) -> &sled::Tree {
        &self.load_stats
    }

    /// Flush all pending writes to disk
    pub fn flush(&self) -> Result<(), StoreError> {
        self.db.flush()?;
        Ok(())
    }

    /// Get database size estimate
    pub fn size_on_disk(&self) -> Result<u64, StoreError> {
        Ok(self.db.size_on_disk()?)
    }
}
