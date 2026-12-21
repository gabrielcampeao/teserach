use std::time::Duration;

use sqlx::PgPool;
use uuid::Uuid;

pub async fn sweep_once(pool: &PgPool, batch: i64) -> Result<u64, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let due: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM holds
         WHERE status = 'active' AND expires_at <= now()
         ORDER BY expires_at
         LIMIT $1
         FOR UPDATE SKIP LOCKED",
    )
    .bind(batch)
    .fetch_all(&mut *tx)
    .await?;
    if due.is_empty() {
        tx.commit().await?;
        return Ok(0);
    }

    sqlx::query(
        "SELECT s.id FROM seats s
         JOIN hold_seats hs ON hs.seat_id = s.id
         WHERE hs.hold_id = ANY($1) AND hs.active
         ORDER BY s.id
         FOR UPDATE OF s",
    )
    .bind(&due)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE holds SET status = 'expired' WHERE id = ANY($1)")
        .bind(&due)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "WITH released AS (
             UPDATE hold_seats SET active = false
             WHERE hold_id = ANY($1) AND active
             RETURNING seat_id
         )
         UPDATE seats s SET state = 'available', version = s.version + 1
         FROM released WHERE s.id = released.seat_id AND s.state = 'held'",
    )
    .bind(&due)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(due.len() as u64)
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
