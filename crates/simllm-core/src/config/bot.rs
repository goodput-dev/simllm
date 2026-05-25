use rand::RngExt; // rand 0.10: .random() moved from Rng to the RngExt trait
use serde::{Deserialize, Serialize};

use crate::distribution::Distribution;
use super::ConfigError;

/// Bot type configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BotConfig {
    pub name: String,
    pub weight: f64,
    pub prompt_set: String,
    #[serde(default)]
    pub turns: Option<Distribution>,
    #[serde(default)]
    pub output_len_tokens: Option<Distribution>,
    #[serde(default)]
    pub tool_call_rate: Option<f64>,
    #[serde(default)]
    pub structured_output_rate: Option<f64>,
    #[serde(default)]
    pub refusal_bias: Option<f64>,
}

impl BotConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.weight < 0.0 || self.weight > 1.0 {
            return Err(ConfigError::ValidationError(format!(
                "Bot '{}' weight must be between 0.0 and 1.0, got {}",
                self.name, self.weight
            )));
        }

        if let Some(ref turns) = self.turns {
            turns.validate()?;
        }

        if let Some(ref output_len) = self.output_len_tokens {
            output_len.validate()?;
        }

        if let Some(rate) = self.tool_call_rate {
            if !(0.0..=1.0).contains(&rate) {
                return Err(ConfigError::ValidationError(format!(
                    "Bot '{}' tool_call_rate must be between 0.0 and 1.0",
                    self.name
                )));
            }
        }

        if let Some(rate) = self.structured_output_rate {
            if !(0.0..=1.0).contains(&rate) {
                return Err(ConfigError::ValidationError(format!(
                    "Bot '{}' structured_output_rate must be between 0.0 and 1.0",
                    self.name
                )));
            }
        }

        Ok(())
    }
}

/// Weighted bot selector for traffic distribution
pub struct BotSelector {
    bots: Vec<BotConfig>,
    cumulative_weights: Vec<f64>,
}

impl BotSelector {
    pub fn new(bots: Vec<BotConfig>) -> Self {
        let mut cumulative = Vec::with_capacity(bots.len());
        let mut sum = 0.0;
        for bot in &bots {
            sum += bot.weight;
            cumulative.push(sum);
        }
        Self {
            bots,
            cumulative_weights: cumulative,
        }
    }

    /// Select a bot based on weighted probability
    pub fn select<R: rand::Rng>(&self, rng: &mut R) -> &BotConfig {
        let r: f64 = rng.random();
        for (i, &threshold) in self.cumulative_weights.iter().enumerate() {
            if r < threshold {
                return &self.bots[i];
            }
        }
        // Fallback to last bot
        self.bots.last().unwrap()
    }

    /// Get a bot by name
    pub fn get_by_name(&self, name: &str) -> Option<&BotConfig> {
        self.bots.iter().find(|b| b.name == name)
    }

    /// Get all bots
    pub fn bots(&self) -> &[BotConfig] {
        &self.bots
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand_chacha::ChaCha8Rng;

    #[test]
    fn test_bot_selector() {
        let bots = vec![
            BotConfig {
                name: "helpdesk".to_string(),
                weight: 0.5,
                prompt_set: "helpdesk".to_string(),
                turns: None,
                output_len_tokens: None,
                tool_call_rate: None,
                structured_output_rate: None,
                refusal_bias: None,
            },
            BotConfig {
                name: "tool_user".to_string(),
                weight: 0.5,
                prompt_set: "tool_calls".to_string(),
                turns: None,
                output_len_tokens: None,
                tool_call_rate: Some(0.6),
                structured_output_rate: None,
                refusal_bias: None,
            },
        ];

        let selector = BotSelector::new(bots);
        let mut rng = ChaCha8Rng::seed_from_u64(42);

        // Run multiple selections and verify distribution is roughly 50/50
        let mut counts = [0, 0];
        for _ in 0..1000 {
            let bot = selector.select(&mut rng);
            if bot.name == "helpdesk" {
                counts[0] += 1;
            } else {
                counts[1] += 1;
            }
        }

        // Allow 10% variance
        assert!(counts[0] > 400 && counts[0] < 600);
        assert!(counts[1] > 400 && counts[1] < 600);
    }
}
