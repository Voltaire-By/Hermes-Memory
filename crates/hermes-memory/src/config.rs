//! Configuration: TOML file (optional) with environment overrides.
//! Precedence: env > file > defaults. Secrets (embedding API key)
//! should come from the environment, never from a committed file.

use memory_core::{DecayConfig, HybridWeights};
use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    pub server: ServerConfig,
    pub identity: IdentityConfig,
    pub store: StoreSection,
    pub embedding: EmbeddingConfig,
    pub search: SearchSection,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    /// Bind address. On the VPS this is the Tailscale IP.
    pub bind: String,
    /// Optional Bearer token for the HTTP surfaces (MCP endpoint +
    /// dashboard API). Prefer HERMES_MEMORY_TOKEN over a file value.
    /// Unset = no auth (stdio/local, Tailscale isolation only).
    pub auth_token: Option<String>,
    /// Extra Host authorities accepted by the MCP HTTP endpoint
    /// (DNS-rebinding protection). The bind authority and loopback
    /// are always allowed.
    pub allowed_hosts: Vec<String>,
    /// SQLite connection pool size (WAL readers + queued writers).
    pub pool_size: usize,
}

/// Provenance defaults for MCP tool calls that omit them. A
/// connector process can set these once (e.g. channel = "telegram")
/// instead of sending them on every call.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct IdentityConfig {
    pub channel: Option<String>,
    pub session_id: Option<String>,
    pub model: Option<String>,
    pub source: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct StoreSection {
    pub db_path: String,
    /// Unified identity: primary user across all connectors.
    pub default_user_id: String,
    pub embedding_dim: usize,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct EmbeddingConfig {
    /// "none" (FTS5+graph fallback) or "openai-compatible".
    pub provider: String,
    pub base_url: String,
    pub model: String,
    /// Prefer HERMES_MEMORY_EMBEDDING_API_KEY over putting this in a file.
    pub api_key: Option<String>,
}

/// Hybrid search tuning (DESIGN.md §5). All values optional in TOML.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct SearchSection {
    pub weights: HybridWeights,
    pub decay: DecayConfig,
    /// Cosine similarity for near-duplicate merge on add/consolidate.
    pub dedup_similarity_threshold: f64,
    /// Token Jaccard threshold for no-embedding consolidation.
    pub consolidate_jaccard_threshold: f64,
}

impl Default for SearchSection {
    fn default() -> Self {
        Self {
            weights: HybridWeights::default(),
            decay: DecayConfig::default(),
            dedup_similarity_threshold: 0.92,
            consolidate_jaccard_threshold: 0.85,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server: ServerConfig::default(),
            identity: IdentityConfig::default(),
            store: StoreSection::default(),
            embedding: EmbeddingConfig::default(),
            search: SearchSection::default(),
        }
    }
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1:8765".to_string(),
            auth_token: None,
            allowed_hosts: Vec::new(),
            pool_size: 4,
        }
    }
}

impl Default for StoreSection {
    fn default() -> Self {
        Self {
            db_path: "hermes-memory.db".to_string(),
            default_user_id: "lea".to_string(),
            embedding_dim: 1536,
        }
    }
}

impl Default for EmbeddingConfig {
    fn default() -> Self {
        Self {
            provider: "none".to_string(),
            base_url: "https://openrouter.ai/api/v1".to_string(),
            model: "openai/text-embedding-3-small".to_string(),
            api_key: None,
        }
    }
}

impl Config {
    /// Load from `path` when it exists, then apply env overrides.
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let mut config = if path.exists() {
            let raw = std::fs::read_to_string(path)?;
            toml::from_str(&raw)?
        } else {
            Config::default()
        };
        config.apply_env();
        Ok(config)
    }

    fn apply_env(&mut self) {
        if let Ok(v) = std::env::var("HERMES_MEMORY_BIND") {
            self.server.bind = v;
        }
        if let Ok(v) = std::env::var("HERMES_MEMORY_DB_PATH") {
            self.store.db_path = v;
        }
        if let Ok(v) = std::env::var("HERMES_MEMORY_EMBEDDING_DIM") {
            if let Ok(dim) = v.parse::<usize>() {
                if dim > 0 {
                    self.store.embedding_dim = dim;
                }
            }
        }
        if let Ok(v) = std::env::var("HERMES_MEMORY_USER_ID") {
            self.store.default_user_id = v;
        }
        if let Ok(v) = std::env::var("HERMES_MEMORY_EMBEDDING_PROVIDER") {
            self.embedding.provider = v;
        }
        if let Ok(v) = std::env::var("HERMES_MEMORY_EMBEDDING_BASE_URL") {
            self.embedding.base_url = v;
        }
        if let Ok(v) = std::env::var("HERMES_MEMORY_EMBEDDING_MODEL") {
            self.embedding.model = v;
        }
        if let Ok(v) = std::env::var("HERMES_MEMORY_EMBEDDING_API_KEY") {
            self.embedding.api_key = Some(v);
        }
        if let Ok(v) = std::env::var("HERMES_MEMORY_TOKEN") {
            self.server.auth_token = Some(v);
        }
        if let Ok(v) = std::env::var("HERMES_MEMORY_CHANNEL") {
            self.identity.channel = Some(v);
        }
        if let Ok(v) = std::env::var("HERMES_MEMORY_SESSION_ID") {
            self.identity.session_id = Some(v);
        }
        if let Ok(v) = std::env::var("HERMES_MEMORY_MODEL") {
            self.identity.model = Some(v);
        }
        if let Ok(v) = std::env::var("HERMES_MEMORY_SOURCE") {
            self.identity.source = Some(v);
        }
    }
}
