mod common;

use common::TestDb;

#[tokio::test]
async fn migrations_create_all_tables() {
    let db = TestDb::start().await;
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables
         WHERE table_schema = 'public' AND table_name <> '_sqlx_migrations'
         ORDER BY table_name",
    )
    .fetch_all(&db.pool)
    .await
    .expect("tables are listed");
    assert_eq!(
        tables,
        [
            "events",
            "hold_seats",
            "holds",
            "idempotency_keys",
            "orders",
            "outbox",
            "processed_messages",
            "seats",
            "tickets"
        ]
    );
}

#[tokio::test]
async fn database_rejects_a_second_active_hold_on_the_same_seat() {
    let db = TestDb::start().await;
    let (event, seats) = common::event_with_seats(&db.pool, 1, 1).await;
    for _ in 0..2 {
        let hold_id = uuid::Uuid::now_v7();
        sqlx::query(
            "INSERT INTO holds (id, event_id, status, expires_at) VALUES ($1, $2, 'active', now())",
        )
        .bind(hold_id)
        .bind(event.id)
        .execute(&db.pool)
        .await
        .expect("hold row inserts");
        let result = sqlx::query("INSERT INTO hold_seats (hold_id, seat_id) VALUES ($1, $2)")
            .bind(hold_id)
            .bind(seats[0].id)
            .execute(&db.pool)
            .await;
        if result.is_err() {
            return;
        }
    }
    panic!("two active holds were stored for one seat");
}
