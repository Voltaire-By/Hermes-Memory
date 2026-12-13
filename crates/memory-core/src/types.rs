use crate::scoring::{HybridWeights, ScoreBreakdown};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A memory as stored. `channel`, `session_id`, `model`, and `source`
/// record where the memory came from; identity is unified through
/// `user_id` so the same person is recognised across connectors.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Memory {
    pub id: i64,
    pub user_id: String,
    pub namespace: String,
    pub content: String,
    pub summary: Option<String>,
    pub importance: f64,
    pub content_hash: String,
    pub channel: Option<String>,
    pub session_id: Option<String>,
    pub model: Option<String>,
    pub source: Option<String>,
    pub metadata: Value,
    pub tags: Vec<String>,
    pub superseded_by: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_accessed_at: Option<i64>,
    pub access_count: i64,
}

/// Input for adding a memory. `user_id: None` falls back to the store's
/// configured primary user (unified identity).
#[derive(Debug, Clone, Default)]
pub struct NewMemory {
    pub user_id: Option<String>,
    pub namespace: String,
    pub content: String,
    pub summary: Option<String>,
    pub importance: f64,
    pub channel: Option<String>,
    pub session_id: Option<String>,
    pub model: Option<String>,
    pub source: Option<String>,
    pub metadata: Value,
    pub tags: Vec<String>,
    pub embedding: Option<Vec<f32>>,
    /// Explicit contradiction: the new fact replaces this memory id,
    /// which is marked `superseded_by` the new row and excluded from
    /// default search. Declared by the caller (agent/LLM) because
    /// contradiction cannot be inferred from similarity alone.
    pub supersedes: Option<i64>,
}

impl NewMemory {
    pub fn new(namespace: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            namespace: namespace.into(),
            content: content.into(),
            importance: 0.5,
            metadata: Value::Object(Default::default()),
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddOutcome {
    pub id: i64,
    /// True when an identical memory already existed and no row was inserted.
    pub deduplicated: bool,
    /// True when a near-duplicate (vector similarity above the
    /// configured threshold) was merged into the existing row instead
    /// of inserting a second one. `id` is the surviving memory.
    pub merged: bool,
}

/// Fields that may change on update; `None` leaves the value untouched.
#[derive(Debug, Clone, Default)]
pub struct MemoryUpdate {
    pub content: Option<String>,
    pub summary: Option<String>,
    pub importance: Option<f64>,
    pub embedding: Option<Vec<f32>>,
    /// Replace the whole tag set when present (dashboard edit).
    pub tags: Option<Vec<String>>,
}

/// Working-context checkpoint for session handoff across connectors
/// and LLM models.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Checkpoint {
    pub id: i64,
    pub user_id: String,
    pub namespace: String,
    pub topic: String,
    pub summary: String,
    pub progress: Option<String>,
    /// Related variables/files as free-form JSON.
    pub context: Value,
    pub next_action: Option<String>,
    pub channel: Option<String>,
    pub session_id: Option<String>,
    pub model: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Default)]
pub struct NewCheckpoint {
    pub user_id: Option<String>,
    pub namespace: String,
    pub topic: String,
    pub summary: String,
    pub progress: Option<String>,
    pub context: Value,
    pub next_action: Option<String>,
    pub channel: Option<String>,
    pub session_id: Option<String>,
    pub model: Option<String>,
}

impl NewCheckpoint {
    pub fn new(topic: impl Into<String>, summary: impl Into<String>) -> Self {
        Self {
            namespace: "default".to_string(),
            topic: topic.into(),
            summary: summary.into(),
            context: Value::Object(Default::default()),
            ..Default::default()
        }
    }
}

/// Everything a fresh session/model needs to continue without repeating
/// the conversation: latest checkpoint + relevant memories + recent ones.
#[derive(Debug, Clone, Serialize)]
pub struct ResumeContext {
    pub checkpoint: Option<Checkpoint>,
    pub relevant: Vec<Memory>,
    pub recent: Vec<Memory>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct StoreStats {
    pub memories: i64,
    pub entities: i64,
    pub relations: i64,
    pub checkpoints: i64,
    pub namespaces: Vec<String>,
}

/// Hybrid search request. Filters are optional; by default search
/// crosses channels (unified identity) and excludes superseded rows.
#[derive(Debug, Clone)]
pub struct SearchQuery {
    pub text: String,
    /// Query embedding; None in no-embedding mode (keyword+graph only).
    pub embedding: Option<Vec<f32>>,
    pub user_id: Option<String>,
    pub namespace: Option<String>,
    pub channel: Option<String>,
    /// All listed tags must be present on a result.
    pub tags: Vec<String>,
    pub limit: usize,
    pub include_superseded: bool,
    /// Per-query weight override; None uses the store configuration.
    pub weights: Option<HybridWeights>,
    /// Clock override (epoch seconds) for deterministic tests.
    pub now: Option<i64>,
}

impl SearchQuery {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            embedding: None,
            user_id: None,
            namespace: None,
            channel: None,
            tags: Vec::new(),
            limit: 10,
            include_superseded: false,
            weights: None,
            now: None,
        }
    }
}

