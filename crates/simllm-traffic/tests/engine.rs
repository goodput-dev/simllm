//! End-to-end tests of the traffic engine against an in-process mock gateway:
//! scenario phases drive load, retries and abandonment are applied.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use parking_lot::Mutex;
use simllm_traffic::gateway::{
    ChatRequest, Gateway, GatewayError, GatewayResponse, GatewayStreamResponse, HealthStatus,
    StreamChunk,
};
use simllm_traffic::monitor::{run_collection_loop, MetricsCollector};
use simllm_traffic::{ScenarioConfig, TrafficConfig, TrafficCoordinator};

/// Streams `chunks` content chunks, one every `chunk_delay`; the first
/// `fail_first` calls return HTTP 429.
struct MockGateway {
    chunks: u32,
    chunk_delay: Duration,
    fail_first: u64,
    calls: AtomicU64,
    /// Request start times
    starts: Mutex<Vec<Instant>>,
    in_flight: AtomicU64,
    max_in_flight: AtomicU64,
}

impl MockGateway {
    fn new(chunks: u32, chunk_delay: Duration, fail_first: u64) -> Arc<Self> {
        Arc::new(Self {
            chunks,
            chunk_delay,
            fail_first,
            calls: AtomicU64::new(0),
            starts: Mutex::new(Vec::new()),
            in_flight: AtomicU64::new(0),
            max_in_flight: AtomicU64::new(0),
        })
    }
}

