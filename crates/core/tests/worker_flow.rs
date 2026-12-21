use teserach_testkit as common;

use std::time::Duration;

use futures::future::join_all;
use teserach_core::orders::{self, PlaceOrder};
use teserach_core::outbox::{self, OrderConfirmed};
use teserach_core::{expiry, holds, tickets};
use teserach_testkit::{TestDb, TestRedis};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_sweepers_release_each_hold_once() {
    let db = TestDb::start().await;
    let (event, seats) = common::event_with_seats(&db.pool, 5, 10).await;
    for seat in &seats {
        holds::create(&db.pool, event.id, &[seat.id], Duration::from_millis(1))
            .await
            .expect("hold is created");
    }
    tokio::time::sleep(Duration::from_millis(20)).await;

    let sweeps = (0..4).map(|_| {
        let pool = db.pool.clone();
        tokio::spawn(async move {
            let mut total = 0;
            loop {
                let n = expiry::sweep_once(&pool, 7).await.expect("sweep runs");
                if n == 0 {
                    return total;
                }
                total += n;
            }
        })
    });
    let released: u64 = join_all(sweeps)
        .await
        .into_iter()
        .map(|r| r.expect("task"))
        .sum();

    assert_eq!(released, 50);
    assert_eq!(
        common::count(
            &db.pool,
            "SELECT count(*) FROM seats WHERE state = 'available'"
        )
        .await,
        50
    );
    assert_eq!(
        common::count(&db.pool, "SELECT count(*) FROM hold_seats WHERE active").await,
        0
    );
}

#[tokio::test]
async fn expired_seat_can_be_held_again() {
    let db = TestDb::start().await;
    let (event, seats) = common::event_with_seats(&db.pool, 1, 1).await;
    holds::create(&db.pool, event.id, &[seats[0].id], Duration::from_millis(1))
        .await
        .expect("first hold");
    tokio::time::sleep(Duration::from_millis(20)).await;
    expiry::sweep_once(&db.pool, 100).await.expect("sweep runs");

    let second = holds::create(&db.pool, event.id, &[seats[0].id], Duration::from_secs(60)).await;
    assert!(second.is_ok());
}

#[tokio::test]
async fn sweeper_leaves_confirmed_holds_alone() {
    let db = TestDb::start().await;
    let (event, seats) = common::event_with_seats(&db.pool, 1, 1).await;
    let hold = holds::create(
        &db.pool,
        event.id,
        &[seats[0].id],
        Duration::from_millis(300),
    )
    .await
    .expect("hold");
    orders::place(
        &db.pool,
        &common::tokens(),
        "key-before-expiry",
        &PlaceOrder { hold_id: hold.id },
    )
    .await
    .expect("order");
    tokio::time::sleep(Duration::from_millis(400)).await;

    assert_eq!(expiry::sweep_once(&db.pool, 100).await.expect("sweep"), 0);
    assert_eq!(common::seat_state(&db.pool, seats[0].id).await, "sold");
}

#[tokio::test]
async fn publisher_sends_only_committed_orders_once() {
    let db = TestDb::start().await;
    let mut redis = TestRedis::start().await;
    let (event, seats) = common::event_with_seats(&db.pool, 1, 3).await;
    let hold = holds::create(&db.pool, event.id, &[seats[0].id], Duration::from_secs(60))
        .await
        .expect("hold");
    orders::place(
        &db.pool,
        &common::tokens(),
        "key-publish-1",
        &PlaceOrder { hold_id: hold.id },
    )
    .await
    .expect("order");

    let mut tx = db.pool.begin().await.expect("tx");
    sqlx::query("INSERT INTO outbox (id, topic, payload) VALUES ($1, 'order.confirmed', '{}')")
        .bind(uuid::Uuid::now_v7())
        .execute(&mut *tx)
        .await
        .expect("uncommitted row");

    let sent = outbox::publish_once(&db.pool, &mut redis.conn, &redis.stream, 100)
        .await
        .expect("publish");
    tx.rollback().await.expect("rollback");
    let again = outbox::publish_once(&db.pool, &mut redis.conn, &redis.stream, 100)
        .await
        .expect("publish again");

    let length: i64 = redis::cmd("XLEN")
        .arg(&redis.stream)
        .query_async(&mut redis.conn)
        .await
        .expect("xlen");
    assert_eq!((sent, again, length), (1, 0, 1));
}

