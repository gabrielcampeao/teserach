use teserach_testkit as common;

use std::time::Duration;

use futures::future::join_all;
use teserach_core::AppError;
use teserach_core::holds;
use teserach_testkit::TestDb;

const TTL: Duration = Duration::from_secs(300);

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn two_hundred_clients_one_seat_one_winner() {
    let db = TestDb::start().await;
    let (event, seats) = common::event_with_seats(&db.pool, 1, 1).await;
    let seat = seats[0].id;

    let attempts = (0..200).map(|_| {
        let pool = db.pool.clone();
        tokio::spawn(async move { holds::create(&pool, event.id, &[seat], TTL).await })
    });
    let results: Vec<_> = join_all(attempts)
        .await
        .into_iter()
        .map(|r| r.expect("task finishes"))
        .collect();

    let wins = results.iter().filter(|r| r.is_ok()).count();
    let conflicts = results
        .iter()
        .filter(|r| matches!(r, Err(AppError::Conflict { seats }) if seats == &vec![seat]))
        .count();
    assert_eq!(wins, 1);
    assert_eq!(conflicts, 199);
    assert_eq!(common::seat_state(&db.pool, seat).await, "held");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn overlapping_requests_never_split_a_hold() {
    let db = TestDb::start().await;
    let (event, seats) = common::event_with_seats(&db.pool, 10, 30).await;

    let (triples, _) = seats.as_chunks::<3>();
    let rounds = triples.iter().take(100).map(|[first, middle, last]| {
        let (s1, s2, s3) = (first.id, middle.id, last.id);
        let (a, b) = (db.pool.clone(), db.pool.clone());
        let event_id = event.id;
        async move {
            let left =
                tokio::spawn(async move { holds::create(&a, event_id, &[s1, s2], TTL).await });
            let right =
                tokio::spawn(async move { holds::create(&b, event_id, &[s3, s2], TTL).await });
            let (left, right) = (
                left.await.expect("left finishes"),
                right.await.expect("right finishes"),
            );
            (left.is_ok(), right.is_ok())
        }
    });
    let outcomes = join_all(rounds).await;

    assert_eq!(outcomes.len(), 100);
    assert!(
        outcomes.iter().all(|(l, r)| l ^ r),
        "exactly one side wins every round"
    );
    let orphans = common::count(
        &db.pool,
        "SELECT count(*) FROM seats s WHERE s.state = 'held'
         AND NOT EXISTS (SELECT 1 FROM hold_seats hs WHERE hs.seat_id = s.id AND hs.active)",
    )
    .await;
    assert_eq!(orphans, 0);
    let held = common::count(&db.pool, "SELECT count(*) FROM seats WHERE state = 'held'").await;
    assert_eq!(held, 200);
}

#[tokio::test]
async fn duplicate_seat_in_request_is_rejected() {
    let db = TestDb::start().await;
    let (event, seats) = common::event_with_seats(&db.pool, 1, 2).await;
    let result = holds::create(&db.pool, event.id, &[seats[0].id, seats[0].id], TTL).await;
    assert!(matches!(result, Err(AppError::Validation(_))));
    assert_eq!(common::seat_state(&db.pool, seats[0].id).await, "available");
}

#[tokio::test]
async fn seat_from_another_event_is_not_found() {
    let db = TestDb::start().await;
    let (first, _) = common::event_with_seats(&db.pool, 1, 1).await;
    let (_, other_seats) = common::event_with_seats(&db.pool, 1, 1).await;
    let result = holds::create(&db.pool, first.id, &[other_seats[0].id], TTL).await;
    assert!(matches!(result, Err(AppError::NotFound)));
}

#[tokio::test]
async fn hold_limit_is_enforced() {
    let db = TestDb::start().await;
    let (event, seats) = common::event_with_seats(&db.pool, 1, 9).await;
    let ids: Vec<_> = seats.iter().map(|s| s.id).collect();
    assert!(matches!(
        holds::create(&db.pool, event.id, &ids, TTL).await,
        Err(AppError::Validation(_))
    ));
    assert!(matches!(
        holds::create(&db.pool, event.id, &[], TTL).await,
        Err(AppError::Validation(_))
    ));
}
