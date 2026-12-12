use serde::{Deserialize, Serialize};

use super::{schema, Store, StoreError};
use simllm_core::config::{BotConfig, ProviderProfile};

/// Cached parsed configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ConfigCache {
    pub config_hash: String,
    pub profiles: Vec<ProviderProfile>,
    pub bots: Vec<BotConfig>,
    pub cached_at: u64,
}

impl ConfigCache {
    pub fn new(config_hash: String, profiles: Vec<ProviderProfile>, bots: Vec<BotConfig>) -> Self {
        let cached_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        Self {
            config_hash,
            profiles,
            bots,
            cached_at,
        }
    }
}

/// Config cache store operations
pub struct ConfigCacheStore<'a> {
    store: &'a Store,
}

impl<'a> ConfigCacheStore<'a> {
    pub fn new(store: &'a Store) -> Self {
        Self { store }
    }

    /// Get cached config by hash
    pub fn get(&self, config_hash: &str) -> Result<Option<ConfigCache>, StoreError> {
        match self.store.config().get(config_hash.as_bytes())? {
            Some(bytes) => {
                let cache: ConfigCache = schema::deserialize(&bytes)?;
                Ok(Some(cache))
            }
            None => Ok(None),
        }
    }

    /// Save config cache
    pub fn save(&self, cache: &ConfigCache) -> Result<(), StoreError> {
        let bytes = schema::serialize(cache)?;
        self.store
            .config()
            .insert(cache.config_hash.as_bytes(), bytes)?;
        Ok(())
    }

    /// Check if config is cached and fresh
    pub fn is_cached(&self, config_hash: &str) -> bool {
        self.store
            .config()
            .contains_key(config_hash.as_bytes())
            .unwrap_or(false)
    }

    /// Clear all cached configs
    pub fn clear(&self) -> Result<(), StoreError> {
        self.store.config().clear()?;
        Ok(())
    }
}

/// Compute a hash of config file contents for cache invalidation
pub fn compute_config_hash(content: &str) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let mut hasher = DefaultHasher::new();
    content.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use simllm_core::config::{DistributionWithDrift, LatencyConfig, TokensConfig};
    use simllm_core::distribution::Distribution;

    #[test]
    fn test_config_cache() {
        let store = Store::open_temporary().unwrap();
        let cache_store = ConfigCacheStore::new(&store);

        let profile = ProviderProfile {
            name: "test".to_string(),
            protocol: "openai".to_string(),
            model_family: None,
            latency: LatencyConfig {
                ttft_ms: DistributionWithDrift {
                    dist: Distribution::Lognormal {
                        p50: 100.0,
                        p95: 500.0,
                    },
                    drift: None,
                },
                itl_ms: DistributionWithDrift {
                    dist: Distribution::NormalPos {
                        mean: 20.0,
                        jitter_pct: 30.0,
                    },
                    drift: None,
                },
            },
            tokens: TokensConfig {
                input_overhead_tokens: 10,
                output_len_tokens: Distribution::Negbin {
                    mean: 100.0,
                    dispersion: 0.5,
                },
            },
            streaming: None,
            errors: None,
            quality: None,
            pricing: None,
            aliases: Vec::new(),
            context_window: None,
            embedding_dimensions: None,
            caching: None,
            rate_limits: None,
            reasoning: None,
        };

        let cache = ConfigCache::new("abc123".to_string(), vec![profile], vec![]);

        // Save and retrieve
        cache_store.save(&cache).unwrap();
        assert!(cache_store.is_cached("abc123"));

        let loaded = cache_store.get("abc123").unwrap().unwrap();
        assert_eq!(loaded.profiles.len(), 1);
        assert_eq!(loaded.profiles[0].name, "test");
    }

    #[test]
    fn test_config_hash() {
        let hash1 = compute_config_hash("config content 1");
        let hash2 = compute_config_hash("config content 2");
        let hash3 = compute_config_hash("config content 1");

        assert_ne!(hash1, hash2);
        assert_eq!(hash1, hash3);
    }
}
