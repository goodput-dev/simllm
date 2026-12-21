//! The dialect-independent core of every generating endpoint.
//!
//! A request is normalised into a [`GenSpec`]; [`admit`] applies auth, model
//! resolution, rate limits and fault injection; [`plan`] decides — up front and
//! deterministically for a seed — the text, tool calls, logprobs, usage and
//! timing of the answer; [`events`] replays that plan as a paced token stream.
//! Each dialect module only translates specs in and plans/events out.

pub mod embed;
pub mod fault;
pub mod fixtures;
pub mod logprobs;
pub mod otlp;
pub mod replay;
pub mod schema;
pub mod state;
pub mod util;

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use axum::http::{HeaderMap, HeaderValue};
use axum::response::Response;
use futures_util::Stream;
use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde_json::Value;

use simllm_core::config::{interpolate_drift_prob, BotConfig, DriftSignal, ProviderProfile};
use simllm_generator::{ContentGenerator, TimingCalculator};

pub use fault::Fault;
use logprobs::{LogprobContext, TokenLogprob};
use util::{tokenize, Fnv};

use crate::state::AppState;

/// Wire format of a request and its response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    OpenAI,
    Azure,
    Anthropic,
    Gemini,
    Bedrock,
    Cohere,
    Ollama,
}

impl Dialect {
    /// `gen_ai.provider.name` (OTel GenAI semantic conventions).
    pub fn provider(&self) -> &'static str {
        match self {
            Dialect::OpenAI => "openai",
            Dialect::Azure => "azure.ai.openai",
            Dialect::Anthropic => "anthropic",
            Dialect::Gemini => "gcp.gemini",
            Dialect::Bedrock => "aws.bedrock",
            Dialect::Cohere => "cohere",
            Dialect::Ollama => "ollama",
        }
    }
}

/// One conversation turn, flattened to text for counting, caching and matching.
#[derive(Debug, Clone, Default)]
pub struct Msg {
    pub role: String,
    pub text: String,
    /// Anthropic/Bedrock cache breakpoint on this turn.
    pub cache_mark: bool,
}