struct InFlight(Arc<MockGateway>);
impl Drop for InFlight {
    fn drop(&mut self) {
        self.0.in_flight.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Wrapper so the stream can hold an `Arc` to the mock.
struct Handle(Arc<MockGateway>);

#[async_trait]
impl Gateway for Handle {
    async fn chat_completion(&self, _: ChatRequest) -> Result<GatewayResponse, GatewayError> {
        unimplemented!()
    }

    async fn chat_completion_stream(
        &self,
        request: ChatRequest,
    ) -> Result<GatewayStreamResponse, GatewayError> {
        let m = self.0.clone();
        let n = m.calls.fetch_add(1, Ordering::SeqCst);
        m.starts.lock().push(Instant::now());
        if n < m.fail_first {
            return Err(GatewayError::RateLimited);
        }
        let now = m.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        m.max_in_flight.fetch_max(now, Ordering::SeqCst);
        let guard = InFlight(m.clone());
        let (chunks, delay) = (m.chunks, m.chunk_delay);
        let stream = async_stream::stream! {
            let _guard = guard;
            for i in 0..chunks {
                tokio::time::sleep(delay).await;
                yield Ok(StreamChunk {
                    content: Some("word ".to_string()),
                    is_first: i == 0,
                    is_final: false,
                    finish_reason: None,
                });
            }
            yield Ok(StreamChunk {
                content: None,
                is_first: false,
                is_final: true,
                finish_reason: Some("stop".into()),
            });
        };
        Ok(GatewayStreamResponse {
            stream: Box::pin(stream),
            model_used: request.model,
            started_at: Instant::now(),
        })
    }

    async fn health_check(&self) -> Result<HealthStatus, GatewayError> {
        Ok(HealthStatus {
            healthy: true,
            latency_ms: 0.0,
            details: None,
        })
    }

    async fn list_models(&self) -> Result<Vec<String>, GatewayError> {
        Ok(vec![])
    }

    fn gateway_type(&self) -> &str {
        "mock"
    }

    fn url(&self) -> &str {
        "mock://"
    }
}

fn config(users: u32, think_secs: f64, behavior_extra: &str) -> TrafficConfig {
    format!(
        r#"
seed: 7
gateway: {{ gateway_type: direct, url: "http://unused" }}
personas:
  - name: p
    concurrent_users: {users}
    behavior:
      think_time: {{ type: fixed, seconds: {think_secs} }}
{behavior_extra}
model_selection:
  models: [{{ name: m, weight: 1.0 }}]
"#
    )
    .parse()
    .unwrap()
}

fn scenario(yaml: &str) -> ScenarioConfig {
    let s: ScenarioConfig = serde_yaml::from_str(yaml).unwrap();
    s.validate().unwrap();
    s
}

async fn run(
    cfg: TrafficConfig,
    gw: Arc<MockGateway>,
    sc: &ScenarioConfig,
    total: Duration,
) -> Arc<MetricsCollector> {
    let collector = Arc::new(MetricsCollector::new());
    let mut coord =
        TrafficCoordinator::with_gateway(cfg, collector.clone(), Arc::new(Handle(gw))).unwrap();
    let rx = coord.take_result_rx();
    let collect = tokio::spawn(run_collection_loop(
        collector.clone(),
        rx,
        Duration::from_secs(1),
    ));
    coord.start_scenario(sc, total).await.unwrap();
    tokio::time::sleep(total).await;
    coord.stop().await;
    // let the collector drain
    tokio::time::sleep(Duration::from_millis(100)).await;
    collect.abort();
    collector
}

fn starts_between(gw: &MockGateway, from: Duration, to: Duration, t0: Instant) -> usize {
    gw.starts
        .lock()
        .iter()
        .filter(|t| {
            let d = t.duration_since(t0);
            d >= from && d < to
        })
        .count()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn target_rps_paces_arrivals_and_adds_users() {
    // 2 configured users, each request takes ~200 ms and users think 1 s:
    // closed loop would give < 2 RPS. The phase asks for 40 RPS.
    let gw = MockGateway::new(4, Duration::from_millis(50), 0);
    let sc = scenario(
        r#"
name: paced
duration: 3s
phases:
  - { name: fast, duration: 3s, target_rps: 40 }
"#,
    );
    let t0 = Instant::now();
    let c = run(config(2, 1.0, ""), gw.clone(), &sc, Duration::from_secs(3)).await;
    let n = starts_between(
        &gw,
        Duration::from_millis(500),
        Duration::from_millis(2500),
        t0,
    );
    // 2 s at 40 RPS = 80 requests
    assert!((64..=96).contains(&n), "requests in the window: {n}");
    assert!(
        gw.max_in_flight.load(Ordering::SeqCst) > 2,
        "users were added"
    );
    assert_eq!(c.dropped_arrivals(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn phases_change_active_users() {
    // Closed loop, requests ~400 ms, no think time: in-flight == active users.
    let gw = MockGateway::new(8, Duration::from_millis(50), 0);
    let sc = scenario(
        r#"
name: shape
duration: 3s
phases:
  - { name: low, duration: 1500ms, target_concurrency: 2 }
  - { name: high, duration: 1500ms, load_factor: 3.0 }
"#,
    );
    let t0 = Instant::now();
    let _ = run(config(4, 0.0, ""), gw.clone(), &sc, Duration::from_secs(3)).await;
    let low = starts_between(
        &gw,
        Duration::from_millis(400),
        Duration::from_millis(1400),
        t0,
    );
    let high = starts_between(
        &gw,
        Duration::from_millis(1900),
        Duration::from_millis(2900),
        t0,
    );
    // 2 users vs 12 users, ~2.5 requests per user per second
    assert!(low <= 8, "low phase: {low}");
    assert!(high >= 20, "high phase: {high}");
    assert!(gw.max_in_flight.load(Ordering::SeqCst) >= 10);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pause_event_stops_new_requests() {
    let gw = MockGateway::new(1, Duration::from_millis(10), 0);
    let sc = scenario(
        r#"
name: pause
duration: 3s
events:
  - { at: 1s, event: { type: pause }, duration: 1s }
"#,
    );
    let t0 = Instant::now();
    let _ = run(config(3, 0.05, ""), gw.clone(), &sc, Duration::from_secs(3)).await;
    let before = starts_between(
        &gw,
        Duration::from_millis(200),
        Duration::from_millis(900),
        t0,
    );
    let during = starts_between(
        &gw,
        Duration::from_millis(1100),
        Duration::from_millis(1900),
        t0,
    );
    let after = starts_between(
        &gw,
        Duration::from_millis(2100),
        Duration::from_millis(2900),
        t0,
    );
    assert!(before > 10, "{before}");
    assert_eq!(during, 0);
    assert!(after > 10, "{after}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn retries_follow_behavior_retry() {
    let gw = MockGateway::new(1, Duration::from_millis(1), 3);
    let sc = scenario("{ name: r, duration: 1s }");
    let extra = "      retry: { max_retries: 2, backoff: { type: fixed, delay_secs: 0.05 } }";
    let c = run(
        config(1, 5.0, extra),
        gw.clone(),
        &sc,
        Duration::from_secs(1),
    )
    .await;
    // One user, one turn in 1 s (think time 5 s): attempt, 2 retries, give up.
    assert_eq!(c.retries(), 2);
    assert_eq!(gw.calls.load(Ordering::SeqCst), 3);
    assert_eq!(c.get_errors_by_code().get(&429), Some(&3));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn abandon_rate_closes_streams_early() {
    let gw = MockGateway::new(600, Duration::ZERO, 0);
    let sc = scenario("{ name: a, duration: 1s }");
    let c = run(
        config(4, 0.0, "      abandon_rate: 1.0"),
        gw.clone(),
        &sc,
        Duration::from_secs(1),
    )
    .await;
    let m = c.get_response_metrics();
    assert!(m.request_count > 0);
    assert_eq!(c.abandoned(), m.success_count);
    assert_eq!(m.error_count, 0);
}
