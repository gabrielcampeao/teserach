use redis::aio::ConnectionManager;
use redis::streams::{StreamAutoClaimReply, StreamId, StreamReadReply};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::AppError;

pub const ORDERS_STREAM: &str = "teserach.orders";
pub const MAX_DELIVERIES: u64 = 5;

pub fn dead_letter_stream(stream: &str) -> String {
    format!("{stream}.dead")
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Batch {
    pub messages: Vec<StreamMessage>,
    pub malformed: Vec<String>,
}

impl Batch {
    fn from_entries<'a>(entries: impl Iterator<Item = &'a StreamId>) -> Self {
        let mut batch = Batch::default();
        for entry in entries {
            match parse(entry) {
                Ok(message) => batch.messages.push(message),
                Err(_) => batch.malformed.push(entry.id.clone()),
            }
        }
        batch
    }
}

pub async fn consumer_connection(
    client: redis::Client,
    block_ms: usize,
) -> Result<ConnectionManager, AppError> {
    let block = u64::try_from(block_ms).unwrap_or(u64::MAX);
    let config = redis::aio::ConnectionManagerConfig::new().set_response_timeout(Some(
        std::time::Duration::from_millis(block.saturating_add(5_000)),
    ));
    Ok(ConnectionManager::new_with_config(client, config).await?)
}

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
) -> Result<Batch, AppError> {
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
    Ok(reply
        .map(|r| Batch::from_entries(r.keys.iter().flat_map(|k| k.ids.iter())))
        .unwrap_or_default())
}

pub async fn claim_stale(
    redis: &mut ConnectionManager,
    stream: &str,
    group: &str,
    consumer: &str,
    min_idle_ms: usize,
    count: usize,
) -> Result<Batch, AppError> {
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
    Ok(Batch::from_entries(reply.claimed.iter()))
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

pub async fn delivery_count(
    redis: &mut ConnectionManager,
    stream: &str,
    group: &str,
    entry_id: &str,
) -> Result<u64, AppError> {
    let pending: Vec<(String, String, u64, u64)> = redis::cmd("XPENDING")
        .arg(stream)
        .arg(group)
        .arg(entry_id)
        .arg(entry_id)
        .arg(1)
        .query_async(redis)
        .await?;
    Ok(pending.first().map(|(_, _, _, count)| *count).unwrap_or(0))
}

pub async fn dead_letter(
    redis: &mut ConnectionManager,
    stream: &str,
    group: &str,
    entry_id: &str,
    reason: &str,
) -> Result<(), AppError> {
    let entries: Vec<(String, Vec<(String, String)>)> = redis::cmd("XRANGE")
        .arg(stream)
        .arg(entry_id)
        .arg(entry_id)
        .query_async(redis)
        .await?;
    let fields = entries
        .into_iter()
        .next()
        .map(|(_, f)| f)
        .unwrap_or_default();
    let mut add = redis::cmd("XADD");
    add.arg(dead_letter_stream(stream))
        .arg("*")
        .arg("source_entry")
        .arg(entry_id)
        .arg("reason")
        .arg(reason);
    for (field, value) in fields {
        add.arg(format!("original_{field}")).arg(value);
    }
    add.query_async::<String>(redis).await?;
    ack(redis, stream, group, entry_id).await
}