impl Msg {
    pub fn new(role: &str, text: impl Into<String>) -> Self {
        Self {
            role: role.to_string(),
            text: text.into(),
            cache_mark: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ToolDef {
    pub name: String,
    pub parameters: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ToolMode {
    Auto,
    None,
    Required,
    Named(String),
}

#[derive(Debug, Clone)]
pub enum Format {
    Text,
    JsonObject,
    JsonSchema(Value),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Effort {
    Minimal,
    Low,
    Medium,
    High,
}

impl Effort {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "minimal" | "none" => Some(Effort::Minimal),
            "low" => Some(Effort::Low),
            "medium" => Some(Effort::Medium),
            "high" | "xhigh" | "max" => Some(Effort::High),
            _ => None,
        }
    }
    fn default_tokens(&self) -> u32 {
        match self {
            Effort::Minimal => 0,
            Effort::Low => 128,
            Effort::Medium => 512,
            Effort::High => 2048,
        }
    }
}

/// A generation request in dialect-neutral form.
#[derive(Debug, Clone)]
pub struct GenSpec {
    /// `gen_ai.operation.name`: chat, text_completion, generate_content, ...
    pub op: &'static str,
    pub dialect: Dialect,
    pub model: String,
    pub messages: Vec<Msg>,
    /// Raw-text prompt (`/v1/completions`, Ollama generate): counted without
    /// chat-template overhead, and logprobs continue from the prompt tokens.
    pub raw_prompt: Option<String>,
    pub max_tokens: Option<u32>,
    pub seed: Option<u64>,
    pub n: u32,
    pub tools: Vec<ToolDef>,
    pub tool_mode: ToolMode,
    pub parallel_tool_calls: bool,
    pub format: Format,
    /// Top-k for logprobs; `Some(0)` means logprobs without alternatives.
    pub logprobs: Option<usize>,
    pub reasoning: Option<Effort>,
    pub reasoning_budget: Option<u32>,
    pub stop: Vec<String>,
    pub stream: bool,
    /// Extra input tokens (tool definitions, images) on top of the messages.
    pub extra_input_tokens: u32,
}

impl GenSpec {
    pub fn new(op: &'static str, dialect: Dialect, model: impl Into<String>) -> Self {
        Self {
            op,
            dialect,
            model: model.into(),
            messages: Vec::new(),
            raw_prompt: None,
            max_tokens: None,
            seed: None,
            n: 1,
            tools: Vec::new(),
            tool_mode: ToolMode::Auto,
            parallel_tool_calls: true,
            format: Format::Text,
            logprobs: None,
            reasoning: None,
            reasoning_budget: None,
            stop: Vec::new(),
            stream: false,
            extra_input_tokens: 0,
        }
    }

    fn last_is_tool_result(&self) -> bool {
        self.messages
            .last()
            .is_some_and(|m| m.role == "tool" || m.role == "tool_result")
    }

    /// Text of the last user turn (fixtures match on it; tools are picked from it).
    pub fn last_user_text(&self) -> &str {
        if let Some(p) = &self.raw_prompt {
            return p;
        }
        self.messages
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .map(|m| m.text.as_str())
            .unwrap_or("")
    }

    fn context_string(&self) -> String {
        let mut s = String::new();
        for m in &self.messages {
            s.push_str(&m.role);
            s.push('\u{1}');
            s.push_str(&m.text);
            s.push('\u{2}');
        }
        s
    }
}

/// Count prompt tokens like OpenAI's chat recipe: each message's tokens plus 4,
/// plus 3 to prime the reply.
pub fn count_messages(messages: &[Msg]) -> u32 {
    if messages.is_empty() {
        return 0;
    }
    messages
        .iter()
        .map(|m| util::count_tokens(&m.text) + 4)
        .sum::<u32>()
        + 3
}

// ---------------------------------------------------------------------------
// Admission
// ---------------------------------------------------------------------------

/// Rate-limit snapshot for response headers.
#[derive(Debug, Clone, Copy, Default)]
pub struct RateInfo {
    pub limit_requests: u32,
    pub remaining_requests: u32,
    pub limit_tokens: u32,
    pub remaining_tokens: u32,
    pub reset_secs: f64,
}

/// A request that passed admission: it has a profile, a seed and a tracker.
pub struct Admitted {
    pub state: AppState,
    pub profile: ProviderProfile,
    pub bot: BotConfig,
    pub dialect: Dialect,
    pub op: &'static str,
    /// The model name the client asked for (echoed back in responses).
    pub model: String,
    pub request_id: String,
    pub seed: u64,
    pub rng: ChaCha8Rng,
    pub rate: RateInfo,
    pub load: (f64, f64),
    pub forced: Forced,
    pub tracker: Tracker,
}

/// Behaviour forced by the `x-simllm-fault` request header.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Forced {
    pub abort: bool,
    pub refusal: bool,
    pub timeout: bool,
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

/// The API key a client sent, in any provider's convention.
fn presented_keys(headers: &HeaderMap, query_key: Option<&str>) -> Vec<String> {
    let mut keys = Vec::new();
    if let Some(a) = header(headers, "authorization") {
        if let Some(k) = a
            .strip_prefix("Bearer ")
            .or_else(|| a.strip_prefix("bearer "))
        {
            keys.push(k.trim().to_string());
        }
    }
    for h in ["x-api-key", "api-key", "x-goog-api-key"] {
        if let Some(k) = header(headers, h) {
            keys.push(k.trim().to_string());
        }
    }
    if let Some(k) = query_key {
        keys.push(k.to_string());
    }
    keys
}

fn has_sigv4(headers: &HeaderMap) -> bool {
    header(headers, "authorization").is_some_and(|a| a.starts_with("AWS4-HMAC-SHA256"))
}

/// Context passed from a handler into admission.
pub struct AdmitArgs<'a> {
    pub headers: &'a HeaderMap,
    pub query_key: Option<&'a str>,
    pub dialect: Dialect,
    pub op: &'static str,
    pub model: &'a str,
    /// Estimated tokens for rate limiting and the context-window check.
    pub tokens: u32,
    pub max_tokens: Option<u32>,
    pub seed: Option<u64>,
    /// Content used for `seed_from_request`.
    pub seed_material: &'a str,
}

/// Auth, model resolution, rate limits and injected faults.
pub fn admit(state: &AppState, a: AdmitArgs<'_>) -> Result<Admitted, (Fault, String)> {
    let request_id = util::new_id("req_");
    state.extras.total_requests.fetch_add(1, Ordering::Relaxed);
    let tracker = Tracker::start(state, a.dialect, a.op, a.model, &request_id);
    let fail = |mut tracker: Tracker, f: Fault, rid: &str| {
        tracker.fail(f.status);
        (f, rid.to_string())
    };

    // Auth: any key is fine unless server.api_keys is set. SigV4 is accepted
    // without verification.
    let keys = &state.config.server.api_keys;
    if !keys.is_empty()
        && !has_sigv4(a.headers)
        && !presented_keys(a.headers, a.query_key)
            .iter()
            .any(|k| keys.contains(k))
    {
        return Err(fail(tracker, Fault::unauthorized(), &request_id));
    }

    let profile = match state.resolve_profile(a.model) {
        Some(p) => p,
        None => return Err(fail(tracker, Fault::model_not_found(a.model), &request_id)),
    };
    let mut tracker = tracker;
    tracker.profile = profile.name.clone();
    tracker.pricing = profile.pricing.clone();

    let seed = a.seed.unwrap_or_else(|| {
        if state.config.server.seed_from_request {
            Fnv::new()
                .u64(state.config.server.seed.unwrap_or(0))
                .str(a.model)
                .str(a.seed_material)
                .finish()
        } else {
            state.next_seed()
        }
    });
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let bot = state.select_bot_with(&mut rng);
    tracker.bot = bot.name.clone();

    // Context window
    if let Some(window) = profile.context_window {
        let want = a.tokens + a.max_tokens.unwrap_or(0);
        if want > window {
            let f = Fault::bad_request(format!(
                "This model's maximum context length is {window} tokens. However, you requested {want} tokens ({} in the messages, {} in the completion). Please reduce the length of the messages or completion.",
                a.tokens,
                a.max_tokens.unwrap_or(0)
            ))
            .param("messages")
            .code("context_length_exceeded");
            return Err(fail(tracker, f, &request_id));
        }
    }

    // Rate limits (headers always; 429 when enforced)
    let rate = match state.extras.rate_check(&profile, a.tokens) {
        Ok(r) => r,
        Err(retry) => {
            let mut f = Fault::injected(429);
            f.retry_after = Some(retry);
            f.message = format!(
                "Rate limit reached for {} on requests or tokens per minute. Please try again in {retry}s.",
                profile.name
            );
            return Err(fail(tracker, f, &request_id));
        }
    };

    // Forced faults via header
    let mut forced = Forced::default();
    if let Some(v) = header(a.headers, "x-simllm-fault") {
        for part in v.split(',').map(str::trim) {
            match part {
                "abort" => forced.abort = true,
                "refusal" => forced.refusal = true,
                "timeout" => forced.timeout = true,
                code => {
                    if let Ok(c) = code.parse::<u16>() {
                        if (400..600).contains(&c) {
                            return Err(fail(tracker, Fault::injected(c), &request_id));
                        }
                    }
                }
            }
        }
    }

    // Probabilistic faults from the profile, with load drift.
    let load = (state.current_rps(), state.load_tracker.queue_depth() as f64);
    if let Some(errors) = &profile.errors {
        for (code, e) in errors.http.all() {
            let drift = e
                .drift
                .as_ref()
                .map(|d| {
                    let x = match d.signal {
                        DriftSignal::Rps => load.0,
                        DriftSignal::QueueDepth => load.1,
                    };
                    interpolate_drift_prob(&d.points, x)
                })
                .unwrap_or(0.0);
            if rng.random::<f64>() < e.base_prob + drift {
                return Err(fail(tracker, Fault::injected(code), &request_id));
            }
        }
    }

    Ok(Admitted {
        state: state.clone(),
        profile,
        bot,
        dialect: a.dialect,
        op: a.op,
        model: a.model.to_string(),
        request_id,
        seed,
        rng,
        rate,
        load,
        forced,
        tracker,
    })
}

impl Admitted {
    pub fn timing(&self) -> TimingCalculator<'_> {
        TimingCalculator::with_signals(&self.profile, self.load.0, self.load.1)
    }

    /// Wait out the time to first token; fails with 504 when the profile's
    /// timeout fires (after the wait, like a real upstream timeout). With
    /// `errors.timeout.hang_ms` set, it first holds the request that long.
    pub async fn wait_first_token(&mut self) -> Result<f64, Fault> {
        let timing = TimingCalculator::with_signals(&self.profile, self.load.0, self.load.1);
        let ttft = timing.sample_ttft(&mut self.rng);
        let timeout = timing.should_timeout(&mut self.rng, ttft) || self.forced.timeout;
        sleep_ms(ttft).await;
        self.tracker.ttft_ms = ttft;
        if timeout {
            let hang = self
                .profile
                .errors
                .as_ref()
                .and_then(|e| e.timeout.as_ref())
                .and_then(|t| t.hang_ms);
            if let Some(h) = hang {
                sleep_ms(h).await;
            }
            self.tracker.fail(504);
            return Err(Fault::injected(504));
        }
        Ok(ttft)
    }

    /// Add rate-limit and request-id headers in this dialect's convention.
    pub fn decorate(&self, resp: &mut Response) {
        decorate(resp, self.dialect, &self.rate, &self.request_id);
    }

    /// Fail after admission (records the error) and render it.
    pub fn fail(mut self, f: Fault) -> Response {
        self.tracker.fail(f.status);
        let mut r = f.render(self.dialect, &self.request_id);
        self.decorate(&mut r);
        r
    }
}

pub fn decorate(resp: &mut Response, dialect: Dialect, rate: &RateInfo, request_id: &str) {
    let h = resp.headers_mut();
    let mut set = |k: &'static str, v: String| {
        if let Ok(v) = HeaderValue::from_str(&v) {
            h.insert(k, v);
        }
    };
    match dialect {
        Dialect::OpenAI | Dialect::Azure => {
            set("x-request-id", request_id.to_string());
            if rate.limit_requests > 0 {
                set(
                    "x-ratelimit-limit-requests",
                    rate.limit_requests.to_string(),
                );
                set(
                    "x-ratelimit-remaining-requests",
                    rate.remaining_requests.to_string(),
                );
                set(
                    "x-ratelimit-reset-requests",
                    format!("{:.0}s", rate.reset_secs.ceil()),
                );
                set("x-ratelimit-limit-tokens", rate.limit_tokens.to_string());
                set(
                    "x-ratelimit-remaining-tokens",
                    rate.remaining_tokens.to_string(),
                );
                set(
                    "x-ratelimit-reset-tokens",
                    format!("{:.0}s", rate.reset_secs.ceil()),
                );
            }
        }
        Dialect::Anthropic => {
            set("request-id", request_id.to_string());
            if rate.limit_requests > 0 {
                let reset = (chrono::Utc::now()
                    + chrono::Duration::milliseconds((rate.reset_secs * 1000.0) as i64))
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
                set(
                    "anthropic-ratelimit-requests-limit",
                    rate.limit_requests.to_string(),
                );
                set(
                    "anthropic-ratelimit-requests-remaining",
                    rate.remaining_requests.to_string(),
                );
                set("anthropic-ratelimit-requests-reset", reset.clone());
                for kind in ["tokens", "input-tokens", "output-tokens"] {
                    let (l, r) = (
                        rate.limit_tokens.to_string(),
                        rate.remaining_tokens.to_string(),
                    );
                    match kind {
                        "tokens" => {
                            set("anthropic-ratelimit-tokens-limit", l);
                            set("anthropic-ratelimit-tokens-remaining", r);
                            set("anthropic-ratelimit-tokens-reset", reset.clone());
                        }
                        "input-tokens" => {
                            set("anthropic-ratelimit-input-tokens-limit", l);
                            set("anthropic-ratelimit-input-tokens-remaining", r);
                            set("anthropic-ratelimit-input-tokens-reset", reset.clone());
                        }
                        _ => {
                            set("anthropic-ratelimit-output-tokens-limit", l);
                            set("anthropic-ratelimit-output-tokens-remaining", r);
                            set("anthropic-ratelimit-output-tokens-reset", reset.clone());
                        }
                    }
                }
            }
        }
        Dialect::Bedrock => set("x-amzn-requestid", request_id.to_string()),
        Dialect::Cohere => set("x-request-id", request_id.to_string()),
        Dialect::Gemini | Dialect::Ollama => {}
    }
}

