use std::time::Duration;

use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use teserach_core::events::{self, NewEvent};
use teserach_core::orders::{self, PlaceOrder};
use teserach_core::{AppError, holds, tickets};
use tower_http::trace::TraceLayer;
use uuid::Uuid;

use crate::extract::JsonBody;
use crate::{AppState, page, rate_limit};

pub fn metrics_router(state: AppState) -> Router {
    Router::new()
        .route("/metrics", get(metrics))
        .route("/healthz", get(|| async { "ok" }))
        .with_state(state)
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(page::index))
        .route("/static/app.js", get(page::script))
        .route("/static/style.css", get(page::style))
        .route("/v1/events", post(create_event).get(list_events))
        .route("/v1/events/{id}", get(get_event))
        .route("/v1/events/{id}/seats", get(list_seats))
        .route("/v1/holds", post(create_hold))
        .route("/v1/orders", post(place_order))
        .route("/v1/orders/{id}", get(get_order))
        .route("/healthz", get(|| async { "ok" }))
        .route("/readyz", get(ready))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            rate_limit::observe,
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

#[derive(Deserialize)]
struct CreateEvent {
    name: String,
    starts_at: DateTime<Utc>,
    price_cents: i32,
    rows: u8,
    seats_per_row: u8,
}

fn digest(value: &str) -> [u8; 32] {
    Sha256::digest(value.as_bytes()).into()
}

fn require_admin(state: &AppState, headers: &HeaderMap) -> Result<(), AppError> {
    let expected = state.admin_token.as_deref().ok_or(AppError::Unauthorized)?;
    let presented = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or(AppError::Unauthorized)?;
    if digest(presented) == digest(expected) {
        Ok(())
    } else {
        Err(AppError::Unauthorized)
    }
}

async fn create_event(
    State(state): State<AppState>,
    headers: HeaderMap,
    JsonBody(body): JsonBody<CreateEvent>,
) -> Result<Response, AppError> {
    require_admin(&state, &headers)?;
    let event = events::create(
        &state.pool,
        NewEvent {
            name: body.name,
            starts_at: body.starts_at,
            price_cents: body.price_cents,
            rows: body.rows,
            seats_per_row: body.seats_per_row,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(event)).into_response())
}

async fn list_events(State(state): State<AppState>) -> Result<Response, AppError> {
    Ok(Json(events::list(&state.pool, 20).await?).into_response())
}

async fn get_event(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    Ok(Json(events::get(&state.pool, id).await?).into_response())
}

async fn list_seats(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    Ok(Json(events::seats(&state.pool, id).await?).into_response())
}

#[derive(Deserialize)]
struct CreateHold {
    event_id: Uuid,
    seat_ids: Vec<Uuid>,
}

async fn create_hold(
    State(state): State<AppState>,
    JsonBody(body): JsonBody<CreateHold>,
) -> Result<Response, AppError> {
    let result = holds::create(&state.pool, body.event_id, &body.seat_ids, state.hold_ttl).await;
    let outcome = match &result {
        Ok(_) => "created",
        Err(AppError::Conflict { .. }) => "conflict",
        Err(_) => "rejected",
    };
    state
        .metrics
        .inc("teserach_holds_total", &[("result", outcome)]);
    Ok((StatusCode::CREATED, Json(result?)).into_response())
}

async fn place_order(
    State(state): State<AppState>,
    headers: HeaderMap,
    JsonBody(body): JsonBody<PlaceOrder>,
) -> Result<Response, AppError> {
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| AppError::BadRequest("the Idempotency-Key header is required".into()))?;
    let stored = orders::place(&state.pool, &state.order_tokens, key, &body).await?;
    let status =
        StatusCode::from_u16(stored.status).map_err(|e| AppError::Internal(Box::new(e)))?;
    let outcome = if status == StatusCode::CREATED {
        "confirmed"
    } else {
        "rejected"
    };
    state
        .metrics
        .inc("teserach_orders_total", &[("result", outcome)]);
    Ok((status, Json(stored.body)).into_response())
}

async fn get_order(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let token = headers
        .get("x-order-token")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| AppError::BadRequest("the X-Order-Token header is required".into()))?;
    let order = orders::get(&state.pool, &state.order_tokens, id, token).await?;
    let issued = tickets::for_order(&state.pool, id).await?;
    Ok(Json(json!({ "order": order, "tickets": issued })).into_response())
}

async fn ready(State(state): State<AppState>) -> StatusCode {
    let database = tokio::time::timeout(
        Duration::from_secs(2),
        sqlx::query("SELECT 1").execute(&state.pool),
    )
    .await;
    let mut redis = state.redis.clone();
    let cache = tokio::time::timeout(
        Duration::from_secs(2),
        redis::cmd("PING").query_async::<String>(&mut redis),
    )
    .await;
    match (database, cache) {
        (Ok(Ok(_)), Ok(Ok(_))) => StatusCode::OK,
        _ => StatusCode::SERVICE_UNAVAILABLE,
    }
}

async fn metrics(State(state): State<AppState>) -> impl IntoResponse {
    (
        [("content-type", "text/plain; version=0.0.4")],
        state.metrics.render(),
    )
}
