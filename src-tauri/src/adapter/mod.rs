//! Unified adapter trait and registry.
//!
//! Every vector backend (Chroma, Qdrant, pgvector, Milvus, …)
//! implements [`VectorAdapter`]. The registry keeps them all and
//! resolves one by adapter name when a connection is opened.

use crate::capabilities::AdapterCapabilities;
use crate::filter::FilterExpr;
use crate::types::*;
use async_trait::async_trait;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use thiserror::Error;

/// Errors that adapters may surface.
///
/// Each adapter maps its native error into one of these variants
/// before returning — so the UI always gets a structured error.
#[derive(Debug, Error, Clone, Serialize)]
pub enum AdapterError {
    #[error("connection failed: {0}")]
    ConnectionFailed(String),

    #[error("authentication failed: {0}")]
    AuthFailed(String),

    #[error("collection '{0}' not found")]
    CollectionNotFound(String),

    #[error("collection '{0}' already exists")]
    CollectionAlreadyExists(String),

    #[error("vector '{0}' not found")]
    VectorNotFound(String),

    #[error("unsupported operation: {0}")]
    Unsupported(String),

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("filter not supported: {0}")]
    FilterUnsupported(String),

    #[error("backend error: {0}")]
    Backend(String),

    #[error("timeout")]
    Timeout,
}

/// Adapter factory — each adapter backend registers one of these
/// so the registry can build fresh instances on demand.
#[async_trait]
pub trait AdapterFactory: Send + Sync {
    fn name(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    async fn build(&self, config: &ConnectionConfig) -> Result<Arc<dyn VectorAdapter>, AdapterError>;
}

/// The universal interface every vector backend must implement.
///
/// Design choice: **capability-declared rich interface**. Every
/// method has a default impl that returns [`AdapterError::Unsupported`];
/// adapters override the subset they actually support. The UI reads
/// [`VectorAdapter::capabilities`] and gates controls accordingly.
#[async_trait]
pub trait VectorAdapter: Send + Sync {
    // ── Identity ──────────────────────────────────────────────
    fn adapter_name(&self) -> &'static str;
    fn capabilities(&self) -> AdapterCapabilities;

    // ── Connection & health ────────────────────────────────────
    async fn health_check(&self) -> Result<HealthCheck, AdapterError>;

    // ── Collection CRUD ────────────────────────────────────────
    async fn list_collections(&self) -> Result<Vec<Collection>, AdapterError>;

    async fn create_collection(
        &self,
        name: &str,
        dimension: Option<u32>,
        metric: Option<DistanceMetric>,
    ) -> Result<Collection, AdapterError> {
        Err(AdapterError::Unsupported(
            "create_collection".to_string(),
        ))
    }

    async fn delete_collection(&self, name: &str) -> Result<(), AdapterError> {
        Err(AdapterError::Unsupported(
            "delete_collection".to_string(),
        ))
    }

    async fn get_collection(&self, name: &str) -> Result<Collection, AdapterError>;

    // ── Vector CRUD ────────────────────────────────────────────
    async fn upsert(
        &self,
        collection: &str,
        records: Vec<VectorRecord>,
    ) -> Result<u64, AdapterError>;

    async fn get(
        &self,
        collection: &str,
        id: &VectorId,
    ) -> Result<VectorRecord, AdapterError>;

    async fn list(
        &self,
        collection: &str,
        pagination: Pagination,
        filter: Option<&FilterExpr>,
    ) -> Result<Page<VectorRecordSummary>, AdapterError>;

    async fn delete(
        &self,
        collection: &str,
        ids: Vec<VectorId>,
    ) -> Result<u64, AdapterError>;

    async fn delete_by_filter(
        &self,
        collection: &str,
        filter: &FilterExpr,
    ) -> Result<u64, AdapterError> {
        Err(AdapterError::Unsupported(
            "delete_by_filter".to_string(),
        ))
    }

    async fn update_metadata(
        &self,
        collection: &str,
        id: &VectorId,
        metadata: Metadata,
    ) -> Result<(), AdapterError> {
        Err(AdapterError::Unsupported(
            "update_metadata".to_string(),
        ))
    }

    // ── Search ──────────────────────────────────────────────────
    async fn search(
        &self,
        collection: &str,
        vector: &[f32],
        top_k: u32,
        filter: Option<&FilterExpr>,
    ) -> Result<Vec<SearchResult>, AdapterError>;

    async fn search_by_text(
        &self,
        _collection: &str,
        _text: &str,
        _top_k: u32,
        _filter: Option<&FilterExpr>,
    ) -> Result<Vec<SearchResult>, AdapterError> {
        Err(AdapterError::Unsupported(
            "search_by_text — adapter has no built-in embedding".to_string(),
        ))
    }
}

/// Global adapter registry.
pub struct AdapterRegistry {
    factories: HashMap<&'static str, Arc<dyn AdapterFactory>>,
}

impl AdapterRegistry {
    pub fn new() -> Self {
        Self {
            factories: HashMap::new(),
        }
    }

    pub fn register(&mut self, factory: Arc<dyn AdapterFactory>) {
        self.factories.insert(factory.name(), factory);
    }

    pub fn names(&self) -> Vec<&'static str> {
        let mut v: Vec<_> = self.factories.keys().copied().collect();
        v.sort();
        v
    }

    pub fn display_names(&self) -> Vec<(&'static str, &'static str)> {
        let mut v: Vec<_> = self
            .factories
            .values()
            .map(|f| (f.name(), f.display_name()))
            .collect();
        v.sort_by_key(|(n, _)| *n);
        v
    }

    pub async fn build(
        &self,
        name: &str,
        config: &ConnectionConfig,
    ) -> Result<Arc<dyn VectorAdapter>, AdapterError> {
        let factory = self
            .factories
            .get(name)
            .ok_or_else(|| AdapterError::InvalidInput(format!("unknown adapter '{name}'")))?;
        factory.build(config).await
    }
}

impl Default for AdapterRegistry {
    fn default() -> Self {
        let mut reg = Self::new();
        // Built-in adapters get registered here.
        reg.register(Arc::new(crate::adapters::chroma::ChromaFactory));
        reg.register(Arc::new(crate::adapters::qdrant::QdrantFactory));
        reg.register(Arc::new(crate::adapters::pgvector::PgVectorFactory));
        reg.register(Arc::new(crate::adapters::milvus::MilvusFactory));
        reg
    }
}
