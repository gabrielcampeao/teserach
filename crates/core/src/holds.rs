use std::collections::HashSet;
use std::time::Duration;

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::AppError;
use crate::model::Hold;

pub const MAX_SEATS_PER_HOLD: usize = 8;

pub async fn create(
    pool: &PgPool,
    event_id: Uuid,
    seat_ids: &[Uuid],
    ttl: Duration,
) -> Result<Hold, AppError> {
    if seat_ids.is_empty() || seat_ids.len() > MAX_SEATS_PER_HOLD {
        return Err(AppError::Validation(format!(
            "a hold needs between 1 and {MAX_SEATS_PER_HOLD} seats"
        )));
    }
    let unique: HashSet<&Uuid> = seat_ids.iter().collect();
    if unique.len() != seat_ids.len() {
        return Err(AppError::Validation(
            "the same seat appears more than once".into(),
        ));
    }

    let mut wanted = seat_ids.to_vec();
    wanted.sort_unstable();

    let mut tx = pool.begin().await?;
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, state FROM seats WHERE event_id = $1 AND id = ANY($2)
         ORDER BY id FOR UPDATE",
    )
    .bind(event_id)
    .bind(&wanted)
    .fetch_all(&mut *tx)
    .await?;

    if rows.len() != wanted.len() {
        return Err(AppError::NotFound);
    }
    let taken: Vec<Uuid> = rows
        .iter()
        .filter(|(_, state)| state != "available")
        .map(|(id, _)| *id)
        .collect();
    if !taken.is_empty() {
        return Err(AppError::Conflict { seats: taken });
    }

    sqlx::query("UPDATE seats SET state = 'held', version = version + 1 WHERE id = ANY($1)")
        .bind(&wanted)
        .execute(&mut *tx)
        .await?;

    let id = Uuid::now_v7();
    let ttl_ms = i64::try_from(ttl.as_millis())
        .map_err(|_| AppError::Validation("hold duration is too long".into()))?;
    let expires_at: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO holds (id, event_id, status, expires_at)
         VALUES ($1, $2, 'active', now() + $3 * interval '1 millisecond')
         RETURNING expires_at",
    )
    .bind(id)
    .bind(event_id)
    .bind(ttl_ms)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO hold_seats (hold_id, seat_id) SELECT $1, UNNEST($2::uuid[])")
        .bind(id)
        .bind(&wanted)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok(Hold {
        id,
        event_id,
        seat_ids: wanted,
        expires_at,
        status: "active".into(),
    })
}
