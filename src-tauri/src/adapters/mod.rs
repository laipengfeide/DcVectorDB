//! Built-in vector backend adapters.
//!
//! Each sub-module implements [`crate::adapter::VectorAdapter`]
//! against a specific backend. The goal here is full functional
//! coverage of the unified interface — not production-grade
//! robustness (that will come once we move to real SDKs).

pub mod chroma;
pub mod milvus;
pub mod pgvector;
pub mod qdrant;
