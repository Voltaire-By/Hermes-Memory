//! Optional Bearer-token authentication for the HTTP surfaces
//! (streamable-HTTP MCP endpoint and dashboard API).
//!
//! Defence in depth on top of Tailscale network isolation: when no
//! token is configured the middleware passes everything through
//! (stdio/local use); when a token is configured every request must
//! carry `Authorization: Bearer <token>` or it gets 401. The token
//! value is never logged.
//!
//! Usage: `.layer(axum::middleware::from_fn_with_state(
//!     memory_mcp::auth::token_state(config_token),
//!     memory_mcp::auth::require_bearer))`

use axum::{
    extract::{Request, State},
    http::{header, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::sync::Arc;

/// Middleware state: the configured token, or `None` for no auth.
pub type AuthToken = Option<Arc<str>>;

/// Normalise a configured token into middleware state. Empty string
/// counts as "not configured".
pub fn token_state(token: Option<String>) -> AuthToken {
    token.filter(|t| !t.is_empty()).map(Arc::from)
}

/// Pass through when no token is configured; otherwise require a
/// matching Bearer token.
pub async fn require_bearer(State(token): State<AuthToken>, req: Request, next: Next) -> Response {
    let Some(expected) = token else {
        return next.run(req).await;
    };
    let presented = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    match presented {
        Some(candidate) if constant_time_eq(candidate.as_bytes(), expected.as_bytes()) => {
            next.run(req).await
        }
        _ => (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
            Json(json!({ "error": "unauthorized" })),
        )
            .into_response(),
    }
}

/// True when `candidate` matches the configured token. Used by the
/// SSE events endpoint, where EventSource cannot set headers and
/// the token arrives as a query parameter instead.
pub fn token_matches(expected: &AuthToken, candidate: Option<&str>) -> bool {
    match (expected, candidate) {
        (None, _) => true,
        (Some(expected), Some(candidate)) => {
            constant_time_eq(candidate.as_bytes(), expected.as_bytes())
        }
        (Some(_), None) => false,
    }
}

/// Length-checked constant-time comparison so token checks do not
/// leak prefix information through timing.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
