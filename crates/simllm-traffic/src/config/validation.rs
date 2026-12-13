//! Configuration validation.

use super::{ConfigError, TrafficConfig};

impl TrafficConfig {
    /// Validate the configuration
    pub fn validate(&self) -> Result<(), ConfigError> {
        // Validate personas
        if self.personas.is_empty() {
            return Err(ConfigError::ValidationError(
                "At least one persona must be defined".to_string(),
            ));
        }

        // Validate persona weights sum
        let total_weight: f64 = self.personas.iter().map(|p| p.weight).sum();
        if total_weight <= 0.0 {
            return Err(ConfigError::ValidationError(
                "Total persona weight must be positive".to_string(),
            ));
        }

        // Validate each persona
        for persona in &self.personas {
            persona.validate()?;
        }

        // Validate model selection
        if !self.model_selection.models.is_empty() {
            let total_weight: f64 = self.model_selection.models.iter().map(|m| m.weight).sum();
            if total_weight <= 0.0 {
                return Err(ConfigError::ValidationError(
                    "Total model weight must be positive".to_string(),
                ));
            }
        }

        // Validate gateway config
        self.gateway.validate()?;

        // Validate scenario if present
        if let Some(ref scenario) = self.scenario {
            scenario.validate()?;
        }

        Ok(())
    }
}

impl super::GatewayConfig {
    /// Validate gateway configuration
    pub fn validate(&self) -> Result<(), ConfigError> {
        use super::GatewayType;

        match self.gateway_type {
            GatewayType::Custom => {
                if self.url.is_none() {
                    return Err(ConfigError::ValidationError(
                        "Custom gateway requires 'url' to be set".to_string(),
                    ));
                }
            }
            GatewayType::UltraLLM => {
                if self.url.is_none() {
                    return Err(ConfigError::ValidationError(
                        "ultrallm gateway requires 'url' to be set (auto_start only runs LiteLLM)"
                            .to_string(),
                    ));
                }
            }
            GatewayType::LiteLLM | GatewayType::Direct => {
                // Either URL or auto_start should be provided
                if self.url.is_none() && self.auto_start.is_none() {
                    return Err(ConfigError::ValidationError(
                        "Gateway requires either 'url' or 'auto_start' configuration".to_string(),
                    ));
                }
            }
        }

        // Validate auto_start if present
        if let Some(ref auto_start) = self.auto_start {
            if auto_start.simllm_config.is_empty() {
                return Err(ConfigError::ValidationError(
                    "auto_start.simllm_config is required".to_string(),
                ));
            }

            if matches!(self.gateway_type, GatewayType::LiteLLM)
                && auto_start.litellm_config.is_none()
            {
                return Err(ConfigError::ValidationError(
                    "LiteLLM gateway requires auto_start.litellm_config".to_string(),
                ));
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty_personas_fails() {
        let config_str = r#"
gateway:
  gateway_type: direct
  url: http://localhost:8080
personas: []
"#;
        let result: Result<TrafficConfig, _> = config_str.parse();
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("At least one persona"));
    }

    #[test]
    fn test_custom_gateway_requires_url() {
        let config_str = r#"
gateway:
  gateway_type: custom
personas:
  - name: test
    weight: 1.0
    concurrent_users: 1
    behavior:
      think_time:
        type: fixed
        seconds: 1.0
"#;
        let result: Result<TrafficConfig, _> = config_str.parse();
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("url"));
    }
}
