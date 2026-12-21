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
        .expect("read");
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
    assert_eq!(crashed.len(), 1);
    tokio::time::sleep(Duration::from_millis(60)).await;

    let claimed = outbox::claim_stale(&mut redis.conn, &redis.stream, "tickets", "healthy", 50, 10)
        .await
        .expect("claim");
    assert_eq!(claimed.len(), 1);
    assert_eq!(claimed[0].message_id, "m-1");
    drop(db);
}
