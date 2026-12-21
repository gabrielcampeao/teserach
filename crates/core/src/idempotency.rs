use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::AppError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredResponse {
    pub status: u16,
    pub body: serde_json::Value,
}

pub fn validate_key(key: &str) -> Result<(), AppError> {
    let valid_length = (8..=200).contains(&key.len());
    let valid_chars = key.bytes().all(|b| b.is_ascii_graphic());
    if valid_length && valid_chars {
        Ok(())
    } else {
        Err(AppError::Validation(
            "Idempotency-Key must have between 8 and 200 visible ASCII characters".into(),
        ))
    }
}

pub fn request_hash<T: Serialize>(request: &T) -> Result<Vec<u8>, AppError> {
    let bytes = serde_json::to_vec(request).map_err(|e| AppError::Internal(Box::new(e)))?;
    Ok(Sha256::digest(bytes).to_vec())
}