#[tokio::test]
async fn consumer_issues_tickets_and_ignores_redelivery() {
    let db = TestDb::start().await;
    let mut redis = TestRedis::start().await;
    let (event, seats) = common::event_with_seats(&db.pool, 1, 2).await;
    let ids: Vec<_> = seats.iter().map(|s| s.id).collect();
    let hold = holds::create(&db.pool, event.id, &ids, Duration::from_secs(60))
        .await
        .expect("hold");
    let order = orders::place(
        &db.pool,
        &common::tokens(),
        "key-tickets-1",
        &PlaceOrder { hold_id: hold.id },
    )
    .await
    .expect("order");
    outbox::publish_once(&db.pool, &mut redis.conn, &redis.stream, 100)
        .await
        .expect("publish");
    outbox::ensure_group(&mut redis.conn, &redis.stream, "tickets")
        .await
        .expect("group");

    let messages = outbox::read_new(&mut redis.conn, &redis.stream, "tickets", "c1", 10, 100)
        .await
        .expect("read")
        .messages;
    assert_eq!(messages.len(), 1);
    let message = &messages[0];
    assert_eq!(message.payload.seat_ids.len(), 2);

    let first = tickets::issue(&db.pool, &message.message_id, &message.payload)
        .await
        .expect("first delivery");
    let second = tickets::issue(&db.pool, &message.message_id, &message.payload)
        .await
        .expect("second delivery");
    outbox::ack(&mut redis.conn, &redis.stream, "tickets", &message.entry_id)
        .await
        .expect("ack");

    assert!(first);
    assert!(!second);
    let order_id: uuid::Uuid = serde_json::from_value(order.body["id"].clone()).expect("order id");
    let issued = tickets::for_order(&db.pool, order_id)
        .await
        .expect("tickets");
    assert_eq!(issued.len(), 2);
}

#[tokio::test]
async fn message_left_unacked_by_a_crashed_consumer_is_claimed() {
    let db = TestDb::start().await;
    let mut redis = TestRedis::start().await;
    outbox::ensure_group(&mut redis.conn, &redis.stream, "tickets")
        .await
        .expect("group");
    let payload = OrderConfirmed {
        order_id: uuid::Uuid::now_v7(),
        event_id: uuid::Uuid::now_v7(),
        seat_ids: vec![],
    };
    redis::cmd("XADD")
        .arg(&redis.stream)
        .arg("*")
        .arg("message_id")
        .arg("m-1")
        .arg("payload")
        .arg(serde_json::to_string(&payload).expect("json"))
        .query_async::<String>(&mut redis.conn)
        .await
        .expect("xadd");

    let crashed = outbox::read_new(
        &mut redis.conn,
        &redis.stream,
        "tickets",
        "crashed",
        10,
        100,
    )
    .await
    .expect("read");
    assert_eq!(crashed.messages.len(), 1);
    tokio::time::sleep(Duration::from_millis(60)).await;

    let claimed = outbox::claim_stale(&mut redis.conn, &redis.stream, "tickets", "healthy", 50, 10)
        .await
        .expect("claim")
        .messages;
    assert_eq!(claimed.len(), 1);
    assert_eq!(claimed[0].message_id, "m-1");
    drop(db);
}

