//! memory-core: the engine behind hermes-memory-server.
//!
//! SQLite hybrid storage (rows + FTS5 + sqlite-vec + knowledge graph),
//! unified identity across connectors, working-context checkpoints
//! for session handoff, and pluggable embedding providers.

pub mod embedding;
pub mod error;
pub mod scoring;
pub mod store;
pub mod types;

pub use embedding::{EmbeddingProvider, NoEmbedding, OpenAiCompatible};
pub use error::{Error, Result};
pub use scoring::{DecayConfig, HybridWeights, ScoreBreakdown};
pub use store::{content_hash, Store, StoreConfig};
pub use types::*;
