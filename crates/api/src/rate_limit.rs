use std::net::{IpAddr, SocketAddr};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use axum::extract::{ConnectInfo, MatchedPath, Request, State};
use axum::http::{HeaderValue, Method};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use teserach_core::AppError;

use crate::AppState;

fn client_ip(state: &AppState, req: &Request) -> String {
    if state.trust_forwarded_for {
        let appended = req
            .headers()
            .get_all("x-forwarded-for")
            .iter()
            .next_back()
            .map(|v| v.to_str().ok().and_then(|v| v.rsplit(',').next()));
        match appended {
            Some(Some(entry)) => {
                return match entry.trim().parse::<IpAddr>() {
                    Ok(ip) => ip.to_string(),
                    Err(_) => "malformed-forwarded-for".into(),
                };
            }
            Some(None) => return "malformed-forwarded-for".into(),
            None => {}
        }
    }
    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip().to_string())
        .unwrap_or_else(|| "unknown".into())
}

async fn over_limit(state: &AppState, ip: &str) -> bool {
    if state.rate_limit_per_minute == 0 {
        return false;
    }
    let minute = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() / 60)
        .unwrap_or_default();
    let key = format!("teserach:rate:{ip}:{minute}");
    let mut redis = state.redis.clone();
    let counted: Result<(u64,), redis::RedisError> = redis::pipe()
        .atomic()
        .incr(&key, 1)
        .expire(&key, 120)
        .ignore()
        .query_async(&mut redis)
        .await;
    match counted {
        Ok((count,)) => count > state.rate_limit_per_minute,
        Err(err) => {
            tracing::warn!(error = %err, "rate limiter unavailable, letting the request through");
            state.metrics.inc("teserach_rate_limiter_errors_total", &[]);
            false
        }
    }
}

pub async fn observe(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let started = Instant::now();
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map(|p| p.as_str().to_owned())
        .unwrap_or_else(|| "unmatched".into());
    let method = req.method().clone();

    let mut response =
        if method == Method::POST && over_limit(&state, &client_ip(&state, &req)).await {
            AppError::RateLimited.into_response()
        } else {
            next.run(req).await
        };
    if let Ok(value) = HeaderValue::from_str(&state.instance) {
        response.headers_mut().insert("x-served-by", value);
    }

    let status = response.status().as_u16().to_string();
    let method_label = match method {
        Method::GET => "GET",
        Method::POST => "POST",
        Method::HEAD => "HEAD",
        _ => "other",
    };
    let labels = [
        ("method", method_label),
        ("route", route.as_str()),
        ("status", status.as_str()),
    ];
    state.metrics.inc("teserach_http_requests_total", &labels);
    state.metrics.observe(
        "teserach_http_request_duration_seconds",
        &[("route", route.as_str())],
        started.elapsed().as_secs_f64(),
    );
    response
}
