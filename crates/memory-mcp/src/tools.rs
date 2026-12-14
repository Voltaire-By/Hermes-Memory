//! The nine MCP tools Hermes Agent calls, implemented with the
//! official rmcp SDK macros. Every tool returns JSON content;
//! provenance (`channel`, `session_id`, `model`, `source`) may be
//! sent per call by the client or fall back to server defaults, and
//! identity stays unified through `user_id` (default from config).

use crate::events::ActivityOrigin;
use crate::service::{EntityInput, MemoryService, RelationInput, ServiceError};
use memory_core::{GraphQuery, MemoryUpdate, NewCheckpoint, NewMemory, SearchQuery};
use rmcp::{
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, ContentBlock, ServerCapabilities, ServerConfig},
    schemars, tool, tool_handler, tool_router, ErrorData as McpError, ServerHandler,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Provenance defaults applied when a tool call omits them (from
/// config/env: e.g. a Telegram connector process sets channel once).
#[derive(Debug, Clone, Default)]
pub struct SessionDefaults {
    pub user_id: Option<String>,
    pub channel: Option<String>,
    pub session_id: Option<String>,
    pub model: Option<String>,
    pub source: Option<String>,
}

impl SessionDefaults {
    fn pick(&self, value: Option<String>, default: &Option<String>) -> Option<String> {
        value.or_else(|| default.clone())
    }

    /// Live-pulse origin: per-call provenance, else server defaults,
    /// else "mcp" — a tool call always has a recorded channel, so
    /// provenance never silently degrades to telemetry "unknown"
    /// (audit 14 Des 2026). Send `channel` per call (telegram/cli/
    /// web) or set identity.channel / HERMES_MEMORY_CHANNEL.
    fn origin(
        &self,
        channel: Option<String>,
        session_id: Option<String>,
        model: Option<String>,
    ) -> ActivityOrigin {
        ActivityOrigin::new(
            Some(
                self.pick(channel, &self.channel)
                    .unwrap_or_else(|| "mcp".to_string()),
            ),
            self.pick(session_id, &self.session_id),
            self.pick(model, &self.model),
        )
    }

    /// Channel stored on writes: per-call, else server default,
    /// else "mcp".
    fn channel_or_mcp(&self, channel: Option<String>) -> Option<String> {
        Some(self.pick(channel, &self.channel).unwrap_or_else(|| "mcp".to_string()))
    }
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct EntityParam {
    /// Entity name, e.g. "Lea" or "KREAVOLTA".
    pub name: String,
    /// Entity type: person, project, place, concept, ... (default concept).
    #[serde(default, rename = "type")]
    pub entity_type: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RelationParam {
    /// Source entity name.
    pub source: String,
    /// Target entity name.
    pub target: String,
    /// Relation type, e.g. "works_on", "lives_in", "uses".
    #[serde(rename = "type")]
    pub relation_type: String,
    #[serde(default)]
    pub weight: Option<f64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MemoryAddParams {
    /// The fact or note to remember.
    pub content: String,
    /// Workspace namespace, e.g. PERSONAL, SEKOLAH, CREATOR_STUDIO.
    #[serde(default)]
    pub namespace: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    /// 0.0..=1.0, default 0.5.
    #[serde(default)]
    pub importance: Option<f64>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    /// Free-form JSON metadata.
    #[serde(default)]
    pub metadata: Option<Value>,
    /// Entities the agent extracted; linked to this memory.
    #[serde(default)]
    pub entities: Option<Vec<EntityParam>>,
    /// Relations between entities (by name), grounded in this memory.
    #[serde(default)]
    pub relations: Option<Vec<RelationParam>>,
    /// Id of a memory this fact explicitly replaces (contradiction):
    /// the old memory is marked superseded and leaves default search.
    #[serde(default)]
    pub supersedes_id: Option<i64>,
    #[serde(default)]
    pub user_id: Option<String>,
    /// Origin connector: telegram, cli, dashboard, api.
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    /// LLM model that produced this memory.
    #[serde(default)]
    pub model: Option<String>,
    /// Hermes agent profile that stored it.
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MemorySearchParams {
    /// Natural-language query; hybrid vector+keyword+graph ranking.
    pub query: String,
    #[serde(default)]
    pub namespace: Option<String>,
    /// Optional channel filter; default searches across all channels.
    #[serde(default)]
    pub channel: Option<String>,
    /// All listed tags must be present.
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub include_superseded: Option<bool>,
    #[serde(default)]
    pub user_id: Option<String>,
    /// Connector asking (telegram/cli/...), for live dashboard pulse.
    #[serde(default)]
    pub origin_channel: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MemoryGraphQueryParams {
    /// Start entity by name (or use entity_id).
    #[serde(default)]
    pub entity_name: Option<String>,
    #[serde(default)]
    pub entity_id: Option<i64>,
    #[serde(default)]
    pub namespace: Option<String>,
    #[serde(default)]
    pub relation_type: Option<String>,
    /// Neighbourhood depth, 1..=2 (default 1).
    #[serde(default)]
    pub hops: Option<usize>,
    #[serde(default)]
    pub memory_limit: Option<usize>,
    #[serde(default)]
    pub user_id: Option<String>,
    #[serde(default)]
    pub origin_channel: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MemoryUpdateParams {
    pub id: i64,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub importance: Option<f64>,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MemoryDeleteParams {
    pub id: i64,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MemoryConsolidateParams {
    /// Restrict consolidation to one namespace; default all.
    #[serde(default)]
    pub namespace: Option<String>,
    #[serde(default)]
    pub user_id: Option<String>,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaveCheckpointParams {
    /// What is currently being worked on.
    pub topic: String,
    /// Compact summary of the active context.
    pub summary: String,
    #[serde(default)]
    pub progress: Option<String>,
    /// Related variables/files as free-form JSON.
    #[serde(default)]
    pub context: Option<Value>,
    /// The immediate next step for whoever resumes.
    #[serde(default)]
    pub next_action: Option<String>,
    #[serde(default)]
    pub namespace: Option<String>,
    #[serde(default)]
    pub user_id: Option<String>,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ResumeContextParams {
    #[serde(default)]
    pub namespace: Option<String>,
    /// Max relevant + recent memories each (default 5).
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub user_id: Option<String>,
    /// Channel asking to resume (recorded in the response echo).
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    /// Model that will continue the conversation.
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct MemoryStatsParams {}

fn json_result<T: Serialize>(value: T) -> Result<CallToolResult, McpError> {
    Ok(CallToolResult::success(vec![ContentBlock::json(value)?]))
}

fn map_err(err: ServiceError) -> McpError {
    match err {
        ServiceError::Core(memory_core::Error::NotFound(id)) => {
            McpError::invalid_params(format!("memory {id} not found"), None)
        }
        ServiceError::Core(memory_core::Error::Invalid(msg)) => McpError::invalid_params(msg, None),
        other => McpError::internal_error(other.to_string(), None),
    }
}

#[derive(Clone)]
pub struct MemoryMcpServer {
    service: MemoryService,
    defaults: SessionDefaults,
    #[expect(dead_code, reason = "tool_handler macro accesses this router field")]
    tool_router: ToolRouter<Self>,
}

impl MemoryMcpServer {
    pub fn new(service: MemoryService, defaults: SessionDefaults) -> Self {
        Self {
            service,
            defaults,
            tool_router: Self::tool_router(),
        }
    }

    pub fn service(&self) -> &MemoryService {
        &self.service
    }
}

#[tool_router]
impl MemoryMcpServer {
    #[tool(
        description = "Store a memory (fact/note) with optional agent-extracted entities and relations. Entities sharing a memory also gain automatic related_to co-occurrence edges. Near-duplicates merge automatically; pass supersedes_id when this fact explicitly replaces an older memory. Always send channel (telegram/cli/web) so provenance is recorded; omitted channel defaults to mcp."
    )]
    pub async fn memory_add(
        &self,
        Parameters(params): Parameters<MemoryAddParams>,
    ) -> Result<CallToolResult, McpError> {
        if params.content.trim().is_empty() {
            return Err(McpError::invalid_params("content must not be empty", None));
        }
        let defaults = &self.defaults;
        let mut new = NewMemory::new(
            params.namespace.clone().unwrap_or_else(|| "default".into()),
            params.content,
        );
        new.user_id = defaults.pick(params.user_id, &defaults.user_id);
        new.summary = params.summary;
        if let Some(importance) = params.importance {
            new.importance = importance.clamp(0.0, 1.0);
        }
        new.tags = params.tags.unwrap_or_default();
        if let Some(metadata) = params.metadata {
            new.metadata = metadata;
        }
        new.channel = defaults.channel_or_mcp(params.channel);
        new.session_id = defaults.pick(params.session_id, &defaults.session_id);
        new.model = defaults.pick(params.model, &defaults.model);
        new.source = defaults.pick(params.source, &defaults.source);
        new.supersedes = params.supersedes_id;

        let entities: Vec<EntityInput> = params
            .entities
            .unwrap_or_default()
            .into_iter()
            .map(|e| EntityInput {
                name: e.name,
                entity_type: e.entity_type,
                description: e.description,
            })
            .collect();
        let relations: Vec<RelationInput> = params
            .relations
            .unwrap_or_default()
            .into_iter()
            .map(|r| RelationInput {
                source: r.source,
                target: r.target,
                relation_type: r.relation_type,
                weight: r.weight,
            })
            .collect();
        let extract_keyword = entities.is_empty() && relations.is_empty();
        let result = self
            .service
            .add_memory(new, entities, relations, extract_keyword)
            .await
            .map_err(map_err)?;
        json_result(json!({
            "id": result.outcome.id,
            "deduplicated": result.outcome.deduplicated,
            "merged": result.outcome.merged,
            "embedded": result.embedded,
            "warning": result.warning,
            "entities": result.entities.iter().map(|e| json!({
                "id": e.id, "name": e.name, "type": e.entity_type,
            })).collect::<Vec<_>>(),
            "relations_created": result.relations_created,
            "cooccurrence_relations": result.cooccurrence_relations,
        }))
    }

    #[tool(
        description = "Hybrid search over memories (vector + keyword + graph + temporal decay + importance), across all channels by default. Each result carries its per-component score breakdown."
    )]
    pub async fn memory_search(
        &self,
        Parameters(params): Parameters<MemorySearchParams>,
    ) -> Result<CallToolResult, McpError> {
        let mut query = SearchQuery::new(params.query);
        query.user_id = self.defaults.pick(params.user_id, &self.defaults.user_id);
        query.namespace = params.namespace;
        query.channel = params.channel;
        query.tags = params.tags.unwrap_or_default();
        query.limit = params.limit.unwrap_or(10).clamp(1, 100);
        query.include_superseded = params.include_superseded.unwrap_or(false);
        let origin = self
            .defaults
            .origin(params.origin_channel, params.session_id, params.model);
        let results = self.service.search(query, origin).await.map_err(map_err)?;
        json_result(json!({ "results": results }))
    }

    #[tool(
        description = "Knowledge-graph neighbourhood around an entity (by name or id), 1-2 hops, with relations and linked memories."
    )]
    pub async fn memory_graph_query(
        &self,
        Parameters(params): Parameters<MemoryGraphQueryParams>,
    ) -> Result<CallToolResult, McpError> {
        if params.entity_id.is_none() && params.entity_name.is_none() {
            return Err(McpError::invalid_params(
                "entity_name or entity_id is required",
                None,
            ));
        }
        let query = GraphQuery {
            entity_id: params.entity_id,
            entity_name: params.entity_name,
            user_id: self.defaults.pick(params.user_id, &self.defaults.user_id),
            namespace: params.namespace,
            relation_type: params.relation_type,
            hops: params.hops.unwrap_or(1).clamp(1, 2),
            memory_limit: params.memory_limit.unwrap_or(20).clamp(1, 100),
        };
        let origin = self
            .defaults
            .origin(params.origin_channel, params.session_id, params.model);
        let neighbourhood = self
            .service
            .graph_query(query, origin)
            .await
            .map_err(map_err)?;
        json_result(neighbourhood)
    }

    #[tool(description = "Update a memory's content, summary, or importance by id.")]
    pub async fn memory_update(
        &self,
        Parameters(params): Parameters<MemoryUpdateParams>,
    ) -> Result<CallToolResult, McpError> {
        let update = MemoryUpdate {
            content: params.content,
            summary: params.summary,
            importance: params.importance.map(|v| v.clamp(0.0, 1.0)),
            embedding: None,
            tags: None,
        };
        let origin = self
            .defaults
            .origin(params.channel, params.session_id, params.model);
        let memory = self
            .service
            .update_memory(params.id, update, origin)
            .await
            .map_err(map_err)?;
        json_result(memory)
    }

    #[tool(description = "Delete a memory by id (row, keyword index, and vector).")]
    pub async fn memory_delete(
        &self,
        Parameters(params): Parameters<MemoryDeleteParams>,
    ) -> Result<CallToolResult, McpError> {
        let origin = self
            .defaults
            .origin(params.channel, params.session_id, params.model);
        self.service
            .delete_memory(params.id, origin)
            .await
            .map_err(map_err)?;
        json_result(json!({ "deleted": true, "id": params.id }))
    }

    #[tool(
        description = "Batch consolidation: merge near-duplicate memories per namespace (vector similarity, or token similarity without embeddings)."
    )]
    pub async fn memory_consolidate(
        &self,
        Parameters(params): Parameters<MemoryConsolidateParams>,
    ) -> Result<CallToolResult, McpError> {
        let report = self
            .service
            .consolidate(
                self.defaults.pick(params.user_id, &self.defaults.user_id),
                params.namespace,
                self.defaults
                    .origin(params.channel, params.session_id, params.model),
            )
            .await
            .map_err(map_err)?;
        json_result(report)
    }

    #[tool(
        description = "Save a working-context checkpoint (topic, summary, progress, related files/variables, next action) so another connector or model can resume without repeating the conversation."
    )]
    pub async fn memory_save_checkpoint(
        &self,
        Parameters(params): Parameters<SaveCheckpointParams>,
    ) -> Result<CallToolResult, McpError> {
        let defaults = &self.defaults;
        let mut new = NewCheckpoint::new(params.topic, params.summary);
        new.namespace = params.namespace.unwrap_or_else(|| "default".into());
        new.progress = params.progress;
        if let Some(context) = params.context {
            new.context = context;
        }
        new.next_action = params.next_action;
        new.user_id = defaults.pick(params.user_id, &defaults.user_id);
        new.channel = defaults.channel_or_mcp(params.channel);
        new.session_id = defaults.pick(params.session_id, &defaults.session_id);
        new.model = defaults.pick(params.model, &defaults.model);
        let checkpoint = self.service.save_checkpoint(new).await.map_err(map_err)?;
        json_result(checkpoint)
    }

    #[tool(
        description = "Resume context in one call: latest checkpoint + most relevant memories + recent memories. Call at session start, after switching connector (Telegram/CLI), or after changing LLM model."
    )]
    pub async fn memory_resume_context(
        &self,
        Parameters(params): Parameters<ResumeContextParams>,
    ) -> Result<CallToolResult, McpError> {
        let defaults = &self.defaults;
        let resumed_via = json!({
            "channel": defaults.pick(params.channel, &defaults.channel),
            "session_id": defaults.pick(params.session_id, &defaults.session_id),
            "model": defaults.pick(params.model, &defaults.model),
        });
        let origin = defaults.origin(
            resumed_via["channel"].as_str().map(str::to_string),
            resumed_via["session_id"].as_str().map(str::to_string),
            resumed_via["model"].as_str().map(str::to_string),
        );
        let context = self
            .service
            .resume_context(
                defaults.pick(params.user_id, &defaults.user_id),
                params.namespace,
                params.limit.unwrap_or(5).clamp(1, 50),
                origin,
            )
            .await
            .map_err(map_err)?;
        json_result(json!({
            "checkpoint": context.checkpoint,
            "relevant": context.relevant,
            "recent": context.recent,
            "resumed_via": resumed_via,
        }))
    }

    #[tool(
        description = "Store statistics: memory/entity/relation/checkpoint counts and namespaces."
    )]
    pub async fn memory_stats(
        &self,
        Parameters(_params): Parameters<MemoryStatsParams>,
    ) -> Result<CallToolResult, McpError> {
        let stats = self.service.stats().await.map_err(map_err)?;
        json_result(stats)
    }
}

#[tool_handler]
impl ServerHandler for MemoryMcpServer {
    fn get_info(&self) -> ServerConfig {
        let mut info = ServerConfig::new(ServerCapabilities::builder().enable_tools().build());
        info.server_info.name = "hermes-memory-server".to_string();
        info.server_info.version = env!("CARGO_PKG_VERSION").to_string();
        info.instructions = Some(
            "Long-term memory for Hermes Agent. Call memory_resume_context at session \
             start (and after switching connector or model), memory_add for durable \
             facts (supply entities/relations you extracted; supersedes_id for facts \
             that replace older ones), memory_search before answering from memory, \
             and memory_save_checkpoint when context shifts."
                .to_string(),
        );
        info
    }
}