/// Render a fault that happened before admission produced an `Admitted`.
pub fn reject(dialect: Dialect, (f, request_id): (Fault, String)) -> Response {
    let mut r = f.render(dialect, &request_id);
    let h = r.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&request_id) {
        match dialect {
            Dialect::Anthropic => {
                h.insert("request-id", v);
            }
            Dialect::Bedrock => {
                h.insert("x-amzn-requestid", v);
            }
            Dialect::OpenAI | Dialect::Azure | Dialect::Cohere => {
                h.insert("x-request-id", v);
            }
            _ => {}
        }
    }
    r
}

pub async fn sleep_ms(ms: f64) {
    if ms > 0.0 {
        tokio::time::sleep(Duration::from_micros((ms * 1000.0) as u64)).await;
    }
}

// ---------------------------------------------------------------------------
// Planning
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finish {
    Stop,
    Length,
    ToolCalls,
    StopSequence,
}

#[derive(Debug, Clone)]
pub struct ToolCallPlan {
    pub id: String,
    pub name: String,
    /// JSON-encoded arguments.
    pub arguments: String,
}

impl ToolCallPlan {
    pub fn args_value(&self) -> Value {
        serde_json::from_str(&self.arguments).unwrap_or(Value::Object(Default::default()))
    }
}

/// Everything one choice will say, decided before any byte is sent.
#[derive(Debug, Clone)]
pub struct ChoicePlan {
    pub reasoning: Vec<String>,
    pub text: Vec<String>,
    pub logprobs: Option<Vec<TokenLogprob>>,
    pub tool_calls: Vec<ToolCallPlan>,
    pub finish: Finish,
    pub stop_sequence: Option<String>,
    pub refusal: Option<String>,
    /// Streams stop after this many text tokens without finishing.
    pub abort_after: Option<usize>,
}

