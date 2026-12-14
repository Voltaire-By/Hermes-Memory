//! Fase 3 integration tests: cross-connector handoff, tool surface,
//! concurrent read/write without lock errors, and Bearer auth.

use memory_core::{NoEmbedding, StoreConfig};
use memory_mcp::tools::*;
use memory_mcp::{MemoryMcpServer, MemoryService, SessionDefaults};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

fn temp_db(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "hermes-memory-fase3-{tag}-{}.db",
        std::process::id()
    ));
    cleanup(&path);
    path
}

fn cleanup(path: &PathBuf) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(path.with_extension("db-wal"));
    let _ = std::fs::remove_file(path.with_extension("db-shm"));
}

fn server_on(path: &PathBuf) -> MemoryMcpServer {
    let service = MemoryService::open(
        path,
        StoreConfig {
            embedding_dim: 4,
            ..Default::default()
        },
        4,
        Arc::new(NoEmbedding),
    )
    .unwrap();
    MemoryMcpServer::new(service, SessionDefaults::default())
}

fn result_json(result: CallToolResult) -> Value {
    match &result.content[0] {
        ContentBlock::Text(text) => serde_json::from_str(&text.text).unwrap(),
        other => panic!("expected text content, got {other:?}"),
    }
}

fn params<T: serde::de::DeserializeOwned>(value: Value) -> Parameters<T> {
    Parameters(serde_json::from_value(value).unwrap())
}

/// The Fase 3 acceptance scenario: memory + checkpoint saved from
/// Telegram under model A must resume identically from CLI under
/// model B (unified identity, channel is provenance not partition).
#[tokio::test]
async fn telegram_to_cli_handoff_with_model_switch() {
    let path = temp_db("handoff");
    let server = server_on(&path);

    let added = result_json(
        server
            .memory_add(params(json!({
                "content": "Lea membangun KREAVOLTA, kanal edukasi animasi Naka",
                "namespace": "CREATOR_STUDIO",
                "channel": "telegram",
                "session_id": "tg-123",
                "model": "model-a",
                "entities": [
                    {"name": "Lea", "type": "person"},
                    {"name": "KREAVOLTA", "type": "project"}
                ],
                "relations": [
                    {"source": "Lea", "target": "KREAVOLTA", "type": "builds"}
                ]
            })))
            .await
            .unwrap(),
    );
    assert_eq!(added["relations_created"], 1);
    assert_eq!(added["entities"].as_array().unwrap().len(), 2);

    let checkpoint = result_json(
        server
            .memory_save_checkpoint(params(json!({
                "topic": "Produksi video KREAVOLTA",
                "summary": "Naka gaya baru disetujui, lanjut siapkan episode KREAVOLTA",
                "progress": "set still v7 selesai",
                "context": {"files": ["contact-sheet-v7.png"]},
                "next_action": "preview gerakan lalu episode pertama",
                "namespace": "CREATOR_STUDIO",
                "channel": "telegram",
                "session_id": "tg-123",
                "model": "model-a"
            })))
            .await
            .unwrap(),
    );
    assert_eq!(checkpoint["channel"], "telegram");
    assert_eq!(checkpoint["user_id"], "lea");

    // Switch connector AND model: resume must return the same context.
    let resumed = result_json(
        server
            .memory_resume_context(params(json!({
                "namespace": "CREATOR_STUDIO",
                "channel": "cli",
                "session_id": "cli-9",
                "model": "model-b"
            })))
            .await
            .unwrap(),
    );
    assert_eq!(resumed["checkpoint"]["topic"], "Produksi video KREAVOLTA");
    assert_eq!(resumed["checkpoint"]["channel"], "telegram");
    assert_eq!(resumed["checkpoint"]["model"], "model-a");
    assert_eq!(resumed["resumed_via"]["channel"], "cli");
    assert_eq!(resumed["resumed_via"]["model"], "model-b");
    let relevant = resumed["relevant"].as_array().unwrap();
    assert!(
        relevant
            .iter()
            .any(|m| m["content"].as_str().unwrap().contains("KREAVOLTA")),
        "relevant memories must cross the channel switch: {relevant:?}"
    );

    // Plain search from CLI also sees the Telegram memory, with
    // provenance intact and a score breakdown attached.
    let found = result_json(
        server
            .memory_search(params(json!({"query": "kanal edukasi animasi"})))
            .await
            .unwrap(),
    );
    let results = found["results"].as_array().unwrap();
    assert!(!results.is_empty());
    assert_eq!(results[0]["memory"]["channel"], "telegram");
    assert_eq!(results[0]["memory"]["model"], "model-a");
    assert!(results[0]["score"]["total"].as_f64().unwrap() > 0.0);

    cleanup(&path);
}

