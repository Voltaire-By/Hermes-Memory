//! Live Neural Pulse event tests: every MCP tool activity class
//! broadcasts with origin channel and involved ids, so the
//! dashboard can animate the exact edges Hermes just used.

use memory_core::{NoEmbedding, StoreConfig};
use memory_mcp::tools::*;
use memory_mcp::{ActivityKind, MemoryMcpServer, MemoryService, SessionDefaults};
use rmcp::handler::server::wrapper::Parameters;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

fn temp_db(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "hermes-memory-pulse-{tag}-{}.db",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    path
}

fn params<T: serde::de::DeserializeOwned>(value: Value) -> Parameters<T> {
    Parameters(serde_json::from_value(value).unwrap())
}

#[tokio::test]
async fn tool_calls_broadcast_pulse_events() {
    let path = temp_db("events");
    let service = MemoryService::open(
        &path,
        StoreConfig {
            embedding_dim: 4,
            ..Default::default()
        },
        2,
        Arc::new(NoEmbedding),
    )
    .unwrap();
    let mut rx = service.subscribe_events();
    let server = MemoryMcpServer::new(service, SessionDefaults::default());

    // write: add with agent-supplied entities + relation
    server
        .memory_add(params(json!({
            "content": "Hermes-Commander mengoordinasikan Hermes-SD untuk Dapodik",
            "namespace": "SYSTEM",
            "channel": "telegram",
            "model": "model-a",
            "entities": [
                {"name": "Hermes-Commander", "type": "tool"},
                {"name": "Hermes-SD", "type": "tool"}
            ],
            "relations": [
                {"source": "Hermes-Commander", "target": "Hermes-SD", "type": "mengoordinasikan"}
            ]
        })))
        .await
        .unwrap();
    let event = rx.try_recv().expect("write event");
    assert_eq!(event.activity, ActivityKind::Write);
    assert_eq!(event.tool, "memory_add");
    assert_eq!(event.channel.as_deref(), Some("telegram"));
    assert_eq!(event.model.as_deref(), Some("model-a"));
    assert_eq!(event.memory_ids.len(), 1);
    assert_eq!(event.entity_ids.len(), 2);
    assert_eq!(event.relation_ids.len(), 1);

    // recall: search from CLI under another model
    server
        .memory_search(params(json!({
            "query": "Dapodik Hermes",
            "origin_channel": "cli",
            "model": "model-b"
        })))
        .await
        .unwrap();
    let event = rx.try_recv().expect("recall event");
    assert_eq!(event.activity, ActivityKind::Recall);
    assert_eq!(event.tool, "memory_search");
    assert_eq!(event.channel.as_deref(), Some("cli"));
    assert!(!event.memory_ids.is_empty());
    assert!(!event.entity_ids.is_empty());

    // checkpoint: handoff save
    server
        .memory_save_checkpoint(params(json!({
            "topic": "Pulse test",
            "summary": "Menguji event checkpoint",
            "namespace": "SYSTEM",
            "channel": "telegram",
            "model": "model-a"
        })))
        .await
        .unwrap();
    let event = rx.try_recv().expect("checkpoint event");
    assert_eq!(event.activity, ActivityKind::Checkpoint);
    assert_eq!(event.namespace.as_deref(), Some("SYSTEM"));

    // recall: resume from the other connector
    server
        .memory_resume_context(params(json!({
            "channel": "cli",
            "model": "model-b"
        })))
        .await
        .unwrap();
    let event = rx.try_recv().expect("resume event");
    assert_eq!(event.activity, ActivityKind::Recall);
    assert_eq!(event.tool, "memory_resume_context");
    assert_eq!(event.channel.as_deref(), Some("cli"));

    let _ = std::fs::remove_file(&path);
}