impl ChoicePlan {
    pub fn text_string(&self) -> String {
        self.text.concat()
    }
    pub fn reasoning_string(&self) -> String {
        self.reasoning.concat()
    }
    pub fn tool_tokens(&self) -> u32 {
        self.tool_calls
            .iter()
            .map(|t| util::count_tokens(&t.arguments) + util::count_tokens(&t.name) + 3)
            .sum()
    }
    /// Visible output tokens (text or refusal, plus tool calls).
    pub fn output_tokens(&self) -> u32 {
        let refusal = self.refusal.as_deref().map(util::count_tokens).unwrap_or(0);
        self.text.len() as u32 + self.tool_tokens() + refusal
    }
    pub fn reasoning_tokens(&self) -> u32 {
        self.reasoning.len() as u32
    }
}

/// Token accounting for a response.
#[derive(Debug, Clone, Copy, Default)]
pub struct Usage {
    /// All prompt tokens, cached ones included.
    pub input: u32,
    /// Prompt tokens read from the prefix cache.
    pub cached: u32,
    /// Prompt tokens written to the cache (Anthropic/Bedrock explicit caching).
    pub cache_write: u32,
    /// Visible output tokens.
    pub output: u32,
    pub reasoning: u32,
}

impl Usage {
    /// Completion tokens as OpenAI counts them (reasoning included).
    pub fn completion(&self) -> u32 {
        self.output + self.reasoning
    }
    pub fn total(&self) -> u32 {
        self.input + self.completion()
    }
}

