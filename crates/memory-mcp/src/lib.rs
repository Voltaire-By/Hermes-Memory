//! memory-mcp: MCP server for Hermes Agent (Fase 3).
//!
//! Transports: stdio (local Hermes process) and streamable HTTP/SSE
//! (via Tailscale), both serving the same nine memory tools over a
//! shared async [`MemoryService`]. Optional Bearer auth
//! ([`auth::require_bearer`]) guards the HTTP surfaces.

pub mod auth;
pub mod events;
pub mod service;
pub mod tools;

pub use events::{ActivityEvent, ActivityKind, ActivityOrigin};
pub use service::{AddResult, EntityInput, MemoryService, RelationInput, ServiceError};
pub use tools::{MemoryMcpServer, SessionDefaults};

use rmcp::transport::streamable_http_server::{
    session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
};
use rmcp::ServiceExt;
use std::sync::Arc;

/// MCP tools exposed to Hermes Agent. The first eight are the
/// contract from DESIGN.md §2.4; `memory_stats` is auxiliary.
pub const TOOL_NAMES: [&str; 9] = [
    "memory_add",
    "memory_search",
    "memory_graph_query",
    "memory_update",
    "memory_delete",
    "memory_consolidate",
    "memory_save_checkpoint",
    "memory_resume_context",
    "memory_stats",
];

pub fn tool_names() -> &'static [&'static str] {
    &TOOL_NAMES
}

/// Axum router exposing the MCP streamable-HTTP endpoint at `/mcp`.
/// `allowed_hosts` must include the authority clients will use
/// (e.g. the Tailscale IP:port); rmcp defaults to loopback only as
/// DNS-rebinding protection. Authentication is applied by the
/// caller as a router layer so it also covers the dashboard.
pub fn http_router(server: MemoryMcpServer, allowed_hosts: Vec<String>) -> axum::Router {
    let mut config = StreamableHttpServerConfig::default();
    if !allowed_hosts.is_empty() {
        config.allowed_hosts = allowed_hosts;
    }
    let service = StreamableHttpService::new(
        move || Ok(server.clone()),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    axum::Router::new().nest_service("/mcp", service)
}

/// Serve MCP over stdin/stdout until the client disconnects.
/// Callers must keep stdout clean: log to stderr in this mode.
pub async fn serve_stdio(server: MemoryMcpServer) -> anyhow::Result<()> {
    let running = server
        .serve(rmcp::transport::io::stdio())
        .await
        .map_err(|err| anyhow::anyhow!("MCP stdio initialize failed: {err}"))?;
    running
        .waiting()
        .await
        .map_err(|err| anyhow::anyhow!("MCP stdio task failed: {err}"))?;
    Ok(())
}
