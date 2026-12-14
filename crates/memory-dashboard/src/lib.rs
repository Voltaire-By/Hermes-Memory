//! memory-dashboard: REST API + embedded Svelte frontend (Fase 4).
//!
//! "Neural Telemetry & Precision Lab" (docs/DESIGN.md §8): the
//! Svelte bundle in `frontend/dist` is embedded into the binary via
//! rust-embed and served from `/`; the JSON API under `/api` talks
//! to the same async [`MemoryService`] as the MCP tools, so every
//! dashboard action lands in the same SQLite store connectors use.
//!
//! Auth split: static assets are public (the shell must load so the
//! UI can ask for a token), while `/api/*` and `/health` sit behind
//! the optional Bearer middleware — a 401 there is what triggers
//! the dashboard's token prompt.

use axum::{
    extract::{Path, Query, State},
    http::{header, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use memory_core::{EntityUpdate, MemoryUpdate, NewCheckpoint, NewMemory, SearchQuery};
use memory_mcp::auth::AuthToken;
use memory_mcp::{ActivityOrigin, EntityInput, MemoryService, RelationInput, ServiceError};
use rust_embed::RustEmbed;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Instant;

#[derive(RustEmbed)]
#[folder = "../../frontend/dist"]
struct Assets;

#[derive(Clone)]
pub struct DashboardState {
    pub service: MemoryService,
    pub version: &'static str,
    pub started_at: Instant,
}

impl DashboardState {
    pub fn new(service: MemoryService, version: &'static str) -> Self {
        Self {
            service,
            version,
            started_at: Instant::now(),
        }
    }
}

/// Dashboard router: public static shell + Bearer-protected API.
/// The caller applies the same auth layer to the MCP router.
pub fn router(state: DashboardState, auth: AuthToken) -> Router {
    // Live Neural Pulse stream. Separate from the Bearer layer:
    // EventSource cannot set headers, so this endpoint also accepts
    // the token as `?token=` (checked constant-time, never logged).
    let events = Router::new()
        .route("/api/events", get(events_sse))
        .with_state((state.clone(), auth.clone()));
    let api = Router::new()
        .route("/health", get(health))
        .route("/api/telemetry", get(telemetry))
        .route("/api/graph", get(graph))
        .route("/api/memories", get(list_memories).post(add_memory))
        .route(
            "/api/memories/{id}",
            get(get_memory).put(update_memory).delete(delete_memory),
        )
        .route("/api/search", post(search))
        .route(
            "/api/checkpoints",
            get(list_checkpoints).post(add_checkpoint),
        )
        .route(
            "/api/entities/{id}",
            axum::routing::put(update_entity).delete(delete_entity),
        )
        .route("/api/entities/{id}/memories", get(entity_memories))
        .route("/api/consolidate", post(consolidate))
        .layer(axum::middleware::from_fn_with_state(
            auth,
            memory_mcp::auth::require_bearer,
        ))
        .with_state(state);

    Router::new()
        .route("/", get(index))
        .route("/assets/{*path}", get(asset))
        .merge(events)
        .merge(api)
        .fallback(spa_fallback)
}

// ---- static assets -------------------------------------------------

fn serve_embedded(path: &str) -> Option<Response> {
    let file = Assets::get(path)?;
    let mime = match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "json" => "application/json",
        "map" => "application/json",
        _ => "application/octet-stream",
    };
    // Hashed asset names are immutable; the shell must revalidate so
    // a rebuilt dashboard is picked up immediately.
    let cache = if path == "index.html" {
        "no-cache"
    } else {
        "public, max-age=31536000, immutable"
    };
    Some(
        (
            [(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, cache)],
            file.data.into_owned(),
        )
            .into_response(),
    )
}

async fn index() -> Response {
    serve_embedded("index.html").unwrap_or_else(|| {
        (StatusCode::INTERNAL_SERVER_ERROR, "frontend assets missing").into_response()
    })
}

async fn asset(Path(path): Path<String>) -> Response {
    serve_embedded(&format!("assets/{path}"))
        .unwrap_or_else(|| (StatusCode::NOT_FOUND, "not found").into_response())
}

/// Unknown non-API paths get the SPA shell; unknown API paths get a
/// JSON 404 (never HTML, so fetch error handling stays honest).
async fn spa_fallback(uri: Uri) -> Response {
    if uri.path().starts_with("/api/") || uri.path() == "/mcp" {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response();
    }
    index().await
}

// ---- error mapping --------------------------------------------------

fn api_error(err: ServiceError) -> Response {
    let (status, message) = match &err {
        ServiceError::Core(memory_core::Error::NotFound(id)) => {
            (StatusCode::NOT_FOUND, format!("not found: {id}"))
        }
        ServiceError::Core(memory_core::Error::Invalid(msg)) => {
            (StatusCode::BAD_REQUEST, msg.clone())
        }
        other => {
            tracing::error!(error = %other, "dashboard api error");
            (StatusCode::INTERNAL_SERVER_ERROR, other.to_string())
        }
    };
    (status, Json(json!({ "error": message }))).into_response()
}

type ApiResult = Result<Json<Value>, Response>;

fn ok(value: Value) -> ApiResult {
    Ok(Json(value))
}

fn bad_request(message: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({ "error": message }))).into_response()
}