/// A planned response.
pub struct Prepared {
    pub adm: Admitted,
    pub spec: GenSpec,
    pub choices: Vec<ChoicePlan>,
    pub input_tokens: u32,
    pub cached_tokens: u32,
    pub cache_write_tokens: u32,
    pub ttft_ms: f64,
    pub created: u64,
}

impl Prepared {
    pub fn usage(&self) -> Usage {
        Usage {
            input: self.input_tokens,
            cached: self.cached_tokens,
            cache_write: self.cache_write_tokens,
            output: self.choices.iter().map(|c| c.output_tokens()).sum(),
            reasoning: self.choices.iter().map(|c| c.reasoning_tokens()).sum(),
        }
    }

    /// Usage after a stream that emitted `emitted` text tokens of choice 0.
    pub fn usage_emitted(&self, emitted: usize) -> Usage {
        let mut u = self.usage();
        if let Some(c) = self.choices.first() {
            if c.abort_after.is_some() {
                u.output = emitted as u32;
            }
        }
        u
    }

    /// Sleep for the generation time of a non-streamed response (all choices
    /// are generated in parallel, so the longest one counts).
    pub async fn wait_generation(&mut self) {
        let mut rng = ChaCha8Rng::seed_from_u64(self.adm.seed ^ 0x17);
        let timing =
            TimingCalculator::with_signals(&self.adm.profile, self.adm.load.0, self.adm.load.1);
        let units = self
            .choices
            .iter()
            .map(|c| c.reasoning.len() + c.text.len() + c.tool_calls.len() * 3)
            .max()
            .unwrap_or(0);
        let total: f64 = (0..units).map(|_| timing.sample_itl(&mut rng)).sum();
        self.adm.tracker.itl_ms = if units > 0 { total / units as f64 } else { 0.0 };
        sleep_ms(total).await;
    }

    /// Record a completed response in metrics and traces.
    pub fn complete(&mut self, usage: Usage, aborted: bool) {
        let finish: Vec<&'static str> = self
            .choices
            .iter()
            .map(|c| match c.finish {
                Finish::Stop | Finish::StopSequence => "stop",
                Finish::Length => "length",
                Finish::ToolCalls => "tool_calls",
            })
            .collect();
        self.adm.tracker.finish_reasons = finish;
        // Streamed responses: the measured mean gap between generated units
        // (non-streamed ones set it in wait_generation).
        if self.adm.tracker.itl_ms == 0.0 && self.spec.stream {
            let units = usage.output + usage.reasoning;
            if units > 1 {
                let gen_ms = self.adm.tracker.start.elapsed().as_secs_f64() * 1000.0
                    - self.adm.tracker.ttft_ms;
                self.adm.tracker.itl_ms = (gen_ms / (units - 1) as f64).max(0.0);
            }
        }
        self.adm.tracker.complete(usage, aborted);
    }

    pub fn decorate(&self, resp: &mut Response) {
        self.adm.decorate(resp);
    }

    /// The model string to put in responses.
    pub fn model(&self) -> &str {
        &self.adm.model
    }
}

