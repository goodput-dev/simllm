use serde::{de::DeserializeOwned, Serialize};

use super::StoreError;

/// Serialize a value using JSON (supports serde's tagged enums)
pub fn serialize<T: Serialize>(value: &T) -> Result<Vec<u8>, StoreError> {
    serde_json::to_vec(value)
        .map_err(|e| StoreError::Serialization(e.to_string()))
}

/// Deserialize a value using JSON
pub fn deserialize<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, StoreError> {
    serde_json::from_slice(bytes)
        .map_err(|e| StoreError::Deserialization(e.to_string()))
}
