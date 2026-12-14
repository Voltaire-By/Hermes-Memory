//! Async service layer over the synchronous memory-core engine.
//!
//! Concurrency model (Fase 3): a small pool of SQLite connections to
//! the same database file, each behind its own mutex. Every operation
//! runs inside `tokio::task::spawn_blocking`, so rusqlite work (FTS5,
//! vector KNN) and synchronous embedding HTTP calls never block the
//! Tokio/Axum event loop. WAL mode lets pooled readers run alongside
//! a writer; `busy_timeout=5000` (set in memory-core) makes writers
//! queue briefly instead of failing with SQLITE_BUSY. Hybrid search
//! and resume record accesses, so they take `&mut Store` — the pool
//! mutex provides that exclusivity per connection without serialising
//! the whole server behind one lock.

use memory_core::{
    AddOutcome, Checkpoint, ConsolidationReport, EmbeddingProvider, Entity, EntityUpdate,
    GraphNeighborhood, GraphQuery, GraphSnapshot, Memory, MemoryUpdate, NewCheckpoint, NewEntity,
    NewMemory, NewRelation, ResumeContext, ScoredMemory, SearchQuery, Store, StoreConfig,
    StoreStats, Telemetry,
};
use crate::events::{ActivityEvent, ActivityKind, ActivityOrigin};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::broadcast;

