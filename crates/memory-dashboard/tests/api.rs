//! Fase 4 dashboard API tests: REST surface over the same service
//! the MCP tools use, Bearer split (static public, API protected).

use axum::body::Body;
use axum::http::{Request, StatusCode};
use memory_core::{NoEmbedding, Store, StoreConfig};
use memory_dashboard::{router, DashboardState};
use memory_mcp::{auth, MemoryService};
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

fn app(token: Option<&str>) -> axum::Router {
    let store = Store::open_in_memory(StoreConfig::default()).unwrap();
    let service = MemoryService::from_store(store, Arc::new(NoEmbedding));
    router(
        DashboardState::new(service, "test"),
        auth::token_state(token.map(str::to_string)),
    )
}

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
    token: Option<&str>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let request = match body {
        Some(value) => builder
            .header("content-type", "application/json")
            .body(Body::from(value.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, value)
}

#[tokio::test]
async fn dashboard_api_end_to_end() {
    let app = app(None);

    // Add via REST with agent-style entities/relations.
    let (status, body) = call(
        &app,
        "POST",
        "/api/memories",
        Some(json!({
            "content": "Sinkronisasi Dapodik semester genap ditutup 31 Januari, validasi rombel belum beres.",
            "namespace": "SEKOLAH",
            "channel": "telegram",
            "model": "model-a",
            "tags": ["dapodik"],
            "entities": [
                {"name": "Dapodik", "type": "system"},
                {"name": "Hermes-SD", "type": "tool"}
            ],
            "relations": [
                {"source": "Hermes-SD", "target": "Dapodik", "relation_type": "mengelola"}
            ]
        })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let memory_id = body["memory"]["id"].as_i64().unwrap();
    assert_eq!(body["relations_created"], 1);

    // Telemetry: counts + handoff indicator + embedding mode.
    let (status, body) = call(&app, "GET", "/api/telemetry", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["memories"], 1);
    assert_eq!(body["entities"], 2);
    assert_eq!(body["last_channel"], "telegram");
    assert_eq!(body["last_model"], "model-a");
    assert_eq!(body["embedding"]["mode"], "fts5-graph");

    // Graph snapshot carries nodes, relations, linked memories.
    let (status, body) = call(&app, "GET", "/api/graph", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["nodes"].as_array().unwrap().len(), 2);
    assert_eq!(body["relations"].as_array().unwrap().len(), 1);
    assert_eq!(body["memories"].as_array().unwrap().len(), 1);
    assert_eq!(body["nodes"][0]["channels"][0], "telegram");
    let entity_id = |name: &str| {
        body["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["name"] == name)
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    let dapodik_id = entity_id("Dapodik");
    let hermes_sd_id = entity_id("Hermes-SD");

    // Hybrid search returns score breakdown.
    let (status, body) = call(
        &app,
        "POST",
        "/api/search",
        Some(json!({"query": "Dapodik validasi"})),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 1);
    assert!(results[0]["score"]["keyword"].as_f64().unwrap() > 0.0);
    assert!(results[0]["score"]["total"].as_f64().unwrap() > 0.0);

    // Entity edit/delete round-trip: memories survive entity deletion,
    // relations and links to the deleted entity are removed.
    let (status, body) = call(
        &app,
        "PUT",
        &format!("/api/entities/{dapodik_id}"),
        Some(json!({
            "namespace": "SEKOLAH",
            "name": "Dapodik Nasional",
            "type": "system",
            "description": "Data pokok pendidikan"
        })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["entity"]["name"], "Dapodik Nasional");
    assert_eq!(body["entity"]["description"], "Data pokok pendidikan");

    let (status, _) = call(
        &app,
        "DELETE",
        &format!("/api/entities/{hermes_sd_id}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = call(&app, "GET", "/api/graph", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["nodes"].as_array().unwrap().len(), 1);
    assert_eq!(body["relations"].as_array().unwrap().len(), 0);
    assert_eq!(body["memories"].as_array().unwrap().len(), 1);

    // Checkpoint create + history (append-only versions).
    for topic in ["Topik awal", "Topik lanjutan"] {
        let (status, _) = call(
            &app,
            "POST",
            "/api/checkpoints",
            Some(json!({
                "topic": topic,
                "summary": "Ringkasan konteks",
                "namespace": "SEKOLAH",
                "channel": "cli",
                "model": "model-b",
                "next_action": "Validasi rombel",
                "context": {"file": "dapodik.xlsx"}
            })),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
    let (_, body) = call(&app, "GET", "/api/checkpoints", None, None).await;
    let checkpoints = body["checkpoints"].as_array().unwrap();
    assert_eq!(checkpoints.len(), 2);
    assert_eq!(checkpoints[0]["topic"], "Topik lanjutan");

    // Update + delete round-trip.
    let (status, body) = call(
        &app,
        "PUT",
        &format!("/api/memories/{memory_id}"),
        Some(json!({"importance": 0.9, "tags": ["dapodik", "deadline"]})),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["memory"]["tags"].as_array().unwrap().len(), 2);

    let (status, _) = call(
        &app,
        "DELETE",
        &format!("/api/memories/{memory_id}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &app,
        "GET",
        &format!("/api/memories/{memory_id}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn auth_split_static_public_api_protected() {
    let app = app(Some("rahasia-uji"));

    // Shell loads without a token so the UI can prompt for one.
    let (status, _) = call(&app, "GET", "/", None, None).await;
    assert_eq!(status, StatusCode::OK);

    // API requires the Bearer token.
    let (status, _) = call(&app, "GET", "/api/telemetry", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(&app, "GET", "/api/telemetry", None, Some("salah")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(&app, "GET", "/api/telemetry", None, Some("rahasia-uji")).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&app, "GET", "/health", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Unknown API route: JSON 404, never the SPA shell.
    let (status, body) = call(&app, "GET", "/api/tidak-ada", None, Some("rahasia-uji")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "not found");
}

#[tokio::test]
async fn events_sse_auth_query_token() {
    // EventSource cannot set headers: ?token= must work, and the
    // stream must stay behind the same Bearer protection.
    let app = app(Some("rahasia-uji"));
    let (status, _) = call(&app, "GET", "/api/events", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(&app, "GET", "/api/events?token=salah", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let request = Request::builder()
        .method("GET")
        .uri("/api/events?token=rahasia-uji")
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    assert!(
        content_type.starts_with("text/event-stream"),
        "content-type: {content_type}"
    );
    // Header auth works too.
    let request = Request::builder()
        .method("GET")
        .uri("/api/events")
        .header("authorization", "Bearer rahasia-uji")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}
