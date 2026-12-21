use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("resource not found")]
    NotFound,
    #[error("seats are not available")]
    Conflict { seats: Vec<Uuid> },
    #[error("{0}")]
    AlreadyConfirmed(String),
    #[error("hold has expired")]
    Gone,
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    BadRequest(String),
    #[error("too many requests, try again in a minute")]
    RateLimited,
    #[error("a valid bearer token is required")]
    Unauthorized,
    #[error("idempotency key was already used with a different request")]
    IdempotencyMismatch,
    #[error("internal error")]
    Internal(#[source] Box<dyn std::error::Error + Send + Sync>),
}

impl AppError {
    pub fn status(&self) -> StatusCode {
        match self {
            AppError::NotFound => StatusCode::NOT_FOUND,
            AppError::Conflict { .. } | AppError::AlreadyConfirmed(_) => StatusCode::CONFLICT,
            AppError::Gone => StatusCode::GONE,
            AppError::Validation(_) | AppError::IdempotencyMismatch => {
                StatusCode::UNPROCESSABLE_ENTITY
            }
            AppError::BadRequest(_) => StatusCode::BAD_REQUEST,
            AppError::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            AppError::Unauthorized => StatusCode::UNAUTHORIZED,
            AppError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            AppError::NotFound => "not_found",
            AppError::Conflict { .. } => "seats_unavailable",
            AppError::AlreadyConfirmed(_) => "already_confirmed",
            AppError::Gone => "hold_expired",
            AppError::Validation(_) => "validation_failed",
            AppError::BadRequest(_) => "bad_request",
            AppError::RateLimited => "rate_limited",
            AppError::Unauthorized => "unauthorized",
            AppError::IdempotencyMismatch => "idempotency_key_reused",
            AppError::Internal(_) => "internal",
        }
    }

    pub fn is_business(&self) -> bool {
        !matches!(self, AppError::Internal(_))
    }

    pub fn body(&self) -> serde_json::Value {
        match self {
            AppError::Conflict { seats } => {
                json!({ "error": self.code(), "message": self.to_string(), "seats": seats })
            }
            _ => json!({ "error": self.code(), "message": self.to_string() }),
        }
    }
}

impl From<sqlx::Error> for AppError {
    fn from(err: sqlx::Error) -> Self {
        AppError::Internal(Box::new(err))
    }
}

impl From<redis::RedisError> for AppError {
    fn from(err: redis::RedisError) -> Self {
        AppError::Internal(Box::new(err))
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        if let AppError::Internal(source) = &self {
            tracing::error!(error = %source, "request failed");
        }
        (self.status(), Json(self.body())).into_response()
    }
}
