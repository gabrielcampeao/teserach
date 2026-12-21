use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::AppError;
use crate::model::{Event, Seat};

pub struct NewEvent {
    pub name: String,
    pub starts_at: DateTime<Utc>,
    pub price_cents: i32,
    pub rows: u8,
    pub seats_per_row: u8,
}

pub fn seat_label(row: u8, number: u8) -> String {
    format!("{}{}", char::from(b'A' + row), number + 1)
}

pub async fn create(pool: &PgPool, new: NewEvent) -> Result<Event, AppError> {
    let name = new.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(AppError::Validation(
            "name must have between 1 and 200 characters".into(),
        ));
    }
    if !(1..=26).contains(&new.rows) || !(1..=50).contains(&new.seats_per_row) {
        return Err(AppError::Validation(
            "rows must be between 1 and 26 and seats_per_row between 1 and 50".into(),
        ));
    }
    if new.price_cents < 0 {
        return Err(AppError::Validation(
            "price_cents cannot be negative".into(),
        ));
    }

    let id = Uuid::now_v7();
    let mut labels = Vec::with_capacity(usize::from(new.rows) * usize::from(new.seats_per_row));
    for row in 0..new.rows {
        for number in 0..new.seats_per_row {
            labels.push(seat_label(row, number));
        }
    }
    let seat_ids: Vec<Uuid> = labels.iter().map(|_| Uuid::now_v7()).collect();

    let mut tx = pool.begin().await?;
    let event = sqlx::query_as::<_, Event>(
        "INSERT INTO events (id, name, starts_at, price_cents) VALUES ($1, $2, $3, $4)
         RETURNING id, name, starts_at, price_cents",
    )
    .bind(id)
    .bind(&name)
    .bind(new.starts_at)
    .bind(new.price_cents)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO seats (id, event_id, label)
         SELECT seat_id, $1, label FROM UNNEST($2::uuid[], $3::text[]) AS t (seat_id, label)",
    )
    .bind(id)
    .bind(&seat_ids)
    .bind(&labels)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(event)
}

pub async fn get(pool: &PgPool, id: Uuid) -> Result<Event, AppError> {
    sqlx::query_as::<_, Event>("SELECT id, name, starts_at, price_cents FROM events WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or(AppError::NotFound)
}

pub async fn seats(pool: &PgPool, event_id: Uuid) -> Result<Vec<Seat>, AppError> {
    get(pool, event_id).await?;
    let seats = sqlx::query_as::<_, Seat>(
        "SELECT id, label, state FROM seats WHERE event_id = $1
         ORDER BY left(label, 1), substring(label FROM 2)::int",
    )
    .bind(event_id)
    .fetch_all(pool)
    .await?;
    Ok(seats)
}

pub async fn list(pool: &PgPool, limit: i64) -> Result<Vec<Event>, AppError> {
    let events = sqlx::query_as::<_, Event>(
        "SELECT id, name, starts_at, price_cents FROM events ORDER BY created_at DESC, id DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(events)
}
