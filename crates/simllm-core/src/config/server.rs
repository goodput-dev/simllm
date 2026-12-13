use serde::{Deserialize, Serialize};

/// Server configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ServerConfig {
    pub listen: String,
    #[serde(default)]
    pub seed: Option<u64>,
    /// Derive each request's seed from its content (model + prompt) instead of
    /// arrival order, so the same request always gets the same answer.
    #[serde(default)]
    pub seed_from_request: bool,
    /// When non-empty, requests must present one of these keys (Authorization
    /// Bearer, x-api-key, api-key, x-goog-api-key or ?key=); others get a 401.
    #[serde(default)]
    pub api_keys: Vec<String>,
    /// Unknown model names get a 404 instead of falling back to the first profile.
    #[serde(default)]
    pub strict_models: bool,
    /// YAML file of request matchers and canned responses (see docs/fixtures.md).
    #[serde(default)]
    pub fixtures: Option<String>,
    /// JSON Lines recording from `simllm proxy --record`; matching requests
    /// get the recorded response (see docs/replay.md).
    #[serde(default)]
    pub replay: Option<String>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            listen: "0.0.0.0:8080".to_string(),
            seed: None,
            seed_from_request: false,
            api_keys: Vec::new(),
            strict_models: false,
            fixtures: None,
            replay: None,
        }
    }
}