/// Decide the response. Also waits for the first token (TTFT), so callers
/// return headers only when the upstream would.
pub async fn plan(mut adm: Admitted, spec: GenSpec) -> Result<Prepared, Response> {
    // Prompt accounting and prefix caching
    let (input_tokens, prefix_tokens) = match &spec.raw_prompt {
        Some(p) => (util::count_tokens(p), Vec::new()),
        None => {
            let mut acc = 0u32;
            let mut prefixes = Vec::new();
            for m in &spec.messages {
                acc += util::count_tokens(&m.text) + 4;
                prefixes.push(acc);
            }
            (count_messages(&spec.messages), prefixes)
        }
    };
    let overhead = if spec.raw_prompt.is_some() {
        0
    } else {
        adm.profile.tokens.input_overhead_tokens
    };
    let input_tokens = input_tokens + spec.extra_input_tokens + overhead;
    let (cached_tokens, cache_write_tokens) =
        adm.state
            .extras
            .prefix_cache(&adm.profile, &spec, &prefix_tokens);
    adm.tracker.input_tokens = input_tokens;

    // Refusal (with bot bias) is decided before waiting, like the other faults.
    let refuse = adm.forced.refusal || {
        let bias = adm.bot.refusal_bias;
        let timing = adm.timing();
        let mut rng = adm.rng.clone();
        let r = timing.should_refuse(&mut rng, bias);
        adm.rng = rng;
        r
    };

    let fixture = adm.state.extras.fixtures.find(&spec, &adm.state);

    let ttft = match adm.wait_first_token().await {
        Ok(t) => t,
        Err(f) => {
            let mut r = f.render(adm.dialect, &adm.request_id);
            adm.decorate(&mut r);
            return Err(r);
        }
    };

    if let Some(fx) = &fixture {
        if let Some(err) = &fx.error {
            let mut f = Fault::injected(err.status);
            if let Some(m) = &err.message {
                f.message = m.clone();
            }
            return Err(adm.fail(f));
        }
    }

    let mut choices = Vec::new();
    for i in 0..spec.n.max(1) {
        let mut rng = if i == 0 {
            adm.rng.clone()
        } else {
            ChaCha8Rng::seed_from_u64(adm.seed.wrapping_add(i as u64 * 0x9E37_79B9))
        };
        let choice = match &fixture {
            Some(fx) => fx.plan(&spec, &mut rng),
            None => plan_choice(&adm, &spec, &mut rng, refuse),
        };
        choices.push(choice);
    }
    // Logprobs
    if let Some(k) = spec.logprobs {
        for c in &mut choices {
            let mut ctx = match &spec.raw_prompt {
                Some(p) => {
                    let mut ctx = LogprobContext::for_text(&adm.profile.name);
                    for t in tokenize(p) {
                        ctx.push(t);
                    }
                    ctx
                }
                None => LogprobContext::new(&adm.profile.name, &spec.context_string()),
            };
            c.logprobs = Some(c.text.iter().map(|t| ctx.next(t, k)).collect());
        }
    }

    Ok(Prepared {
        adm,
        spec,
        choices,
        input_tokens,
        cached_tokens,
        cache_write_tokens,
        ttft_ms: ttft,
        created: util::now_secs(),
    })
}

