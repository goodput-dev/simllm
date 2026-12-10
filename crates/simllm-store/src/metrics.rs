use serde::{Deserialize, Serialize};

use super::{schema, Store, StoreError};

/// Metrics entry for a completed request
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MetricsEntry {
    pub timestamp: u64,
    pub request_id: String,
    pub profile: String,
    pub bot_type: String,
    pub ttft_ms: f64,
    pub itl_ms_avg: f64,
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub cost_usd: f64,
    pub error_code: Option<u16>,
    pub stream_aborted: bool,
    pub quality_degraded: bool,
}

impl MetricsEntry {
    pub fn new(request_id: String, profile: String, bot_type: String) -> Self {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;

        Self {
            timestamp,
            request_id,
            profile,
            bot_type,
            ttft_ms: 0.0,
            itl_ms_avg: 0.0,
            input_tokens: 0,
            output_tokens: 0,
            cost_usd: 0.0,
            error_code: None,
            stream_aborted: false,
            quality_degraded: false,
        }
    }

    /// Generate storage key (timestamp + request_id for ordering)
    pub fn key(&self) -> Vec<u8> {
        format!("{}:{}", self.timestamp, self.request_id).into_bytes()
    }
}

/// Load statistics for a time bucket
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LoadStats {
    pub bucket_start: u64,
    pub bucket_end: u64,
    pub request_count: u64,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub total_cost_usd: f64,
    pub error_count: u64,
    pub abort_count: u64,
    pub p50_ttft_ms: f64,
    pub p95_ttft_ms: f64,
    pub p99_ttft_ms: f64,
}

/// Metrics store operations
pub struct MetricsStore<'a> {
    store: &'a Store,
}

impl<'a> MetricsStore<'a> {
    pub fn new(store: &'a Store) -> Self {
        Self { store }
    }

    /// Record a metrics entry
    pub fn record(&self, entry: &MetricsEntry) -> Result<(), StoreError> {
        let key = entry.key();
        let bytes = schema::serialize(entry)?;
        self.store.metrics().insert(key, bytes)?;
        Ok(())
    }

    /// Get entries in a time range
    pub fn get_range(&self, start_ts: u64, end_ts: u64) -> Result<Vec<MetricsEntry>, StoreError> {
        let start_key = format!("{}:", start_ts);
        let end_key = format!("{}:", end_ts + 1);

        let mut entries = Vec::new();
        for result in self
            .store
            .metrics()
            .range(start_key.as_bytes()..end_key.as_bytes())
        {
            let (_, value) = result?;
            let entry: MetricsEntry = schema::deserialize(&value)?;
            entries.push(entry);
        }

        Ok(entries)
    }

    /// Get recent entries (last N)
    pub fn get_recent(&self, limit: usize) -> Result<Vec<MetricsEntry>, StoreError> {
        let mut entries = Vec::new();

        for result in self.store.metrics().iter().rev().take(limit) {
            let (_, value) = result?;
            let entry: MetricsEntry = schema::deserialize(&value)?;
            entries.push(entry);
        }

        entries.reverse();
        Ok(entries)
    }

    /// Compute aggregate statistics for a time range
    pub fn compute_stats(&self, start_ts: u64, end_ts: u64) -> Result<LoadStats, StoreError> {
        let entries = self.get_range(start_ts, end_ts)?;

        if entries.is_empty() {
            return Ok(LoadStats {
                bucket_start: start_ts,
                bucket_end: end_ts,
                request_count: 0,
                total_input_tokens: 0,
                total_output_tokens: 0,
                total_cost_usd: 0.0,
                error_count: 0,
                abort_count: 0,
                p50_ttft_ms: 0.0,
                p95_ttft_ms: 0.0,
                p99_ttft_ms: 0.0,
            });
        }

        let request_count = entries.len() as u64;
        let total_input_tokens: u64 = entries.iter().map(|e| e.input_tokens as u64).sum();
        let total_output_tokens: u64 = entries.iter().map(|e| e.output_tokens as u64).sum();
        let total_cost_usd: f64 = entries.iter().map(|e| e.cost_usd).sum();
        let error_count = entries.iter().filter(|e| e.error_code.is_some()).count() as u64;
        let abort_count = entries.iter().filter(|e| e.stream_aborted).count() as u64;

        // Calculate percentiles for TTFT
        let mut ttfts: Vec<f64> = entries.iter().map(|e| e.ttft_ms).collect();
        ttfts.sort_by(|a, b| a.partial_cmp(b).unwrap());

        let p50_idx = (ttfts.len() as f64 * 0.50) as usize;
        let p95_idx = (ttfts.len() as f64 * 0.95) as usize;
        let p99_idx = (ttfts.len() as f64 * 0.99) as usize;

        Ok(LoadStats {
            bucket_start: start_ts,
            bucket_end: end_ts,
            request_count,
            total_input_tokens,
            total_output_tokens,
            total_cost_usd,
            error_count,
            abort_count,
            p50_ttft_ms: ttfts.get(p50_idx).copied().unwrap_or(0.0),
            p95_ttft_ms: ttfts.get(p95_idx).copied().unwrap_or(0.0),
            p99_ttft_ms: ttfts.get(p99_idx).copied().unwrap_or(0.0),
        })
    }

    /// Clear entries older than a timestamp
    pub fn clear_before(&self, before_ts: u64) -> Result<usize, StoreError> {
        let end_key = format!("{}:", before_ts);
        let mut removed = 0;

        let keys_to_remove: Vec<_> = self
            .store
            .metrics()
            .range(..end_key.as_bytes())
            .filter_map(|r| r.ok())
            .map(|(k, _)| k)
            .collect();

        for key in keys_to_remove {
            self.store.metrics().remove(&key)?;
            removed += 1;
        }

        Ok(removed)
    }

    /// Count total entries
    pub fn count(&self) -> usize {
        self.store.metrics().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_metrics_store() {
        let store = Store::open_temporary().unwrap();
        let metrics = MetricsStore::new(&store);

        // Record some entries
        let mut entry1 = MetricsEntry::new(
            "req-1".to_string(),
            "openai_like".to_string(),
            "helpdesk".to_string(),
        );
        entry1.ttft_ms = 100.0;
        entry1.input_tokens = 50;
        entry1.output_tokens = 100;

        let mut entry2 = MetricsEntry::new(
            "req-2".to_string(),
            "openai_like".to_string(),
            "analyst".to_string(),
        );
        entry2.ttft_ms = 200.0;
        entry2.input_tokens = 100;
        entry2.output_tokens = 200;
        entry2.error_code = Some(429);

        metrics.record(&entry1).unwrap();
        metrics.record(&entry2).unwrap();

        // Count
        assert_eq!(metrics.count(), 2);

        // Get recent
        let recent = metrics.get_recent(10).unwrap();
        assert_eq!(recent.len(), 2);
    }
}