// ---- telemetry / health ---------------------------------------------

async fn health(State(state): State<DashboardState>) -> Json<Value> {
    match state.service.stats().await {
        Ok(stats) => Json(json!({
            "status": "ok",
            "version": state.version,
            "memories": stats.memories,
            "entities": stats.entities,
            "relations": stats.relations,
            "checkpoints": stats.checkpoints,
            "namespaces": stats.namespaces,
        })),
        Err(err) => Json(json!({
            "status": "degraded",
            "version": state.version,
            "error": err.to_string(),
        })),
    }
}

async fn telemetry(State(state): State<DashboardState>) -> ApiResult {
    let telemetry = state.service.telemetry(None).await.map_err(api_error)?;
    let (mode, dimension) = state.service.embedding_mode();
    let mut value = serde_json::to_value(&telemetry).unwrap_or(Value::Null);
    if let Value::Object(map) = &mut value {
        map.insert("version".into(), json!(state.version));
        map.insert(
            "uptime_secs".into(),
            json!(state.started_at.elapsed().as_secs()),
        );
        map.insert(
            "embedding".into(),
            json!({
                "mode": if mode == "none" { "fts5-graph" } else { "api" },
                "provider": mode,
                "dimension": dimension,
            }),
        );
    }
    ok(value)
}

// ---- graph -----------------------------------------------------------

#[derive(Debug, Deserialize)]
struct GraphParams {
    namespace: Option<String>,
    channel: Option<String>,
}

async fn graph(
    State(state): State<DashboardState>,
    Query(params): Query<GraphParams>,
) -> ApiResult {
    let snapshot = state
        .service
        .graph_snapshot(None, params.namespace, params.channel)
        .await
        .map_err(api_error)?;
    ok(serde_json::to_value(snapshot).unwrap_or(Value::Null))
}

async fn entity_memories(State(state): State<DashboardState>, Path(id): Path<i64>) -> ApiResult {
    let memories = state
        .service
        .entity_memories(id, 50)
        .await
        .map_err(api_error)?;
    ok(json!({ "memories": memories }))
}

#[derive(Debug, Deserialize)]
struct UpdateEntityDto {
    #[serde(default)]
    namespace: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default, rename = "type")]
    entity_type: Option<String>,
    /// Present-but-empty clears the description; absent leaves it.
    #[serde(default)]
    description: Option<String>,
}

async fn update_entity(
    State(state): State<DashboardState>,
    Path(id): Path<i64>,
    Json(dto): Json<UpdateEntityDto>,
) -> ApiResult {
    let update = EntityUpdate {
        namespace: dto.namespace,
        name: dto.name,
        entity_type: dto.entity_type,
        description: dto.description.map(Some),
    };
    let entity = state
        .service
        .update_entity(id, update, ActivityOrigin::dashboard())
        .await
        .map_err(api_error)?;
    ok(json!({ "entity": entity }))
}

async fn delete_entity(State(state): State<DashboardState>, Path(id): Path<i64>) -> ApiResult {
    state
        .service
        .delete_entity(id, ActivityOrigin::dashboard())
        .await.map_err(api_error)?;
    ok(json!({ "deleted": id }))
}

// ---- memories CRUD ----------------------------------------------------

#[derive(Debug, Deserialize)]
struct ListParams {
    namespace: Option<String>,
    channel: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
}

async fn list_memories(
    State(state): State<DashboardState>,
    Query(params): Query<ListParams>,
) -> ApiResult {
    let memories = state
        .service
        .list_memories(
            None,
            params.namespace,
            params.channel,
            params.limit.unwrap_or(50).clamp(1, 200),
            params.offset.unwrap_or(0),
        )
        .await
        .map_err(api_error)?;
    ok(json!({ "memories": memories }))
}