/// A search result with its full per-component score breakdown.
#[derive(Debug, Clone, Serialize)]
pub struct ScoredMemory {
    pub memory: Memory,
    pub score: ScoreBreakdown,
}

/// Knowledge-graph entity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entity {
    pub id: i64,
    pub user_id: String,
    pub namespace: String,
    pub name: String,
    #[serde(rename = "type")]
    pub entity_type: String,
    pub description: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Default)]
pub struct NewEntity {
    pub user_id: Option<String>,
    pub namespace: String,
    pub name: String,
    pub entity_type: String,
    pub description: Option<String>,
}

impl NewEntity {
    pub fn new(namespace: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            namespace: namespace.into(),
            name: name.into(),
            entity_type: "concept".to_string(),
            ..Default::default()
        }
    }
}

/// Fields that may change on an entity update; `None` leaves the
/// value untouched. Description uses a nested option so callers can
/// explicitly clear it with `Some(None)`.
#[derive(Debug, Clone, Default)]
pub struct EntityUpdate {
    pub namespace: Option<String>,
    pub name: Option<String>,
    pub entity_type: Option<String>,
    pub description: Option<Option<String>>,
}

/// Directed, typed relation between two entities, optionally grounded
/// in the memory that stated it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Relation {
    pub id: i64,
    pub source_entity: i64,
    pub target_entity: i64,
    pub relation_type: String,
    pub memory_id: Option<i64>,
    pub weight: f64,
    pub created_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewRelation {
    pub source_entity: i64,
    pub target_entity: i64,
    pub relation_type: String,
    pub memory_id: Option<i64>,
    pub weight: f64,
}

impl NewRelation {
    pub fn new(source_entity: i64, target_entity: i64, relation_type: impl Into<String>) -> Self {
        Self {
            source_entity,
            target_entity,
            relation_type: relation_type.into(),
            memory_id: None,
            weight: 1.0,
        }
    }
}

/// Graph neighbourhood query: BFS from one entity (by id or name),
/// 1-2 hops, optionally filtered by relation type and namespace.
#[derive(Debug, Clone)]
pub struct GraphQuery {
    pub entity_id: Option<i64>,
    pub entity_name: Option<String>,
    pub user_id: Option<String>,
    pub namespace: Option<String>,
    pub relation_type: Option<String>,
    /// Clamped to 1..=2.
    pub hops: usize,
    /// Max memories attached to the neighbourhood.
    pub memory_limit: usize,
}

impl GraphQuery {
    pub fn from_entity(entity_id: i64) -> Self {
        Self {
            entity_id: Some(entity_id),
            entity_name: None,
            user_id: None,
            namespace: None,
            relation_type: None,
            hops: 1,
            memory_limit: 20,
        }
    }

    pub fn from_name(name: impl Into<String>) -> Self {
        Self {
            entity_id: None,
            entity_name: Some(name.into()),
            user_id: None,
            namespace: None,
            relation_type: None,
            hops: 1,
            memory_limit: 20,
        }
    }
}

/// Result of a graph query: the entities reached, the relations among
/// them, and the memories linked to those entities.
#[derive(Debug, Clone, Serialize)]
pub struct GraphNeighborhood {
    pub entities: Vec<Entity>,
    pub relations: Vec<Relation>,
    pub memories: Vec<Memory>,
}

/// Outcome of a batch consolidation run.
#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct ConsolidationReport {
    /// Active memories examined.
    pub scanned: usize,
    /// Near-duplicate pairs combined into a survivor.
    pub merged: usize,
    /// Rows marked superseded by consolidation.
    pub superseded: usize,
    /// Active memories remaining afterwards.
    pub remaining: usize,
}

/// One entity node of the dashboard knowledge graph, annotated with
/// the active memories linked to it and the channels they came from
/// (so the UI can filter by namespace/channel instantly).
#[derive(Debug, Clone, Serialize)]
pub struct GraphNode {
    #[serde(flatten)]
    pub entity: Entity,
    pub memory_count: i64,
    pub memory_ids: Vec<i64>,
    pub channels: Vec<String>,
}

/// Full knowledge-graph snapshot for the dashboard canvas: entity
/// nodes, relations among them, and the active memories linked to
/// those entities (rendered as satellite nodes, click → inspector).
#[derive(Debug, Clone, Serialize)]
pub struct GraphSnapshot {
    pub nodes: Vec<GraphNode>,
    pub relations: Vec<Relation>,
    pub memories: Vec<Memory>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NamespaceCount {
    pub namespace: String,
    pub memories: i64,
    pub entities: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChannelCount {
    pub channel: String,
    pub memories: i64,
}

/// Live counters + session-handoff indicator for the dashboard
/// telemetry bar. `last_channel`/`last_model` come from whichever is
/// newer: the latest checkpoint or the latest memory.
#[derive(Debug, Clone, Serialize)]
pub struct Telemetry {
    pub memories: i64,
    pub entities: i64,
    pub relations: i64,
    pub checkpoints: i64,
    pub namespaces: Vec<NamespaceCount>,
    pub channels: Vec<ChannelCount>,
    pub last_channel: Option<String>,
    pub last_model: Option<String>,
    pub last_activity_at: Option<i64>,
}
