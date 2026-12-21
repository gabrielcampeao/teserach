use std::env;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use axum::Router;
use axum::extract::State;
use axum::routing::get;
use redis::aio::ConnectionManager;
use sqlx::PgPool;
use teserach_core::metrics::Metrics;
use teserach_core::outbox::{self, Batch, ORDERS_STREAM};
use teserach_core::{expiry, tickets};
use tokio::sync::watch;
use tracing_subscriber::EnvFilter;

const GROUP: &str = "tickets";
const BLOCK_MS: usize = 2_000;

#[derive(Clone)]
struct Worker {
    pool: PgPool,
    redis: ConnectionManager,
    stream: ConnectionManager,
    metrics: Arc<Metrics>,
    consumer: String,
}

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
    let redis_url = env::var("REDIS_URL").context("REDIS_URL is required")?;
    let pool =
        teserach_core::db::connect(&database_url, var("DATABASE_POOL_SIZE", "5").parse()?).await?;
    let client = redis::Client::open(redis_url)?;
    let redis = ConnectionManager::new(client.clone()).await?;
    let stream = outbox::consumer_connection(client, BLOCK_MS).await?;
    let worker = Worker {
        pool,
        redis,
        stream,
        metrics: Arc::new(Metrics::default()),
        consumer: var("POD_NAME", "worker-local"),
    };

    let (stop_tx, stop_rx) = watch::channel(false);
    let tasks = vec![
        tokio::spawn(sweeper(worker.clone(), stop_rx.clone())),
        tokio::spawn(publisher(worker.clone(), stop_rx.clone())),
        tokio::spawn(consumer(worker.clone(), stop_rx.clone())),
    ];

    let app = Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route(
            "/metrics",
            get(|State(w): State<Worker>| async move { w.metrics.render() }),
        )
        .with_state(worker.clone());
    let listener = tokio::net::TcpListener::bind(var("BIND_ADDR", "0.0.0.0:9090")).await?;
    let mut server_stop = stop_rx.clone();
    let server = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = server_stop.changed().await;
            })
            .await
    });

    shutdown_signal().await;
    tracing::info!("stopping worker loops");
    let _ = stop_tx.send(true);
    for task in tasks {
        let _ = task.await;
    }
    let _ = server.await;
    Ok(())
}

async fn pause(stop: &mut watch::Receiver<bool>, period: Duration) -> bool {
    tokio::select! {
        _ = tokio::time::sleep(period) => !*stop.borrow(),
        _ = stop.changed() => false,
    }
}

async fn sweeper(w: Worker, mut stop: watch::Receiver<bool>) {
    loop {
        match expiry::sweep_once(&w.pool, 500).await {
            Ok(0) => {}
            Ok(n) => {
                w.metrics.add("teserach_holds_expired_total", &[], n);
                tracing::info!(expired = n, "holds expired");
                continue;
            }
            Err(err) => tracing::error!(error = %err, "sweep failed"),
        }
        if !pause(&mut stop, Duration::from_secs(1)).await {
            return;
        }
    }
}

async fn publisher(mut w: Worker, mut stop: watch::Receiver<bool>) {
    loop {
        match outbox::publish_once(&w.pool, &mut w.redis, ORDERS_STREAM, 200).await {
            Ok(0) => {}
            Ok(n) => {
                w.metrics.add("teserach_outbox_published_total", &[], n);
                continue;
            }
            Err(err) => tracing::error!(error = %err, "publish failed"),
        }
        if !pause(&mut stop, Duration::from_millis(200)).await {
            return;
        }
    }
}

async fn consumer(mut w: Worker, mut stop: watch::Receiver<bool>) {
    while let Err(err) = outbox::ensure_group(&mut w.stream, ORDERS_STREAM, GROUP).await {
        tracing::error!(error = %err, "could not create consumer group");
        if !pause(&mut stop, Duration::from_secs(2)).await {
            return;
        }
    }
    loop {
        if *stop.borrow() {
            return;
        }
        let claimed =
            match outbox::claim_stale(&mut w.stream, ORDERS_STREAM, GROUP, &w.consumer, 30_000, 50)
                .await
            {
                Ok(batch) => batch,
                Err(err) => {
                    tracing::error!(error = %err, "claiming stale entries failed");
                    Batch::default()
                }
            };
        let batch = if claimed.messages.is_empty() && claimed.malformed.is_empty() {
            match outbox::read_new(
                &mut w.stream,
                ORDERS_STREAM,
                GROUP,
                &w.consumer,
                50,
                BLOCK_MS,
            )
            .await
            {
                Ok(batch) => batch,
                Err(err) => {
                    tracing::error!(error = %err, "stream read failed");
                    if !pause(&mut stop, Duration::from_secs(1)).await {
                        return;
                    }
                    continue;
                }
            }
        } else {
            claimed
        };
        handle(&mut w, batch).await;
    }
}

async fn handle(w: &mut Worker, batch: Batch) {
    for entry_id in &batch.malformed {
        retire(w, entry_id, "malformed entry").await;
    }
    for message in batch.messages {
        match tickets::issue(&w.pool, &message.message_id, &message.payload).await {
            Ok(first) => {
                let result = if first { "issued" } else { "duplicate" };
                w.metrics
                    .inc("teserach_ticket_messages_total", &[("result", result)]);
                if let Err(err) =
                    outbox::ack(&mut w.stream, ORDERS_STREAM, GROUP, &message.entry_id).await
                {
                    tracing::error!(error = %err, "ack failed");
                }
            }
            Err(err) => {
                tracing::error!(error = %err, message = %message.message_id, "ticket issue failed");
                let deliveries =
                    outbox::delivery_count(&mut w.stream, ORDERS_STREAM, GROUP, &message.entry_id)
                        .await
                        .unwrap_or(0);
                if deliveries >= outbox::MAX_DELIVERIES {
                    retire(w, &message.entry_id, &err.to_string()).await;
                }
            }
        }
    }
}

async fn retire(w: &mut Worker, entry_id: &str, reason: &str) {
    match outbox::dead_letter(&mut w.stream, ORDERS_STREAM, GROUP, entry_id, reason).await {
        Ok(()) => {
            w.metrics.inc("teserach_dead_letters_total", &[]);
            tracing::warn!(entry = %entry_id, %reason, "entry moved to the dead letter stream");
        }
        Err(err) => tracing::error!(error = %err, entry = %entry_id, "dead letter failed"),
    }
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
}
