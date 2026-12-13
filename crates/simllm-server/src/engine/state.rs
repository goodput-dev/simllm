//! Mutable server-wide state used by the engine: counters, the prefix cache,
//! rate-limit windows, fixtures and stored objects (responses, files, batches).

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::time::Instant;

use parking_lot::Mutex;
use serde_json::Value;
use simllm_core::config::ProviderProfile;

use super::fixtures::Fixtures;
use super::util::Fnv;
use super::{Dialect, GenSpec, RateInfo, Usage};

/// One finished request, for the GenAI trace exporter.
#[derive(Debug, Clone)]
pub struct GenAiRecord {
    pub provider: &'static str,
    pub op: &'static str,
    pub model: String,
    pub response_model: String,
    pub request_id: String,
    pub start: std::time::SystemTime,
    pub duration: std::time::Duration,
    pub ttft_ms: f64,
    pub usage: Usage,
    pub finish_reasons: Vec<&'static str>,
    pub error: Option<u16>,
    pub aborted: bool,
    pub stream: bool,
}

pub trait RecordSink: Send + Sync {
    fn record(&self, r: GenAiRecord);
}

#[derive(Clone)]
pub struct StoredFile {
    pub meta: Value,
    pub content: bytes::Bytes,
}

struct Window {
    start: Instant,
    requests: u32,
    tokens: u32,
}

const MAX_STORED: usize = 10_000;
const MAX_FILE_BYTES: usize = 512 * 1024 * 1024;

pub struct Extras {
    pub started: Instant,
    pub total_requests: AtomicU64,
    prefixes: Mutex<HashMap<u64, u32>>,
    windows: Mutex<HashMap<String, Window>>,
    pub fixtures: Fixtures,
    pub genai: Option<Arc<dyn RecordSink>>,
    pub replay: Option<Arc<super::replay::Replay>>,
    pub responses: Mutex<BTreeMap<String, Value>>,
    pub files: Mutex<BTreeMap<String, StoredFile>>,
    pub batches: Mutex<BTreeMap<String, Value>>,
}

impl Default for Extras {
    fn default() -> Self {
        Self::new(Fixtures::default(), None)
    }
}

impl Extras {
    pub fn new(fixtures: Fixtures, genai: Option<Arc<dyn RecordSink>>) -> Self {
        Self {
            started: Instant::now(),
            total_requests: AtomicU64::new(0),
            prefixes: Mutex::new(HashMap::new()),
            windows: Mutex::new(HashMap::new()),
            fixtures,
            genai,
            replay: None,
            responses: Mutex::new(BTreeMap::new()),
            files: Mutex::new(BTreeMap::new()),
            batches: Mutex::new(BTreeMap::new()),
        }
    }

    /// Answer recorded requests from this recording (`--replay`).
    pub fn with_replay(mut self, replay: super::replay::Replay) -> Self {
        self.replay = Some(Arc::new(replay));
        self
    }

    /// Count this request against the profile's per-minute window. `Err(secs)`
    /// when an enforced limit is exceeded.
    pub fn rate_check(&self, profile: &ProviderProfile, tokens: u32) -> Result<RateInfo, u64> {
        let cfg = profile.rate_limits.clone().unwrap_or_default();
        let mut windows = self.windows.lock();
        let now = Instant::now();
        let w = windows.entry(profile.name.clone()).or_insert(Window {
            start: now,
            requests: 0,
            tokens: 0,
        });
        if now.duration_since(w.start).as_secs_f64() >= 60.0 {
            *w = Window {
                start: now,
                requests: 0,
                tokens: 0,
            };
        }
        let reset = (60.0 - now.duration_since(w.start).as_secs_f64()).max(0.0);
        if cfg.enforce
            && (w.requests + 1 > cfg.requests_per_minute
                || w.tokens.saturating_add(tokens) > cfg.tokens_per_minute)
        {
            return Err(reset.ceil().max(1.0) as u64);
        }
        w.requests += 1;
        w.tokens = w.tokens.saturating_add(tokens);
        Ok(RateInfo {
            limit_requests: cfg.requests_per_minute,
            remaining_requests: cfg.requests_per_minute.saturating_sub(w.requests),
            limit_tokens: cfg.tokens_per_minute,
            remaining_tokens: cfg.tokens_per_minute.saturating_sub(w.tokens),
            reset_secs: reset,
        })
    }

    /// (cached, cache_write) prompt tokens for this request, and remember its
    /// prefixes. `prefix_tokens[i]` is the token count of messages `0..=i`.
    pub fn prefix_cache(
        &self,
        profile: &ProviderProfile,
        spec: &GenSpec,
        prefix_tokens: &[u32],
    ) -> (u32, u32) {
        let cfg = profile.caching.clone().unwrap_or_default();
        if !cfg.enabled || prefix_tokens.is_empty() {
            return (0, 0);
        }
        let explicit = matches!(spec.dialect, Dialect::Anthropic | Dialect::Bedrock);
        let last_mark = spec.messages.iter().rposition(|m| m.cache_mark);
        if explicit && last_mark.is_none() {
            return (0, 0);
        }
        let mut h = Fnv::new();
        h.str(&profile.name).str(&format!("{:?}", spec.dialect));
        let mut hashes = Vec::with_capacity(spec.messages.len());
        for m in &spec.messages {
            h.str(&m.role).str(&m.text);
            hashes.push(h.finish());
        }
        let mut map = self.prefixes.lock();
        let hit = hashes
            .iter()
            .zip(prefix_tokens)
            .rev()
            .find(|(k, _)| map.contains_key(*k))
            .map(|(_, t)| *t)
            .unwrap_or(0);
        if map.len() > 200_000 {
            map.clear();
        }
        // Cache everything up to the last breakpoint (explicit) or the whole prompt.
        let upto = last_mark.unwrap_or(hashes.len() - 1);
        for (k, t) in hashes.iter().zip(prefix_tokens).take(upto + 1) {
            if *t >= cfg.min_prefix_tokens {
                map.insert(*k, *t);
            }
        }
        let cached = if hit >= cfg.min_prefix_tokens { hit } else { 0 };
        let write = if explicit {
            prefix_tokens[upto].saturating_sub(cached)
        } else {
            0
        };
        let write = if explicit && prefix_tokens[upto] < cfg.min_prefix_tokens {
            0
        } else {
            write
        };
        (cached, write)
    }

    pub fn store_response(&self, id: &str, v: Value) {
        let mut m = self.responses.lock();
        if m.len() >= MAX_STORED {
            if let Some(k) = m.keys().next().cloned() {
                m.remove(&k);
            }
        }
        m.insert(id.to_string(), v);
    }

    pub fn store_file(&self, id: &str, f: StoredFile) -> Result<(), String> {
        let mut m = self.files.lock();
        let total: usize = m.values().map(|f| f.content.len()).sum();
        if total + f.content.len() > MAX_FILE_BYTES || m.len() >= MAX_STORED {
            return Err(
                "simllm file store is full (512 MiB / 10000 files); delete files first".into(),
            );
        }
        m.insert(id.to_string(), f);
        Ok(())
    }
}
