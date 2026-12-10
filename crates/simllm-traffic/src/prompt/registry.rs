//! Prompt registry for managing and selecting prompts.

use rand::{Rng, RngExt};
use std::collections::HashMap;

use super::{
    builtin, PromptCategory, PromptConfig, PromptDefaults, PromptTemplate, ResolvedPrompt,
    VariableValues,
};
use crate::user::ChatMessage;

/// Registry of all available prompts
pub struct PromptRegistry {
    categories: HashMap<String, PromptCategory>,
    category_weights: Vec<(String, f64)>,
}

impl PromptRegistry {
    /// Create a new empty registry
    pub fn new() -> Self {
        Self {
            categories: HashMap::new(),
            category_weights: Vec::new(),
        }
    }

    /// Create from configuration
    pub fn from_config(config: &PromptConfig) -> Result<Self, PromptError> {
        let mut registry = Self::new();

        // Load builtins if requested
        if config.use_builtins {
            registry = Self::with_builtins();
        }

        // Load from files
        for file_path in &config.files {
            let content = std::fs::read_to_string(file_path).map_err(|e| {
                PromptError::LoadError(format!("Failed to read {}: {}", file_path, e))
            })?;

            let file_config: PromptFileConfig = serde_yaml::from_str(&content).map_err(|e| {
                PromptError::ParseError(format!("Failed to parse {}: {}", file_path, e))
            })?;

            for category in file_config.categories {
                registry.register_category(category);
            }
        }

        // Add inline categories
        for category in &config.categories {
            registry.register_category(category.clone());
        }

        Ok(registry)
    }

    /// Create with built-in prompt sets
    pub fn with_builtins() -> Self {
        let mut registry = Self::new();
        registry.register_category(builtin::coding_prompts());
        registry.register_category(builtin::writing_prompts());
        registry.register_category(builtin::qa_prompts());
        registry.register_category(builtin::analysis_prompts());
        registry
    }

    /// Register a prompt category
    pub fn register_category(&mut self, category: PromptCategory) {
        let total_weight: f64 = category.prompts.iter().map(|p| p.weight).sum();
        self.category_weights
            .push((category.name.clone(), total_weight));
        self.categories.insert(category.name.clone(), category);
    }

    /// Select a random prompt from specified categories
    pub fn select<R: Rng>(&self, rng: &mut R, categories: &[String]) -> Option<ResolvedPrompt> {
        // Filter to requested categories (or all if empty)
        let available: Vec<&PromptCategory> = if categories.is_empty() {
            self.categories.values().collect()
        } else {
            categories
                .iter()
                .filter_map(|name| self.categories.get(name))
                .collect()
        };

        if available.is_empty() {
            return None;
        }

        // Calculate total weight
        let total_weight: f64 = available
            .iter()
            .flat_map(|c| c.prompts.iter())
            .map(|p| p.weight)
            .sum();

        if total_weight <= 0.0 {
            return None;
        }

        // Weighted random selection
        let mut roll = rng.random::<f64>() * total_weight;

        for category in &available {
            for template in &category.prompts {
                roll -= template.weight;
                if roll <= 0.0 {
                    return Some(self.resolve_template(rng, category, template));
                }
            }
        }

        // Fallback to first prompt
        let first_cat = available.first()?;
        let first_prompt = first_cat.prompts.first()?;
        Some(self.resolve_template(rng, first_cat, first_prompt))
    }

    /// Resolve a template into a prompt
    fn resolve_template<R: Rng>(
        &self,
        rng: &mut R,
        category: &PromptCategory,
        template: &PromptTemplate,
    ) -> ResolvedPrompt {
        // Substitute variables
        let mut user_content = template.user.clone();

        for var in &template.variables {
            let value = self.resolve_variable(rng, var);
            user_content = user_content.replace(&format!("{{{}}}", var.name), &value);
        }

        // Build messages
        let mut messages = Vec::new();

        if let Some(ref system) = template.system {
            messages.push(ChatMessage::system(system.clone()));
        }

        messages.push(ChatMessage::user(user_content));

        ResolvedPrompt {
            system: template.system.clone(),
            messages,
            max_tokens: category.defaults.max_tokens,
            temperature: category.defaults.temperature,
            stream: category.defaults.stream.unwrap_or(true),
            category: category.name.clone(),
            template_id: template.id.clone(),
        }
    }

    /// Resolve a variable to a value
    fn resolve_variable<R: Rng>(&self, rng: &mut R, var: &super::VariableDefinition) -> String {
        match &var.values {
            VariableValues::List(values) => {
                if values.is_empty() {
                    return String::new();
                }
                let idx = rng.random_range(0..values.len());
                values[idx].clone()
            }
            VariableValues::File { path } => {
                // Try to load file, cache in real impl
                if let Ok(content) = std::fs::read_to_string(path) {
                    let lines: Vec<&str> = content.lines().collect();
                    if lines.is_empty() {
                        return String::new();
                    }
                    let idx = rng.random_range(0..lines.len());
                    lines[idx].to_string()
                } else {
                    String::new()
                }
            }
        }
    }

    /// Get a specific prompt by category/id
    pub fn get(&self, category: &str, id: &str) -> Option<&PromptTemplate> {
        self.categories
            .get(category)?
            .prompts
            .iter()
            .find(|p| p.id == id)
    }

    /// Get all category names
    pub fn categories(&self) -> Vec<&str> {
        self.categories.keys().map(|s| s.as_str()).collect()
    }
}

impl Default for PromptRegistry {
    fn default() -> Self {
        Self::with_builtins()
    }
}

/// Prompt file configuration (for loading from YAML)
#[derive(Debug, serde::Deserialize)]
struct PromptFileConfig {
    categories: Vec<PromptCategory>,
}

/// Prompt errors
#[derive(Debug, thiserror::Error)]
pub enum PromptError {
    #[error("Failed to load prompt file: {0}")]
    LoadError(String),

    #[error("Failed to parse prompt file: {0}")]
    ParseError(String),
}
