use rand::{Rng, RngExt};

/// Content generator for synthetic responses
pub struct ContentGenerator {
    /// Word pool for generating content
    word_pool: Vec<&'static str>,
}

impl Default for ContentGenerator {
    fn default() -> Self {
        Self::new()
    }
}

impl ContentGenerator {
    pub fn new() -> Self {
        Self {
            word_pool: vec![
                "the",
                "a",
                "is",
                "are",
                "was",
                "were",
                "be",
                "been",
                "being",
                "have",
                "has",
                "had",
                "do",
                "does",
                "did",
                "will",
                "would",
                "could",
                "should",
                "may",
                "might",
                "must",
                "shall",
                "can",
                "need",
                "dare",
                "ought",
                "used",
                "to",
                "and",
                "but",
                "or",
                "nor",
                "for",
                "yet",
                "so",
                "in",
                "on",
                "at",
                "by",
                "with",
                "about",
                "against",
                "between",
                "into",
                "through",
                "during",
                "before",
                "after",
                "above",
                "below",
                "from",
                "up",
                "down",
                "out",
                "off",
                "over",
                "under",
                "again",
                "further",
                "then",
                "once",
                "here",
                "there",
                "when",
                "where",
                "why",
                "how",
                "all",
                "each",
                "every",
                "both",
                "few",
                "more",
                "most",
                "other",
                "some",
                "such",
                "no",
                "not",
                "only",
                "own",
                "same",
                "than",
                "too",
                "very",
                "just",
                "also",
                "now",
                "help",
                "provide",
                "information",
                "system",
                "user",
                "data",
                "process",
                "request",
                "response",
                "service",
                "application",
                "function",
                "method",
                "class",
                "object",
                "variable",
                "value",
                "type",
                "string",
                "number",
                "array",
                "list",
                "map",
                "set",
                "key",
                "index",
                "element",
                "item",
                "record",
                "field",
                "column",
                "row",
                "table",
                "database",
                "query",
                "result",
                "error",
                "exception",
                "message",
                "code",
                "file",
                "path",
                "directory",
                "folder",
                "document",
                "text",
                "content",
                "format",
                "output",
                "input",
                "parameter",
                "argument",
                "return",
                "call",
                "invoke",
                "execute",
                "run",
                "start",
                "stop",
                "create",
                "read",
                "update",
                "delete",
                "insert",
                "select",
                "find",
                "search",
                "filter",
                "sort",
                "order",
                "group",
                "count",
                "sum",
                "average",
                "max",
                "min",
                "first",
                "last",
                "next",
                "previous",
                "current",
                "new",
                "old",
            ],
        }
    }

    /// Generate random content with approximately the given number of tokens
    pub fn generate<R: Rng>(&self, rng: &mut R, token_count: u32) -> String {
        let mut words = Vec::with_capacity(token_count as usize);

        for i in 0..token_count {
            let word = self.word_pool[rng.random_range(0..self.word_pool.len())];

            // Capitalize first word or after period
            let word = if i == 0
                || (i > 0
                    && words
                        .last()
                        .map(|w: &String| w.ends_with('.'))
                        .unwrap_or(false))
            {
                let mut chars: Vec<char> = word.chars().collect();
                if let Some(first) = chars.first_mut() {
                    *first = first.to_ascii_uppercase();
                }
                chars.into_iter().collect()
            } else {
                word.to_string()
            };

            words.push(word);

            // Add punctuation occasionally
            if i > 0 && i % 15 == 0 && rng.random::<f64>() < 0.3 {
                if let Some(last) = words.last_mut() {
                    last.push('.');
                }
            } else if i > 0 && i % 8 == 0 && rng.random::<f64>() < 0.2 {
                if let Some(last) = words.last_mut() {
                    last.push(',');
                }
            }
        }

        // Ensure ending punctuation
        if let Some(last) = words.last_mut() {
            if !last.ends_with('.') && !last.ends_with('!') && !last.ends_with('?') {
                last.push('.');
            }
        }

        words.join(" ")
    }

    /// Generate a refusal message
    pub fn generate_refusal<R: Rng>(&self, rng: &mut R) -> String {
        let refusals = [
            "I can't help with that request.",
            "I'm not able to assist with this particular request.",
            "I apologize, but I cannot provide assistance with that.",
            "This request falls outside what I can help with.",
            "I'm unable to fulfill this request.",
        ];
        refusals[rng.random_range(0..refusals.len())].to_string()
    }

    /// Generate degraded content (shorter or more generic)
    pub fn generate_degraded<R: Rng>(
        &self,
        rng: &mut R,
        mode: &str,
        original_tokens: u32,
    ) -> String {
        match mode {
            "shorten" => {
                // Return roughly half the tokens
                self.generate(rng, original_tokens / 2)
            }
            "generic_answer" => {
                // Return a generic response
                let generics = [
                    "I understand your question. Here's what I can tell you about that topic.",
                    "That's an interesting point. Let me provide some general information.",
                    "Based on my understanding, here are some relevant details.",
                    "I can offer some insights on this matter.",
                ];
                generics[rng.random_range(0..generics.len())].to_string()
            }
            _ => self.generate(rng, original_tokens),
        }
    }

    /// Generate invalid JSON (for structured output failure simulation)
    pub fn generate_invalid_json<R: Rng>(&self, rng: &mut R) -> String {
        let invalid_jsons = [
            r#"{"result": "incomplete"#,
            r#"{"data": [1, 2, 3"#,
            r#"{"key": undefined}"#,
            r#"{result: "missing quotes"}"#,
            r#"{"nested": {"broken": }"#,
        ];
        invalid_jsons[rng.random_range(0..invalid_jsons.len())].to_string()
    }

    /// Split content into tokens (words) for streaming
    pub fn tokenize(content: &str) -> Vec<String> {
        content.split_whitespace().map(|s| s.to_string()).collect()
    }

    /// Number of tokens in `content`, counted the same way as `tokenize`
    pub fn count_tokens(content: &str) -> u32 {
        content.split_whitespace().count() as u32
    }

    /// Keep at most `max_tokens` tokens of `content`
    pub fn truncate(content: &str, max_tokens: usize) -> String {
        if content.split_whitespace().count() <= max_tokens {
            return content.to_string();
        }
        content
            .split_whitespace()
            .take(max_tokens)
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand_chacha::ChaCha8Rng;

    #[test]
    fn test_content_generation() {
        let generator = ContentGenerator::new();
        let mut rng = ChaCha8Rng::seed_from_u64(42);

        let content = generator.generate(&mut rng, 50);
        let tokens = ContentGenerator::tokenize(&content);

        // Should have roughly the requested number of tokens
        assert!(tokens.len() >= 45 && tokens.len() <= 55);

        // Should end with punctuation
        assert!(content.ends_with('.') || content.ends_with('!') || content.ends_with('?'));

        // First word should be capitalized
        let first_char = content.chars().next().unwrap();
        assert!(first_char.is_uppercase());
    }

    #[test]
    fn test_degraded_content() {
        let generator = ContentGenerator::new();
        let mut rng = ChaCha8Rng::seed_from_u64(42);

        let shortened = generator.generate_degraded(&mut rng, "shorten", 100);
        let tokens = ContentGenerator::tokenize(&shortened);
        assert!(tokens.len() < 60); // Should be roughly half

        let generic = generator.generate_degraded(&mut rng, "generic_answer", 100);
        assert!(!generic.is_empty());
    }
}
