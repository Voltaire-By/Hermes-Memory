//! Hybrid scoring: normalised combination of vector similarity, BM25
//! keyword relevance, graph proximity, temporal decay, and importance
//! (DESIGN.md §5). Every component is in [0, 1]; optional components
//! (vector/keyword/graph) are excluded from the weighted average when
//! the signal is absent, so no-embedding mode is not penalised.

use serde::{Deserialize, Serialize};

/// Weights for the hybrid score. Defaults favour semantic similarity,
/// then keyword, then graph/temporal, then importance.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HybridWeights {
    pub vector: f64,
    pub keyword: f64,
    pub graph: f64,
    pub temporal: f64,
    pub importance: f64,
}

impl Default for HybridWeights {
    fn default() -> Self {
        Self {
            vector: 0.35,
            keyword: 0.25,
            graph: 0.15,
            temporal: 0.15,
            importance: 0.10,
        }
    }
}

/// Temporal decay parameters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DecayConfig {
    /// Days after which the recency component halves.
    pub half_life_days: f64,
    /// How strongly frequent access offsets ageing, in [0, 1].
    /// 0 = pure recency; 1 = a frequently accessed memory never decays.
    pub access_boost: f64,
}

impl Default for DecayConfig {
    fn default() -> Self {
        Self {
            half_life_days: 30.0,
            access_boost: 0.5,
        }
    }
}

/// Per-component score breakdown, surfaced for dashboard inspection.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScoreBreakdown {
    /// Cosine similarity clamped to [0, 1]; None without embeddings.
    pub vector: Option<f64>,
    /// BM25 mapped through a saturating function; None without a
    /// keyword match.
    pub keyword: Option<f64>,
    /// Shared-entity proximity; None when the query names no entities.
    pub graph: Option<f64>,
    pub temporal: f64,
    pub importance: f64,
    pub total: f64,
}

pub fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

/// Cosine similarity of two equal-length vectors, in [-1, 1].
/// Returns 0 for zero vectors or length mismatch.
pub fn cosine(a: &[f32], b: &[f32]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let (mut dot, mut na, mut nb) = (0.0f64, 0.0f64, 0.0f64);
    for (x, y) in a.iter().zip(b.iter()) {
        let (x, y) = (*x as f64, *y as f64);
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 {
        return 0.0;
    }
    dot / (na.sqrt() * nb.sqrt())
}

/// Map an FTS5 BM25 score (negative, lower is better) to [0, 1] with a
/// saturating curve: bm25 -1 -> 0.5, -4 -> 0.8, -9 -> 0.9.
pub fn keyword_score(bm25: f64) -> f64 {
    let strength = (-bm25).max(0.0);
    clamp01(strength / (1.0 + strength))
}

/// Temporal relevance in [0, 1].
///
/// Recency decays exponentially from the last activity
/// (`max(created_at, last_accessed_at)`) with the configured half-life.
/// Access frequency saturates as `1 - exp(-count/5)` and offsets decay:
/// `temporal = recency + access_boost * freq * (1 - recency)`, so an old
/// but frequently used memory stays relevant while an old untouched one
/// fades toward zero.
pub fn temporal_score(
    created_at: i64,
    last_accessed_at: Option<i64>,
    access_count: i64,
    now: i64,
    cfg: &DecayConfig,
) -> f64 {
    let last_activity = last_accessed_at.unwrap_or(created_at).max(created_at);
    let age_days = ((now - last_activity).max(0) as f64) / 86_400.0;
    let half_life = if cfg.half_life_days > 0.0 {
        cfg.half_life_days
    } else {
        30.0
    };
    let recency = 0.5f64.powf(age_days / half_life);
    let freq = 1.0 - (-(access_count.max(0) as f64) / 5.0).exp();
    clamp01(recency + clamp01(cfg.access_boost) * freq * (1.0 - recency))
}

/// Weighted average over the components that are present. Temporal and
/// importance always participate; absent optional signals redistribute
/// their weight instead of scoring zero.
pub fn combine(weights: &HybridWeights, parts: &ScoreBreakdown) -> f64 {
    let mut sum = weights.temporal * parts.temporal + weights.importance * parts.importance;
    let mut total_weight = weights.temporal + weights.importance;
    if let Some(v) = parts.vector {
        sum += weights.vector * v;
        total_weight += weights.vector;
    }
    if let Some(k) = parts.keyword {
        sum += weights.keyword * k;
        total_weight += weights.keyword;
    }
    if let Some(g) = parts.graph {
        sum += weights.graph * g;
        total_weight += weights.graph;
    }
    if total_weight <= 0.0 {
        return 0.0;
    }
    clamp01(sum / total_weight)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400;

    #[test]
    fn decay_fresh_beats_old() {
        let cfg = DecayConfig::default();
        let now = 100 * DAY;
        let fresh = temporal_score(now - DAY, None, 0, now, &cfg);
        let old = temporal_score(now - 90 * DAY, None, 0, now, &cfg);
        assert!(fresh > 0.9, "fresh={fresh}");
        assert!(old < 0.2, "old={old}"); // 3 half-lives -> 0.125
        assert!(fresh > old);
    }

    #[test]
    fn decay_frequent_access_offsets_age() {
        let cfg = DecayConfig::default();
        let now = 200 * DAY;
        let created = now - 180 * DAY;
        // Same age, but one is accessed often (last access also old, so
        // only frequency can save it).
        let untouched = temporal_score(created, None, 0, now, &cfg);
        let frequent = temporal_score(created, Some(created + DAY), 40, now, &cfg);
        assert!(frequent > untouched + 0.3, "{frequent} vs {untouched}");
        // Recent access refreshes recency outright.
        let recent = temporal_score(created, Some(now - DAY), 1, now, &cfg);
        assert!(recent > 0.9, "recent={recent}");
    }

    #[test]
    fn keyword_mapping_saturates() {
        assert!((keyword_score(-1.0) - 0.5).abs() < 1e-9);
        assert!((keyword_score(-4.0) - 0.8).abs() < 1e-9);
        assert_eq!(keyword_score(0.5), 0.0);
    }

    #[test]
    fn combine_redistributes_absent_signals() {
        let weights = HybridWeights::default();
        let no_vector = ScoreBreakdown {
            vector: None,
            keyword: Some(1.0),
            graph: None,
            temporal: 1.0,
            importance: 1.0,
            total: 0.0,
        };
        // Perfect present signals -> perfect total even without vectors.
        assert!((combine(&weights, &no_vector) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn cosine_basics() {
        assert!((cosine(&[1.0, 0.0], &[1.0, 0.0]) - 1.0).abs() < 1e-9);
        assert!(cosine(&[1.0, 0.0], &[0.0, 1.0]).abs() < 1e-9);
        assert_eq!(cosine(&[0.0, 0.0], &[1.0, 0.0]), 0.0);
    }
}
