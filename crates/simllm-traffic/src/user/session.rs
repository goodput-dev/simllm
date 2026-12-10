//! User session management.

use rand::Rng;
use serde::{Deserialize, Serialize};
use std::time::Instant;

use super::{ContextMode, PersonaConfig};

/// Active user session state
#[derive(Debug, Clone)]
pub struct UserSession {
    /// Unique session ID
    pub session_id: String,

    /// Current turn count
    pub turn_count: u32,

    /// Maximum turns for this session
    pub max_turns: u32,

    /// Conversation history (messages)
    pub conversation_history: Vec<ChatMessage>,

    /// Session start time
    pub started_at: Instant,

    /// Last activity time
    pub last_activity: Instant,

    /// Context mode for this session
    context_mode: ContextMode,

    /// Session timeout in seconds
    timeout_secs: u64,
}

impl UserSession {
    /// Create a new session
    pub fn new<R: Rng>(persona: &PersonaConfig, rng: &mut R) -> Self {
        let max_turns = persona.session.turns.sample_u32(rng);

        Self {
            session_id: uuid::Uuid::new_v4().to_string(),
            turn_count: 0,
            max_turns,
            conversation_history: Vec::new(),
            started_at: Instant::now(),
            last_activity: Instant::now(),
            context_mode: persona.session.context_mode.clone(),
            timeout_secs: persona.session.timeout_secs,
        }
    }

    /// Check if the session should end
    pub fn should_end(&self) -> bool {
        // Check turn limit
        if self.turn_count >= self.max_turns {
            return true;
        }

        // Check timeout
        let timeout = std::time::Duration::from_secs(self.timeout_secs);
        if self.last_activity.elapsed() > timeout {
            return true;
        }

        false
    }

    /// Record a turn in the session
    pub fn record_turn(&mut self, user_message: ChatMessage, assistant_response: ChatMessage) {
        self.turn_count += 1;
        self.last_activity = Instant::now();

        // Add messages based on context mode
        match &self.context_mode {
            ContextMode::Full => {
                self.conversation_history.push(user_message);
                self.conversation_history.push(assistant_response);
            }
            ContextMode::SlidingWindow { messages } => {
                self.conversation_history.push(user_message);
                self.conversation_history.push(assistant_response);

                // Keep only the last N messages
                let keep_count = *messages * 2; // pairs of user/assistant
                if self.conversation_history.len() > keep_count {
                    let drain_count = self.conversation_history.len() - keep_count;
                    self.conversation_history.drain(0..drain_count);
                }
            }
            ContextMode::Summarized { keep_recent } => {
                // For now, behave like sliding window
                // Future: integrate with summarization
                self.conversation_history.push(user_message);
                self.conversation_history.push(assistant_response);

                let keep_count = *keep_recent * 2;
                if self.conversation_history.len() > keep_count {
                    let drain_count = self.conversation_history.len() - keep_count;
                    self.conversation_history.drain(0..drain_count);
                }
            }
            ContextMode::None => {
                // Don't store history
                self.conversation_history.clear();
            }
        }
    }

    /// Get messages to include in next request
    pub fn get_context_messages(&self) -> Vec<ChatMessage> {
        self.conversation_history.clone()
    }

    /// Get session duration
    pub fn duration(&self) -> std::time::Duration {
        self.started_at.elapsed()
    }

    /// Check if this is the first turn
    pub fn is_first_turn(&self) -> bool {
        self.turn_count == 0
    }
}

/// Chat message
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    /// Role (system, user, assistant)
    pub role: String,

    /// Message content
    pub content: String,
}

impl ChatMessage {
    /// Create a new user message
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".to_string(),
            content: content.into(),
        }
    }

    /// Create a new assistant message
    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: "assistant".to_string(),
            content: content.into(),
        }
    }

    /// Create a new system message
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".to_string(),
            content: content.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::user::SessionConfig;
    use rand::SeedableRng;
    use rand_chacha::ChaCha8Rng;
    use simllm_core::Distribution;

    fn test_persona() -> PersonaConfig {
        PersonaConfig {
            name: "test".to_string(),
            weight: 1.0,
            concurrent_users: 1,
            behavior: super::super::BehaviorConfig {
                think_time: super::super::ThinkTimeConfig::Fixed { seconds: 1.0 },
                abandon_rate: 0.0,
                retry: super::super::RetryBehavior::default(),
            },
            prompt_categories: vec![],
            model_preferences: None,
            session: SessionConfig {
                turns: Distribution::Negbin {
                    mean: 5.0,
                    dispersion: 0.5,
                },
                timeout_secs: 1800,
                new_session_probability: 0.0,
                context_mode: ContextMode::Full,
            },
        }
    }

    #[test]
    fn test_session_turn_limit() {
        let mut rng = ChaCha8Rng::seed_from_u64(42);
        let persona = test_persona();
        let mut session = UserSession::new(&persona, &mut rng);

        // Simulate turns until session ends
        while !session.should_end() {
            session.record_turn(
                ChatMessage::user("test"),
                ChatMessage::assistant("response"),
            );
        }

        assert!(session.turn_count <= session.max_turns);
    }

    #[test]
    fn test_sliding_window_context() {
        let mut rng = ChaCha8Rng::seed_from_u64(42);
        let mut persona = test_persona();
        persona.session.context_mode = ContextMode::SlidingWindow { messages: 2 };
        persona.session.turns = Distribution::Negbin {
            mean: 10.0,
            dispersion: 0.5,
        };

        let mut session = UserSession::new(&persona, &mut rng);

        // Add 5 turns
        for i in 0..5 {
            session.record_turn(
                ChatMessage::user(format!("user {}", i)),
                ChatMessage::assistant(format!("assistant {}", i)),
            );
        }

        // Should only keep last 2 pairs (4 messages)
        assert_eq!(session.conversation_history.len(), 4);
    }
}
