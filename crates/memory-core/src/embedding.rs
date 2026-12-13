//! Embedding providers. The engine works with or without embeddings:
//! without them, search falls back to FTS5 + graph (Fase 2 hybrid
//! scoring treats a missing vector score as neutral).

use crate::error::{Error, Result};
use serde_json::{json, Value};

pub trait EmbeddingProvider: Send + Sync {
    fn name(&self) -> &str;
    fn dimension(&self) -> usize;
    fn embed(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>>;
}

/// Fallback mode: no vectors are produced.
#[derive(Debug, Default)]
pub struct NoEmbedding;

impl EmbeddingProvider for NoEmbedding {
    fn name(&self) -> &str {
        "none"
    }
    fn dimension(&self) -> usize {
        0
    }
    fn embed(&self, _texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        Err(Error::EmbeddingDisabled)
    }
}

/// OpenAI-compatible `/embeddings` endpoint (OpenAI, OpenRouter, and
/// compatible gateways). Synchronous HTTP via ureq to keep the core
/// runtime-agnostic; callers on async runtimes should use spawn_blocking.
#[derive(Debug, Clone)]
pub struct OpenAiCompatible {
    pub base_url: String,
    pub api_key: Option<String>,
    pub model: String,
    pub dimension: usize,
}

impl OpenAiCompatible {
    pub fn new(
        base_url: impl Into<String>,
        api_key: Option<String>,
        model: impl Into<String>,
        dimension: usize,
    ) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            api_key,
            model: model.into(),
            dimension,
        }
    }
}

impl EmbeddingProvider for OpenAiCompatible {
    fn name(&self) -> &str {
        "openai-compatible"
    }
    fn dimension(&self) -> usize {
        self.dimension
    }
    fn embed(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let url = format!("{}/embeddings", self.base_url);
        let body = json!({ "model": self.model, "input": texts });
        let mut req = ureq::post(&url).header("content-type", "application/json");
        if let Some(key) = &self.api_key {
            req = req.header("authorization", &format!("Bearer {key}"));
        }
        let mut resp = req
            .send_json(&body)
            .map_err(|e| Error::EmbeddingRequest(e.to_string()))?;
        let value: Value = resp
            .body_mut()
            .read_json()
            .map_err(|e| Error::EmbeddingRequest(e.to_string()))?;
        parse_embeddings(&value, texts.len(), self.dimension)
    }
}

fn parse_embeddings(value: &Value, expected: usize, dimension: usize) -> Result<Vec<Vec<f32>>> {
    let data = value
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::EmbeddingRequest("response has no data array".into()))?;
    if data.len() != expected {
        return Err(Error::EmbeddingRequest(format!(
            "expected {expected} embeddings, got {}",
            data.len()
        )));
    }
    let mut ordered: Vec<Option<Vec<f32>>> = vec![None; expected];
    for (fallback_idx, item) in data.iter().enumerate() {
        let idx = item
            .get("index")
            .and_then(Value::as_u64)
            .map(|i| i as usize)
            .unwrap_or(fallback_idx);
        let raw = item
            .get("embedding")
            .and_then(Value::as_array)
            .ok_or_else(|| Error::EmbeddingRequest("item has no embedding array".into()))?;
        if dimension > 0 && raw.len() != dimension {
            return Err(Error::EmbeddingDimension {
                expected: dimension,
                got: raw.len(),
            });
        }
        let vec: Vec<f32> = raw
            .iter()
            .filter_map(Value::as_f64)
            .map(|v| v as f32)
            .collect();
        if vec.len() != raw.len() {
            return Err(Error::EmbeddingRequest(
                "non-numeric embedding value".into(),
            ));
        }
        if idx >= expected {
            return Err(Error::EmbeddingRequest(format!("index {idx} out of range")));
        }
        ordered[idx] = Some(vec);
    }
    ordered
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| Error::EmbeddingRequest("missing embedding in response".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_orders_by_index() {
        let value = json!({"data": [
            {"index": 1, "embedding": [0.3, 0.4]},
            {"index": 0, "embedding": [0.1, 0.2]}
        ]});
        let out = parse_embeddings(&value, 2, 2).unwrap();
        assert_eq!(out[0], vec![0.1, 0.2]);
        assert_eq!(out[1], vec![0.3, 0.4]);
    }

    #[test]
    fn parse_rejects_wrong_dimension() {
        let value = json!({"data": [{"index": 0, "embedding": [0.1]}]});
        assert!(matches!(
            parse_embeddings(&value, 1, 2),
            Err(Error::EmbeddingDimension { .. })
        ));
    }

    #[test]
    fn no_embedding_is_disabled() {
        assert!(matches!(
            NoEmbedding.embed(&["x"]),
            Err(Error::EmbeddingDisabled)
        ));
    }
}
