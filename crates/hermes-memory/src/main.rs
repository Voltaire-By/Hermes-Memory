//! hermes-memory-server binary: one process hosting the MCP server
//! (stdio or streamable HTTP/SSE) and the web dashboard, backed by
//! memory-core through a pooled async service layer.
//!
//! Modes:
//! - default: HTTP — dashboard + `/health` + MCP at `/mcp`, optional
//!   Bearer auth over everything.
//! - `--stdio`: MCP over stdin/stdout for a local Hermes process.
//!   Logs always go to stderr so stdout stays pure protocol.

mod config;

use anyhow::Context;
use config::Config;
use memory_core::{EmbeddingProvider, NoEmbedding, OpenAiCompatible, StoreConfig};
use memory_dashboard::DashboardState;
use memory_mcp::{MemoryMcpServer, MemoryService, SessionDefaults};
use std::path::PathBuf;
use std::sync::Arc;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "hermes_memory=info,memory_core=info,memory_mcp=info".into()),
        )
        .init();

    let args: Vec<String> = std::env::args().collect();
    let stdio_mode = args.iter().any(|arg| arg == "--stdio");
    let config_path = args
        .iter()
        .position(|arg| arg == "--config")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("config.toml"));
    let config = Config::load(&config_path)
        .with_context(|| format!("memuat config {}", config_path.display()))?;

    let embedding: Arc<dyn EmbeddingProvider> = match config.embedding.provider.as_str() {
        "openai-compatible" => Arc::new(OpenAiCompatible::new(
            config.embedding.base_url.clone(),
            config.embedding.api_key.clone(),
            config.embedding.model.clone(),
            config.store.embedding_dim,
        )),
        "none" => Arc::new(NoEmbedding),
        other => anyhow::bail!("embedding.provider tidak dikenal: {other}"),
    };

    let service = MemoryService::open(
        &config.store.db_path,
        StoreConfig {
            default_user_id: config.store.default_user_id.clone(),
            embedding_dim: config.store.embedding_dim,
            weights: config.search.weights,
            decay: config.search.decay,
            dedup_similarity_threshold: config.search.dedup_similarity_threshold,
            consolidate_jaccard_threshold: config.search.consolidate_jaccard_threshold,
        },
        config.server.pool_size,
        embedding,
    )
    .with_context(|| format!("membuka database {}", config.store.db_path))?;

    let defaults = SessionDefaults {
        user_id: Some(config.store.default_user_id.clone()),
        channel: config.identity.channel.clone(),
        session_id: config.identity.session_id.clone(),
        model: config.identity.model.clone(),
        source: config.identity.source.clone(),
    };
    let mcp_server = MemoryMcpServer::new(service.clone(), defaults);

    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        user_id = %config.store.default_user_id,
        embedding_provider = %config.embedding.provider,
        auth = config.server.auth_token.is_some(),
        mcp_tools = ?memory_mcp::tool_names(),
        "hermes-memory-server starting"
    );

    if stdio_mode {
        tracing::info!("MCP stdio transport active");
        return memory_mcp::serve_stdio(mcp_server).await;
    }

    // rmcp validates the Host header (DNS-rebinding protection):
    // always allow loopback plus the bind authority (Tailscale IP),
    // plus anything explicitly configured.
    let mut allowed_hosts = vec![
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        config.server.bind.clone(),
    ];
    if let Some((host, _port)) = config.server.bind.rsplit_once(':') {
        allowed_hosts.push(host.to_string());
    }
    allowed_hosts.extend(config.server.allowed_hosts.iter().cloned());

    // Auth split (Fase 4): the dashboard shell/assets are public so
    // the UI can load and ask for a token; /api + /health (inside
    // the dashboard router) and /mcp require the Bearer token when
    // one is configured.
    let auth = memory_mcp::auth::token_state(config.server.auth_token.clone());
    let dashboard = memory_dashboard::router(
        DashboardState::new(service, env!("CARGO_PKG_VERSION")),
        auth.clone(),
    );
    let mcp = memory_mcp::http_router(mcp_server, allowed_hosts).layer(
        axum::middleware::from_fn_with_state(auth, memory_mcp::auth::require_bearer),
    );
    let app = dashboard.merge(mcp);

    let listener = tokio::net::TcpListener::bind(&config.server.bind)
        .await
        .with_context(|| format!("bind {}", config.server.bind))?;
    tracing::info!(
        bind = %config.server.bind,
        "dashboard + /health + MCP /mcp listening"
    );
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
            tracing::info!("shutdown signal received");
        })
        .await?;
    Ok(())
}