#[tokio::test]
async fn tools_crud_graph_supersede_consolidate_stats() {
    let path = temp_db("crud");
    let server = server_on(&path);

    let first = result_json(
        server
            .memory_add(params(json!({
                "content": "Jadwal posting KREAVOLTA jam 19.00 WIB",
                "namespace": "CREATOR_STUDIO",
                "channel": "cli",
                "entities": [{"name": "KREAVOLTA", "type": "project"}]
            })))
            .await
            .unwrap(),
    );
    let first_id = first["id"].as_i64().unwrap();

    // Explicit supersede: new fact replaces the old one.
    let second = result_json(
        server
            .memory_add(params(json!({
                "content": "Jadwal posting KREAVOLTA pindah jam 20.00 WIB",
                "namespace": "CREATOR_STUDIO",
                "channel": "telegram",
                "supersedes_id": first_id
            })))
            .await
            .unwrap(),
    );
    let second_id = second["id"].as_i64().unwrap();
    assert_ne!(first_id, second_id);

    let found = result_json(
        server
            .memory_search(params(json!({"query": "jadwal posting KREAVOLTA"})))
            .await
            .unwrap(),
    );
    let ids: Vec<i64> = found["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["memory"]["id"].as_i64().unwrap())
        .collect();
    assert!(ids.contains(&second_id));
    assert!(
        !ids.contains(&first_id),
        "superseded must leave default search"
    );

    let graph = result_json(
        server
            .memory_graph_query(params(json!({"entity_name": "KREAVOLTA", "hops": 1})))
            .await
            .unwrap(),
    );
    // Co-occurrence edges (v0.4.0) connect KREAVOLTA to the other
    // entities extracted from the same memory, so the neighbourhood
    // is no longer a single isolated node.
    assert!(graph["entities"].as_array().unwrap().len() > 1);
    assert!(!graph["relations"].as_array().unwrap().is_empty());
    assert!(!graph["memories"].as_array().unwrap().is_empty());

    let updated = result_json(
        server
            .memory_update(params(json!({"id": second_id, "importance": 0.95})))
            .await
            .unwrap(),
    );
    assert_eq!(updated["importance"], 0.95);

    let report = result_json(
        server
            .memory_consolidate(params(json!({"namespace": "CREATOR_STUDIO"})))
            .await
            .unwrap(),
    );
    assert!(report["scanned"].as_u64().unwrap() >= 1);

    let stats = result_json(server.memory_stats(params(json!({}))).await.unwrap());
    assert_eq!(stats["memories"], 2);
    assert!(stats["namespaces"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n == "CREATOR_STUDIO"));

    let deleted = result_json(
        server
            .memory_delete(params(json!({"id": second_id})))
            .await
            .unwrap(),
    );
    assert_eq!(deleted["deleted"], true);
    // Second delete is a clean tool error, not a panic.
    assert!(server
        .memory_delete(params::<MemoryDeleteParams>(json!({"id": second_id})))
        .await
        .is_err());

    cleanup(&path);
}

/// Concurrent writers (Telegram/CLI) plus readers (dashboard/search)
/// over the pooled WAL store: no SQLITE_BUSY, no lost writes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_read_write_without_lock_errors() {
    let path = temp_db("concurrency");
    let server = server_on(&path);

    let mut handles = Vec::new();
    for worker in 0..8 {
        let server = server.clone();
        handles.push(tokio::spawn(async move {
            for i in 0..25 {
                server
                    .memory_add(params(json!({
                        "content": format!("fakta unik pekerja {worker} nomor {i} tentang topik {worker}"),
                        "namespace": "PERSONAL",
                        "channel": if worker % 2 == 0 { "telegram" } else { "cli" },
                    })))
                    .await
                    .unwrap();
                server
                    .memory_search(params(json!({"query": "fakta unik topik", "limit": 5})))
                    .await
                    .unwrap();
                server.memory_stats(params(json!({}))).await.unwrap();
            }
        }));
    }
    for handle in handles {
        handle.await.unwrap();
    }

    let stats = result_json(server.memory_stats(params(json!({}))).await.unwrap());
    assert_eq!(stats["memories"], 200);
    cleanup(&path);
}

#[tokio::test]
async fn bearer_auth_guards_http_surfaces() {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    let path = temp_db("auth");
    let server = server_on(&path);

    let build_app = |token: Option<String>| {
        axum::Router::new()
            .route("/health", axum::routing::get(|| async { "ok" }))
            .merge(memory_mcp::http_router(
                server.clone(),
                vec!["localhost".to_string()],
            ))
            .layer(axum::middleware::from_fn_with_state(
                memory_mcp::auth::token_state(token),
                memory_mcp::auth::require_bearer,
            ))
    };

    let get_health = |app: axum::Router, auth: Option<String>| async move {
        let mut builder = Request::builder().uri("/health").method("GET");
        if let Some(value) = auth {
            builder = builder.header("authorization", value);
        }
        app.oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status()
    };

    // No token configured: open (stdio/local + Tailscale isolation).
    assert_eq!(get_health(build_app(None), None).await, StatusCode::OK);

    // Token configured: missing/wrong -> 401, correct -> 200.
    let token = Some("rahasia-uji".to_string());
    assert_eq!(
        get_health(build_app(token.clone()), None).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        get_health(build_app(token.clone()), Some("Bearer salah".into())).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        get_health(build_app(token.clone()), Some("Bearer rahasia-uji".into())).await,
        StatusCode::OK
    );

    // MCP endpoint itself: initialize without token -> 401, with -> 200.
    let init_body = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": {"name": "fase3-test", "version": "0.1.0"}
        }
    })
    .to_string();
    let post_mcp = |app: axum::Router, auth: Option<String>| {
        let body = init_body.clone();
        async move {
            let mut builder = Request::builder()
                .uri("/mcp")
                .method("POST")
                .header("content-type", "application/json")
                .header("accept", "application/json, text/event-stream")
                .header("host", "localhost");
            if let Some(value) = auth {
                builder = builder.header("authorization", value);
            }
            app.oneshot(builder.body(Body::from(body)).unwrap())
                .await
                .unwrap()
                .status()
        }
    };
    assert_eq!(
        post_mcp(build_app(token.clone()), None).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        post_mcp(build_app(token), Some("Bearer rahasia-uji".into())).await,
        StatusCode::OK
    );

    cleanup(&path);
}
