use arc_swap::ArcSwap;
use parking_lot::RwLock;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Sliding window RPS tracker
pub struct LoadTracker {
    /// Request timestamps in the sliding window
    window: RwLock<VecDeque<Instant>>,
    /// Window duration
    window_duration: Duration,
    /// Cached RPS value (updated on each request)
    cached_rps: ArcSwap<f64>,
    /// Current in-flight requests (queue depth)
    in_flight: AtomicU32,
}

impl LoadTracker {
    pub fn new(window_duration: Duration) -> Self {
        Self {
            window: RwLock::new(VecDeque::with_capacity(10000)),
            window_duration,
            cached_rps: ArcSwap::new(Arc::new(0.0)),
            in_flight: AtomicU32::new(0),
        }
    }

    /// Record a new request arrival
    pub fn record_request(&self) {
        let now = Instant::now();
        let mut window = self.window.write();

        // Clean old entries
        while let Some(front) = window.front() {
            if now.duration_since(*front) > self.window_duration {
                window.pop_front();
            } else {
                break;
            }
        }

        window.push_back(now);

        // Update cached RPS
        let rps = window.len() as f64 / self.window_duration.as_secs_f64();
        self.cached_rps.store(Arc::new(rps));

        // Increment in-flight
        self.in_flight.fetch_add(1, Ordering::Relaxed);
    }

    /// Mark request as complete
    pub fn request_complete(&self) {
        self.in_flight.fetch_sub(1, Ordering::Relaxed);
    }

    /// Get current RPS (fast path using cached value)
    pub fn current_rps(&self) -> f64 {
        **self.cached_rps.load()
    }

    /// Get current queue depth (alias for active_requests)
    pub fn queue_depth(&self) -> u32 {
        self.in_flight.load(Ordering::Relaxed)
    }

    /// Get current number of active requests
    pub fn active_requests(&self) -> u32 {
        self.in_flight.load(Ordering::Relaxed)
    }

    /// Get stats snapshot
    pub fn stats(&self) -> LoadStats {
        LoadStats {
            rps: self.current_rps(),
            queue_depth: self.queue_depth(),
        }
    }
}

/// Load statistics snapshot
#[derive(Debug, Clone, Copy)]
pub struct LoadStats {
    pub rps: f64,
    pub queue_depth: u32,
}

/// Guard that decrements in-flight count on drop
pub struct RequestGuard<'a> {
    tracker: &'a LoadTracker,
}

impl<'a> RequestGuard<'a> {
    pub fn new(tracker: &'a LoadTracker) -> Self {
        tracker.record_request();
        Self { tracker }
    }
}

impl<'a> Drop for RequestGuard<'a> {
    fn drop(&mut self) {
        self.tracker.request_complete();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_load_tracker() {
        let tracker = LoadTracker::new(Duration::from_secs(1));

        // Initially no load
        assert_eq!(tracker.current_rps(), 0.0);
        assert_eq!(tracker.queue_depth(), 0);

        // Record some requests
        for _ in 0..10 {
            tracker.record_request();
        }

        assert!(tracker.current_rps() > 0.0);
        assert_eq!(tracker.queue_depth(), 10);

        // Complete some requests
        for _ in 0..5 {
            tracker.request_complete();
        }

        assert_eq!(tracker.queue_depth(), 5);
    }

    #[test]
    fn test_request_guard() {
        let tracker = LoadTracker::new(Duration::from_secs(1));

        {
            let _guard = RequestGuard::new(&tracker);
            assert_eq!(tracker.queue_depth(), 1);
        }

        // Guard dropped, queue depth should be 0
        assert_eq!(tracker.queue_depth(), 0);
    }
}
