use std::env;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use teserach_api::AppState;
use teserach_core::metrics::Metrics;
use teserach_core::orders::OrderTokens;
use tracing_subscriber::EnvFilter;

fn var(name: &str, default: &str) -> String {
    env::var(name).unwrap_or_else(|_| default.to_owned())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let database_url = env::var("DATABASE_URL").context("DATABASE_URL is required")?;
    let pool = teserach_core::db::connect(&database_url, var("DATABASE_POOL_SIZE", "20").parse()?)
        .await
        .context("connecting to PostgreSQL")?;

    match env::args().nth(1).as_deref() {
        Some("migrate") => {
            teserach_core::db::migrate(&pool)
                .await
                .context("running migrations")?;
            tracing::info!("migrations applied");
            return Ok(());
        }
        Some("purge-keys") => {
            let hours: u64 = var("IDEMPOTENCY_RETENTION_HOURS", "24").parse()?;
            let removed = teserach_core::expiry::purge_idempotency_keys(
                &pool,
                Duration::from_secs(hours * 3600),
            )
            .await?;
            tracing::info!(removed, "expired idempotency keys purged");
            return Ok(());
        }
        Some(other) => anyhow::bail!("unknown command {other}, expected migrate or purge-keys"),
        None => {}
    }

    let redis_url = env::var("REDIS_URL").context("REDIS_URL is required")?;
    let redis = redis::aio::ConnectionManager::new(redis::Client::open(redis_url)?)
        .await
        .context("connecting to Redis")?;

    let state = AppState {
        pool,
        redis,
        metrics: Arc::new(Metrics::default()),
        hold_ttl: Duration::from_secs(var("HOLD_TTL_SECONDS", "300").parse()?),
        rate_limit_per_minute: var("RATE_LIMIT_PER_MINUTE", "600").parse()?,
        trust_forwarded_for: var("TRUST_FORWARDED_FOR", "false").parse()?,
        instance: var("POD_NAME", "local"),
        admin_token: env::var("ADMIN_TOKEN").ok().filter(|t| t.len() >= 24),
        order_tokens: OrderTokens::new(
            env::var("ORDER_TOKEN_SECRET")
                .context("ORDER_TOKEN_SECRET is required")?
                .as_bytes(),
        )?,
    };

    let bind = var("BIND_ADDR", "0.0.0.0:8080");
    let metrics_bind = var("METRICS_ADDR", "0.0.0.0:9090");
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    let metrics_listener = tokio::net::TcpListener::bind(&metrics_bind).await?;
    tracing::info!(%bind, %metrics_bind, "api listening");
    teserach_api::serve(listener, metrics_listener, state, shutdown_signal()).await?;
    Ok(())
}

async fn shutdown_signal() {
    let mut term = match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        Ok(signal) => signal,
        Err(_) => return std::future::pending().await,
    };
    tokio::select! {
        _ = term.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
    tracing::info!("shutdown requested, draining connections");
}
