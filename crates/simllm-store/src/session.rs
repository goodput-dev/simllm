use serde::{Deserialize, Serialize};

use super::{schema, Store, StoreError};

/// Session state for multi-turn conversations
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SessionState {
    pub session_id: String,
    pub bot_type: String,
    pub turn_count: u32,
    pub total_input_tokens: u32,
    pub total_output_tokens: u32,
    pub total_cost_usd: f64,
    pub created_at: u64,
    pub last_activity: u64,
}

impl SessionState {
    pub fn new(session_id: String, bot_type: String) -> Self {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        Self {
            session_id,
            bot_type,
            turn_count: 0,
            total_input_tokens: 0,
            total_output_tokens: 0,
            total_cost_usd: 0.0,
            created_at: now,
            last_activity: now,
        }
    }

    /// Record a completed turn
    pub fn record_turn(&mut self, input_tokens: u32, output_tokens: u32, cost_usd: f64) {
        self.turn_count += 1;
        self.total_input_tokens += input_tokens;
        self.total_output_tokens += output_tokens;
        self.total_cost_usd += cost_usd;
        self.last_activity = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
    }
}

/// Session store operations
pub struct SessionStore<'a> {
    store: &'a Store,
}

impl<'a> SessionStore<'a> {
    pub fn new(store: &'a Store) -> Self {
        Self { store }
    }

    /// Get a session by ID
    pub fn get(&self, session_id: &str) -> Result<Option<SessionState>, StoreError> {
        match self.store.sessions().get(session_id.as_bytes())? {
            Some(bytes) => {
                let session: SessionState = schema::deserialize(&bytes)?;
                Ok(Some(session))
            }
            None => Ok(None),
        }
    }

    /// Save a session
    pub fn save(&self, session: &SessionState) -> Result<(), StoreError> {
        let bytes = schema::serialize(session)?;
        self.store
            .sessions()
            .insert(session.session_id.as_bytes(), bytes)?;
        Ok(())
    }

    /// Delete a session
    pub fn delete(&self, session_id: &str) -> Result<(), StoreError> {
        self.store.sessions().remove(session_id.as_bytes())?;
        Ok(())
    }

    /// Get or create a session
    pub fn get_or_create(
        &self,
        session_id: &str,
        bot_type: &str,
    ) -> Result<SessionState, StoreError> {
        match self.get(session_id)? {
            Some(session) => Ok(session),
            None => {
                let session = SessionState::new(session_id.to_string(), bot_type.to_string());
                self.save(&session)?;
                Ok(session)
            }
        }
    }

    /// List all session IDs
    pub fn list_ids(&self) -> Result<Vec<String>, StoreError> {
        let mut ids = Vec::new();
        for result in self.store.sessions().iter() {
            let (key, _) = result?;
            if let Ok(id) = String::from_utf8(key.to_vec()) {
                ids.push(id);
            }
        }
        Ok(ids)
    }

    /// Count sessions
    pub fn count(&self) -> usize {
        self.store.sessions().len()
    }

    /// Clear expired sessions (older than max_age_secs)
    pub fn clear_expired(&self, max_age_secs: u64) -> Result<usize, StoreError> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let cutoff = now.saturating_sub(max_age_secs);
        let mut removed = 0;

        let keys_to_remove: Vec<_> = self
            .store
            .sessions()
            .iter()
            .filter_map(|result| {
                let (key, value) = result.ok()?;
                let session: SessionState = schema::deserialize(&value).ok()?;
                if session.last_activity < cutoff {
                    Some(key)
                } else {
                    None
                }
            })
            .collect();

        for key in keys_to_remove {
            self.store.sessions().remove(&key)?;
            removed += 1;
        }

        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_session_store() {
        let store = Store::open_temporary().unwrap();
        let sessions = SessionStore::new(&store);

        // Create session
        let mut session = SessionState::new("test-123".to_string(), "helpdesk".to_string());
        session.record_turn(100, 50, 0.01);

        // Save and retrieve
        sessions.save(&session).unwrap();
        let loaded = sessions.get("test-123").unwrap().unwrap();

        assert_eq!(loaded.session_id, "test-123");
        assert_eq!(loaded.bot_type, "helpdesk");
        assert_eq!(loaded.turn_count, 1);
        assert_eq!(loaded.total_input_tokens, 100);

        // Get or create existing
        let existing = sessions.get_or_create("test-123", "other").unwrap();
        assert_eq!(existing.bot_type, "helpdesk"); // Original type preserved

        // Get or create new
        let new_session = sessions.get_or_create("test-456", "analyst").unwrap();
        assert_eq!(new_session.bot_type, "analyst");
        assert_eq!(new_session.turn_count, 0);

        // Count
        assert_eq!(sessions.count(), 2);
    }
}
