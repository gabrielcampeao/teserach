use sqlx::PgPool;
use uuid::Uuid;

use crate::AppError;
use crate::model::Ticket;
use crate::outbox::OrderConfirmed;

pub async fn issue(
    pool: &PgPool,
    message_id: &str,
    event: &OrderConfirmed,
) -> Result<bool, AppError> {
    let mut tx = pool.begin().await?;
    let first_time = sqlx::query(
        "INSERT INTO processed_messages (message_id) VALUES ($1) ON CONFLICT DO NOTHING",
    )
    .bind(message_id)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if !first_time {
        tx.commit().await?;
        return Ok(false);
    }

    let ids: Vec<Uuid> = event.seat_ids.iter().map(|_| Uuid::new_v4()).collect();
    let codes: Vec<String> = ids
        .iter()
        .map(|id| id.simple().to_string()[..12].to_uppercase())
        .collect();
    sqlx::query(
        "INSERT INTO tickets (id, order_id, seat_id, code)
         SELECT ticket_id, $1, seat_id, code
         FROM UNNEST($2::uuid[], $3::uuid[], $4::text[]) AS t (ticket_id, seat_id, code)",
    )
    .bind(event.order_id)
    .bind(&ids)
    .bind(&event.seat_ids)
    .bind(&codes)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

pub async fn for_order(pool: &PgPool, order_id: Uuid) -> Result<Vec<Ticket>, AppError> {
    let tickets = sqlx::query_as::<_, Ticket>(
        "SELECT id, seat_id, code FROM tickets WHERE order_id = $1 ORDER BY code",
    )
    .bind(order_id)
    .fetch_all(pool)
    .await?;
    Ok(tickets)
}