#[tokio::test]
async fn blocking_reads_outlast_the_default_response_timeout() {
    let redis = TestRedis::start().await;
    let client = redis::Client::open(redis.url.as_str()).expect("url");
    let mut conn = outbox::consumer_connection(client, 1_500)
        .await
        .expect("connects");
    outbox::ensure_group(&mut conn, &redis.stream, "tickets")
        .await
        .expect("group");

    let started = std::time::Instant::now();
    let batch = outbox::read_new(&mut conn, &redis.stream, "tickets", "idle", 10, 1_500)
        .await
        .expect("an idle read returns empty instead of timing out");
    assert!(batch.messages.is_empty());
    assert!(started.elapsed() >= Duration::from_millis(1_400));
}

#[tokio::test]
async fn malformed_entries_go_to_the_dead_letter_stream() {
    let mut redis = TestRedis::start().await;
    outbox::ensure_group(&mut redis.conn, &redis.stream, "tickets")
        .await
        .expect("group");
    let good = serde_json::json!({
        "order_id": uuid::Uuid::now_v7(),
        "event_id": uuid::Uuid::now_v7(),
        "seat_ids": [uuid::Uuid::now_v7()]
    });
    let _: String = redis::cmd("XADD")
        .arg(&redis.stream)
        .arg("*")
        .arg("message_id")
        .arg("broken")
        .query_async(&mut redis.conn)
        .await
        .expect("xadd");
    let _: String = redis::cmd("XADD")
        .arg(&redis.stream)
        .arg("*")
        .arg("message_id")
        .arg("fine")
        .arg("payload")
        .arg(good.to_string())
        .query_async(&mut redis.conn)
        .await
        .expect("xadd");

    let batch = outbox::read_new(&mut redis.conn, &redis.stream, "tickets", "c1", 10, 100)
        .await
        .expect("one bad entry does not fail the batch");
    assert_eq!(batch.messages.len(), 1);
    assert_eq!(batch.messages[0].message_id, "fine");
    assert_eq!(batch.malformed.len(), 1);

    outbox::dead_letter(
        &mut redis.conn,
        &redis.stream,
        "tickets",
        &batch.malformed[0],
        "malformed entry",
    )
    .await
    .expect("dead letter");
    let dead: i64 = redis::cmd("XLEN")
        .arg(outbox::dead_letter_stream(&redis.stream))
        .query_async(&mut redis.conn)
        .await
        .expect("xlen");
    assert_eq!(dead, 1);
    assert_eq!(
        outbox::delivery_count(
            &mut redis.conn,
            &redis.stream,
            "tickets",
            &batch.malformed[0]
        )
        .await
        .expect("pending"),
        0
    );
    assert_eq!(
        outbox::delivery_count(
            &mut redis.conn,
            &redis.stream,
            "tickets",
            &batch.messages[0].entry_id
        )
        .await
        .expect("pending"),
        1
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn sweeps_and_overlapping_holds_never_deadlock() {
    let db = TestDb::start().await;
    let (event, seats) = common::event_with_seats(&db.pool, 1, 12).await;
    let ids: Vec<uuid::Uuid> = seats.iter().map(|s| s.id).collect();

    for round in 0..15 {
        for chunk in ids.chunks(3) {
            let _ = holds::create(&db.pool, event.id, chunk, Duration::from_millis(1)).await;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
        let tasks = (0..16).map(|i| {
            let pool = db.pool.clone();
            let ids = ids.clone();
            let event_id = event.id;
            tokio::spawn(async move {
                if i % 2 == 0 {
                    expiry::sweep_once(&pool, 2)
                        .await
                        .map(|_| ())
                        .map_err(|e| e.to_string())
                } else {
                    let start = (i + round) % 10;
                    let pick: Vec<uuid::Uuid> = ids[start..start + 3].to_vec();
                    match holds::create(&pool, event_id, &pick, Duration::from_millis(1)).await {
                        Ok(_) | Err(teserach_core::AppError::Conflict { .. }) => Ok(()),
                        Err(other) => Err(other.to_string()),
                    }
                }
            })
        });
        for result in join_all(tasks).await {
            result
                .expect("task finishes")
                .expect("no deadlock or internal error");
        }
    }
}