fn plan_choice(adm: &Admitted, spec: &GenSpec, rng: &mut ChaCha8Rng, refuse: bool) -> ChoicePlan {
    let timing = adm.timing();
    let content = ContentGenerator::new();
    let mut plan = ChoicePlan {
        reasoning: Vec::new(),
        text: Vec::new(),
        logprobs: None,
        tool_calls: Vec::new(),
        finish: Finish::Stop,
        stop_sequence: None,
        refusal: None,
        abort_after: None,
    };

    // Reasoning tokens
    let reasoning_on = spec.reasoning.is_some()
        || spec.reasoning_budget.is_some()
        || adm.profile.reasoning.as_ref().is_some_and(|r| r.always);
    if reasoning_on {
        let mut n = match adm
            .profile
            .reasoning
            .as_ref()
            .and_then(|r| r.tokens.as_ref())
        {
            Some(d) => d.sample_u32(rng),
            None => spec.reasoning.unwrap_or(Effort::Medium).default_tokens(),
        };
        if let Some(b) = spec.reasoning_budget {
            n = n.min(b);
        }
        if n > 0 {
            let text = content.generate(rng, n);
            plan.reasoning = tokenize(&text)
                .into_iter()
                .take(n as usize)
                .map(String::from)
                .collect();
        }
    }

    if refuse {
        plan.refusal = Some(content.generate_refusal(rng));
        return plan;
    }

    // Tool calls
    let wants_tools = !spec.tools.is_empty()
        && match &spec.tool_mode {
            ToolMode::None => false,
            ToolMode::Required | ToolMode::Named(_) => true,
            ToolMode::Auto => {
                !spec.last_is_tool_result()
                    && rng.random::<f64>() < adm.bot.tool_call_rate.unwrap_or(1.0)
            }
        };
    if wants_tools {
        let chosen: Vec<&ToolDef> = match &spec.tool_mode {
            ToolMode::Named(n) => spec.tools.iter().filter(|t| &t.name == n).collect(),
            _ => {
                let user = spec.last_user_text().to_lowercase();
                let mentioned: Vec<&ToolDef> = spec
                    .tools
                    .iter()
                    .filter(|t| user.contains(&t.name.to_lowercase()))
                    .collect();
                if mentioned.is_empty() {
                    let i = rng.random_range(0..spec.tools.len());
                    vec![&spec.tools[i]]
                } else if spec.parallel_tool_calls {
                    mentioned
                } else {
                    vec![mentioned[0]]
                }
            }
        };
        if !chosen.is_empty() {
            plan.tool_calls = chosen
                .into_iter()
                .map(|t| ToolCallPlan {
                    id: format!("call_{}", &util::new_id("")[..24]),
                    name: t.name.clone(),
                    arguments: serde_json::to_string(&schema::sample(&t.parameters))
                        .unwrap_or_else(|_| "{}".into()),
                })
                .collect();
            plan.finish = if matches!(spec.tool_mode, ToolMode::Named(_))
                && spec.dialect == Dialect::OpenAI
            {
                Finish::Stop
            } else {
                Finish::ToolCalls
            };
            return plan;
        }
    }

    // Text
    let sampled = adm.profile.tokens.output_len_tokens.sample_u32(rng).max(1);
    let (budget, limited) = match spec.max_tokens {
        Some(max) if sampled > max => (max, true),
        _ => (sampled, false),
    };
    let text = match &spec.format {
        Format::Text => match timing.select_degrade_mode(rng) {
            Some(mode) => content.generate_degraded(rng, &mode, budget),
            None => content.generate(rng, budget),
        },
        f => {
            if timing.should_invalid_json(rng) {
                content.generate_invalid_json(rng)
            } else {
                let v = match f {
                    Format::JsonSchema(s) => schema::sample(s),
                    _ => serde_json::json!({"result": content.generate(rng, budget.min(24))}),
                };
                serde_json::to_string(&v).unwrap_or_default()
            }
        }
    };
    // A raw-text continuation starts with a space, so prompt + completion
    // tokenizes back into exactly the prompt tokens followed by these.
    let text = match &spec.raw_prompt {
        Some(p) if !p.is_empty() && !p.ends_with(char::is_whitespace) => format!(" {text}"),
        _ => text,
    };
    let mut tokens: Vec<String> = tokenize(&text).into_iter().map(String::from).collect();
    let mut finish = Finish::Stop;
    if tokens.len() > budget as usize {
        tokens.truncate(budget as usize);
    }
    if limited {
        finish = Finish::Length;
    }
    // Stop sequences: cut before the earliest match.
    if !spec.stop.is_empty() {
        let joined = tokens.concat();
        if let Some((pos, s)) = spec
            .stop
            .iter()
            .filter(|s| !s.is_empty())
            .filter_map(|s| joined.find(s.as_str()).map(|p| (p, s.clone())))
            .min_by_key(|(p, _)| *p)
        {
            let kept = &joined[..pos];
            tokens = tokenize(kept).into_iter().map(String::from).collect();
            finish = Finish::StopSequence;
            plan.stop_sequence = Some(s);
        }
    }
    plan.text = tokens;
    plan.finish = finish;

    // Mid-stream abort (streaming only)
    if spec.stream {
        let abort = if adm.forced.abort {
            Some(((plan.text.len() / 2).max(1)) as u32)
        } else {
            timing.should_abort_stream(rng, plan.text.len() as u32)
        };
        plan.abort_after = abort.map(|a| (a as usize).min(plan.text.len()));
    }
    plan
}

// ---------------------------------------------------------------------------
// Streaming
// ---------------------------------------------------------------------------

/// One paced unit of a streamed answer.
#[derive(Debug, Clone)]
pub enum Ev {
    Reasoning(String),
    Text {
        index: usize,
        token: String,
        logprob: Option<TokenLogprob>,
    },
    ToolStart {
        index: usize,
        id: String,
        name: String,
    },
    ToolArgs {
        index: usize,
        delta: String,
    },
    ToolEnd {
        index: usize,
    },
}

/// Split JSON arguments into a few streamed fragments.
pub fn arg_chunks(args: &str) -> Vec<String> {
    let chars: Vec<char> = args.chars().collect();
    if chars.len() <= 8 {
        return vec![args.to_string()];
    }
    let size = chars.len().div_ceil(3);
    chars.chunks(size).map(|c| c.iter().collect()).collect()
}

/// Replay a choice as timed events (inter-token latency between each).
pub fn events(p: &Prepared, choice: usize) -> impl Stream<Item = Ev> + Send + 'static {
    let plan = p.choices[choice].clone();
    let profile = p.adm.profile.clone();
    let load = p.adm.load;
    let seed = p.adm.seed ^ 0x17 ^ choice as u64;
    async_stream::stream! {
        let timing = TimingCalculator::with_signals(&profile, load.0, load.1);
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        let mut first = true;
        macro_rules! pace {
            () => {
                if !first {
                    sleep_ms(timing.sample_itl(&mut rng)).await;
                }
                first = false;
            };
        }
        for r in &plan.reasoning {
            pace!();
            yield Ev::Reasoning(r.clone());
        }
        let limit = plan.abort_after.unwrap_or(plan.text.len());
        for (i, t) in plan.text.iter().take(limit).enumerate() {
            pace!();
            let logprob = plan.logprobs.as_ref().and_then(|l| l.get(i).cloned());
            yield Ev::Text { index: i, token: t.clone(), logprob };
        }
        if plan.abort_after.is_some() {
            return;
        }
        for (i, tc) in plan.tool_calls.iter().enumerate() {
            pace!();
            yield Ev::ToolStart { index: i, id: tc.id.clone(), name: tc.name.clone() };
            for chunk in arg_chunks(&tc.arguments) {
                pace!();
                yield Ev::ToolArgs { index: i, delta: chunk };
            }
            yield Ev::ToolEnd { index: i };
        }
    }
}

