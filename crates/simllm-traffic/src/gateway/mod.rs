//! Gateway abstraction for LLM routing.

mod direct;
mod litellm;
mod r#trait;

use std::sync::Arc;

pub use direct::DirectGateway;
pub use litellm::LiteLLMGateway;
pub use r#trait::*;

use crate::config::{GatewayConfig, GatewayType};

/// Build the gateway client described by `config`.
pub fn build_gateway(config: &GatewayConfig) -> Arc<dyn Gateway> {
    let url = config.effective_url();
    match config.gateway_type {
        GatewayType::LiteLLM => {
            let api_key = config.api_key.clone();
            tracing::info!(url = %url, has_api_key = api_key.is_some(), "Creating LiteLLM gateway");
            Arc::new(LiteLLMGateway::new(url, api_key))
        }
        GatewayType::Direct | GatewayType::Custom => {
            tracing::info!(url = %url, "Creating direct gateway");
            Arc::new(DirectGateway::new(url))
        }
    }
}

/// Human-readable name of what the generator talks to, for dashboards:
/// `LiteLLM`, `direct` or `custom`, with the host and port of the URL.
pub fn target_label(config: &GatewayConfig) -> String {
    let kind = match config.gateway_type {
        GatewayType::LiteLLM => "LiteLLM",
        GatewayType::Direct => "direct",
        GatewayType::Custom => "custom",
    };
    let url = config.effective_url();
    let host = url
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(&url)
        .split('/')
        .next()
        .unwrap_or_default();
    if host.is_empty() {
        kind.to_string()
    } else {
        format!("{kind} @ {host}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(t: GatewayType, url: &str) -> GatewayConfig {
        GatewayConfig {
            gateway_type: t,
            url: Some(url.to_string()),
            api_key: None,
            auto_start: None,
            health_check: Default::default(),
        }
    }

    #[test]
    fn labels_name_the_actual_target() {
        assert_eq!(
            target_label(&cfg(GatewayType::Direct, "http://127.0.0.1:8080")),
            "direct @ 127.0.0.1:8080"
        );
        assert_eq!(
            target_label(&cfg(GatewayType::LiteLLM, "https://gw.example.com/v1")),
            "LiteLLM @ gw.example.com"
        );
        assert_eq!(
            target_label(&cfg(GatewayType::Custom, "http://h:1")),
            "custom @ h:1"
        );
    }
}
