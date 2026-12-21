mod extract;
mod page;
mod rate_limit;
mod routes;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use redis::aio::ConnectionManager;
use sqlx::PgPool;
use teserach_core::metrics::Metrics;
use teserach_core::orders::OrderTokens;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub redis: ConnectionManager,
    pub metrics: Arc<Metrics>,
    pub hold_ttl: Duration,
    pub rate_limit_per_minute: u64,
    pub trust_forwarded_for: bool,
    pub instance: String,
    pub admin_token: Option<String>,
    pub order_tokens: OrderTokens,
}

pub fn router(state: AppState) -> Router {
    routes::router(state)
}

pub async fn serve(
    listener: tokio::net::TcpListener,
    state: AppState,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(
        listener,
        router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown)
    .await
}
