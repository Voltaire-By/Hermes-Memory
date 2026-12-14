//! SQLite-backed memory store.
//!
//! Hybrid layout: `memories` (rows + provenance metadata),
//! `memories_fts` (FTS5 keyword index), `memory_vectors` (sqlite-vec
//! vec0), `entities`/`relations`/`memory_entities` (knowledge graph),
//! `tags`/`memory_tags`, and `checkpoints` (session handoff).
//! SQLite is bundled via rusqlite and sqlite-vec is registered as a
//! static auto-extension, so the final binary has no system deps.

use crate::error::{Error, Result};
use crate::scoring::{
    clamp01, combine, cosine, keyword_score, temporal_score, DecayConfig, HybridWeights,
    ScoreBreakdown,
};
use crate::types::*;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Once;
use std::time::{SystemTime, UNIX_EPOCH};

static REGISTER_VEC: Once = Once::new();

fn register_sqlite_vec() {
    REGISTER_VEC.call_once(|| unsafe {
        // sqlite-vec's Rust binding declares the init fn without its C
        // signature; transmute to the auto-extension fn pointer type,
        // as in the crate's own example.
        rusqlite::ffi::sqlite3_auto_extension(Some(std::mem::transmute(
            sqlite_vec::sqlite3_vec_init as *const (),
        )));
    });
}

#[derive(Debug, Clone)]
pub struct StoreConfig {
    /// Unified identity: used whenever a call omits `user_id`.
    pub default_user_id: String,
    /// Vector width of the vec0 table; fixed at schema creation.
    pub embedding_dim: usize,
    /// Hybrid search weights (DESIGN.md §5).
    pub weights: HybridWeights,
    /// Temporal decay parameters.
    pub decay: DecayConfig,
    /// Cosine similarity at or above which an incoming memory is a
    /// near-duplicate and merges into the existing row.
    pub dedup_similarity_threshold: f64,
    /// Token Jaccard similarity at or above which consolidation merges
    /// memories when no embeddings are available.
    pub consolidate_jaccard_threshold: f64,
}

impl Default for StoreConfig {
    fn default() -> Self {
        Self {
            default_user_id: "lea".to_string(),
            embedding_dim: 1536,
            weights: HybridWeights::default(),
            decay: DecayConfig::default(),
            dedup_similarity_threshold: 0.92,
            consolidate_jaccard_threshold: 0.85,
        }
    }
}

pub struct Store {
    conn: Connection,
    config: StoreConfig,
}

fn now_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Exact-duplicate fingerprint over identity + namespace + normalised
/// content. Near-duplicate (vector) merging happens in `add_memory`.
pub fn content_hash(user_id: &str, namespace: &str, content: &str) -> String {
    let normalised = content.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut hasher = Sha256::new();
    hasher.update(user_id.as_bytes());
    hasher.update(b"\0");
    hasher.update(namespace.as_bytes());
    hasher.update(b"\0");
    hasher.update(normalised.as_bytes());
    format!("{:x}", hasher.finalize())
}

impl Store {
    pub fn open(path: impl AsRef<Path>, config: StoreConfig) -> Result<Self> {
        register_sqlite_vec();
        let conn = Connection::open(path)?;
        Self::init(conn, config)
    }

    pub fn open_in_memory(config: StoreConfig) -> Result<Self> {
        register_sqlite_vec();
        let conn = Connection::open_in_memory()?;
        Self::init(conn, config)
    }

    fn init(conn: Connection, config: StoreConfig) -> Result<Self> {
        // Concurrency contract (Fase 3): WAL lets dashboard readers run
        // alongside connector writers; synchronous=NORMAL is the safe
        // WAL pairing; busy_timeout makes a writer wait up to 5s for
        // the write lock instead of failing with SQLITE_BUSY.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        let mut store = Self { conn, config };
        store.migrate()?;
        Ok(store)
    }

    pub fn config(&self) -> &StoreConfig {
        &self.config
    }

