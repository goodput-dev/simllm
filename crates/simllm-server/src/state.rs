use arc_swap::ArcSwap;
use metrics_exporter_prometheus::PrometheusHandle;
use parking_lot::RwLock;
use std::sync::Arc;

use simllm_core::config::{BotConfig, BotSelector, Config, ProviderProfile};
use simllm_generator::SeedDispenser;
use simllm_store::Store;

use crate::middleware::load_tracker::LoadTracker;

/// Shared application state
#[derive(Clone)]
pub struct AppState {
    /// Full configuration
    pub config: Arc<Config>,
    /// Provider profiles (hot-reloadable)
    pub profiles: Arc<ArcSwap<Vec<ProviderProfile>>>,
    /// Bot configurations (hot-reloadable)
    pub bots: Arc<ArcSwap<Vec<BotConfig>>>,
    /// Bot selector for weighted selection
    pub bot_selector: Arc<RwLock<BotSelector>>,
    /// Load tracker for RPS/queue depth
    pub load_tracker: Arc<LoadTracker>,
    /// Persistent store
    pub store: Arc<Store>,
    /// Seed dispenser for deterministic mode
    pub seed_dispenser: Arc<SeedDispenser>,
    /// Prometheus metrics handle (if enabled)
    pub prometheus_handle: Option<Arc<PrometheusHandle>>,
}

impl AppState {
    /// Create new application state from configuration
    pub fn new(config: Config, store: Store, prometheus_handle: Option<PrometheusHandle>) -> Self {
        let seed = config.server.seed.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos() as u64
        });

        let profiles = config.profiles.clone();
        let bots = config.bots.clone();
        let bot_selector = BotSelector::new(bots.clone());

        Self {
            config: Arc::new(config),
            profiles: Arc::new(ArcSwap::new(Arc::new(profiles))),
            bots: Arc::new(ArcSwap::new(Arc::new(bots))),
            bot_selector: Arc::new(RwLock::new(bot_selector)),
            load_tracker: Arc::new(LoadTracker::new(std::time::Duration::from_secs(1))),
            store: Arc::new(store),
            seed_dispenser: Arc::new(SeedDispenser::new(seed)),
            prometheus_handle: prometheus_handle.map(Arc::new),
        }
    }

    /// Get a profile by name
    pub fn get_profile(&self, name: &str) -> Option<ProviderProfile> {
        self.profiles
            .load()
            .iter()
            .find(|p| p.name == name)
            .cloned()
    }

    /// Get the first profile (default)
    pub fn get_default_profile(&self) -> Option<ProviderProfile> {
        self.profiles.load().first().cloned()
    }

    /// Select a bot based on weighted probability
    pub fn select_bot(&self) -> BotConfig {
        let mut rng = rand::rng();
        self.bot_selector.read().select(&mut rng).clone()
    }

    /// Get a bot by name
    pub fn get_bot(&self, name: &str) -> Option<BotConfig> {
        self.bots.load().iter().find(|b| b.name == name).cloned()
    }

    /// Get current RPS
    pub fn current_rps(&self) -> f64 {
        self.load_tracker.current_rps()
    }

    /// Get next seed for deterministic generation
    pub fn next_seed(&self) -> u64 {
        self.seed_dispenser.next_seed()
    }

    /// Reload configuration
    pub fn reload_config(&self, new_config: Config) {
        self.profiles.store(Arc::new(new_config.profiles.clone()));
        self.bots.store(Arc::new(new_config.bots.clone()));
        *self.bot_selector.write() = BotSelector::new(new_config.bots);
    }
}