/// Broadcast capacity: enough burst headroom for a chatty agent;
/// a lagging dashboard simply skips missed pulses.
const EVENT_CAPACITY: usize = 256;

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error(transparent)]
    Core(#[from] memory_core::Error),
    #[error("blocking task failed: {0}")]
    Join(#[from] tokio::task::JoinError),
}

pub type Result<T> = std::result::Result<T, ServiceError>;

/// Entity supplied by the calling agent alongside `memory_add`.
#[derive(Debug, Clone)]
pub struct EntityInput {
    pub name: String,
    pub entity_type: Option<String>,
    pub description: Option<String>,
}

/// Relation supplied by the calling agent, endpoints by entity name.
#[derive(Debug, Clone)]
pub struct RelationInput {
    pub source: String,
    pub target: String,
    pub relation_type: String,
    pub weight: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct AddResult {
    pub outcome: AddOutcome,
    /// True when a vector embedding was stored with the memory.
    pub embedded: bool,
    /// Non-fatal degradation note (e.g. embedding API unreachable;
    /// the memory was still stored for keyword+graph search).
    pub warning: Option<String>,
    pub entities: Vec<Entity>,
    pub relations_created: usize,
    /// `related_to` edges derived from entity co-occurrence in this
    /// memory (created or strengthened), so the graph has
    /// entity-entity edges even without explicit relations.
    pub cooccurrence_relations: usize,
}

struct Pool {
    conns: Vec<Mutex<Store>>,
    next: AtomicUsize,
}

impl Pool {
    /// Check out a connection, preferring a free one. Blocking is
    /// fine: callers always run inside `spawn_blocking`.
    fn checkout(&self) -> MutexGuard<'_, Store> {
        let start = self.next.fetch_add(1, Ordering::Relaxed);
        for offset in 0..self.conns.len() {
            let conn = &self.conns[(start + offset) % self.conns.len()];
            if let Ok(guard) = conn.try_lock() {
                return guard;
            }
        }
        // All busy: queue on the first-choice connection. SQLite's
        // busy_timeout handles writer-vs-writer waits below this.
        self.conns[start % self.conns.len()]
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Cloneable async facade shared by the MCP handler and the dashboard.
#[derive(Clone)]
pub struct MemoryService {
    pool: Arc<Pool>,
    embedding: Arc<dyn EmbeddingProvider>,
    events: broadcast::Sender<ActivityEvent>,
    /// vec0 width of the underlying store; embeddings of any other
    /// length are dropped with a warning instead of failing writes.
    store_embedding_dim: usize,
}

impl MemoryService {
    /// Open a pool of `pool_size` connections to the database file.
    pub fn open(
        path: impl AsRef<Path>,
        config: StoreConfig,
        pool_size: usize,
        embedding: Arc<dyn EmbeddingProvider>,
    ) -> Result<Self> {
        let store_embedding_dim = config.embedding_dim;
        let path = path.as_ref();
        let mut conns = Vec::with_capacity(pool_size.max(1));
        for _ in 0..pool_size.max(1) {
            conns.push(Mutex::new(Store::open(path, config.clone())?));
        }
        Ok(Self {
            pool: Arc::new(Pool {
                conns,
                next: AtomicUsize::new(0),
            }),
            embedding,
            events: broadcast::channel(EVENT_CAPACITY).0,
            store_embedding_dim,
        })
    }

    /// Single-connection service around an existing store (tests,
    /// in-memory databases that cannot be pooled).
    pub fn from_store(store: Store, embedding: Arc<dyn EmbeddingProvider>) -> Self {
        let store_embedding_dim = store.config().embedding_dim;
        Self {
            pool: Arc::new(Pool {
                conns: vec![Mutex::new(store)],
                next: AtomicUsize::new(0),
            }),
            embedding,
            events: broadcast::channel(EVENT_CAPACITY).0,
            store_embedding_dim,
        }
    }

    pub fn embedding_enabled(&self) -> bool {
        self.embedding.dimension() > 0
    }

    /// Subscribe to Live Neural Pulse activity events. Each
    /// dashboard SSE connection holds one receiver.
    pub fn subscribe_events(&self) -> broadcast::Receiver<ActivityEvent> {
        self.events.subscribe()
    }

    /// Fire-and-forget: no dashboard listening is never an error.
    fn emit(&self, event: ActivityEvent) {
        let _ = self.events.send(event);
    }

    /// Provider label for the dashboard telemetry bar: "none" means
    /// FTS5+graph fallback, anything else is an embedding API.
    pub fn embedding_mode(&self) -> (&'static str, usize) {
        // Provider names are &'static str in both implementations;
        // leak-free because name() returns a literal.
        let name = match self.embedding.name() {
            "none" => "none",
            "openai-compatible" => "openai-compatible",
            _ => "custom",
        };
        // Report the store's vec0 width even in no-embedding mode:
        // the dashboard badge describes the database, and 0 would
        // hide a 2048d store behind "VECTOR 0d".
        let dimension = if self.embedding.dimension() > 0 {
            self.embedding.dimension()
        } else {
            self.store_embedding_dim
        };
        (name, dimension)
    }

    /// Embed one text when a provider is configured. Failure is
    /// reported as a warning, never fatal: the memory/search still
    /// works through keyword+graph signals.
    fn embed_one(
        embedding: &Arc<dyn EmbeddingProvider>,
        text: &str,
        expected_dim: usize,
    ) -> (Option<Vec<f32>>, Option<String>) {
        if embedding.dimension() == 0 {
            return (None, None);
        }
        match embedding.embed(&[text]) {
            Ok(mut vectors) if vectors.len() == 1 => {
                let vector = vectors.pop().unwrap();
                if vector.len() != expected_dim {
                    // Misconfigured model/dimension must degrade to
                    // keyword+graph, never fail the memory write.
                    let warning = format!(
                        "embedding dimension {} != store dimension {}; stored without vector",
                        vector.len(),
                        expected_dim
                    );
                    tracing::warn!(%warning);
                    return (None, Some(warning));
                }
                (Some(vector), None)
            }
            Ok(_) => (None, Some("embedding provider returned no vector".into())),
            Err(err) => {
                tracing::warn!(error = %err, "embedding failed; continuing without vector");
                (None, Some(format!("embedding failed: {err}")))
            }
        }
    }

    pub async fn add_memory(
        &self,
        mut new: NewMemory,
        entities: Vec<EntityInput>,
        relations: Vec<RelationInput>,
        extract_keyword_entities: bool,
    ) -> Result<AddResult> {
        let origin = ActivityOrigin::new(
            new.channel.clone(),
            new.session_id.clone(),
            new.model.clone(),
        );
        let pool = Arc::clone(&self.pool);
        let embedding = Arc::clone(&self.embedding);
        let store_dim = self.store_embedding_dim;
        let (result, entity_ids, relation_ids) = tokio::task::spawn_blocking(move || {
            let mut warning = None;
            if new.embedding.is_none() {
                let (vector, warn) = Self::embed_one(&embedding, &new.content, store_dim);
                new.embedding = vector;
                warning = warn;
            }
            let embedded = new.embedding.is_some();
            let namespace = new.namespace.clone();
            let user_id = new.user_id.clone();
            let mut store = pool.checkout();
            let outcome = store.add_memory(new)?;

            // Agent-supplied entities/relations (explicit graph, no
            // extra LLM call on the server); keyword extraction only
            // when the agent supplied none.
            let mut linked: Vec<Entity> = Vec::new();
            let mut by_name: std::collections::HashMap<String, i64> = Default::default();
            for input in &entities {
                let mut entity = NewEntity::new(&namespace, &input.name);
                entity.user_id = user_id.clone();
                if let Some(kind) = &input.entity_type {
                    entity.entity_type = kind.clone();
                }
                entity.description = input.description.clone();
                let entity = store.add_entity(entity)?;
                store.link_memory_entity(outcome.id, entity.id)?;
                by_name.insert(input.name.clone(), entity.id);
                linked.push(entity);
            }
            let mut relations_created = 0;
            let mut relation_ids: Vec<i64> = Vec::new();
            for relation in &relations {
                let mut resolve = |store: &mut Store, name: &str| -> Result<i64> {
                    if let Some(id) = by_name.get(name) {
                        return Ok(*id);
                    }
                    let mut entity = NewEntity::new(&namespace, name);
                    entity.user_id = user_id.clone();
                    let entity = store.add_entity(entity)?;
                    by_name.insert(name.to_string(), entity.id);
                    Ok(entity.id)
                };
                let source = resolve(&mut store, &relation.source)?;
                let target = resolve(&mut store, &relation.target)?;
                // Relation endpoints are part of this memory's graph
                // too: link them so they carry memory/channel
                // annotation instead of floating as orphans.
                for endpoint in [source, target] {
                    store.link_memory_entity(outcome.id, endpoint)?;
                    if !linked.iter().any(|e| e.id == endpoint) {
                        linked.push(store.get_entity(endpoint)?);
                    }
                }
                let mut new_relation =
                    NewRelation::new(source, target, relation.relation_type.clone());
                new_relation.memory_id = Some(outcome.id);
                if let Some(weight) = relation.weight {
                    new_relation.weight = weight;
                }
                let relation = store.add_relation(new_relation)?;
                relation_ids.push(relation.id);
                relations_created += 1;
            }
            if entities.is_empty() && extract_keyword_entities {
                linked = store.extract_entities_keyword(outcome.id)?;
            }
            // Co-occurrence edges: entities sharing a memory are
            // related even when the agent sent no typed relations.
            // Without this the graph is disconnected satellites
            // (audit 14 Des 2026: 192 entities, 0 relations).
            let linked_ids: Vec<i64> = linked.iter().map(|e| e.id).collect();
            let cooccurrence_relations =
                store.link_cooccurrence_relations(outcome.id, &linked_ids)?;

            let entity_ids: Vec<i64> = linked.iter().map(|e| e.id).collect();
            Ok::<_, ServiceError>((
                AddResult {
                    outcome,
                    embedded,
                    warning,
                    entities: linked,
                    relations_created,
                    cooccurrence_relations,
                },
                entity_ids,
                relation_ids,
            ))
        })
        .await??;
        self.emit(
            ActivityEvent::new(ActivityKind::Write, "memory_add", &origin).with_ids(
                None,
                entity_ids,
                vec![result.outcome.id],
                relation_ids,
            ),
        );
        Ok(result)
    }

    pub async fn search(
        &self,
        mut query: SearchQuery,
        origin: ActivityOrigin,
    ) -> Result<Vec<ScoredMemory>> {
        let namespace = query.namespace.clone();
        let pool = Arc::clone(&self.pool);
        let embedding = Arc::clone(&self.embedding);
        let store_dim = self.store_embedding_dim;
        let results = tokio::task::spawn_blocking(move || {
            if query.embedding.is_none() {
                query.embedding = Self::embed_one(&embedding, &query.text, store_dim).0;
            }
            let mut store = pool.checkout();
            let results = store.search_hybrid(query)?;
            // Entity ids for the pulse: entities linked to the hits.
            let mut entity_ids = Vec::new();
            for scored in &results {
                if let Ok(entities) = store.memory_entities(scored.memory.id) {
                    entity_ids.extend(entities.iter().map(|e| e.id));
                }
            }
            Ok::<_, ServiceError>((results, entity_ids))
        })
        .await??;
        let (results, entity_ids) = results;
        self.emit(
            ActivityEvent::new(ActivityKind::Recall, "memory_search", &origin).with_ids(
                namespace,
                entity_ids,
                results.iter().map(|r| r.memory.id).collect(),
                Vec::new(),
            ),
        );
        Ok(results)
    }

    pub async fn graph_query(
        &self,
        query: GraphQuery,
        origin: ActivityOrigin,
    ) -> Result<GraphNeighborhood> {
        let namespace = query.namespace.clone();
        let pool = Arc::clone(&self.pool);
        let hood = tokio::task::spawn_blocking(move || {
            let store = pool.checkout();
            Ok::<_, ServiceError>(store.graph_query(query)?)
        })
        .await??;
        self.emit(
            ActivityEvent::new(ActivityKind::Recall, "memory_graph_query", &origin).with_ids(
                namespace,
                hood.entities.iter().map(|e| e.id).collect(),
                hood.memories.iter().map(|m| m.id).collect(),
                hood.relations.iter().map(|r| r.id).collect(),
            ),
        );
        Ok(hood)
    }

    pub async fn update_memory(
        &self,
        id: i64,
        mut update: MemoryUpdate,
        origin: ActivityOrigin,
    ) -> Result<Memory> {
        let pool = Arc::clone(&self.pool);
        let embedding = Arc::clone(&self.embedding);
        let store_dim = self.store_embedding_dim;
        let (memory, entity_ids) = tokio::task::spawn_blocking(move || {
            // Re-embed when content changes so the vector stays true.
            if update.embedding.is_none() {
                if let Some(content) = &update.content {
                    update.embedding = Self::embed_one(&embedding, content, store_dim).0;
                }
            }
            let mut store = pool.checkout();
            let memory = store.update_memory(id, update)?;
            let entity_ids = store
                .memory_entities(id)
                .map(|es| es.iter().map(|e| e.id).collect::<Vec<_>>())
                .unwrap_or_default();
            Ok::<_, ServiceError>((memory, entity_ids))
        })
        .await??;
        self.emit(
            ActivityEvent::new(ActivityKind::Write, "memory_update", &origin).with_ids(
                Some(memory.namespace.clone()),
                entity_ids,
                vec![memory.id],
                Vec::new(),
            ),
        );
        Ok(memory)
    }

    pub async fn delete_memory(&self, id: i64, origin: ActivityOrigin) -> Result<()> {
        let pool = Arc::clone(&self.pool);
        let entity_ids = tokio::task::spawn_blocking(move || {
            let mut store = pool.checkout();
            // Capture linked entities before the row disappears so
            // the pulse can still travel to them.
            let entity_ids = store
                .memory_entities(id)
                .map(|es| es.iter().map(|e| e.id).collect::<Vec<_>>())
                .unwrap_or_default();
            store.delete_memory(id)?;
            Ok::<_, ServiceError>(entity_ids)
        })
        .await??;
        self.emit(
            ActivityEvent::new(ActivityKind::Write, "memory_delete", &origin)
                .with_ids(None, entity_ids, vec![id], Vec::new()),
        );
        Ok(())
    }

    pub async fn consolidate(
        &self,
        user_id: Option<String>,
        namespace: Option<String>,
        origin: ActivityOrigin,
    ) -> Result<ConsolidationReport> {
        let event_namespace = namespace.clone();
        let pool = Arc::clone(&self.pool);
        let report = tokio::task::spawn_blocking(move || {
            let mut store = pool.checkout();
            Ok::<_, ServiceError>(store.consolidate(user_id.as_deref(), namespace.as_deref())?)
        })
        .await??;
        self.emit(
            ActivityEvent::new(ActivityKind::Write, "memory_consolidate", &origin)
                .with_ids(event_namespace, Vec::new(), Vec::new(), Vec::new()),
        );
        Ok(report)
    }

    pub async fn save_checkpoint(&self, new: NewCheckpoint) -> Result<Checkpoint> {
        let origin = ActivityOrigin::new(
            new.channel.clone(),
            new.session_id.clone(),
            new.model.clone(),
        );
        let namespace = new.namespace.clone();
        let pool = Arc::clone(&self.pool);
        let checkpoint = tokio::task::spawn_blocking(move || {
            let mut store = pool.checkout();
            Ok::<_, ServiceError>(store.save_checkpoint(new)?)
        })
        .await??;
        self.emit(
            ActivityEvent::new(ActivityKind::Checkpoint, "memory_save_checkpoint", &origin)
                .with_ids(Some(namespace), Vec::new(), Vec::new(), Vec::new()),
        );
        Ok(checkpoint)
    }

    /// Session handoff: latest checkpoint + hybrid-relevant memories
    /// (seeded by checkpoint topic/summary, embedded when a provider
    /// is configured) + recent memories. Identity is unified, so a
    /// checkpoint saved from Telegram resumes identically from CLI
    /// under a different model.
    pub async fn resume_context(
        &self,
        user_id: Option<String>,
        namespace: Option<String>,
        limit: usize,
        origin: ActivityOrigin,
    ) -> Result<ResumeContext> {
        let pool = Arc::clone(&self.pool);
        let embedding = Arc::clone(&self.embedding);
        let store_dim = self.store_embedding_dim;
        let event_namespace = namespace.clone();
        let (context, entity_ids) = tokio::task::spawn_blocking(move || {
            // Read the checkpoint first, release the connection while
            // the embedding HTTP call runs, then resume.
            let seed = {
                let store = pool.checkout();
                store
                    .latest_checkpoint(user_id.as_deref(), namespace.as_deref())?
                    .map(|cp| format!("{} {}", cp.topic, cp.summary))
            };
            let seed_embedding = seed
                .as_deref()
                .and_then(|text| Self::embed_one(&embedding, text, store_dim).0);
            let mut store = pool.checkout();
            let context = store.resume_context_with(
                user_id.as_deref(),
                namespace.as_deref(),
                limit,
                seed_embedding,
            )?;
            let mut entity_ids = Vec::new();
            for memory in context.relevant.iter().chain(context.recent.iter()) {
                if let Ok(entities) = store.memory_entities(memory.id) {
                    entity_ids.extend(entities.iter().map(|e| e.id));
                }
            }
            Ok::<_, ServiceError>((context, entity_ids))
        })
        .await??;
        let memory_ids = context
            .relevant
            .iter()
            .chain(context.recent.iter())
            .map(|m| m.id)
            .collect();
        self.emit(
            ActivityEvent::new(ActivityKind::Recall, "memory_resume_context", &origin)
                .with_ids(event_namespace, entity_ids, memory_ids, Vec::new()),
        );
        Ok(context)
    }

    pub async fn stats(&self) -> Result<StoreStats> {
        let pool = Arc::clone(&self.pool);
        tokio::task::spawn_blocking(move || {
            let store = pool.checkout();
            Ok(store.stats()?)
        })
        .await?
    }

    // ---- Dashboard read models (Fase 4) ---------------------------

    pub async fn telemetry(&self, user_id: Option<String>) -> Result<Telemetry> {
        let pool = Arc::clone(&self.pool);
        tokio::task::spawn_blocking(move || {
            let store = pool.checkout();
            Ok(store.telemetry(user_id.as_deref())?)
        })
        .await?
    }

    pub async fn graph_snapshot(
        &self,
        user_id: Option<String>,
        namespace: Option<String>,
        channel: Option<String>,
    ) -> Result<GraphSnapshot> {
        let pool = Arc::clone(&self.pool);
        tokio::task::spawn_blocking(move || {
            let store = pool.checkout();
            Ok(store.graph_snapshot(
                user_id.as_deref(),
                namespace.as_deref(),
                channel.as_deref(),
            )?)
        })
        .await?
    }

    pub async fn list_memories(
        &self,
        user_id: Option<String>,
        namespace: Option<String>,
        channel: Option<String>,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<Memory>> {
        let pool = Arc::clone(&self.pool);
        tokio::task::spawn_blocking(move || {
            let store = pool.checkout();
            Ok(store.list_memories(
                user_id.as_deref(),
                namespace.as_deref(),
                channel.as_deref(),
                limit,
                offset,
            )?)
        })
        .await?
    }

    pub async fn get_memory(&self, id: i64) -> Result<Memory> {
        let pool = Arc::clone(&self.pool);
        tokio::task::spawn_blocking(move || {
            let store = pool.checkout();
            Ok(store.get_memory(id)?)
        })
        .await?
    }

    pub async fn memory_entities(&self, memory_id: i64) -> Result<Vec<Entity>> {
        let pool = Arc::clone(&self.pool);
        tokio::task::spawn_blocking(move || {
            let store = pool.checkout();
            Ok(store.memory_entities(memory_id)?)
        })
        .await?
    }

    pub async fn entity_memories(&self, entity_id: i64, limit: usize) -> Result<Vec<Memory>> {
        let pool = Arc::clone(&self.pool);
        tokio::task::spawn_blocking(move || {
            let store = pool.checkout();
            Ok(store.entity_memories(entity_id, limit)?)
        })
        .await?
    }

    pub async fn update_entity(
        &self,
        id: i64,
        update: EntityUpdate,
        origin: ActivityOrigin,
    ) -> Result<Entity> {
        let pool = Arc::clone(&self.pool);
        let entity = tokio::task::spawn_blocking(move || {
            let mut store = pool.checkout();
            Ok::<_, ServiceError>(store.update_entity(id, update)?)
        })
        .await??;
        self.emit(
            ActivityEvent::new(ActivityKind::Write, "entity_update", &origin).with_ids(
                Some(entity.namespace.clone()),
                vec![entity.id],
                Vec::new(),
                Vec::new(),
            ),
        );
        Ok(entity)
    }

    pub async fn delete_entity(&self, id: i64, origin: ActivityOrigin) -> Result<()> {
        let pool = Arc::clone(&self.pool);
        tokio::task::spawn_blocking(move || {
            let mut store = pool.checkout();
            Ok::<_, ServiceError>(store.delete_entity(id)?)
        })
        .await??;
        self.emit(
            ActivityEvent::new(ActivityKind::Write, "entity_delete", &origin)
                .with_ids(None, vec![id], Vec::new(), Vec::new()),
        );
        Ok(())
    }

    pub async fn list_checkpoints(
        &self,
        user_id: Option<String>,
        namespace: Option<String>,
        limit: usize,
    ) -> Result<Vec<Checkpoint>> {
        let pool = Arc::clone(&self.pool);
        tokio::task::spawn_blocking(move || {
            let store = pool.checkout();
            Ok(store.list_checkpoints(user_id.as_deref(), namespace.as_deref(), limit)?)
        })
        .await?
    }
}
