use std::time::Duration;

use sqlx::PgPool;

pub async fn sweep_once(pool: &PgPool, batch: i64) -> Result<u64, sqlx::Error> {
    let expired: Vec<uuid::Uuid> = sqlx::query_scalar(
        "WITH due AS (
             SELECT id FROM holds
             WHERE status = 'active' AND expires_at <= now()
             ORDER BY expires_at
             LIMIT $1
             FOR UPDATE SKIP LOCKED
         ),
         expired AS (
             UPDATE holds h SET status = 'expired' FROM due WHERE h.id = due.id RETURNING h.id
         ),
         released AS (
             UPDATE hold_seats hs SET active = false
             FROM expired WHERE hs.hold_id = expired.id AND hs.active
             RETURNING hs.seat_id
         ),
         freed AS (
             UPDATE seats s SET state = 'available', version = s.version + 1
             FROM released WHERE s.id = released.seat_id AND s.state = 'held'
             RETURNING s.id
         )
         SELECT id FROM expired",
    )
    .bind(batch)
    .fetch_all(pool)
    .await?;
    Ok(expired.len() as u64)
}

pub async fn purge_idempotency_keys(
    pool: &PgPool,
    older_than: Duration,
) -> Result<u64, sqlx::Error> {
    let millis = i64::try_from(older_than.as_millis()).unwrap_or(i64::MAX);
    let result = sqlx::query(
        "DELETE FROM idempotency_keys WHERE created_at < now() - $1 * interval '1 millisecond'",
    )
    .bind(millis)
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}
