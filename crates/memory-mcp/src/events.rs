//! Live Neural Pulse activity events (Fase 4 polishing lanjutan).
//!
//! Every meaningful memory operation — MCP tool call or the
//! equivalent dashboard REST action — broadcasts one lightweight
//! JSON event through a `tokio::sync::broadcast` channel owned by
//! [`crate::MemoryService`]. The dashboard subscribes via
//! `GET /api/events` (SSE) and animates an electric pulse along the
//! graph edges that were just used: cyan for recall
//! (search/graph/resume), emerald for write/checkpoint.
//!
//! Events are fire-and-forget telemetry: a slow or absent dashboard
//! never blocks or fails the memory operation itself.

use serde::Serialize;
use std::time::{SystemTime, UNIX_EPOCH};

/// Semantic activity class; the dashboard colours pulses by this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ActivityKind {
    /// Hermes remembering: search, graph query, resume context.
    Recall,
    /// Hermes storing/changing: add, update, delete, consolidate.
    Write,
    /// Session handoff checkpoint saved.
    Checkpoint,
}

/// Where an operation originated. Recorded on the event so the
/// dashboard can show e.g. `telegram • model-a` activity live.
#[derive(Debug, Clone, Default)]
pub struct ActivityOrigin {
    pub channel: Option<String>,
    pub session_id: Option<String>,
    pub model: Option<String>,
}

impl ActivityOrigin {
    pub fn new(
        channel: Option<String>,
        session_id: Option<String>,
        model: Option<String>,
    ) -> Self {
        Self {
            channel,
            session_id,
            model,
        }
    }

    pub fn dashboard() -> Self {
        Self {
            channel: Some("dashboard".to_string()),
            session_id: None,
            model: None,
        }
    }
}

/// One broadcast activity event (SSE `data:` JSON payload).
#[derive(Debug, Clone, Serialize)]
pub struct ActivityEvent {
    /// recall | write | checkpoint
    pub activity: ActivityKind,
    /// Tool/operation name, e.g. `memory_search`.
    pub tool: String,
    /// Origin connector: telegram, cli, dashboard, api, ...
    pub channel: Option<String>,
    pub session_id: Option<String>,
    pub model: Option<String>,
    pub namespace: Option<String>,
    pub entity_ids: Vec<i64>,
    pub memory_ids: Vec<i64>,
    pub relation_ids: Vec<i64>,
    /// Unix epoch seconds.
    pub timestamp: i64,
}

impl ActivityEvent {
    pub fn new(activity: ActivityKind, tool: &str, origin: &ActivityOrigin) -> Self {
        Self {
            activity,
            tool: tool.to_string(),
            channel: origin.channel.clone(),
            session_id: origin.session_id.clone(),
            model: origin.model.clone(),
            namespace: None,
            entity_ids: Vec::new(),
            memory_ids: Vec::new(),
            relation_ids: Vec::new(),
            timestamp: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0),
        }
    }

    pub fn with_ids(
        mut self,
        namespace: Option<String>,
        entity_ids: Vec<i64>,
        memory_ids: Vec<i64>,
        relation_ids: Vec<i64>,
    ) -> Self {
        self.namespace = namespace;
        self.entity_ids = dedup(entity_ids);
        self.memory_ids = dedup(memory_ids);
        self.relation_ids = dedup(relation_ids);
        self
    }
}

fn dedup(mut ids: Vec<i64>) -> Vec<i64> {
    ids.sort_unstable();
    ids.dedup();
    ids
}
