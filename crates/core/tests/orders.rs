use teserach_testkit as common;

use std::time::Duration;

use futures::future::join_all;
use teserach_core::orders::{self, PlaceOrder};
use teserach_core::{AppError, holds};
use teserach_testkit::TestDb;
use uuid::Uuid;

const TTL: Duration = Duration::from_secs(300);

async fn held(db: &TestDb, seats: usize) -> (Uuid, Vec<Uuid>) {
    let (event, all) = common::event_with_seats(&db.pool, 1, 10).await;
    let ids: Vec<Uuid> = all.iter().take(seats).map(|s| s.id).collect();
    let hold = holds::create(&db.pool, event.id, &ids, TTL)
        .await
        .expect("hold is created");
    (hold.id, ids)
}

#[tokio::test]
async fn order_sells_the_seats_and_writes_the_outbox() {
    let db = TestDb::start().await;
    let (hold_id, seats) = held(&db, 2).await;

    let response = orders::place(
        &db.pool,
        &common::tokens(),
        "key-order-1",
        &PlaceOrder { hold_id },
    )
    .await
    .expect("order is placed");

    assert_eq!(response.status, 201);
    assert_eq!(response.body["total_cents"], 9000);
    for seat in seats {
        assert_eq!(common::seat_state(&db.pool, seat).await, "sold");
    }
    assert_eq!(
        common::count(&db.pool, "SELECT count(*) FROM outbox").await,
        1
    );
}

#[tokio::test]
async fn same_key_same_body_returns_same_order() {
    let db = TestDb::start().await;
    let (hold_id, _) = held(&db, 1).await;
    let request = PlaceOrder { hold_id };

    let first = orders::place(&db.pool, &common::tokens(), "key-repeat-1", &request)
        .await
        .expect("first call");
    let second = orders::place(&db.pool, &common::tokens(), "key-repeat-1", &request)
        .await
        .expect("second call");

    assert_eq!(first, second);
    assert_eq!(
        common::count(&db.pool, "SELECT count(*) FROM orders").await,
        1
    );
}

