use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::Sha256;
use sqlx::{Acquire, PgConnection, PgPool};
use uuid::Uuid;

use crate::AppError;
use crate::idempotency::{StoredResponse, request_hash, validate_key};
use crate::model::Order;

pub const ORDER_CONFIRMED_TOPIC: &str = "order.confirmed";
const SCOPE: &str = "orders";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlaceOrder {
    pub hold_id: Uuid,
}

pub const MIN_TOKEN_SECRET_LEN: usize = 32;

#[derive(Clone)]
pub struct OrderTokens {
    secret: Vec<u8>,
}

impl OrderTokens {
    pub fn new(secret: &[u8]) -> Result<Self, AppError> {
        if secret.len() < MIN_TOKEN_SECRET_LEN {
            return Err(AppError::Internal(
                format!("the order token secret needs at least {MIN_TOKEN_SECRET_LEN} bytes")
                    .into(),
            ));
        }
        Ok(Self {
            secret: secret.to_vec(),
        })
    }

    fn mac(&self, order_id: Uuid) -> Hmac<Sha256> {
        let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(&self.secret)
            .unwrap_or_else(|_| unreachable!("HMAC accepts keys of any length"));
        mac.update(b"teserach order access v1");
        mac.update(order_id.as_bytes());
        mac
    }

    pub fn issue(&self, order_id: Uuid) -> String {
        hex::encode(self.mac(order_id).finalize().into_bytes())
    }

    pub fn verify(&self, order_id: Uuid, token: &str) -> bool {
        match hex::decode(token) {
            Ok(bytes) => self.mac(order_id).verify_slice(&bytes).is_ok(),
            Err(_) => false,
        }
    }
}

fn with_access_token(mut body: serde_json::Value, tokens: &OrderTokens) -> serde_json::Value {
    let id = body
        .get("id")
        .and_then(|v| v.as_str())
        .and_then(|v| Uuid::parse_str(v).ok());
    if let (Some(id), Some(map)) = (id, body.as_object_mut()) {
        map.insert(
            "access_token".into(),
            serde_json::Value::String(tokens.issue(id)),
        );
    }
    body
}

pub async fn place(
    pool: &PgPool,
    tokens: &OrderTokens,
    key: &str,
    request: &PlaceOrder,
) -> Result<StoredResponse, AppError> {
    validate_key(key)?;
    let hash = request_hash(request)?;

    let mut tx = pool.begin().await?;
    let inserted = sqlx::query(
        "INSERT INTO idempotency_keys (scope, key, request_hash) VALUES ($1, $2, $3)
         ON CONFLICT DO NOTHING",
    )
    .bind(SCOPE)
    .bind(key)
    .bind(&hash)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;

    if !inserted {
        let (stored_hash, status, body): (Vec<u8>, Option<i32>, Option<serde_json::Value>) =
            sqlx::query_as(
                "SELECT request_hash, response_status, response_body FROM idempotency_keys
                 WHERE scope = $1 AND key = $2",
            )
            .bind(SCOPE)
            .bind(key)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        if stored_hash != hash {
            return Err(AppError::IdempotencyMismatch);
        }
        return match (status, body) {
            (Some(201), Some(body)) => Ok(StoredResponse {
                status: 201,
                body: with_access_token(body, tokens),
            }),
            (Some(status), Some(body)) => Ok(StoredResponse {
                status: u16::try_from(status).map_err(|e| AppError::Internal(Box::new(e)))?,
                body,
            }),
            _ => Err(AppError::Internal(
                "idempotency key stored without a response".into(),
            )),
        };
    }

    let mut savepoint = (&mut *tx).begin().await?;
    let outcome = confirm(&mut savepoint, request.hold_id).await;
    let response = match outcome {
        Ok(order) => {
            savepoint.commit().await?;
            StoredResponse {
                status: 201,
                body: serde_json::to_value(&order).map_err(|e| AppError::Internal(Box::new(e)))?,
            }
        }
        Err(err) if err.is_business() => {
            savepoint.rollback().await?;
            StoredResponse {
                status: err.status().as_u16(),
                body: err.body(),
            }
        }
        Err(err) => return Err(err),
    };

    sqlx::query(
        "UPDATE idempotency_keys SET response_status = $3, response_body = $4
         WHERE scope = $1 AND key = $2",
    )
    .bind(SCOPE)
    .bind(key)
    .bind(i32::from(response.status))
    .bind(&response.body)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    if response.status == 201 {
        return Ok(StoredResponse {
            status: 201,
            body: with_access_token(response.body, tokens),
        });
    }
    Ok(response)
}

