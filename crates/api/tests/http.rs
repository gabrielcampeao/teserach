use std::sync::Arc;
use std::time::Duration;

use futures::future::join_all;
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use teserach_api::AppState;
use teserach_core::metrics::Metrics;
use teserach_testkit::{TestDb, TestRedis};
use tokio::net::TcpListener;

const ADMIN: &str = "test-admin-token-0123456789abcdef";

struct TestApp {
    base: String,
    metrics_base: String,
    http: Client,
    _db: TestDb,
}

async fn spawn(rate_limit_per_minute: u64) -> TestApp {
    let db = TestDb::start().await;
    let pool = db.pool.clone();
    spawn_with_pool(db, pool, rate_limit_per_minute).await
}

async fn spawn_with_pool(db: TestDb, pool: PgPool, rate_limit_per_minute: u64) -> TestApp {
    let redis = TestRedis::start().await;
    let state = AppState {
        pool,
        redis: redis.conn.clone(),
        metrics: Arc::new(Metrics::default()),
        hold_ttl: Duration::from_secs(120),
        rate_limit_per_minute,
        trust_forwarded_for: true,
        instance: "api-test-0".into(),
        admin_token: Some(ADMIN.into()),
        order_tokens: teserach_testkit::tokens(),
    };
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port is free");
    let metrics_listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port is free");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let metrics_base = format!("http://{}", metrics_listener.local_addr().expect("address"));
    tokio::spawn(teserach_api::serve(
        listener,
        metrics_listener,
        state,
        std::future::pending(),
    ));
    TestApp {
        base,
        metrics_base,
        http: Client::new(),
        _db: db,
    }
}

fn unique_ip() -> String {
    let bytes = uuid::Uuid::new_v4().into_bytes();
    format!("10.{}.{}.{}", bytes[0], bytes[1], bytes[2])
}

impl TestApp {
    async fn anonymous_hold(&self, forwarded_for: &str) -> StatusCode {
        self.http
            .post(format!("{}/v1/holds", self.base))
            .header("x-forwarded-for", forwarded_for)
            .json(&json!({}))
            .send()
            .await
            .expect("request is sent")
            .status()
    }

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

    async fn create_event(&self, token: Option<&str>) -> (StatusCode, Value) {
        let mut request = self
            .http
            .post(format!("{}/v1/events", self.base))
            .json(&json!({
                "name": "Concert",
                "starts_at": "2027-03-01T20:00:00Z",
                "price_cents": 3000,
                "rows": 2,
                "seats_per_row": 5
            }));
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        let response = request.send().await.expect("request is sent");
        let status = response.status();
        (status, response.json().await.unwrap_or(Value::Null))
    }

    async fn order_details(&self, id: &str, token: Option<&str>) -> (StatusCode, Value) {
        let mut request = self.http.get(format!("{}/v1/orders/{id}", self.base));
        if let Some(token) = token {
            request = request.header("X-Order-Token", token);
        }
        let response = request.send().await.expect("request is sent");
        let status = response.status();
        (status, response.json().await.unwrap_or(Value::Null))
    }

    async fn event(&self) -> (String, Vec<Value>) {
        let (status, event) = self.create_event(Some(ADMIN)).await;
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

    let id = order["id"].as_str().expect("id");
    let token = order["access_token"].as_str().expect("access token");
    let (status, fetched) = app.order_details(id, Some(token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(fetched["order"]["total_cents"], 6000);
    assert!(fetched["order"].get("access_token").is_none());

    let (status, _) = app.order_details(id, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = app.order_details(id, Some(&"f".repeat(64))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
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
    let limited = unique_ip();
    let mut statuses = Vec::new();
    for _ in 0..7 {
        statuses.push(app.anonymous_hold(&limited).await);
    }
    let other = app.anonymous_hold(&unique_ip()).await;

    assert_eq!(statuses[0], StatusCode::UNPROCESSABLE_ENTITY);
    assert!(statuses.contains(&StatusCode::TOO_MANY_REQUESTS));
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
        .get(format!("{}/metrics", app.metrics_base))
        .send()
        .await
        .expect("metrics")
        .text()
        .await
        .expect("text");
    assert!(metrics.contains(
        "teserach_http_requests_total{method=\"POST\",route=\"/v1/events\",status=\"201\"} 1"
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
    assert!(page.contains("<title>Teserach</title>"));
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

#[tokio::test]
async fn creating_events_needs_the_admin_token() {
    let app = spawn(0).await;
    let (status, body) = app.create_event(None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "unauthorized");
    let (status, _) = app.create_event(Some("not-the-admin-token-at-all")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = app.create_event(Some(ADMIN)).await;
    assert_eq!(status, StatusCode::CREATED);
}

#[tokio::test]
async fn spoofed_forwarded_prefixes_do_not_reset_the_limit() {
    let app = spawn(2).await;
    let client = unique_ip();
    let mut statuses = Vec::new();
    for _ in 0..5 {
        let spoofed = format!("{}, {client}", unique_ip());
        statuses.push(app.anonymous_hold(&spoofed).await);
    }
    assert!(statuses.contains(&StatusCode::TOO_MANY_REQUESTS));
}

#[tokio::test]
async fn malformed_forwarded_headers_share_one_bucket() {
    let app = spawn(2).await;
    let mut statuses = Vec::new();
    for garbage in ["not an ip", "999.1.1.1", "", "10.0.0.1, banana"] {
        statuses.push(app.anonymous_hold(garbage).await);
    }
    assert!(statuses.contains(&StatusCode::TOO_MANY_REQUESTS));
}

#[tokio::test]
async fn metrics_stay_off_the_public_listener() {
    let app = spawn(0).await;
    let public = app
        .http
        .get(format!("{}/metrics", app.base))
        .send()
        .await
        .expect("request is sent");
    assert_eq!(public.status(), StatusCode::NOT_FOUND);

    for i in 0..5 {
        let method = reqwest::Method::from_bytes(format!("PROBE{i}").as_bytes()).expect("method");
        app.http
            .request(method, format!("{}/healthz", app.base))
            .send()
            .await
            .expect("request is sent");
    }
    let text = app
        .http
        .get(format!("{}/metrics", app.metrics_base))
        .send()
        .await
        .expect("metrics")
        .text()
        .await
        .expect("text");
    assert!(!text.contains("PROBE"));
    assert!(text.contains("method=\"other\""));
}

async fn assert_unavailable(app: &TestApp) {
    let response = app
        .http
        .get(format!("{}/v1/events", app.base))
        .send()
        .await
        .expect("request is sent");
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let retry_after = response
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    assert!(retry_after.is_some_and(|seconds| seconds > 0));
    let body: Value = response.json().await.expect("body is json");
    assert_eq!(body["error"], "unavailable");
}

#[tokio::test]
async fn an_exhausted_pool_answers_503_and_recovers() {
    let db = TestDb::start().await;
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_millis(300))
        .connect(&db.url)
        .await
        .expect("pool connects");
    let app = spawn_with_pool(db, pool.clone(), 1000).await;
    let held = pool.acquire().await.expect("connection is free");
    assert_unavailable(&app).await;
    drop(held);
    assert_eq!(app.get("/v1/events").await.0, StatusCode::OK);
}

#[tokio::test]
async fn an_unreachable_database_answers_503() {
    let db = TestDb::start().await;
    let unused = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port is free");
    let address = unused.local_addr().expect("address");
    drop(unused);
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(300))
        .connect_lazy(&format!("postgres://postgres:postgres@{address}/missing"))
        .expect("url parses");
    let app = spawn_with_pool(db, pool, 1000).await;
    assert_unavailable(&app).await;
}
