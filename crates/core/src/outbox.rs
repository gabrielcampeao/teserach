use redis::aio::ConnectionManager;
use redis::streams::{StreamAutoClaimReply, StreamId, StreamReadReply};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::AppError;

pub const ORDERS_STREAM: &str = "teserach.orders";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OrderConfirmed {
    pub order_id: Uuid,
    pub event_id: Uuid,
    pub seat_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamMessage {
    pub entry_id: String,
    pub message_id: String,
    pub payload: OrderConfirmed,
}

pub async fn publish_once(
    pool: &PgPool,
    redis: &mut ConnectionManager,
    stream: &str,
    batch: i64,
) -> Result<u64, AppError> {
    let mut tx = pool.begin().await?;
    let rows: Vec<(Uuid, String, serde_json::Value)> = sqlx::query_as(
        "SELECT id, topic, payload FROM outbox WHERE published_at IS NULL
         ORDER BY created_at LIMIT $1 FOR UPDATE SKIP LOCKED",
    )
    .bind(batch)
    .fetch_all(&mut *tx)
    .await?;
    if rows.is_empty() {
        return Ok(0);
    }

    for (id, topic, payload) in &rows {
        redis::cmd("XADD")
            .arg(stream)
            .arg("*")
            .arg("message_id")
            .arg(id.to_string())
            .arg("topic")
            .arg(topic)
            .arg("payload")
            .arg(payload.to_string())
            .query_async::<String>(redis)
            .await?;
    }

    let ids: Vec<Uuid> = rows.iter().map(|(id, _, _)| *id).collect();
    sqlx::query("UPDATE outbox SET published_at = now() WHERE id = ANY($1)")
        .bind(&ids)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(ids.len() as u64)
}

pub async fn ensure_group(
    redis: &mut ConnectionManager,
    stream: &str,
    group: &str,
) -> Result<(), AppError> {
    let created: Result<String, redis::RedisError> = redis::cmd("XGROUP")
        .arg("CREATE")
        .arg(stream)
        .arg(group)
        .arg("0")
        .arg("MKSTREAM")
        .query_async(redis)
        .await;
    match created {
        Ok(_) => Ok(()),
        Err(err) if err.code() == Some("BUSYGROUP") => Ok(()),
        Err(err) => Err(err.into()),
    }
}

fn parse(entry: &StreamId) -> Result<StreamMessage, AppError> {
    let message_id: String = entry.get("message_id").ok_or_else(|| {
        AppError::Internal(format!("entry {} has no message_id", entry.id).into())
    })?;
    let raw: String = entry
        .get("payload")
        .ok_or_else(|| AppError::Internal(format!("entry {} has no payload", entry.id).into()))?;
    let payload = serde_json::from_str(&raw).map_err(|e| AppError::Internal(Box::new(e)))?;
    Ok(StreamMessage {
        entry_id: entry.id.clone(),
        message_id,
        payload,
    })
}

pub async fn read_new(
    redis: &mut ConnectionManager,
    stream: &str,
    group: &str,
    consumer: &str,
    count: usize,
    block_ms: usize,
) -> Result<Vec<StreamMessage>, AppError> {
    let reply: Option<StreamReadReply> = redis::cmd("XREADGROUP")
        .arg("GROUP")
        .arg(group)
        .arg(consumer)
        .arg("COUNT")
        .arg(count)
        .arg("BLOCK")
        .arg(block_ms)
        .arg("STREAMS")
        .arg(stream)
        .arg(">")
        .query_async(redis)
        .await?;
    reply
        .map(|r| {
            r.keys
                .iter()
                .flat_map(|k| k.ids.iter())
                .map(parse)
                .collect()
        })
        .unwrap_or_else(|| Ok(Vec::new()))
}

pub async fn claim_stale(
    redis: &mut ConnectionManager,
    stream: &str,
    group: &str,
    consumer: &str,
    min_idle_ms: usize,
    count: usize,
) -> Result<Vec<StreamMessage>, AppError> {
    let reply: StreamAutoClaimReply = redis::cmd("XAUTOCLAIM")
        .arg(stream)
        .arg(group)
        .arg(consumer)
        .arg(min_idle_ms)
        .arg("0-0")
        .arg("COUNT")
        .arg(count)
        .query_async(redis)
        .await?;
    reply.claimed.iter().map(parse).collect()
}

pub async fn ack(
    redis: &mut ConnectionManager,
    stream: &str,
    group: &str,
    entry_id: &str,
) -> Result<(), AppError> {
    redis::cmd("XACK")
        .arg(stream)
        .arg(group)
        .arg(entry_id)
        .query_async::<i64>(redis)
        .await?;
    Ok(())
}
