use chrono::{Duration as ChronoDuration, Utc};
use redis::aio::ConnectionManager;
use sqlx::PgPool;
use std::time::Duration;
use teserach_core::events::{self, NewEvent};
use teserach_core::model::{Event, Seat};

use testcontainers::core::Mount;
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, ImageExt, ReuseDirective};
use testcontainers_modules::postgres::Postgres;
use testcontainers_modules::redis::Redis;
use tokio::sync::OnceCell;
use uuid::Uuid;

static POSTGRES: OnceCell<(ContainerAsync<Postgres>, u16)> = OnceCell::const_new();
static REDIS: OnceCell<(ContainerAsync<Redis>, u16)> = OnceCell::const_new();

async fn postgres_port() -> u16 {
    let (_, port) = POSTGRES
        .get_or_init(|| async {
            let container = Postgres::default()
                .with_tag("18-alpine")
                .with_cmd(["postgres", "-c", "fsync=off", "-c", "max_connections=500"])
                .with_mount(Mount::tmpfs_mount("/var/lib/postgresql"))
                .with_container_name("teserach-test-postgres")
                .with_reuse(ReuseDirective::Always)
                .with_startup_timeout(Duration::from_secs(180))
                .start()
                .await
                .expect("postgres container starts");
            let port = container
                .get_host_port_ipv4(5432)
                .await
                .expect("postgres port is published");
            drop_leftover_databases(port).await;
            (container, port)
        })
        .await;
    *port
}

async fn admin_pool(port: u16) -> PgPool {
    let url = format!("postgres://postgres:postgres@127.0.0.1:{port}/postgres");
    for _ in 0..240 {
        if let Ok(pool) = teserach_core::db::connect(&url, 4).await {
            return pool;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    panic!("postgres never accepted connections");
}

async fn drop_leftover_databases(port: u16) {
    let admin = admin_pool(port).await;
    let names: Vec<String> =
        sqlx::query_scalar("SELECT datname::text FROM pg_database WHERE datname LIKE 'test\\_%'")
            .fetch_all(&admin)
            .await
            .expect("databases are listed");
    for name in names {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP DATABASE IF EXISTS \"{name}\" WITH (FORCE)"
        )))
        .execute(&admin)
        .await
        .expect("leftover database is dropped");
    }
    admin.close().await;
}

pub struct TestDb {
    pub pool: PgPool,
    pub url: String,
}

impl TestDb {
    pub async fn start() -> TestDb {
        let db = TestDb::empty().await;
        teserach_core::db::migrate(&db.pool)
            .await
            .expect("migrations run");
        db
    }

    pub async fn empty() -> TestDb {
        let port = postgres_port().await;
        let name = format!("test_{}", Uuid::new_v4().simple());
        let admin = admin_pool(port).await;
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE \"{name}\"")))
            .execute(&admin)
            .await
            .expect("test database is created");
        admin.close().await;
        let url = format!("postgres://postgres:postgres@127.0.0.1:{port}/{name}");
        let pool = teserach_core::db::connect(&url, 60)
            .await
            .expect("pool connects");
        TestDb { pool, url }
    }
}

pub struct TestRedis {
    pub conn: ConnectionManager,
    pub url: String,
    pub stream: String,
}

async fn redis_ready(url: &str) -> ConnectionManager {
    let client = redis::Client::open(url).expect("redis url parses");
    for _ in 0..240 {
        if let Ok(mut conn) = ConnectionManager::new(client.clone()).await
            && redis::cmd("PING")
                .query_async::<String>(&mut conn)
                .await
                .is_ok()
        {
            return conn;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    panic!("redis never answered PING");
}

impl TestRedis {
    pub async fn start() -> TestRedis {
        let (_, port) = REDIS
            .get_or_init(|| async {
                let container = Redis::default()
                    .with_tag("8-alpine")
                    .with_container_name("teserach-test-redis")
                    .with_reuse(ReuseDirective::Always)
                    .with_startup_timeout(Duration::from_secs(120))
                    .start()
                    .await
                    .expect("redis container starts");
                let port = container
                    .get_host_port_ipv4(6379)
                    .await
                    .expect("redis port is published");
                (container, port)
            })
            .await;
        let url = format!("redis://127.0.0.1:{port}");
        let conn = redis_ready(&url).await;
        TestRedis {
            conn,
            url,
            stream: format!("test.{}", Uuid::new_v4().simple()),
        }
    }
}

pub async fn event_with_seats(pool: &PgPool, rows: u8, seats_per_row: u8) -> (Event, Vec<Seat>) {
    let event = events::create(
        pool,
        NewEvent {
            name: "Opening night".into(),
            starts_at: Utc::now() + ChronoDuration::days(30),
            price_cents: 4500,
            rows,
            seats_per_row,
        },
    )
    .await
    .expect("event is created");
    let seats = events::seats(pool, event.id).await.expect("seats load");
    (event, seats)
}

pub async fn seat_state(pool: &PgPool, seat_id: uuid::Uuid) -> String {
    sqlx::query_scalar("SELECT state FROM seats WHERE id = $1")
        .bind(seat_id)
        .fetch_one(pool)
        .await
        .expect("seat exists")
}

pub async fn count(pool: &PgPool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(pool)
        .await
        .expect("count query runs")
}

pub fn tokens() -> teserach_core::orders::OrderTokens {
    teserach_core::orders::OrderTokens::new(b"teserach test order token secret 0123456789")
        .expect("test secret is long enough")
}