// ---------------------------------------------------------------------------
// Tracking
// ---------------------------------------------------------------------------

/// Per-request bookkeeping: in-flight count, Prometheus metrics, the request
/// counter and the GenAI trace. Records exactly once, on completion, failure
/// or drop (a client that disconnects mid-stream counts as aborted).
pub struct Tracker {
    state: AppState,
    pub dialect: Dialect,
    pub op: &'static str,
    pub model: String,
    pub request_id: String,
    pub profile: String,
    pub bot: String,
    pub pricing: Option<simllm_core::config::PricingConfig>,
    pub start: Instant,
    pub start_wall: std::time::SystemTime,
    pub ttft_ms: f64,
    pub itl_ms: f64,
    pub input_tokens: u32,
    pub finish_reasons: Vec<&'static str>,
    pub stream: bool,
    done: bool,
}

impl Tracker {
    pub fn start(
        state: &AppState,
        dialect: Dialect,
        op: &'static str,
        model: &str,
        rid: &str,
    ) -> Self {
        state.load_tracker.record_request();
        simllm_telemetry::inc_active_requests();
        Self {
            state: state.clone(),
            dialect,
            op,
            model: model.to_string(),
            request_id: rid.to_string(),
            profile: "unknown".into(),
            bot: "none".into(),
            pricing: None,
            start: Instant::now(),
            start_wall: std::time::SystemTime::now(),
            ttft_ms: 0.0,
            itl_ms: 0.0,
            input_tokens: 0,
            finish_reasons: Vec::new(),
            stream: false,
            done: false,
        }
    }

    fn finish(&mut self) -> bool {
        if self.done {
            return false;
        }
        self.done = true;
        self.state.load_tracker.request_complete();
        simllm_telemetry::dec_active_requests();
        true
    }

    pub fn fail(&mut self, status: u16) {
        if !self.finish() {
            return;
        }
        let latency = self.start.elapsed().as_secs_f64() * 1000.0;
        simllm_telemetry::record_request(
            &self.profile,
            &self.bot,
            &self.model,
            self.input_tokens,
            0,
            0.0,
            0.0,
            0.0,
            Some(status),
            false,
            latency,
        );
        self.emit(
            Usage {
                input: self.input_tokens,
                ..Default::default()
            },
            Some(status),
            false,
        );
    }

    pub fn complete(&mut self, usage: Usage, aborted: bool) {
        if !self.finish() {
            return;
        }
        let latency = self.start.elapsed().as_secs_f64() * 1000.0;
        let cost = self
            .pricing
            .as_ref()
            .map(|p| p.calculate_cost(usage.input, usage.completion()))
            .unwrap_or(0.0);
        simllm_telemetry::record_request(
            &self.profile,
            &self.bot,
            &self.model,
            usage.input,
            usage.completion(),
            self.ttft_ms,
            self.itl_ms,
            cost,
            None,
            aborted,
            latency,
        );
        self.emit(usage, None, aborted);
    }

    fn emit(&self, usage: Usage, error: Option<u16>, aborted: bool) {
        if let Some(sink) = &self.state.extras.genai {
            sink.record(state::GenAiRecord {
                provider: self.dialect.provider(),
                op: self.op,
                model: self.model.clone(),
                response_model: self.profile.clone(),
                request_id: self.request_id.clone(),
                start: self.start_wall,
                duration: self.start.elapsed(),
                ttft_ms: self.ttft_ms,
                usage,
                finish_reasons: self.finish_reasons.clone(),
                error,
                aborted,
                stream: self.stream,
            });
        }
    }
}

impl Drop for Tracker {
    fn drop(&mut self) {
        if !self.done {
            // Dropped mid-flight: the client went away.
            let usage = Usage {
                input: self.input_tokens,
                ..Default::default()
            };
            self.complete(usage, true);
        }
    }
}

/// Shared helper: request JSON body or a dialect-specific 400.
///
/// Bodies are parsed by axum's JSON body parser into an untyped
/// `serde_json::Value` (no polymorphic or typed deserialization; serde_json's
/// recursion limit applies) and the router caps body size.
pub fn parse_json(dialect: Dialect, body: &[u8]) -> Result<Value, Response> {
    match axum::Json::<Value>::from_bytes(body) {
        Ok(axum::Json(v)) if v.is_object() => Ok(v),
        Ok(_) => Err(Fault::bad_request("Request body must be a JSON object.").render(dialect, "")),
        Err(e) => Err(Fault::bad_request(format!(
            "We could not parse the JSON body of your request. ({})",
            e.body_text()
        ))
        .render(dialect, "")),
    }
}
