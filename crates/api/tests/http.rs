use std::sync::Arc;
use std::time::Duration;

use futures::future::join_all;
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use tessera_api::AppState;
use tessera_core::metrics::Metrics;
use tessera_testkit::{TestDb, TestRedis};
use tokio::net::TcpListener;

struct TestApp {
    base: String,
    http: Client,
    _db: TestDb,
}

async fn spawn(rate_limit_per_minute: u64) -> TestApp {
    let db = TestDb::start().await;
    let redis = TestRedis::start().await;
    let state = AppState {
        pool: db.pool.clone(),
        redis: redis.conn.clone(),
        metrics: Arc::new(Metrics::default()),
        hold_ttl: Duration::from_secs(120),
        rate_limit_per_minute,
        trust_forwarded_for: true,
        instance: "api-test-0".into(),
    };
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port is free");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    tokio::spawn(tessera_api::serve(listener, state, std::future::pending()));
    TestApp {
        base,
        http: Client::new(),
        _db: db,
    }
}

impl TestApp {
    async fn post(&self, path: &str, body: Value) -> (StatusCode, Value) {
        let response = self
            .http
            .post(format!("{}{path}", self.base))
            .json(&body)
            .send()
            .await
            .expect("request is sent");
        let status = response.status();
        (status, response.json().await.unwrap_or(Value::Null))
    }

    async fn order(&self, key: Option<&str>, hold_id: &Value) -> (StatusCode, Value) {
        let mut request = self
            .http
            .post(format!("{}/v1/orders", self.base))
            .json(&json!({ "hold_id": hold_id }));
        if let Some(key) = key {
            request = request.header("Idempotency-Key", key);
        }
        let response = request.send().await.expect("request is sent");
        let status = response.status();
        (status, response.json().await.unwrap_or(Value::Null))
    }

    async fn get(&self, path: &str) -> (StatusCode, Value) {
        let response = self
            .http
            .get(format!("{}{path}", self.base))
            .send()
            .await
            .expect("request is sent");
        let status = response.status();
        (status, response.json().await.unwrap_or(Value::Null))
    }

    async fn event(&self) -> (String, Vec<Value>) {
        let (status, event) = self
            .post(
                "/v1/events",
                json!({
                    "name": "Concert",
                    "starts_at": "2027-03-01T20:00:00Z",
                    "price_cents": 3000,
                    "rows": 2,
                    "seats_per_row": 5
                }),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED);
        let id = event["id"].as_str().expect("event id").to_owned();
        let (_, seats) = self.get(&format!("/v1/events/{id}/seats")).await;
        (id, seats.as_array().expect("seat list").clone())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn booking_flow_over_http() {
    let app = spawn(0).await;
    let (event_id, seats) = app.event().await;
    assert_eq!(seats.len(), 10);
    assert_eq!(seats[0]["label"], "A1");

    let (status, hold) = app
        .post(
            "/v1/holds",
            json!({ "event_id": event_id, "seat_ids": [seats[0]["id"], seats[1]["id"]] }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, conflict) = app
        .post(
            "/v1/holds",
            json!({ "event_id": event_id, "seat_ids": [seats[1]["id"]] }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(conflict["error"], "seats_unavailable");
    assert_eq!(conflict["seats"][0], seats[1]["id"]);

    let (status, missing) = app.order(None, &hold["id"]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(missing["error"], "bad_request");

    let (status, order) = app.order(Some("http-key-0001"), &hold["id"]).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(order["total_cents"], 6000);
    let (status, replay) = app.order(Some("http-key-0001"), &hold["id"]).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(replay, order);

    let (status, fetched) = app
        .get(&format!("/v1/orders/{}", order["id"].as_str().expect("id")))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(fetched["order"], order);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn invalid_payloads_get_json_errors() {
    let app = spawn(0).await;
    let (status, body) = app
        .post("/v1/holds", json!({ "event_id": "not a uuid" }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "validation_failed");

    let (status, body) = app
        .get("/v1/events/0190b8f5-0000-7000-8000-000000000000")
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "not_found");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn parallel_http_clients_get_one_seat_once() {
    let app = Arc::new(spawn(0).await);
    let (event_id, seats) = app.event().await;
    let seat = seats[3]["id"].clone();

    let attempts = (0..60).map(|_| {
        let app = app.clone();
        let body = json!({ "event_id": event_id, "seat_ids": [seat] });
        tokio::spawn(async move { app.post("/v1/holds", body).await.0 })
    });
    let statuses: Vec<StatusCode> = join_all(attempts)
        .await
        .into_iter()
        .map(|r| r.expect("task finishes"))
        .collect();

    assert_eq!(
        statuses
            .iter()
            .filter(|s| **s == StatusCode::CREATED)
            .count(),
        1
    );
    assert_eq!(
        statuses
            .iter()
            .filter(|s| **s == StatusCode::CONFLICT)
            .count(),
        59
    );
}

#[tokio::test]
async fn rate_limit_applies_per_client() {
    let app = spawn(3).await;
    let mut statuses = Vec::new();
    for _ in 0..4 {
        let response = app
            .http
            .post(format!("{}/v1/holds", app.base))
            .header("x-forwarded-for", "203.0.113.7")
            .json(&json!({}))
            .send()
            .await
            .expect("request is sent");
        statuses.push(response.status());
    }
    let other = app
        .http
        .post(format!("{}/v1/holds", app.base))
        .header("x-forwarded-for", "203.0.113.8")
        .json(&json!({}))
        .send()
        .await
        .expect("request is sent")
        .status();

    assert_eq!(statuses[3], StatusCode::TOO_MANY_REQUESTS);
    assert!(
        statuses[..3]
            .iter()
            .all(|s| *s == StatusCode::UNPROCESSABLE_ENTITY)
    );
    assert_eq!(other, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn health_ready_metrics_and_page() {
    let app = spawn(0).await;
    let health = app
        .http
        .get(format!("{}/healthz", app.base))
        .send()
        .await
        .expect("health");
    assert_eq!(health.status(), StatusCode::OK);
    assert_eq!(health.headers()["x-served-by"], "api-test-0");
    let ready = app
        .http
        .get(format!("{}/readyz", app.base))
        .send()
        .await
        .expect("ready");
    assert_eq!(ready.status(), StatusCode::OK);

    app.event().await;
    let metrics = app
        .http
        .get(format!("{}/metrics", app.base))
        .send()
        .await
        .expect("metrics")
        .text()
        .await
        .expect("text");
    assert!(metrics.contains(
        "tessera_http_requests_total{method=\"POST\",route=\"/v1/events\",status=\"201\"} 1"
    ));

    let page = app
        .http
        .get(&app.base)
        .send()
        .await
        .expect("page")
        .text()
        .await
        .expect("html");
    assert!(page.contains("<title>Tessera</title>"));
}

#[tokio::test]
async fn readiness_fails_when_postgres_is_gone() {
    let app = spawn(0).await;
    app._db.pool.close().await;
    let ready = app
        .http
        .get(format!("{}/readyz", app.base))
        .send()
        .await
        .expect("ready");
    assert_eq!(ready.status(), StatusCode::SERVICE_UNAVAILABLE);
}