pub async fn confirm(conn: &mut PgConnection, hold_id: Uuid) -> Result<Order, AppError> {
    let hold: Option<(Uuid, String, bool)> = sqlx::query_as(
        "SELECT event_id, status, expires_at <= now() FROM holds WHERE id = $1 FOR UPDATE",
    )
    .bind(hold_id)
    .fetch_optional(&mut *conn)
    .await?;
    let (event_id, status, expired) = hold.ok_or(AppError::NotFound)?;
    match status.as_str() {
        "confirmed" => {
            return Err(AppError::AlreadyConfirmed(
                "this hold was already turned into an order".into(),
            ));
        }
        "expired" => return Err(AppError::Gone),
        _ if expired => return Err(AppError::Gone),
        _ => {}
    }

    let held: i64 =
        sqlx::query_scalar("SELECT count(*) FROM hold_seats WHERE hold_id = $1 AND active")
            .bind(hold_id)
            .fetch_one(&mut *conn)
            .await?;
    sqlx::query(
        "SELECT s.id FROM seats s
         JOIN hold_seats hs ON hs.seat_id = s.id
         WHERE hs.hold_id = $1 AND hs.active
         ORDER BY s.id
         FOR UPDATE OF s",
    )
    .bind(hold_id)
    .execute(&mut *conn)
    .await?;
    let sold: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE seats s SET state = 'sold', version = s.version + 1
         FROM hold_seats hs
         WHERE hs.hold_id = $1 AND hs.active AND s.id = hs.seat_id AND s.state = 'held'
         RETURNING s.id",
    )
    .bind(hold_id)
    .fetch_all(&mut *conn)
    .await?;
    if i64::try_from(sold.len()).ok() != Some(held) || held == 0 {
        return Err(AppError::Internal(
            format!(
                "hold {hold_id} covers {held} seats but {} were sold",
                sold.len()
            )
            .into(),
        ));
    }

    sqlx::query("UPDATE holds SET status = 'confirmed' WHERE id = $1")
        .bind(hold_id)
        .execute(&mut *conn)
        .await?;

    let order = sqlx::query_as::<_, Order>(
        "INSERT INTO orders (id, hold_id, event_id, total_cents)
         SELECT $1, $2, $3, e.price_cents::bigint * $4 FROM events e WHERE e.id = $3
         RETURNING id, hold_id, event_id, total_cents, created_at",
    )
    .bind(Uuid::now_v7())
    .bind(hold_id)
    .bind(event_id)
    .bind(held)
    .fetch_one(&mut *conn)
    .await?;

    sqlx::query("INSERT INTO outbox (id, topic, payload) VALUES ($1, $2, $3)")
        .bind(Uuid::now_v7())
        .bind(ORDER_CONFIRMED_TOPIC)
        .bind(json!({ "order_id": order.id, "event_id": event_id, "seat_ids": sold }))
        .execute(&mut *conn)
        .await?;

    Ok(order)
}

pub async fn get(
    pool: &PgPool,
    tokens: &OrderTokens,
    id: Uuid,
    access_token: &str,
) -> Result<Order, AppError> {
    if !tokens.verify(id, access_token) {
        return Err(AppError::NotFound);
    }
    sqlx::query_as::<_, Order>(
        "SELECT id, hold_id, event_id, total_cents, created_at FROM orders WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or(AppError::NotFound)
}
