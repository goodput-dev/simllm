mod config_cache;
mod metrics;
mod schema;
mod session;

pub use config_cache::*;
pub use metrics::*;
pub use schema::*;
pub use session::*;

use std::path::Path;
use std::time::{Duration, Instant};
use thiserror::Error;

/// How long `Store::open` waits for another process to release the store lock.
pub const DEFAULT_LOCK_WAIT: Duration = Duration::from_secs(5);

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
    #[error(
        "the store at {path} is locked by another process (waited {waited_ms} ms). \
         Another simllm server is probably still running or shutting down: stop it, \
         or pass --storage with a different path"
    )]
    Locked { path: String, waited_ms: u128 },
}

fn is_lock_error(e: &sled::Error) -> bool {
    matches!(e, sled::Error::Io(io) if io.to_string().contains("could not acquire lock"))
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
    /// Open or create a store at the given path.
    ///
    /// If another process holds the store's lock (for example a server that was
    /// just killed and has not exited yet), waits up to [`DEFAULT_LOCK_WAIT`]
    /// for it to be released, then fails with [`StoreError::Locked`].
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        Self::open_with_lock_wait(path, DEFAULT_LOCK_WAIT)
    }

    /// Like [`Store::open`], waiting up to `wait` for the store lock.
    pub fn open_with_lock_wait(path: impl AsRef<Path>, wait: Duration) -> Result<Self, StoreError> {
        let path = path.as_ref();
        let start = Instant::now();
        let db = loop {
            match sled::Config::new()
                .path(path)
                .cache_capacity(64 * 1024 * 1024) // 64MB cache
                .mode(sled::Mode::HighThroughput)
                .open()
            {
                Ok(db) => break db,
                Err(e) if is_lock_error(&e) => {
                    if start.elapsed() >= wait {
                        return Err(StoreError::Locked {
                            path: path.display().to_string(),
                            waited_ms: start.elapsed().as_millis(),
                        });
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(e) => return Err(e.into()),
            }
        };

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
        let db = sled::Config::new().temporary(true).open()?;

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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!(
            "simllm-store-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn locked_store_gives_a_clear_error() {
        let path = temp_path("locked");
        let _held = Store::open(&path).unwrap();
        let err = match Store::open_with_lock_wait(&path, Duration::from_millis(300)) {
            Ok(_) => panic!("second open should fail while the lock is held"),
            Err(e) => e,
        };
        assert!(matches!(err, StoreError::Locked { .. }), "got {err:?}");
        let msg = err.to_string();
        assert!(msg.contains(&path.display().to_string()), "{msg}");
        assert!(msg.contains("another process"), "{msg}");
        assert!(msg.contains("--storage"), "{msg}");
        drop(_held);
        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn open_waits_for_the_lock_to_be_released() {
        let path = temp_path("wait");
        let held = Store::open(&path).unwrap();
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        let store = Store::open_with_lock_wait(&path, Duration::from_secs(10));
        releaser.join().unwrap();
        assert!(
            store.is_ok(),
            "open should succeed once the lock is released"
        );
        drop(store);
        let _ = std::fs::remove_dir_all(&path);
    }
}