    fn migrate(&mut self) -> Result<()> {
        let dim = self.config.embedding_dim;
        let sql = format!(
            r#"
            CREATE TABLE IF NOT EXISTS memories (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id TEXT NOT NULL,
                namespace TEXT NOT NULL DEFAULT 'default',
                content TEXT NOT NULL,
                summary TEXT,
                importance REAL NOT NULL DEFAULT 0.5,
                content_hash TEXT NOT NULL,
                channel TEXT,
                session_id TEXT,
                model TEXT,
                source TEXT,
                metadata TEXT NOT NULL DEFAULT '{{}}',
                superseded_by INTEGER REFERENCES memories(id),
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                last_accessed_at INTEGER,
                access_count INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_memories_user_ns
                ON memories(user_id, namespace, created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_memories_hash
                ON memories(user_id, namespace, content_hash);
            CREATE VIRTUAL TABLE IF NOT EXISTS memories_fts USING fts5(
                memory_id UNINDEXED, content, summary
            );
            CREATE VIRTUAL TABLE IF NOT EXISTS memory_vectors USING vec0(
                memory_id INTEGER PRIMARY KEY, embedding float[{dim}]
            );
            CREATE TABLE IF NOT EXISTS entities (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id TEXT NOT NULL,
                namespace TEXT NOT NULL DEFAULT 'default',
                name TEXT NOT NULL,
                type TEXT NOT NULL DEFAULT 'concept',
                description TEXT,
                created_at INTEGER NOT NULL,
                UNIQUE(user_id, namespace, name, type)
            );
            CREATE TABLE IF NOT EXISTS relations (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                source_entity INTEGER NOT NULL REFERENCES entities(id),
                target_entity INTEGER NOT NULL REFERENCES entities(id),
                relation_type TEXT NOT NULL,
                memory_id INTEGER REFERENCES memories(id),
                weight REAL NOT NULL DEFAULT 1.0,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS memory_entities (
                memory_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
                entity_id INTEGER NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
                PRIMARY KEY (memory_id, entity_id)
            );
            CREATE TABLE IF NOT EXISTS tags (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL UNIQUE
            );
            CREATE TABLE IF NOT EXISTS memory_tags (
                memory_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
                tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
                PRIMARY KEY (memory_id, tag_id)
            );
            CREATE TABLE IF NOT EXISTS checkpoints (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id TEXT NOT NULL,
                namespace TEXT NOT NULL DEFAULT 'default',
                topic TEXT NOT NULL,
                summary TEXT NOT NULL,
                progress TEXT,
                context TEXT NOT NULL DEFAULT '{{}}',
                next_action TEXT,
                channel TEXT,
                session_id TEXT,
                model TEXT,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_checkpoints_user
                ON checkpoints(user_id, namespace, created_at DESC);
            "#
        );
        self.conn.execute_batch(&sql)?;
        self.validate_vector_dimension()?;
        self.backfill_cooccurrence_relations()?;
        Ok(())
    }

    /// The vec0 width is fixed when the schema is first created. If
    /// the configured dimension later disagrees with the stored
    /// table (e.g. config changed 1536 -> 2048 on an existing DB),
    /// fail loudly at startup with migration guidance instead of
    /// silently dropping every embedding at write time.
    fn validate_vector_dimension(&self) -> Result<()> {
        let schema: Option<String> = self
            .conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE name = 'memory_vectors'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        let Some(schema) = schema else { return Ok(()) };
        let stored_dim = schema
            .split("float[")
            .nth(1)
            .and_then(|rest| rest.split(']').next())
            .and_then(|n| n.trim().parse::<usize>().ok());
        if let Some(stored_dim) = stored_dim {
            if stored_dim != self.config.embedding_dim {
                return Err(Error::Invalid(format!(
                    "embedding_dim mismatch: database was created with float[{stored_dim}] \
                     but config sets embedding_dim={}. Set embedding_dim={stored_dim} to keep \
                     this database, or start a new database file to change dimension \
                     (existing vectors cannot be resized in place).",
                    self.config.embedding_dim
                )));
            }
        }
        Ok(())
    }

    /// One-time migration (PRAGMA user_version 0 -> 1): databases
    /// written before co-occurrence relations existed have entities
    /// linked to memories but zero entity-entity edges, so the graph
    /// renders as disconnected satellites. Derive `related_to`
    /// edges from entities that co-occur in the same memory.
    /// Runs inside BEGIN IMMEDIATE so pooled connections opening the
    /// same file cannot double-apply it.
    fn backfill_cooccurrence_relations(&mut self) -> Result<()> {
        let version: i64 = self
            .conn
            .pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version >= 1 {
            return Ok(());
        }
        let tx = self.conn.transaction_with_behavior(
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let version: i64 =
            tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version < 1 {
            let mut stmt = tx.prepare(
                "SELECT memory_id, entity_id FROM memory_entities
                 ORDER BY memory_id, entity_id",
            )?;
            let links = stmt
                .query_map([], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(stmt);
            let mut by_memory: Vec<(i64, Vec<i64>)> = Vec::new();
            for (memory_id, entity_id) in links {
                match by_memory.last_mut() {
                    Some((id, entities)) if *id == memory_id => entities.push(entity_id),
                    _ => by_memory.push((memory_id, vec![entity_id])),
                }
            }
            let mut created = 0usize;
            for (memory_id, entities) in &by_memory {
                created += upsert_cooccurrence(&tx, *memory_id, entities)?;
            }
            if created > 0 {
                tracing::info!(
                    relations = created,
                    "backfilled co-occurrence relations for existing database"
                );
            }
            tx.pragma_update(None, "user_version", 1)?;
        }
        tx.commit()?;
        Ok(())
    }

    fn resolve_user<'a>(&'a self, user_id: Option<&'a str>) -> &'a str {
        user_id.unwrap_or(&self.config.default_user_id)
    }

    fn check_embedding(&self, embedding: &[f32]) -> Result<()> {
        if embedding.len() != self.config.embedding_dim {
            return Err(Error::EmbeddingDimension {
                expected: self.config.embedding_dim,
                got: embedding.len(),
            });
        }
        Ok(())
    }

    fn upsert_vector(&self, memory_id: i64, embedding: &[f32]) -> Result<()> {
        self.check_embedding(embedding)?;
        let json = serde_json::to_string(embedding)?;
        // vec0 rejects INSERT OR REPLACE on its primary key; delete first.
        self.conn.execute(
            "DELETE FROM memory_vectors WHERE memory_id = ?1",
            params![memory_id],
        )?;
        self.conn.execute(
            "INSERT INTO memory_vectors(memory_id, embedding) VALUES (?1, ?2)",
            params![memory_id, json],
        )?;
        Ok(())
    }

    fn sync_fts(&self, memory_id: i64, content: &str, summary: Option<&str>) -> Result<()> {
        self.conn.execute(
            "DELETE FROM memories_fts WHERE memory_id = ?1",
            params![memory_id],
        )?;
        self.conn.execute(
            "INSERT INTO memories_fts(memory_id, content, summary) VALUES (?1, ?2, ?3)",
            params![memory_id, content, summary.unwrap_or("")],
        )?;
        Ok(())
    }

    fn attach_tags(&self, memory_id: i64, tags: &[String]) -> Result<()> {
        for tag in tags {
            self.conn
                .execute("INSERT OR IGNORE INTO tags(name) VALUES (?1)", params![tag])?;
            self.conn.execute(
                "INSERT OR IGNORE INTO memory_tags(memory_id, tag_id)
                 SELECT ?1, id FROM tags WHERE name = ?2",
                params![memory_id, tag],
            )?;
        }
        Ok(())
    }

    /// Stored embedding for a memory, if any (read back via vec_to_json).
    fn get_embedding(&self, memory_id: i64) -> Result<Option<Vec<f32>>> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT vec_to_json(embedding) FROM memory_vectors WHERE memory_id = ?1",
                params![memory_id],
                |row| row.get(0),
            )
            .optional()?;
        match raw {
            Some(json) => Ok(Some(serde_json::from_str(&json)?)),
            None => Ok(None),
        }
    }

    /// Nearest active memory (same user + namespace) whose cosine
    /// similarity to `embedding` reaches the dedup threshold.
    fn find_near_duplicate(
        &self,
        user_id: &str,
        namespace: &str,
        embedding: &[f32],
    ) -> Result<Option<(i64, f64)>> {
        let mut best: Option<(i64, f64)> = None;
        for (candidate_id, _distance) in self.search_vector(embedding, 8)? {
            let candidate = match self.get_memory(candidate_id) {
                Ok(m) => m,
                Err(_) => continue,
            };
            if candidate.user_id != user_id
                || candidate.namespace != namespace
                || candidate.superseded_by.is_some()
            {
                continue;
            }
            if let Some(stored) = self.get_embedding(candidate_id)? {
                let sim = cosine(embedding, &stored);
                if sim >= self.config.dedup_similarity_threshold
                    && best.map(|(_, s)| sim > s).unwrap_or(true)
                {
                    best = Some((candidate_id, sim));
                }
            }
        }
        Ok(best)
    }

    /// Merge an incoming near-duplicate into the surviving row: newest
    /// content wins, importance keeps the max, tags union, embedding
    /// and FTS refreshed. Provenance of the survivor is preserved.
    fn merge_into(&mut self, survivor_id: i64, new: &NewMemory) -> Result<()> {
        let survivor = self.get_memory(survivor_id)?;
        let summary = new.summary.clone().or(survivor.summary.clone());
        let importance = survivor.importance.max(new.importance);
        let hash = content_hash(&survivor.user_id, &survivor.namespace, &new.content);
        self.conn.execute(
            "UPDATE memories SET content = ?1, summary = ?2, importance = ?3,
                content_hash = ?4, updated_at = ?5 WHERE id = ?6",
            params![
                new.content,
                summary,
                importance,
                hash,
                now_epoch(),
                survivor_id
            ],
        )?;
        self.sync_fts(survivor_id, &new.content, summary.as_deref())?;
        if let Some(embedding) = &new.embedding {
            self.upsert_vector(survivor_id, embedding)?;
        }
        self.attach_tags(survivor_id, &new.tags)?;
        Ok(())
    }

    fn mark_superseded(&self, old_id: i64, by_id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE memories SET superseded_by = ?1, updated_at = ?2 WHERE id = ?3",
            params![by_id, now_epoch(), old_id],
        )?;
        Ok(())
    }

    /// Add a memory.
    ///
    /// - Exact duplicates (same user, namespace, normalised content)
    ///   return the existing id with `deduplicated: true`.
    /// - Near-duplicates (embedding cosine at or above the configured
    ///   threshold, same user + namespace) merge into the existing row
    ///   and return its id with `merged: true`.
    /// - `supersedes` declares a contradiction: the old memory is
    ///   marked superseded by the new row.
    pub fn add_memory(&mut self, new: NewMemory) -> Result<AddOutcome> {
        if new.content.trim().is_empty() {
            return Err(Error::Invalid("content must not be empty".into()));
        }
        if let Some(embedding) = &new.embedding {
            self.check_embedding(embedding)?;
        }
        let user_id = self.resolve_user(new.user_id.as_deref()).to_string();
        let hash = content_hash(&user_id, &new.namespace, &new.content);
        if let Some(existing) = self
            .conn
            .query_row(
                "SELECT id FROM memories
                 WHERE user_id = ?1 AND namespace = ?2 AND content_hash = ?3
                   AND superseded_by IS NULL
                 ORDER BY id LIMIT 1",
                params![user_id, new.namespace, hash],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
        {
            if let Some(old_id) = new.supersedes {
                if old_id != existing {
                    self.mark_superseded(old_id, existing)?;
                }
            }
            return Ok(AddOutcome {
                id: existing,
                deduplicated: true,
                merged: false,
            });
        }
        if let Some(embedding) = &new.embedding {
            if let Some((survivor_id, sim)) =
                self.find_near_duplicate(&user_id, &new.namespace, embedding)?
            {
                // A declared contradiction is not a merge: the new fact
                // must land as its own row even if it is similar.
                if new.supersedes != Some(survivor_id) {
                    self.merge_into(survivor_id, &new)?;
                    if let Some(old_id) = new.supersedes {
                        if old_id != survivor_id {
                            self.mark_superseded(old_id, survivor_id)?;
                        }
                    }
                    tracing::debug!(
                        memory_id = survivor_id,
                        similarity = sim,
                        "near-duplicate merged"
                    );
                    return Ok(AddOutcome {
                        id: survivor_id,
                        deduplicated: false,
                        merged: true,
                    });
                }
            }
        }
        let now = now_epoch();
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO memories(user_id, namespace, content, summary, importance,
                content_hash, channel, session_id, model, source, metadata,
                created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
            params![
                user_id,
                new.namespace,
                new.content,
                new.summary,
                new.importance,
                hash,
                new.channel,
                new.session_id,
                new.model,
                new.source,
                new.metadata.to_string(),
                now
            ],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        self.sync_fts(id, &new.content, new.summary.as_deref())?;
        if let Some(embedding) = &new.embedding {
            self.upsert_vector(id, embedding)?;
        }
        self.attach_tags(id, &new.tags)?;
        if let Some(old_id) = new.supersedes {
            if old_id != id {
                self.mark_superseded(old_id, id)?;
            }
        }
        tracing::debug!(memory_id = id, namespace = %new.namespace, "memory added");
        Ok(AddOutcome {
            id,
            deduplicated: false,
            merged: false,
        })
    }

    fn row_to_memory(&self, row: &Row<'_>) -> rusqlite::Result<Memory> {
        let id: i64 = row.get("id")?;
        let metadata_raw: String = row.get("metadata")?;
        Ok(Memory {
            id,
            user_id: row.get("user_id")?,
            namespace: row.get("namespace")?,
            content: row.get("content")?,
            summary: row.get("summary")?,
            importance: row.get("importance")?,
            content_hash: row.get("content_hash")?,
            channel: row.get("channel")?,
            session_id: row.get("session_id")?,
            model: row.get("model")?,
            source: row.get("source")?,
            metadata: serde_json::from_str(&metadata_raw).unwrap_or(Value::Null),
            tags: Vec::new(), // filled by load_tags
            superseded_by: row.get("superseded_by")?,
            created_at: row.get("created_at")?,
            updated_at: row.get("updated_at")?,
            last_accessed_at: row.get("last_accessed_at")?,
            access_count: row.get("access_count")?,
        })
    }

    fn load_tags(&self, memory: &mut Memory) -> Result<()> {
        let mut stmt = self.conn.prepare(
            "SELECT t.name FROM tags t
             JOIN memory_tags mt ON mt.tag_id = t.id
             WHERE mt.memory_id = ?1 ORDER BY t.name",
        )?;
        let tags = stmt
            .query_map(params![memory.id], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        memory.tags = tags;
        Ok(())
    }

    pub fn get_memory(&self, id: i64) -> Result<Memory> {
        let mut memory = self
            .conn
            .query_row("SELECT * FROM memories WHERE id = ?1", params![id], |row| {
                self.row_to_memory(row)
            })
            .optional()?
            .ok_or(Error::NotFound(id))?;
        self.load_tags(&mut memory)?;
        Ok(memory)
    }

    pub fn update_memory(&mut self, id: i64, update: MemoryUpdate) -> Result<Memory> {
        let current = self.get_memory(id)?;
        let content = update.content.unwrap_or_else(|| current.content.clone());
        let summary = update.summary.or_else(|| current.summary.clone());
        let importance = update.importance.unwrap_or(current.importance);
        let hash = content_hash(&current.user_id, &current.namespace, &content);
        self.conn.execute(
            "UPDATE memories SET content = ?1, summary = ?2, importance = ?3,
                content_hash = ?4, updated_at = ?5 WHERE id = ?6",
            params![content, summary, importance, hash, now_epoch(), id],
        )?;
        self.sync_fts(id, &content, summary.as_deref())?;
        if let Some(embedding) = &update.embedding {
            self.upsert_vector(id, embedding)?;
        }
        if let Some(tags) = &update.tags {
            self.conn
                .execute("DELETE FROM memory_tags WHERE memory_id = ?1", params![id])?;
            self.attach_tags(id, tags)?;
        }
        self.get_memory(id)
    }

    pub fn delete_memory(&mut self, id: i64) -> Result<()> {
        // Detach inbound references first (FK enforcement): relations
        // lose their grounding memory, and memories this one had
        // superseded become active again — their replacement is gone.
        // memory_entities/memory_tags rows cascade automatically.
        self.conn.execute(
            "UPDATE relations SET memory_id = NULL WHERE memory_id = ?1",
            params![id],
        )?;
        self.conn.execute(
            "UPDATE memories SET superseded_by = NULL WHERE superseded_by = ?1",
            params![id],
        )?;
        self.conn
            .execute("DELETE FROM memories_fts WHERE memory_id = ?1", params![id])?;
        self.conn.execute(
            "DELETE FROM memory_vectors WHERE memory_id = ?1",
            params![id],
        )?;
        let changed = self
            .conn
            .execute("DELETE FROM memories WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Err(Error::NotFound(id));
        }
        Ok(())
    }

    /// Most recent memories for a user (unified identity default),
    /// optionally restricted to one namespace. Channel is not filtered
    /// unless the caller asks — context crosses connectors by default.
    pub fn list_recent(
        &self,
        user_id: Option<&str>,
        namespace: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Memory>> {
        let user = self.resolve_user(user_id);
        let mut stmt = self.conn.prepare(
            "SELECT * FROM memories
             WHERE user_id = ?1 AND superseded_by IS NULL
               AND (?2 IS NULL OR namespace = ?2)
             ORDER BY created_at DESC, id DESC LIMIT ?3",
        )?;
        let mut memories = stmt
            .query_map(params![user, namespace, limit as i64], |row| {
                self.row_to_memory(row)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for memory in &mut memories {
            self.load_tags(memory)?;
        }
        Ok(memories)
    }

    /// Keyword search over FTS5. Returns memories with their BM25 score
    /// (lower is better). Query text is tokenised and OR-joined so
    /// natural-language input cannot break FTS5 syntax.
    pub fn search_fts(
        &self,
        query: &str,
        user_id: Option<&str>,
        namespace: Option<&str>,
        limit: usize,
    ) -> Result<Vec<(Memory, f64)>> {
        let Some(match_expr) = fts_match_expr(query) else {
            return Ok(Vec::new());
        };
        let user = self.resolve_user(user_id);
        let mut stmt = self.conn.prepare(
            "SELECT m.*, bm25(memories_fts) AS score
             FROM memories_fts
             JOIN memories m ON m.id = memories_fts.memory_id
             WHERE memories_fts MATCH ?1 AND m.user_id = ?2
               AND m.superseded_by IS NULL
               AND (?3 IS NULL OR m.namespace = ?3)
             ORDER BY score LIMIT ?4",
        )?;
        let mut results = stmt
            .query_map(params![match_expr, user, namespace, limit as i64], |row| {
                Ok((self.row_to_memory(row)?, row.get::<_, f64>("score")?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (memory, _) in &mut results {
            self.load_tags(memory)?;
        }
        Ok(results)
    }

    /// Vector KNN via sqlite-vec. Returns (memory_id, distance),
    /// nearest first. Empty when no embeddings are stored.
    pub fn search_vector(&self, embedding: &[f32], k: usize) -> Result<Vec<(i64, f64)>> {
        self.check_embedding(embedding)?;
        let json = serde_json::to_string(embedding)?;
        let mut stmt = self.conn.prepare(
            "SELECT memory_id, distance FROM memory_vectors
             WHERE embedding MATCH ?1 AND k = ?2 ORDER BY distance",
        )?;
        let rows = stmt
            .query_map(params![json, k as i64], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    fn touch_access(&self, ids: &[i64], now: i64) -> Result<()> {
        for id in ids {
            self.conn.execute(
                "UPDATE memories SET last_accessed_at = ?1,
                    access_count = access_count + 1 WHERE id = ?2",
                params![now, id],
            )?;
        }
        Ok(())
    }

    /// Entities (for this user) whose name appears in the query text —
    /// the anchor set for graph proximity scoring.
    fn query_entities(
        &self,
        text: &str,
        user_id: &str,
        namespace: Option<&str>,
    ) -> Result<Vec<Entity>> {
        let haystack = text.to_lowercase();
        let mut stmt = self.conn.prepare(
            "SELECT * FROM entities WHERE user_id = ?1
               AND (?2 IS NULL OR namespace = ?2)",
        )?;
        let entities = stmt
            .query_map(params![user_id, namespace], Self::row_to_entity)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(entities
            .into_iter()
            .filter(|e| e.name.chars().count() > 2 && haystack.contains(&e.name.to_lowercase()))
            .collect())
    }

    fn memory_entity_ids(&self, memory_id: i64) -> Result<HashSet<i64>> {
        let mut stmt = self
            .conn
            .prepare("SELECT entity_id FROM memory_entities WHERE memory_id = ?1")?;
        let ids = stmt
            .query_map(params![memory_id], |row| row.get::<_, i64>(0))?
            .collect::<rusqlite::Result<HashSet<_>>>()?;
        Ok(ids)
    }

    /// 1-hop neighbours of a set of entities (either direction).
    fn entity_neighbours(&self, entity_ids: &HashSet<i64>) -> Result<HashSet<i64>> {
        let mut neighbours = HashSet::new();
        let mut stmt = self.conn.prepare(
            "SELECT source_entity, target_entity FROM relations
             WHERE source_entity = ?1 OR target_entity = ?1",
        )?;
        for id in entity_ids {
            let rows = stmt
                .query_map(params![id], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (source, target) in rows {
                neighbours.insert(source);
                neighbours.insert(target);
            }
        }
        Ok(neighbours)
    }

    /// Full hybrid search (DESIGN.md §5): candidates from FTS5 and
    /// vector KNN are scored on vector cosine, BM25 keyword, graph
    /// proximity (shared entities with the query), temporal decay, and
    /// importance, combined as a weighted average over present signals.
    /// Returned results count as accesses for future decay.
    pub fn search_hybrid(&mut self, query: SearchQuery) -> Result<Vec<ScoredMemory>> {
        let user = self.resolve_user(query.user_id.as_deref()).to_string();
        let weights = query.weights.unwrap_or(self.config.weights);
        let now = query.now.unwrap_or_else(now_epoch);
        let limit = query.limit.max(1);
        let candidate_cap = (limit * 4).clamp(20, 200);

        // Candidate generation: keyword hits with BM25, vector hits.
        let mut bm25_by_id: HashMap<i64, f64> = HashMap::new();
        if let Some(match_expr) = fts_match_expr(&query.text) {
            let mut stmt = self.conn.prepare(
                "SELECT m.id, bm25(memories_fts) AS score
                 FROM memories_fts
                 JOIN memories m ON m.id = memories_fts.memory_id
                 WHERE memories_fts MATCH ?1 AND m.user_id = ?2
                   AND (?3 OR m.superseded_by IS NULL)
                 ORDER BY score LIMIT ?4",
            )?;
            let rows = stmt
                .query_map(
                    params![
                        match_expr,
                        user,
                        query.include_superseded as i64,
                        candidate_cap as i64
                    ],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?)),
                )?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (id, score) in rows {
                bm25_by_id.insert(id, score);
            }
        }
        let mut candidate_ids: HashSet<i64> = bm25_by_id.keys().copied().collect();
        if let Some(embedding) = &query.embedding {
            self.check_embedding(embedding)?;
            for (id, _) in self.search_vector(embedding, candidate_cap)? {
                candidate_ids.insert(id);
            }
        }
        if candidate_ids.is_empty() && query.embedding.is_none() && query.text.trim().is_empty() {
            // No signal at all: rank recent memories by decay+importance.
            for memory in
                self.list_recent(Some(&user), query.namespace.as_deref(), candidate_cap)?
            {
                candidate_ids.insert(memory.id);
            }
        }

        // Graph anchors from entities named in the query text.
        let anchors = self.query_entities(&query.text, &user, query.namespace.as_deref())?;
        let anchor_ids: HashSet<i64> = anchors.iter().map(|e| e.id).collect();
        let neighbour_ids = if anchor_ids.is_empty() {
            HashSet::new()
        } else {
            self.entity_neighbours(&anchor_ids)?
        };

        let mut scored: Vec<ScoredMemory> = Vec::new();
        for id in candidate_ids {
            let memory = match self.get_memory(id) {
                Ok(m) => m,
                Err(_) => continue,
            };
            if memory.user_id != user
                || query
                    .namespace
                    .as_deref()
                    .map(|ns| memory.namespace != ns)
                    .unwrap_or(false)
                || query
                    .channel
                    .as_deref()
                    .map(|ch| memory.channel.as_deref() != Some(ch))
                    .unwrap_or(false)
                || (!query.include_superseded && memory.superseded_by.is_some())
                || !query.tags.iter().all(|t| memory.tags.contains(t))
            {
                continue;
            }
            let vector = match (&query.embedding, self.get_embedding(id)?) {
                (Some(query_vec), Some(stored)) => Some(clamp01(cosine(query_vec, &stored))),
                _ => None,
            };
            let keyword = bm25_by_id.get(&id).map(|bm25| keyword_score(*bm25));
            let graph = if anchor_ids.is_empty() {
                None
            } else {
                let linked = self.memory_entity_ids(id)?;
                let shared = linked.intersection(&anchor_ids).count() as f64;
                let near = linked
                    .difference(&anchor_ids)
                    .filter(|e| neighbour_ids.contains(e))
                    .count() as f64;
                let strength = shared + 0.5 * near;
                Some(clamp01(strength / (strength + 1.0)))
            };
            let mut breakdown = ScoreBreakdown {
                vector,
                keyword,
                graph,
                temporal: temporal_score(
                    memory.created_at,
                    memory.last_accessed_at,
                    memory.access_count,
                    now,
                    &self.config.decay,
                ),
                importance: clamp01(memory.importance),
                total: 0.0,
            };
            breakdown.total = combine(&weights, &breakdown);
            scored.push(ScoredMemory {
                memory,
                score: breakdown,
            });
        }
        scored.sort_by(|a, b| {
            b.score
                .total
                .partial_cmp(&a.score.total)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(b.memory.created_at.cmp(&a.memory.created_at))
                .then(b.memory.id.cmp(&a.memory.id))
        });
        scored.truncate(limit);
        let accessed: Vec<i64> = scored.iter().map(|s| s.memory.id).collect();
        self.touch_access(&accessed, now)?;
        Ok(scored)
    }

    fn row_to_entity(row: &Row<'_>) -> rusqlite::Result<Entity> {
        Ok(Entity {
            id: row.get("id")?,
            user_id: row.get("user_id")?,
            namespace: row.get("namespace")?,
            name: row.get("name")?,
            entity_type: row.get("type")?,
            description: row.get("description")?,
            created_at: row.get("created_at")?,
        })
    }

    fn row_to_relation(row: &Row<'_>) -> rusqlite::Result<Relation> {
        Ok(Relation {
            id: row.get("id")?,
            source_entity: row.get("source_entity")?,
            target_entity: row.get("target_entity")?,
            relation_type: row.get("relation_type")?,
            memory_id: row.get("memory_id")?,
            weight: row.get("weight")?,
            created_at: row.get("created_at")?,
        })
    }

    pub fn get_entity(&self, id: i64) -> Result<Entity> {
        self.conn
            .query_row(
                "SELECT * FROM entities WHERE id = ?1",
                params![id],
                Self::row_to_entity,
            )
            .optional()?
            .ok_or(Error::NotFound(id))
    }

    /// Add an entity, or return the existing one with the same
    /// (user, namespace, name, type).
    pub fn add_entity(&mut self, new: NewEntity) -> Result<Entity> {
        if new.name.trim().is_empty() {
            return Err(Error::Invalid("entity name must not be empty".into()));
        }
        let user_id = self.resolve_user(new.user_id.as_deref()).to_string();
        self.conn.execute(
            "INSERT OR IGNORE INTO entities(user_id, namespace, name, type, description, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                user_id,
                new.namespace,
                new.name,
                new.entity_type,
                new.description,
                now_epoch()
            ],
        )?;
        let entity = self.conn.query_row(
            "SELECT * FROM entities
             WHERE user_id = ?1 AND namespace = ?2 AND name = ?3 AND type = ?4",
            params![user_id, new.namespace, new.name, new.entity_type],
            Self::row_to_entity,
        )?;
        Ok(entity)
    }

    /// Update an entity in place. Identity fields are trimmed and
    /// must stay non-empty; a rename that would collide with another
    /// entity's unique (user, namespace, name, type) key is rejected
    /// as Invalid instead of surfacing a raw SQLite constraint error.
    pub fn update_entity(&mut self, id: i64, update: EntityUpdate) -> Result<Entity> {
        let current = self.get_entity(id)?;
        let namespace = update
            .namespace
            .map(|value| value.trim().to_string())
            .unwrap_or_else(|| current.namespace.clone());
        let name = update
            .name
            .map(|value| value.trim().to_string())
            .unwrap_or_else(|| current.name.clone());
        let entity_type = update
            .entity_type
            .map(|value| value.trim().to_string())
            .unwrap_or_else(|| current.entity_type.clone());
        if namespace.is_empty() || name.is_empty() || entity_type.is_empty() {
            return Err(Error::Invalid(
                "entity namespace, name, and type must not be empty".into(),
            ));
        }
        let description = match update.description {
            Some(description) => description
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty()),
            None => current.description.clone(),
        };
        let conflict: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM entities
                 WHERE user_id = ?1 AND namespace = ?2 AND name = ?3 AND type = ?4 AND id != ?5",
                params![current.user_id, namespace, name, entity_type, id],
                |row| row.get(0),
            )
            .optional()?;
        if conflict.is_some() {
            return Err(Error::Invalid(format!(
                "entity '{name}' ({entity_type}) already exists in namespace {namespace}"
            )));
        }
        self.conn.execute(
            "UPDATE entities SET namespace = ?1, name = ?2, type = ?3, description = ?4
             WHERE id = ?5",
            params![namespace, name, entity_type, description, id],
        )?;
        self.get_entity(id)
    }

    /// Delete an entity and its graph edges. Linked memories survive;
    /// only the entity, its relations, and memory-entity links go.
    pub fn delete_entity(&mut self, id: i64) -> Result<()> {
        self.get_entity(id)?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM relations WHERE source_entity = ?1 OR target_entity = ?1",
            params![id],
        )?;
        tx.execute(
            "DELETE FROM memory_entities WHERE entity_id = ?1",
            params![id],
        )?;
        let changed = tx.execute("DELETE FROM entities WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Err(Error::NotFound(id));
        }
        tx.commit()?;
        Ok(())
    }

    pub fn add_relation(&mut self, new: NewRelation) -> Result<Relation> {
        // Idempotent per grounding memory: re-adding a deduplicated
        // memory with the same relations must not stack duplicate
        // edges.
        if let Some(memory_id) = new.memory_id {
            let existing = self
                .conn
                .query_row(
                    "SELECT * FROM relations
                     WHERE source_entity = ?1 AND target_entity = ?2
                       AND relation_type = ?3 AND memory_id = ?4
                     ORDER BY id LIMIT 1",
                    params![new.source_entity, new.target_entity, new.relation_type, memory_id],
                    Self::row_to_relation,
                )
                .optional()?;
            if let Some(relation) = existing {
                return Ok(relation);
            }
        }
        // Foreign keys enforce that both entities (and the grounding
        // memory, when given) exist.
        self.conn.execute(
            "INSERT INTO relations(source_entity, target_entity, relation_type,
                memory_id, weight, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                new.source_entity,
                new.target_entity,
                new.relation_type,
                new.memory_id,
                new.weight,
                now_epoch()
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        let relation = self.conn.query_row(
            "SELECT * FROM relations WHERE id = ?1",
            params![id],
            Self::row_to_relation,
        )?;
        Ok(relation)
    }

    pub fn link_memory_entity(&mut self, memory_id: i64, entity_id: i64) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO memory_entities(memory_id, entity_id) VALUES (?1, ?2)",
            params![memory_id, entity_id],
        )?;
        Ok(())
    }

    /// Derive `related_to` edges between entities that co-occur in
    /// one memory, so the knowledge graph has entity-entity edges
    /// even when the agent supplied entities without explicit
    /// relations (the common case: extraction yields entities, not
    /// typed relations). No LLM involved. Repeated co-occurrence
    /// strengthens the existing edge instead of duplicating it.
    /// Returns how many edges were created or strengthened.
    pub fn link_cooccurrence_relations(
        &mut self,
        memory_id: i64,
        entity_ids: &[i64],
    ) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let touched = upsert_cooccurrence(&tx, memory_id, entity_ids)?;
        tx.commit()?;
        Ok(touched)
    }

    /// Keyword entity extraction (manual/keyword first; LLM extraction
    /// comes later): link entities already known whose name appears in
    /// the memory, and create `concept` entities for capitalised
    /// proper-noun phrases. Returns the entities linked to the memory.
    pub fn extract_entities_keyword(&mut self, memory_id: i64) -> Result<Vec<Entity>> {
        let memory = self.get_memory(memory_id)?;
        let mut linked: Vec<Entity> = Vec::new();
        let mut seen: HashSet<i64> = HashSet::new();

        for entity in self.query_entities(&memory.content, &memory.user_id, None)? {
            if seen.insert(entity.id) {
                self.link_memory_entity(memory_id, entity.id)?;
                linked.push(entity);
            }
        }
        for phrase in proper_noun_phrases(&memory.content) {
            let entity = self.add_entity(NewEntity::new(&memory.namespace, phrase))?;
            if seen.insert(entity.id) {
                self.link_memory_entity(memory_id, entity.id)?;
                linked.push(entity);
            }
        }
        Ok(linked)
    }

    /// BFS neighbourhood around one entity: entities within `hops`
    /// (1-2) relation steps, the relations among them, and memories
    /// linked to those entities. Optional relation-type and namespace
    /// filters apply to traversal and results.
    pub fn graph_query(&self, query: GraphQuery) -> Result<GraphNeighborhood> {
        let user = self.resolve_user(query.user_id.as_deref()).to_string();
        let start = if let Some(id) = query.entity_id {
            self.get_entity(id)?
        } else if let Some(name) = &query.entity_name {
            self.conn
                .query_row(
                    "SELECT * FROM entities WHERE user_id = ?1
                       AND lower(name) = lower(?2)
                       AND (?3 IS NULL OR namespace = ?3)
                     ORDER BY id LIMIT 1",
                    params![user, name, query.namespace],
                    Self::row_to_entity,
                )
                .optional()?
                .ok_or_else(|| Error::Invalid(format!("entity not found: {name}")))?
        } else {
            return Err(Error::Invalid(
                "graph query needs entity_id or entity_name".into(),
            ));
        };

        let hops = query.hops.clamp(1, 2);
        let mut reached: HashSet<i64> = HashSet::from([start.id]);
        let mut frontier: HashSet<i64> = HashSet::from([start.id]);
        let mut relations: Vec<Relation> = Vec::new();
        let mut seen_relations: HashSet<i64> = HashSet::new();
        for _ in 0..hops {
            let mut next: HashSet<i64> = HashSet::new();
            for entity_id in &frontier {
                let mut stmt = self.conn.prepare(
                    "SELECT * FROM relations
                     WHERE (source_entity = ?1 OR target_entity = ?1)
                       AND (?2 IS NULL OR relation_type = ?2)",
                )?;
                let rows = stmt
                    .query_map(
                        params![entity_id, query.relation_type],
                        Self::row_to_relation,
                    )?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                for relation in rows {
                    if seen_relations.insert(relation.id) {
                        relations.push(relation.clone());
                    }
                    for endpoint in [relation.source_entity, relation.target_entity] {
                        if reached.insert(endpoint) {
                            next.insert(endpoint);
                        }
                    }
                }
            }
            frontier = next;
            if frontier.is_empty() {
                break;
            }
        }

        let mut entities = Vec::new();
        for id in &reached {
            if let Ok(entity) = self.get_entity(*id) {
                if entity.user_id == user
                    && query
                        .namespace
                        .as_deref()
                        .map(|ns| entity.namespace == ns)
                        .unwrap_or(true)
                {
                    entities.push(entity);
                }
            }
        }
        entities.sort_by_key(|e| e.id);
        let kept: HashSet<i64> = entities.iter().map(|e| e.id).collect();
        relations.retain(|r| kept.contains(&r.source_entity) && kept.contains(&r.target_entity));
        relations.sort_by_key(|r| r.id);

        let mut memory_ids: Vec<i64> = Vec::new();
        let mut seen_memories: HashSet<i64> = HashSet::new();
        for entity in &entities {
            let mut stmt = self.conn.prepare(
                "SELECT memory_id FROM memory_entities WHERE entity_id = ?1
                 ORDER BY memory_id DESC",
            )?;
            let rows = stmt
                .query_map(params![entity.id], |row| row.get::<_, i64>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for memory_id in rows {
                if seen_memories.insert(memory_id) {
                    memory_ids.push(memory_id);
                }
            }
        }
        let mut memories = Vec::new();
        for memory_id in memory_ids {
            if memories.len() >= query.memory_limit {
                break;
            }
            if let Ok(memory) = self.get_memory(memory_id) {
                if memory.user_id == user && memory.superseded_by.is_none() {
                    memories.push(memory);
                }
            }
        }
        Ok(GraphNeighborhood {
            entities,
            relations,
            memories,
        })
    }

    /// Batch consolidation: combine near-duplicate active memories
    /// within each namespace. With embeddings, pairs at or above the
    /// dedup cosine threshold merge; without, token Jaccard similarity
    /// at or above the configured threshold merges instead — the run
    /// never fails just because embeddings are absent. The survivor is
    /// the most recently updated row; the loser is marked superseded
    /// by it (audit trail kept) after its tags/entities move over.
    pub fn consolidate(
        &mut self,
        user_id: Option<&str>,
        namespace: Option<&str>,
    ) -> Result<ConsolidationReport> {
        let user = self.resolve_user(user_id).to_string();
        let mut stmt = self.conn.prepare(
            "SELECT * FROM memories WHERE user_id = ?1 AND superseded_by IS NULL
               AND (?2 IS NULL OR namespace = ?2)
             ORDER BY namespace, updated_at DESC, id DESC",
        )?;
        let mut active = stmt
            .query_map(params![user, namespace], |row| self.row_to_memory(row))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for memory in &mut active {
            self.load_tags(memory)?;
        }
        let scanned = active.len();
        let embeddings: HashMap<i64, Option<Vec<f32>>> = active
            .iter()
            .map(|m| Ok((m.id, self.get_embedding(m.id)?)))
            .collect::<Result<HashMap<_, _>>>()?;

        let mut report = ConsolidationReport {
            scanned,
            ..Default::default()
        };
        let mut absorbed: HashSet<i64> = HashSet::new();
        // `active` is newest-first, so earlier rows survive.
        for i in 0..active.len() {
            if absorbed.contains(&active[i].id) {
                continue;
            }
            for j in (i + 1)..active.len() {
                if absorbed.contains(&active[j].id) || active[i].namespace != active[j].namespace {
                    continue;
                }
                let similar = match (&embeddings[&active[i].id], &embeddings[&active[j].id]) {
                    (Some(a), Some(b)) => cosine(a, b) >= self.config.dedup_similarity_threshold,
                    _ => {
                        token_jaccard(&active[i].content, &active[j].content)
                            >= self.config.consolidate_jaccard_threshold
                    }
                };
                if !similar {
                    continue;
                }
                let (survivor, loser) = (active[i].id, active[j].id);
                self.attach_tags(survivor, &active[j].tags)?;
                self.conn.execute(
                    "INSERT OR IGNORE INTO memory_entities(memory_id, entity_id)
                     SELECT ?1, entity_id FROM memory_entities WHERE memory_id = ?2",
                    params![survivor, loser],
                )?;
                self.mark_superseded(loser, survivor)?;
                absorbed.insert(loser);
                report.merged += 1;
                report.superseded += 1;
            }
        }
        report.remaining = scanned - absorbed.len();
        tracing::info!(
            scanned = report.scanned,
            merged = report.merged,
            remaining = report.remaining,
            "consolidation finished"
        );
        Ok(report)
    }

    pub fn save_checkpoint(&mut self, new: NewCheckpoint) -> Result<Checkpoint> {
        let user_id = self.resolve_user(new.user_id.as_deref()).to_string();
        self.conn.execute(
            "INSERT INTO checkpoints(user_id, namespace, topic, summary, progress,
                context, next_action, channel, session_id, model, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                user_id,
                new.namespace,
                new.topic,
                new.summary,
                new.progress,
                new.context.to_string(),
                new.next_action,
                new.channel,
                new.session_id,
                new.model,
                now_epoch()
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        self.get_checkpoint(id)
    }

    fn row_to_checkpoint(row: &Row<'_>) -> rusqlite::Result<Checkpoint> {
        let context_raw: String = row.get("context")?;
        Ok(Checkpoint {
            id: row.get("id")?,
            user_id: row.get("user_id")?,
            namespace: row.get("namespace")?,
            topic: row.get("topic")?,
            summary: row.get("summary")?,
            progress: row.get("progress")?,
            context: serde_json::from_str(&context_raw).unwrap_or(Value::Null),
            next_action: row.get("next_action")?,
            channel: row.get("channel")?,
            session_id: row.get("session_id")?,
            model: row.get("model")?,
            created_at: row.get("created_at")?,
        })
    }

    pub fn get_checkpoint(&self, id: i64) -> Result<Checkpoint> {
        self.conn
            .query_row(
                "SELECT * FROM checkpoints WHERE id = ?1",
                params![id],
                Self::row_to_checkpoint,
            )
            .optional()?
            .ok_or(Error::NotFound(id))
    }

    pub fn latest_checkpoint(
        &self,
        user_id: Option<&str>,
        namespace: Option<&str>,
    ) -> Result<Option<Checkpoint>> {
        let user = self.resolve_user(user_id);
        let checkpoint = self
            .conn
            .query_row(
                "SELECT * FROM checkpoints
                 WHERE user_id = ?1 AND (?2 IS NULL OR namespace = ?2)
                 ORDER BY created_at DESC, id DESC LIMIT 1",
                params![user, namespace],
                Self::row_to_checkpoint,
            )
            .optional()?;
        Ok(checkpoint)
    }

    /// Session handoff in one call: latest checkpoint + memories most
    /// relevant to it (full hybrid search seeded by topic/summary) +
    /// most recent memories. Pass the seed embedding when available.
    pub fn resume_context_with(
        &mut self,
        user_id: Option<&str>,
        namespace: Option<&str>,
        limit: usize,
        embedding: Option<Vec<f32>>,
    ) -> Result<ResumeContext> {
        let checkpoint = self.latest_checkpoint(user_id, namespace)?;
        let relevant = match &checkpoint {
            Some(cp) => {
                let mut query = SearchQuery::new(format!("{} {}", cp.topic, cp.summary));
                query.embedding = embedding;
                query.user_id = user_id.map(str::to_string);
                query.namespace = namespace.map(str::to_string);
                query.limit = limit;
                self.search_hybrid(query)?
                    .into_iter()
                    .map(|scored| scored.memory)
                    .collect()
            }
            None => Vec::new(),
        };
        let recent = self.list_recent(user_id, namespace, limit)?;
        Ok(ResumeContext {
            checkpoint,
            relevant,
            recent,
        })
    }

    /// Session handoff without a seed embedding (keyword+graph hybrid).
    pub fn resume_context(
        &mut self,
        user_id: Option<&str>,
        namespace: Option<&str>,
        limit: usize,
    ) -> Result<ResumeContext> {
        self.resume_context_with(user_id, namespace, limit, None)
    }

    pub fn stats(&self) -> Result<StoreStats> {
        let count = |table: &str| -> Result<i64> {
            Ok(self
                .conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                    row.get(0)
                })?)
        };
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT namespace FROM memories ORDER BY namespace")?;
        let namespaces = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(StoreStats {
            memories: count("memories")?,
            entities: count("entities")?,
            relations: count("relations")?,
            checkpoints: count("checkpoints")?,
            namespaces,
        })
    }

    /// Paged memory list for the dashboard explorer. Filters are
    /// optional; superseded rows are excluded (audit trail stays in
    /// the database, out of the working set).
    pub fn list_memories(
        &self,
        user_id: Option<&str>,
        namespace: Option<&str>,
        channel: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<Memory>> {
        let user = self.resolve_user(user_id);
        let mut stmt = self.conn.prepare(
            "SELECT * FROM memories
             WHERE user_id = ?1 AND superseded_by IS NULL
               AND (?2 IS NULL OR namespace = ?2)
               AND (?3 IS NULL OR channel = ?3)
             ORDER BY created_at DESC, id DESC LIMIT ?4 OFFSET ?5",
        )?;
        let mut memories = stmt
            .query_map(
                params![user, namespace, channel, limit as i64, offset as i64],
                |row| self.row_to_memory(row),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for memory in &mut memories {
            self.load_tags(memory)?;
        }
        Ok(memories)
    }

    /// Checkpoint history, newest first (dashboard Active Context
    /// panel). The first entry is the active checkpoint.
    pub fn list_checkpoints(
        &self,
        user_id: Option<&str>,
        namespace: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Checkpoint>> {
        let user = self.resolve_user(user_id);
        let mut stmt = self.conn.prepare(
            "SELECT * FROM checkpoints
             WHERE user_id = ?1 AND (?2 IS NULL OR namespace = ?2)
             ORDER BY created_at DESC, id DESC LIMIT ?3",
        )?;
        let checkpoints = stmt
            .query_map(
                params![user, namespace, limit as i64],
                Self::row_to_checkpoint,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(checkpoints)
    }

    /// Entities linked to one memory (inspector panel).
    pub fn memory_entities(&self, memory_id: i64) -> Result<Vec<Entity>> {
        let mut stmt = self.conn.prepare(
            "SELECT e.* FROM entities e
             JOIN memory_entities me ON me.entity_id = e.id
             WHERE me.memory_id = ?1 ORDER BY e.name",
        )?;
        let entities = stmt
            .query_map(params![memory_id], Self::row_to_entity)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(entities)
    }

    /// Active memories linked to one entity, newest first.
    pub fn entity_memories(&self, entity_id: i64, limit: usize) -> Result<Vec<Memory>> {
        let mut stmt = self.conn.prepare(
            "SELECT m.* FROM memories m
             JOIN memory_entities me ON me.memory_id = m.id
             WHERE me.entity_id = ?1 AND m.superseded_by IS NULL
             ORDER BY m.created_at DESC, m.id DESC LIMIT ?2",
        )?;
        let mut memories = stmt
            .query_map(params![entity_id, limit as i64], |row| {
                self.row_to_memory(row)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for memory in &mut memories {
            self.load_tags(memory)?;
        }
        Ok(memories)
    }

    /// Whole-graph snapshot for the dashboard canvas. Namespace and
    /// channel filters are optional; channel restricts to entities
    /// linked from memories that arrived via that connector. The UI
    /// also filters client-side for instant response, using the
    /// per-node channel/memory annotation returned here.
    pub fn graph_snapshot(
        &self,
        user_id: Option<&str>,
        namespace: Option<&str>,
        channel: Option<&str>,
    ) -> Result<GraphSnapshot> {
        let user = self.resolve_user(user_id).to_string();

        // Active memories in scope, indexed for node annotation.
        let memories = self.list_memories(Some(&user), namespace, channel, 500, 0)?;
        let memory_by_id: HashMap<i64, &Memory> = memories.iter().map(|m| (m.id, m)).collect();

        let mut stmt = self.conn.prepare(
            "SELECT * FROM entities
             WHERE user_id = ?1 AND (?2 IS NULL OR namespace = ?2)
             ORDER BY id",
        )?;
        let entities = stmt
            .query_map(params![user, namespace], Self::row_to_entity)?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut nodes: Vec<GraphNode> = Vec::new();
        for entity in entities {
            let mut link_stmt = self
                .conn
                .prepare("SELECT memory_id FROM memory_entities WHERE entity_id = ?1")?;
            let linked = link_stmt
                .query_map(params![entity.id], |row| row.get::<_, i64>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let memory_ids: Vec<i64> = linked
                .into_iter()
                .filter(|id| memory_by_id.contains_key(id))
                .collect();
            if channel.is_some() && memory_ids.is_empty() {
                continue;
            }
            let mut channels: Vec<String> = Vec::new();
            for id in &memory_ids {
                if let Some(ch) = &memory_by_id[id].channel {
                    if !channels.contains(ch) {
                        channels.push(ch.clone());
                    }
                }
            }
            channels.sort();
            nodes.push(GraphNode {
                memory_count: memory_ids.len() as i64,
                entity,
                memory_ids,
                channels,
            });
        }

        // Drop orphan entities (no active linked memory and no
        // relation): they render as disconnected clutter, e.g. an
        // entity whose only memory was superseded. Relation
        // endpoints always stay so edges never dangle.
        let mut rel_stmt = self.conn.prepare("SELECT * FROM relations ORDER BY id")?;
        let all_relations = rel_stmt
            .query_map([], Self::row_to_relation)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let endpoints: HashSet<i64> = all_relations
            .iter()
            .flat_map(|r| [r.source_entity, r.target_entity])
            .collect();
        nodes.retain(|n| n.memory_count > 0 || endpoints.contains(&n.entity.id));

        let kept: HashSet<i64> = nodes.iter().map(|n| n.entity.id).collect();
        let relations: Vec<Relation> = all_relations
            .into_iter()
            .filter(|r| kept.contains(&r.source_entity) && kept.contains(&r.target_entity))
            .collect();

        // Only memories actually linked to a kept node ride along.
        let linked_ids: HashSet<i64> = nodes
            .iter()
            .flat_map(|n| n.memory_ids.iter().copied())
            .collect();
        let memories = memories
            .into_iter()
            .filter(|m| linked_ids.contains(&m.id))
            .collect();

        Ok(GraphSnapshot {
            nodes,
            relations,
            memories,
        })
    }

    /// Counters + last-activity provenance for the telemetry bar.
    pub fn telemetry(&self, user_id: Option<&str>) -> Result<Telemetry> {
        let user = self.resolve_user(user_id).to_string();
        let stats = self.stats()?;

        let mut ns_stmt = self.conn.prepare(
            "SELECT namespace, COUNT(*) FROM memories
             WHERE user_id = ?1 AND superseded_by IS NULL
             GROUP BY namespace ORDER BY namespace",
        )?;
        let ns_memories = ns_stmt
            .query_map(params![user], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut namespaces = Vec::new();
        for (namespace, memories) in ns_memories {
            let entities: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM entities WHERE user_id = ?1 AND namespace = ?2",
                params![user, namespace],
                |row| row.get(0),
            )?;
            namespaces.push(NamespaceCount {
                namespace,
                memories,
                entities,
            });
        }

        let mut ch_stmt = self.conn.prepare(
            "SELECT COALESCE(channel, 'unknown'), COUNT(*) FROM memories
             WHERE user_id = ?1 AND superseded_by IS NULL
             GROUP BY channel ORDER BY COUNT(*) DESC",
        )?;
        let channels = ch_stmt
            .query_map(params![user], |row| {
                Ok(ChannelCount {
                    channel: row.get(0)?,
                    memories: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        // Session-handoff indicator: newest provenance wins, whether
        // it came from a checkpoint or a plain memory write.
        let latest_cp = self.latest_checkpoint(Some(&user), None)?;
        let latest_mem: Option<(Option<String>, Option<String>, i64)> = self
            .conn
            .query_row(
                "SELECT channel, model, created_at FROM memories
                 WHERE user_id = ?1 ORDER BY created_at DESC, id DESC LIMIT 1",
                params![user],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let (last_channel, last_model, last_activity_at) = match (latest_cp, latest_mem) {
            (Some(cp), Some((ch, model, at))) if at > cp.created_at => (ch, model, Some(at)),
            (Some(cp), _) => (cp.channel, cp.model, Some(cp.created_at)),
            (None, Some((ch, model, at))) => (ch, model, Some(at)),
            (None, None) => (None, None, None),
        };

        Ok(Telemetry {
            memories: stats.memories,
            entities: stats.entities,
            relations: stats.relations,
            checkpoints: stats.checkpoints,
            namespaces,
            channels,
            last_channel,
            last_model,
            last_activity_at,
        })
    }
}

/// Max entities per memory considered for co-occurrence edges;
/// bounds the pair explosion on entity-heavy memories (16 -> 120
/// pairs worst case, typically far fewer).
const COOCCURRENCE_ENTITY_CAP: usize = 16;

/// Upsert undirected `related_to` edges for every entity pair in
/// `entity_ids`. Shared by the write path and the one-time backfill
/// migration. Returns edges created or strengthened.
fn upsert_cooccurrence(
    conn: &Connection,
    memory_id: i64,
    entity_ids: &[i64],
) -> Result<usize> {
    let mut ids: Vec<i64> = entity_ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    ids.truncate(COOCCURRENCE_ENTITY_CAP);
    let mut touched = 0usize;
    for (i, &a) in ids.iter().enumerate() {
        for &b in &ids[i + 1..] {
            // An explicit typed relation grounded in this memory
            // already says more than related_to; don't double-edge.
            let explicit: Option<i64> = conn
                .query_row(
                    "SELECT id FROM relations
                     WHERE relation_type != 'related_to' AND memory_id = ?3
                       AND ((source_entity = ?1 AND target_entity = ?2)
                         OR (source_entity = ?2 AND target_entity = ?1))
                     LIMIT 1",
                    params![a, b, memory_id],
                    |row| row.get(0),
                )
                .optional()?;
            if explicit.is_some() {
                continue;
            }
            let existing: Option<(i64, f64)> = conn
                .query_row(
                    "SELECT id, weight FROM relations
                     WHERE relation_type = 'related_to'
                       AND ((source_entity = ?1 AND target_entity = ?2)
                         OR (source_entity = ?2 AND target_entity = ?1))
                     ORDER BY id LIMIT 1",
                    params![a, b],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            match existing {
                Some((id, weight)) => {
                    conn.execute(
                        "UPDATE relations SET weight = ?1, memory_id = ?2 WHERE id = ?3",
                        params![(weight + 0.25).min(2.0), memory_id, id],
                    )?;
                }
                None => {
                    conn.execute(
                        "INSERT INTO relations(source_entity, target_entity,
                            relation_type, memory_id, weight, created_at)
                         VALUES (?1, ?2, 'related_to', ?3, 0.5, ?4)",
                        params![a, b, memory_id, now_epoch()],
                    )?;
                }
            }
            touched += 1;
        }
    }
    Ok(touched)
}

/// Build a safe FTS5 MATCH expression from free text: alphanumeric
/// tokens longer than 2 chars, quoted and OR-joined.
fn fts_match_expr(query: &str) -> Option<String> {
    let tokens: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.chars().count() > 2)
        .map(|t| format!("\"{}\"", t.to_lowercase()))
        .collect();
    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" OR "))
    }
}

/// Lowercased content tokens (alphanumeric, longer than 2 chars).
fn token_set(text: &str) -> HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.chars().count() > 2)
        .map(|t| t.to_lowercase())
        .collect()
}

/// Jaccard similarity over content tokens; the no-embedding
/// near-duplicate signal for consolidation.
fn token_jaccard(a: &str, b: &str) -> f64 {
    let (set_a, set_b) = (token_set(a), token_set(b));
    if set_a.is_empty() || set_b.is_empty() {
        return 0.0;
    }
    let intersection = set_a.intersection(&set_b).count() as f64;
    let union = set_a.union(&set_b).count() as f64;
    intersection / union
}

/// Capitalised proper-noun phrases ("KREAVOLTA", "Pantai Watu Ulo").
/// Sentence-initial words are skipped unless all-caps, so ordinary
/// capitalisation does not become an entity. Heuristic by design —
/// LLM extraction replaces this later.
fn proper_noun_phrases(text: &str) -> Vec<String> {
    let mut phrases: Vec<String> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let mut sentence_start = true;
    let flush = |current: &mut Vec<&str>, phrases: &mut Vec<String>| {
        if !current.is_empty() {
            let phrase = current.join(" ");
            if phrase.chars().count() > 2 && !phrases.contains(&phrase) {
                phrases.push(phrase);
            }
            current.clear();
        }
    };
    for raw in text.split_whitespace() {
        let word = raw.trim_matches(|c: char| !c.is_alphanumeric());
        let ends_sentence = raw.ends_with(['.', '!', '?']);
        let capitalised = word
            .chars()
            .next()
            .map(|c| c.is_uppercase())
            .unwrap_or(false)
            && word.chars().count() > 2;
        let all_caps = capitalised
            && word.chars().any(|c| c.is_alphabetic())
            && word
                .chars()
                .filter(|c| c.is_alphabetic())
                .all(|c| c.is_uppercase());
        if capitalised && (!sentence_start || all_caps) {
            current.push(word);
        } else {
            flush(&mut current, &mut phrases);
        }
        sentence_start = ends_sentence;
    }
    flush(&mut current, &mut phrases);
    phrases
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_store() -> Store {
        Store::open_in_memory(StoreConfig {
            default_user_id: "lea".to_string(),
            embedding_dim: 4,
            ..Default::default()
        })
        .unwrap()
    }

    #[test]
    fn connection_pragmas_for_concurrency() {
        // File-backed: journal_mode only reports WAL on a real file.
        let path = std::env::temp_dir().join(format!(
            "hermes-memory-pragma-test-{}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let store = Store::open(
            &path,
            StoreConfig {
                embedding_dim: 4,
                ..Default::default()
            },
        )
        .unwrap();
        let journal: String = store
            .conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        assert_eq!(journal.to_lowercase(), "wal");
        let synchronous: i64 = store
            .conn
            .query_row("PRAGMA synchronous", [], |row| row.get(0))
            .unwrap();
        assert_eq!(synchronous, 1); // NORMAL
        let busy_timeout: i64 = store
            .conn
            .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
            .unwrap();
        assert_eq!(busy_timeout, 5000);
        drop(store);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("db-wal"));
        let _ = std::fs::remove_file(path.with_extension("db-shm"));
    }

    #[test]
    fn crud_with_unified_identity_default() {
        let mut store = test_store();
        let mut new = NewMemory::new("PERSONAL", "Lea tinggal di Bagorejo, Gumukmas");
        new.channel = Some("telegram".to_string());
        new.tags = vec!["profil".to_string()];
        let outcome = store.add_memory(new).unwrap();
        assert!(!outcome.deduplicated);

        let memory = store.get_memory(outcome.id).unwrap();
        assert_eq!(memory.user_id, "lea"); // default unified identity
        assert_eq!(memory.channel.as_deref(), Some("telegram"));
        assert_eq!(memory.tags, vec!["profil".to_string()]);

        let updated = store
            .update_memory(
                outcome.id,
                MemoryUpdate {
                    importance: Some(0.9),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(updated.importance, 0.9);

        store.delete_memory(outcome.id).unwrap();
        assert!(matches!(
            store.get_memory(outcome.id),
            Err(Error::NotFound(_))
        ));
    }

    #[test]
    fn exact_duplicate_is_deduplicated() {
        let mut store = test_store();
        let first = store
            .add_memory(NewMemory::new("PERSONAL", "Kucing Lea bernama Mochi"))
            .unwrap();
        // Same content, different channel and whitespace: still a duplicate.
        let mut again = NewMemory::new("PERSONAL", "Kucing  Lea   bernama Mochi");
        again.channel = Some("cli".to_string());
        let second = store.add_memory(again).unwrap();
        assert!(second.deduplicated);
        assert_eq!(first.id, second.id);
        assert_eq!(store.stats().unwrap().memories, 1);
    }

    #[test]
    fn fts_search_crosses_channels() {
        let mut store = test_store();
        let mut from_telegram = NewMemory::new("CREATOR_STUDIO", "Naka adalah karakter KREAVOLTA");
        from_telegram.channel = Some("telegram".to_string());
        store.add_memory(from_telegram).unwrap();
        let mut from_cli = NewMemory::new("CREATOR_STUDIO", "Jadwal posting KREAVOLTA jam 19.00");
        from_cli.channel = Some("cli".to_string());
        store.add_memory(from_cli).unwrap();

        let results = store.search_fts("KREAVOLTA", None, None, 10).unwrap();
        assert_eq!(results.len(), 2);
        let channels: Vec<_> = results
            .iter()
            .filter_map(|(m, _)| m.channel.clone())
            .collect();
        assert!(channels.contains(&"telegram".to_string()));
        assert!(channels.contains(&"cli".to_string()));
    }

    #[test]
    fn vector_knn_orders_by_distance() {
        let mut store = test_store();
        let mut a = NewMemory::new("default", "memori A");
        a.embedding = Some(vec![1.0, 0.0, 0.0, 0.0]);
        let a_id = store.add_memory(a).unwrap().id;
        let mut b = NewMemory::new("default", "memori B");
        b.embedding = Some(vec![0.0, 1.0, 0.0, 0.0]);
        store.add_memory(b).unwrap();

        let hits = store.search_vector(&[0.9, 0.1, 0.0, 0.0], 2).unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].0, a_id);
        assert!(hits[0].1 < hits[1].1);
    }

    #[test]
    fn embedding_dimension_is_enforced() {
        let mut store = test_store();
        let mut bad = NewMemory::new("default", "dimensi salah");
        bad.embedding = Some(vec![0.1, 0.2]);
        assert!(matches!(
            store.add_memory(bad),
            Err(Error::EmbeddingDimension {
                expected: 4,
                got: 2
            })
        ));
    }

    #[test]
    fn checkpoint_resume_handoff() {
        let mut store = test_store();
        store
            .add_memory(NewMemory::new(
                "CREATOR_STUDIO",
                "Video Naka Hari 11 kartu ucapan menunggu verdict suara",
            ))
            .unwrap();
        store
            .add_memory(NewMemory::new("PERSONAL", "Rutinitas pagi jam 04.20"))
            .unwrap();

        let mut cp = NewCheckpoint::new(
            "Produksi video Naka",
            "Hari 11 kartu ucapan selesai render, menunggu verdict Lea",
        );
        cp.namespace = "CREATOR_STUDIO".to_string();
        cp.progress = Some("v2 selesai".to_string());
        cp.next_action = Some("Minta verdict telinga Lea".to_string());
        cp.channel = Some("telegram".to_string());
        cp.model = Some("model-a".to_string());
        store.save_checkpoint(cp).unwrap();

        // A new session from another connector/model resumes instantly.
        let resume = store.resume_context(None, None, 5).unwrap();
        let checkpoint = resume.checkpoint.expect("checkpoint present");
        assert_eq!(checkpoint.topic, "Produksi video Naka");
        assert_eq!(checkpoint.user_id, "lea");
        assert!(
            resume
                .relevant
                .iter()
                .any(|m| m.content.contains("kartu ucapan")),
            "relevant memories seeded by checkpoint"
        );
        assert_eq!(resume.recent.len(), 2);
    }

    #[test]
    fn resume_without_checkpoint_still_returns_recent() {
        let mut store = test_store();
        store
            .add_memory(NewMemory::new("default", "satu-satunya memori"))
            .unwrap();
        let resume = store.resume_context(None, None, 5).unwrap();
        assert!(resume.checkpoint.is_none());
        assert!(resume.relevant.is_empty());
        assert_eq!(resume.recent.len(), 1);
    }

    const DAY: i64 = 86_400;

    fn backdate(store: &Store, id: i64, created_at: i64, access_count: i64) {
        store
            .conn
            .execute(
                "UPDATE memories SET created_at = ?1, updated_at = ?1,
                    last_accessed_at = NULL, access_count = ?2 WHERE id = ?3",
                params![created_at, access_count, id],
            )
            .unwrap();
    }

    #[test]
    fn hybrid_ranks_vector_and_keyword_match_first() {
        let mut store = test_store();
        // Matches keyword AND vector.
        let mut both = NewMemory::new("default", "jadwal posting KREAVOLTA jam sembilan belas");
        both.embedding = Some(vec![1.0, 0.0, 0.0, 0.0]);
        let both_id = store.add_memory(both).unwrap().id;
        // Keyword only, orthogonal vector.
        let mut keyword_only = NewMemory::new("default", "KREAVOLTA adalah akun bisnis cuan");
        keyword_only.embedding = Some(vec![0.0, 1.0, 0.0, 0.0]);
        store.add_memory(keyword_only).unwrap();

        let mut query = SearchQuery::new("KREAVOLTA");
        query.embedding = Some(vec![1.0, 0.0, 0.0, 0.0]);
        let results = store.search_hybrid(query).unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].memory.id, both_id);
        let top = &results[0].score;
        assert!(top.vector.unwrap() > 0.99);
        assert!(top.keyword.is_some());
        assert!(top.total > results[1].score.total);
        // Access was recorded for decay.
        assert_eq!(store.get_memory(both_id).unwrap().access_count, 1);
    }

    #[test]
    fn hybrid_decay_prefers_fresh_and_frequent() {
        let mut store = test_store();
        let now = now_epoch();
        let fresh = store
            .add_memory(NewMemory::new("default", "topik alpha versi baru"))
            .unwrap()
            .id;
        let old_untouched = store
            .add_memory(NewMemory::new("default", "topik alpha versi lama"))
            .unwrap()
            .id;
        let old_frequent = store
            .add_memory(NewMemory::new("default", "topik alpha versi klasik"))
            .unwrap()
            .id;
        backdate(&store, old_untouched, now - 180 * DAY, 0);
        backdate(&store, old_frequent, now - 180 * DAY, 40);

        let mut query = SearchQuery::new("alpha");
        query.now = Some(now);
        let results = store.search_hybrid(query).unwrap();
        assert_eq!(results.len(), 3);
        assert_eq!(results[0].memory.id, fresh, "fresh first");
        assert_eq!(
            results[1].memory.id, old_frequent,
            "frequent beats untouched"
        );
        assert_eq!(results[2].memory.id, old_untouched);
        assert!(results[1].score.temporal > results[2].score.temporal + 0.3);
    }

    #[test]
    fn near_duplicate_merges_on_add() {
        let mut store = test_store();
        let mut first = NewMemory::new("PERSONAL", "Kucing Lea bernama Mochi");
        first.embedding = Some(vec![1.0, 0.0, 0.0, 0.0]);
        first.tags = vec!["hewan".to_string()];
        let first_id = store.add_memory(first).unwrap().id;

        // Restated fact, near-identical vector (cosine ~0.995).
        let mut again = NewMemory::new("PERSONAL", "Nama kucing Lea adalah Mochi");
        again.embedding = Some(vec![0.99, 0.1, 0.0, 0.0]);
        again.tags = vec!["profil".to_string()];
        let outcome = store.add_memory(again).unwrap();
        assert!(outcome.merged);
        assert_eq!(outcome.id, first_id);
        assert_eq!(store.stats().unwrap().memories, 1);
        let merged = store.get_memory(first_id).unwrap();
        assert_eq!(merged.content, "Nama kucing Lea adalah Mochi");
        assert_eq!(merged.tags.len(), 2, "tags unioned");

        // Different namespace: no merge across isolation boundary.
        let mut other_ns = NewMemory::new("SEKOLAH", "Nama kucing Lea adalah Mochi");
        other_ns.embedding = Some(vec![0.99, 0.1, 0.0, 0.0]);
        let outcome = store.add_memory(other_ns).unwrap();
        assert!(!outcome.merged);
        assert_eq!(store.stats().unwrap().memories, 2);
    }

    #[test]
    fn supersede_excludes_old_fact_from_search() {
        let mut store = test_store();
        let old_id = store
            .add_memory(NewMemory::new(
                "PERSONAL",
                "Jadwal posting jam 19.00 setiap hari",
            ))
            .unwrap()
            .id;
        let mut new = NewMemory::new("PERSONAL", "Jadwal posting berubah ke jam 20.00");
        new.supersedes = Some(old_id);
        let new_id = store.add_memory(new).unwrap().id;

        assert_eq!(
            store.get_memory(old_id).unwrap().superseded_by,
            Some(new_id)
        );
        let results = store
            .search_hybrid(SearchQuery::new("jadwal posting"))
            .unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].memory.id, new_id);
        assert_eq!(store.list_recent(None, None, 10).unwrap().len(), 1);

        // Opt-in still sees history.
        let mut query = SearchQuery::new("jadwal posting");
        query.include_superseded = true;
        assert_eq!(store.search_hybrid(query).unwrap().len(), 2);
    }

    #[test]
    fn consolidate_merges_vector_near_duplicates() {
        let mut store = test_store();
        // Insert two memories, then force near-identical embeddings via
        // update so add-time merge does not fire first.
        let mut a = NewMemory::new("default", "fakta tentang kucing Mochi");
        a.embedding = Some(vec![1.0, 0.0, 0.0, 0.0]);
        let a_id = store.add_memory(a).unwrap().id;
        let mut b = NewMemory::new("default", "catatan lain soal Mochi si kucing");
        b.embedding = Some(vec![0.0, 1.0, 0.0, 0.0]);
        b.tags = vec!["hewan".to_string()];
        let b_id = store.add_memory(b).unwrap().id;
        store
            .update_memory(
                b_id,
                MemoryUpdate {
                    embedding: Some(vec![0.995, 0.05, 0.0, 0.0]),
                    ..Default::default()
                },
            )
            .unwrap();
        store
            .add_memory(NewMemory::new("default", "memori yang sama sekali berbeda"))
            .unwrap();

        let report = store.consolidate(None, None).unwrap();
        assert_eq!(report.scanned, 3);
        assert_eq!(report.merged, 1);
        assert_eq!(report.superseded, 1);
        assert_eq!(report.remaining, 2);
        // Survivor is the most recently updated (b), loser points to it,
        // tags moved over.
        assert_eq!(store.get_memory(a_id).unwrap().superseded_by, Some(b_id));
        assert!(store
            .get_memory(b_id)
            .unwrap()
            .tags
            .contains(&"hewan".to_string()));
    }

    #[test]
    fn consolidate_without_embeddings_uses_jaccard() {
        let mut store = test_store();
        store
            .add_memory(NewMemory::new(
                "default",
                "Lea tinggal di Desa Bagorejo Kecamatan Gumukmas Kabupaten Jember",
            ))
            .unwrap();
        store
            .add_memory(NewMemory::new(
                "default",
                "Lea tinggal di Desa Bagorejo Kecamatan Gumukmas Kabupaten Jember Jawa",
            ))
            .unwrap();
        store
            .add_memory(NewMemory::new("default", "Resep sambal terasi pedas manis"))
            .unwrap();

        let report = store.consolidate(None, None).unwrap();
        assert_eq!(report.merged, 1);
        assert_eq!(report.remaining, 2);
    }

    #[test]
    fn graph_query_hops_and_relation_filter() {
        let mut store = test_store();
        let naka = store
            .add_entity(NewEntity::new("CREATOR_STUDIO", "Naka"))
            .unwrap();
        let kreavolta = store
            .add_entity(NewEntity::new("CREATOR_STUDIO", "KREAVOLTA"))
            .unwrap();
        let lea = store
            .add_entity(NewEntity::new("CREATOR_STUDIO", "Lea"))
            .unwrap();
        store
            .add_relation(NewRelation::new(naka.id, kreavolta.id, "maskot_dari"))
            .unwrap();
        store
            .add_relation(NewRelation::new(lea.id, kreavolta.id, "pemilik"))
            .unwrap();
        let memory_id = store
            .add_memory(NewMemory::new(
                "CREATOR_STUDIO",
                "Naka adalah maskot KREAVOLTA",
            ))
            .unwrap()
            .id;
        store.link_memory_entity(memory_id, naka.id).unwrap();
        store.link_memory_entity(memory_id, kreavolta.id).unwrap();

        // 1 hop from Naka: Naka + KREAVOLTA, not Lea.
        let one = store.graph_query(GraphQuery::from_entity(naka.id)).unwrap();
        assert_eq!(one.entities.len(), 2);
        assert_eq!(one.relations.len(), 1);
        assert_eq!(one.memories.len(), 1);

        // 2 hops reaches Lea through KREAVOLTA.
        let mut two_query = GraphQuery::from_name("naka");
        two_query.hops = 2;
        let two = store.graph_query(two_query).unwrap();
        assert_eq!(two.entities.len(), 3);
        assert_eq!(two.relations.len(), 2);

        // Relation filter blocks traversal over other types.
        let mut filtered = GraphQuery::from_entity(naka.id);
        filtered.hops = 2;
        filtered.relation_type = Some("pemilik".to_string());
        let filtered = store.graph_query(filtered).unwrap();
        assert_eq!(filtered.entities.len(), 1);
        assert!(filtered.relations.is_empty());
    }

    #[test]
    fn keyword_extraction_links_known_and_proper_nouns() {
        let mut store = test_store();
        store
            .add_entity(NewEntity::new("CREATOR_STUDIO", "KREAVOLTA"))
            .unwrap();
        let memory_id = store
            .add_memory(NewMemory::new(
                "CREATOR_STUDIO",
                "Video Naka untuk KREAVOLTA direkam di Pantai Watu Ulo",
            ))
            .unwrap()
            .id;
        let linked = store.extract_entities_keyword(memory_id).unwrap();
        let names: Vec<&str> = linked.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"KREAVOLTA"), "{names:?}");
        assert!(names.contains(&"Pantai Watu Ulo"), "{names:?}");
        // Sentence-initial "Video" must not become an entity.
        assert!(!names.contains(&"Video"), "{names:?}");
    }

    #[test]
    fn hybrid_graph_component_rewards_shared_entities() {
        let mut store = test_store();
        let kreavolta = store
            .add_entity(NewEntity::new("CREATOR_STUDIO", "KREAVOLTA"))
            .unwrap();
        let linked_id = store
            .add_memory(NewMemory::new(
                "CREATOR_STUDIO",
                "akun bisnis yang menghasilkan",
            ))
            .unwrap()
            .id;
        store.link_memory_entity(linked_id, kreavolta.id).unwrap();
        let unlinked_id = store
            .add_memory(NewMemory::new(
                "CREATOR_STUDIO",
                "akun bisnis yang berkembang",
            ))
            .unwrap()
            .id;

        // Query names the entity; both match keyword "bisnis", only one
        // shares the entity.
        let results = store
            .search_hybrid(SearchQuery::new("KREAVOLTA bisnis"))
            .unwrap();
        assert_eq!(results[0].memory.id, linked_id);
        assert!(results[0].score.graph.unwrap() > 0.0);
        let unlinked = results.iter().find(|r| r.memory.id == unlinked_id).unwrap();
        assert_eq!(unlinked.score.graph, Some(0.0));
    }

    #[test]
    fn resume_uses_hybrid_ranking() {
        let mut store = test_store();
        let now = now_epoch();
        let relevant_id = store
            .add_memory(NewMemory::new(
                "CREATOR_STUDIO",
                "Kartu ucapan Hari 11 menunggu verdict suara tulus",
            ))
            .unwrap()
            .id;
        backdate(&store, relevant_id, now - 60 * DAY, 0);
        // Newer but unrelated memory must not outrank the relevant one.
        store
            .add_memory(NewMemory::new(
                "CREATOR_STUDIO",
                "Catatan belanja kertas dan spidol warna",
            ))
            .unwrap();
        let mut cp = NewCheckpoint::new(
            "Kartu ucapan Hari 11",
            "Menunggu verdict suara untuk kartu ucapan",
        );
        cp.namespace = "CREATOR_STUDIO".to_string();
        store.save_checkpoint(cp).unwrap();

        let resume = store.resume_context(None, None, 5).unwrap();
        assert_eq!(
            resume.relevant.first().map(|m| m.id),
            Some(relevant_id),
            "hybrid relevance beats recency"
        );
    }

    #[test]
    fn entity_update_and_delete_keep_memories() {
        let mut store = test_store();
        let commander = store
            .add_entity(NewEntity::new("SYSTEM", "Hermes-Commander"))
            .unwrap();
        let mut dapodik = NewEntity::new("SEKOLAH", "Dapodik");
        dapodik.entity_type = "system".to_string();
        let dapodik = store.add_entity(dapodik).unwrap();
        let memory_id = store
            .add_memory(NewMemory::new("SEKOLAH", "Validasi Dapodik belum selesai"))
            .unwrap()
            .id;
        store.link_memory_entity(memory_id, dapodik.id).unwrap();
        store
            .add_relation(NewRelation::new(
                commander.id,
                dapodik.id,
                "mengoordinasikan",
            ))
            .unwrap();

        let updated = store
            .update_entity(
                dapodik.id,
                EntityUpdate {
                    namespace: Some("SEKOLAH".into()),
                    name: Some("Dapodik Nasional".into()),
                    entity_type: Some("system".into()),
                    description: Some(Some("Data pokok pendidikan".into())),
                },
            )
            .unwrap();
        assert_eq!(updated.name, "Dapodik Nasional");
        assert_eq!(
            updated.description.as_deref(),
            Some("Data pokok pendidikan")
        );

        // Renaming onto an existing unique key is a clean Invalid.
        let conflict = store.update_entity(
            commander.id,
            EntityUpdate {
                namespace: Some("SEKOLAH".into()),
                name: Some("Dapodik Nasional".into()),
                entity_type: Some("system".into()),
                description: None,
            },
        );
        assert!(matches!(conflict, Err(Error::Invalid(_))));

        store.delete_entity(dapodik.id).unwrap();
        assert!(matches!(
            store.get_entity(dapodik.id),
            Err(Error::NotFound(_))
        ));
        assert_eq!(store.get_memory(memory_id).unwrap().id, memory_id);
        assert!(store.memory_entities(memory_id).unwrap().is_empty());
        let snapshot = store.graph_snapshot(None, None, None).unwrap();
        assert_eq!(snapshot.relations.len(), 0);
        // The memory itself survives (asserted above); it simply no
        // longer rides along in the graph snapshot without a link.
        assert_eq!(snapshot.memories.len(), 0);
    }

    #[test]
    fn cooccurrence_relations_link_entities_sharing_a_memory() {
        // Audit 14 Des 2026: entities without explicit relations
        // produced a graph with zero edges.
        let mut store = test_store();
        let memory = store
            .add_memory(NewMemory::new(
                "CREATOR_STUDIO",
                "Lea mengelola KREAVOLTA bersama Naka.",
            ))
            .unwrap();
        let lea = store
            .add_entity(NewEntity::new("CREATOR_STUDIO", "Lea"))
            .unwrap();
        let kreavolta = store
            .add_entity(NewEntity::new("CREATOR_STUDIO", "KREAVOLTA"))
            .unwrap();
        let naka = store
            .add_entity(NewEntity::new("CREATOR_STUDIO", "Naka"))
            .unwrap();
        for entity in [&lea, &kreavolta, &naka] {
            store.link_memory_entity(memory.id, entity.id).unwrap();
        }
        let touched = store
            .link_cooccurrence_relations(memory.id, &[lea.id, kreavolta.id, naka.id])
            .unwrap();
        assert_eq!(touched, 3);
        assert_eq!(store.stats().unwrap().relations, 3);

        // Repeat co-occurrence strengthens, never duplicates.
        let memory2 = store
            .add_memory(NewMemory::new("CREATOR_STUDIO", "Naka tampil untuk KREAVOLTA."))
            .unwrap();
        store.link_memory_entity(memory2.id, naka.id).unwrap();
        store.link_memory_entity(memory2.id, kreavolta.id).unwrap();
        store
            .link_cooccurrence_relations(memory2.id, &[naka.id, kreavolta.id])
            .unwrap();
        assert_eq!(store.stats().unwrap().relations, 3);
        let hood = store
            .graph_query(GraphQuery {
                entity_id: None,
                entity_name: Some("Lea".into()),
                user_id: None,
                namespace: None,
                relation_type: None,
                hops: 1,
                memory_limit: 20,
            })
            .unwrap();
        assert_eq!(hood.entities.len(), 3);
        // Traversed edges from Lea; the third edge joins her two
        // neighbours and appears at hops=2.
        assert_eq!(hood.relations.len(), 2);
    }

    #[test]
    fn backfill_migration_derives_relations_for_existing_db() {
        // Simulate a pre-v0.4.0 database: entities linked to a
        // memory, zero relations, user_version still 0.
        let dir = std::env::temp_dir().join(format!(
            "hms-backfill-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("old.db");
        let _ = std::fs::remove_file(&path);
        let config = StoreConfig {
            default_user_id: "lea".to_string(),
            embedding_dim: 4,
            ..Default::default()
        };
        {
            let mut store = Store::open(&path, config.clone()).unwrap();
            let memory = store
                .add_memory(NewMemory::new("PERSONAL", "Lea dan Naka di Bagorejo."))
                .unwrap();
            for name in ["Lea", "Naka", "Bagorejo"] {
                let entity = store.add_entity(NewEntity::new("PERSONAL", name)).unwrap();
                store.link_memory_entity(memory.id, entity.id).unwrap();
            }
            // Rewind the migration marker like an old binary left it.
            store.conn.pragma_update(None, "user_version", 0).unwrap();
            assert_eq!(store.stats().unwrap().relations, 0);
        }
        let store = Store::open(&path, config).unwrap();
        assert_eq!(store.stats().unwrap().relations, 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reopening_with_wrong_embedding_dim_fails_loudly() {
        let dir = std::env::temp_dir().join(format!(
            "hms-dim-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("dim.db");
        let _ = std::fs::remove_file(&path);
        let config = |dim| StoreConfig {
            default_user_id: "lea".to_string(),
            embedding_dim: dim,
            ..Default::default()
        };
        drop(Store::open(&path, config(2048)).unwrap());
        // Same dimension reopens fine (Lea's 2048d store).
        drop(Store::open(&path, config(2048)).unwrap());
        let err = Store::open(&path, config(1536)).err().unwrap();
        assert!(err.to_string().contains("float[2048]"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hybrid_search_filters_by_tags() {
        let mut store = test_store();
        let mut tagged = NewMemory::new("CREATOR_STUDIO", "Konten KREAVOLTA tentang Naka.");
        tagged.tags = vec!["kreavolta".to_string()];
        store.add_memory(tagged).unwrap();
        store
            .add_memory(NewMemory::new("CREATOR_STUDIO", "Konten lain tentang Naka."))
            .unwrap();
        let mut query = SearchQuery::new("Naka");
        query.tags = vec!["kreavolta".to_string()];
        let results = store.search_hybrid(query).unwrap();
        assert_eq!(results.len(), 1);
        assert!(results[0].memory.tags.contains(&"kreavolta".to_string()));
    }
}