#[tokio::test]
async fn same_key_different_body_is_rejected() {
    let db = TestDb::start().await;
    let (hold_a, _) = held(&db, 1).await;
    let (hold_b, _) = held(&db, 1).await;

    orders::place(
        &db.pool,
        &common::tokens(),
        "key-mismatch",
        &PlaceOrder { hold_id: hold_a },
    )
    .await
    .expect("first call");
    let second = orders::place(
        &db.pool,
        &common::tokens(),
        "key-mismatch",
        &PlaceOrder { hold_id: hold_b },
    )
    .await;

    assert!(matches!(second, Err(AppError::IdempotencyMismatch)));
    assert_eq!(
        common::count(&db.pool, "SELECT count(*) FROM orders").await,
        1
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn fifty_parallel_calls_same_key_create_one_order() {
    let db = TestDb::start().await;
    let (hold_id, _) = held(&db, 3).await;

    let calls = (0..50).map(|_| {
        let pool = db.pool.clone();
        tokio::spawn(async move {
            orders::place(
                &pool,
                &common::tokens(),
                "key-parallel",
                &PlaceOrder { hold_id },
            )
            .await
        })
    });
    let responses: Vec<_> = join_all(calls)
        .await
        .into_iter()
        .map(|r| r.expect("task finishes").expect("call succeeds"))
        .collect();

    assert!(responses.iter().all(|r| r == &responses[0]));
    assert_eq!(responses[0].status, 201);
    assert_eq!(
        common::count(&db.pool, "SELECT count(*) FROM orders").await,
        1
    );
    assert_eq!(
        common::count(&db.pool, "SELECT count(*) FROM outbox").await,
        1
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn different_keys_on_one_hold_sell_it_once() {
    let db = TestDb::start().await;
    let (hold_id, _) = held(&db, 2).await;

    let calls = (0..20).map(|i| {
        let pool = db.pool.clone();
        tokio::spawn(async move {
            orders::place(
                &pool,
                &common::tokens(),
                &format!("key-distinct-{i:02}"),
                &PlaceOrder { hold_id },
            )
            .await
        })
    });
    let statuses: Vec<u16> = join_all(calls)
        .await
        .into_iter()
        .map(|r| r.expect("task finishes").expect("call succeeds").status)
        .collect();

    assert_eq!(statuses.iter().filter(|s| **s == 201).count(), 1);
    assert_eq!(statuses.iter().filter(|s| **s == 409).count(), 19);
    assert_eq!(
        common::count(&db.pool, "SELECT count(*) FROM orders").await,
        1
    );
}

#[tokio::test]
async fn expired_hold_returns_gone_before_any_sweep() {
    let db = TestDb::start().await;
    let (event, seats) = common::event_with_seats(&db.pool, 1, 1).await;
    let hold = holds::create(&db.pool, event.id, &[seats[0].id], Duration::from_millis(1))
        .await
        .expect("hold is created");
    tokio::time::sleep(Duration::from_millis(20)).await;

    let response = orders::place(
        &db.pool,
        &common::tokens(),
        "key-expired",
        &PlaceOrder { hold_id: hold.id },
    )
    .await
    .expect("call returns a stored response");

    assert_eq!(response.status, 410);
    assert_eq!(response.body["error"], "hold_expired");
    assert_eq!(common::seat_state(&db.pool, seats[0].id).await, "held");
    assert_eq!(
        common::count(&db.pool, "SELECT count(*) FROM orders").await,
        0
    );
}

#[tokio::test]
async fn failed_attempt_is_replayed_not_retried() {
    let db = TestDb::start().await;
    let (hold_id, _) = held(&db, 1).await;
    orders::place(
        &db.pool,
        &common::tokens(),
        "key-winner",
        &PlaceOrder { hold_id },
    )
    .await
    .expect("winner");

    let first = orders::place(
        &db.pool,
        &common::tokens(),
        "key-loser",
        &PlaceOrder { hold_id },
    )
    .await
    .expect("loser");
    let replay = orders::place(
        &db.pool,
        &common::tokens(),
        "key-loser",
        &PlaceOrder { hold_id },
    )
    .await
    .expect("replay");

    assert_eq!(first.status, 409);
    assert_eq!(replay, first);
}

#[tokio::test]
async fn unknown_hold_is_not_found() {
    let db = TestDb::start().await;
    let response = orders::place(
        &db.pool,
        &common::tokens(),
        "key-unknown",
        &PlaceOrder {
            hold_id: Uuid::now_v7(),
        },
    )
    .await
    .expect("stored response");
    assert_eq!(response.status, 404);
}

#[tokio::test]
async fn malformed_key_is_rejected_and_not_stored() {
    let db = TestDb::start().await;
    let (hold_id, _) = held(&db, 1).await;
    for key in ["short", "has space inside", &"x".repeat(201)] {
        let result = orders::place(&db.pool, &common::tokens(), key, &PlaceOrder { hold_id }).await;
        assert!(
            matches!(result, Err(AppError::Validation(_))),
            "key {key:?}"
        );
    }
    assert_eq!(
        common::count(&db.pool, "SELECT count(*) FROM idempotency_keys").await,
        0
    );
}

#[tokio::test]
async fn order_lookup_requires_the_access_token() {
    let db = TestDb::start().await;
    let (hold_id, _) = held(&db, 1).await;
    let response = orders::place(
        &db.pool,
        &common::tokens(),
        "key-token-1",
        &PlaceOrder { hold_id },
    )
    .await
    .expect("order is placed");
    let id: Uuid = serde_json::from_value(response.body["id"].clone()).expect("order id");
    let token = response.body["access_token"]
        .as_str()
        .expect("token is returned")
        .to_owned();
    assert_eq!(token.len(), 64);

    let found = orders::get(&db.pool, &common::tokens(), id, &token)
        .await
        .expect("owner reads the order");
    assert_eq!(found.id, id);
    assert!(matches!(
        orders::get(&db.pool, &common::tokens(), id, "0".repeat(64).as_str()).await,
        Err(AppError::NotFound)
    ));

    let stored: serde_json::Value =
        sqlx::query_scalar("SELECT response_body FROM idempotency_keys WHERE key = 'key-token-1'")
            .fetch_one(&db.pool)
            .await
            .expect("response is stored");
    assert!(stored.get("access_token").is_none());
    assert!(!stored.to_string().contains(&token));

    let other = teserach_core::orders::OrderTokens::new(&[7u8; 32]).expect("secret is long enough");
    assert!(matches!(
        orders::get(&db.pool, &other, id, &token).await,
        Err(AppError::NotFound)
    ));
    assert!(matches!(
        orders::get(&db.pool, &common::tokens(), id, "not hex").await,
        Err(AppError::NotFound)
    ));

    let replay = orders::place(
        &db.pool,
        &common::tokens(),
        "key-token-1",
        &PlaceOrder { hold_id },
    )
    .await
    .expect("replay succeeds");
    assert_eq!(replay.body["access_token"], token.as_str());
}