#[derive(Debug, Deserialize)]
struct EntityDto {
    name: String,
    #[serde(default, rename = "type")]
    entity_type: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RelationDto {
    source: String,
    target: String,
    relation_type: String,
    #[serde(default)]
    weight: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct AddMemoryDto {
    content: String,
    #[serde(default)]
    namespace: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    importance: Option<f64>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    channel: Option<String>,
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    entities: Vec<EntityDto>,
    #[serde(default)]
    relations: Vec<RelationDto>,
    #[serde(default)]
    supersedes_id: Option<i64>,
}

async fn add_memory(
    State(state): State<DashboardState>,
    Json(dto): Json<AddMemoryDto>,
) -> ApiResult {
    if dto.content.trim().is_empty() {
        return Err(bad_request("content must not be empty"));
    }
    let mut new = NewMemory::new(
        dto.namespace.unwrap_or_else(|| "PERSONAL".to_string()),
        dto.content,
    );
    new.summary = dto.summary;
    if let Some(importance) = dto.importance {
        new.importance = importance.clamp(0.0, 1.0);
    }
    new.tags = dto.tags;
    // Dashboard writes are provenance-tagged like any connector.
    new.channel = Some(dto.channel.unwrap_or_else(|| "dashboard".to_string()));
    new.session_id = dto.session_id;
    new.model = dto.model;
    new.source = Some("dashboard-ui".to_string());
    new.supersedes = dto.supersedes_id;

    let entities: Vec<EntityInput> = dto
        .entities
        .into_iter()
        .map(|e| EntityInput {
            name: e.name,
            entity_type: e.entity_type,
            description: e.description,
        })
        .collect();
    let relations: Vec<RelationInput> = dto
        .relations
        .into_iter()
        .map(|r| RelationInput {
            source: r.source,
            target: r.target,
            relation_type: r.relation_type,
            weight: r.weight,
        })
        .collect();
    let extract = entities.is_empty() && relations.is_empty();
    let result = state
        .service
        .add_memory(new, entities, relations, extract)
        .await
        .map_err(api_error)?;
    let memory = state
        .service
        .get_memory(result.outcome.id)
        .await
        .map_err(api_error)?;
    ok(json!({
        "memory": memory,
        "deduplicated": result.outcome.deduplicated,
        "merged": result.outcome.merged,
        "embedded": result.embedded,
        "warning": result.warning,
        "entities": result.entities,
        "relations_created": result.relations_created,
        "cooccurrence_relations": result.cooccurrence_relations,
    }))
}

async fn get_memory(State(state): State<DashboardState>, Path(id): Path<i64>) -> ApiResult {
    let memory = state.service.get_memory(id).await.map_err(api_error)?;
    let entities = state.service.memory_entities(id).await.map_err(api_error)?;
    ok(json!({ "memory": memory, "entities": entities }))
}

#[derive(Debug, Deserialize)]
struct UpdateMemoryDto {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    importance: Option<f64>,
    #[serde(default)]
    tags: Option<Vec<String>>,
}

async fn update_memory(
    State(state): State<DashboardState>,
    Path(id): Path<i64>,
    Json(dto): Json<UpdateMemoryDto>,
) -> ApiResult {
    let update = MemoryUpdate {
        content: dto.content,
        summary: dto.summary,
        importance: dto.importance.map(|v| v.clamp(0.0, 1.0)),
        embedding: None,
        tags: dto.tags,
    };
    let memory = state
        .service
        .update_memory(id, update, ActivityOrigin::dashboard())
        .await
        .map_err(api_error)?;
    let entities = state.service.memory_entities(id).await.map_err(api_error)?;
    ok(json!({ "memory": memory, "entities": entities }))
}

async fn delete_memory(State(state): State<DashboardState>, Path(id): Path<i64>) -> ApiResult {
    state
        .service
        .delete_memory(id, ActivityOrigin::dashboard())
        .await.map_err(api_error)?;
    ok(json!({ "deleted": id }))
}

// ---- hybrid search ------------------------------------------------------

#[derive(Debug, Deserialize)]
struct SearchDto {
    query: String,
    #[serde(default)]
    namespace: Option<String>,
    #[serde(default)]
    channel: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

async fn search(State(state): State<DashboardState>, Json(dto): Json<SearchDto>) -> ApiResult {
    let mut query = SearchQuery::new(dto.query);
    query.namespace = dto.namespace.filter(|s| !s.is_empty());
    query.channel = dto.channel.filter(|s| !s.is_empty());
    query.limit = dto.limit.unwrap_or(20).clamp(1, 100);
    let results = state
        .service
        .search(query, ActivityOrigin::dashboard())
        .await
        .map_err(api_error)?;
    ok(json!({ "results": results }))
}

// ---- checkpoints ---------------------------------------------------------

#[derive(Debug, Deserialize)]
struct CheckpointParams {
    namespace: Option<String>,
    limit: Option<usize>,
}

async fn list_checkpoints(
    State(state): State<DashboardState>,
    Query(params): Query<CheckpointParams>,
) -> ApiResult {
    let checkpoints = state
        .service
        .list_checkpoints(
            None,
            params.namespace,
            params.limit.unwrap_or(10).clamp(1, 50),
        )
        .await
        .map_err(api_error)?;
    ok(json!({ "checkpoints": checkpoints }))
}

#[derive(Debug, Deserialize)]
struct AddCheckpointDto {
    topic: String,
    summary: String,
    #[serde(default)]
    namespace: Option<String>,
    #[serde(default)]
    progress: Option<String>,
    #[serde(default)]
    context: Option<Value>,
    #[serde(default)]
    next_action: Option<String>,
    #[serde(default)]
    channel: Option<String>,
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default)]
    model: Option<String>,
}

/// Checkpoints are append-only versions: "editing" from the
/// dashboard saves a new checkpoint that becomes the active one,
/// keeping the handoff audit trail intact.
async fn add_checkpoint(
    State(state): State<DashboardState>,
    Json(dto): Json<AddCheckpointDto>,
) -> ApiResult {
    if dto.topic.trim().is_empty() || dto.summary.trim().is_empty() {
        return Err(bad_request("topic and summary must not be empty"));
    }
    let mut new = NewCheckpoint::new(dto.topic, dto.summary);
    if let Some(namespace) = dto.namespace.filter(|s| !s.is_empty()) {
        new.namespace = namespace;
    }
    new.progress = dto.progress;
    if let Some(context) = dto.context {
        new.context = context;
    }
    new.next_action = dto.next_action;
    new.channel = Some(dto.channel.unwrap_or_else(|| "dashboard".to_string()));
    new.session_id = dto.session_id;
    new.model = dto.model;
    let checkpoint = state
        .service
        .save_checkpoint(new)
        .await
        .map_err(api_error)?;
    ok(json!({ "checkpoint": checkpoint }))
}

// ---- consolidation --------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
struct ConsolidateDto {
    #[serde(default)]
    namespace: Option<String>,
}

async fn consolidate(
    State(state): State<DashboardState>,
    body: Option<Json<ConsolidateDto>>,
) -> ApiResult {
    let namespace = body.and_then(|Json(dto)| dto.namespace);
    let report = state
        .service
        .consolidate(None, namespace, ActivityOrigin::dashboard())
        .await
        .map_err(api_error)?;
    ok(json!({ "report": report }))
}

// ---- live neural pulse event stream --------------------------------

#[derive(Debug, Deserialize)]
struct EventsParams {
    /// Bearer token fallback for EventSource (no header support).
    token: Option<String>,
}

/// `GET /api/events` — Server-Sent Events stream of memory activity
/// (recall/write/checkpoint) for the dashboard's electric pulse
/// animation. Auth: `Authorization: Bearer` header OR `?token=`
/// query parameter (EventSource cannot set headers); the token is
/// compared constant-time and never logged. Without a configured
/// token the stream is open, like the rest of the local API.
async fn events_sse(
    State((state, auth)): State<(DashboardState, AuthToken)>,
    Query(params): Query<EventsParams>,
    headers: axum::http::HeaderMap,
) -> Response {
    let header_token = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let presented = header_token.or(params.token.as_deref());
    if !memory_mcp::auth::token_matches(&auth, presented) {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
            Json(json!({ "error": "unauthorized" })),
        )
            .into_response();
    }
    let stream = ActivityStream {
        inner: tokio_stream::wrappers::BroadcastStream::new(state.service.subscribe_events()),
    };
    axum::response::Sse::new(stream)
        .keep_alive(
            axum::response::sse::KeepAlive::new()
                .interval(std::time::Duration::from_secs(15))
                .text("ping"),
        )
        .into_response()
}

/// Broadcast receiver as an SSE stream. A lagging dashboard skips
/// missed pulses (Lagged) instead of disconnecting; the stream
/// ends only when the service itself shuts down.
struct ActivityStream {
    inner: tokio_stream::wrappers::BroadcastStream<memory_mcp::ActivityEvent>,
}

impl futures_core::Stream for ActivityStream {
    type Item = Result<axum::response::sse::Event, std::convert::Infallible>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        loop {
            match std::pin::Pin::new(&mut self.inner).poll_next(cx) {
                std::task::Poll::Ready(Some(Ok(event))) => {
                    let data = serde_json::to_string(&event).unwrap_or_else(|_| "{}".into());
                    return std::task::Poll::Ready(Some(Ok(
                        axum::response::sse::Event::default()
                            .event("activity")
                            .data(data),
                    )));
                }
                // Lagged: skip missed pulses, keep the stream alive.
                std::task::Poll::Ready(Some(Err(_))) => continue,
                std::task::Poll::Ready(None) => return std::task::Poll::Ready(None),
                std::task::Poll::Pending => return std::task::Poll::Pending,
            }
        }
    }
}
