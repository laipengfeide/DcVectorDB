//! Capability declarations.
//!
//! Each adapter reports what features it supports at runtime so that
//! the UI can dynamically enable/disable controls instead of failing
//! with "operation not supported" after the user clicks a button.

use serde::{Deserialize, Serialize};

/// Fine-grained capability flags that adapters OR together.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct AdapterCapabilities {
    // ── Core CRUD ─────────────────────────────────────────────
    pub create_collection: bool,
    pub delete_collection: bool,
    pub rename_collection: bool,

    pub upsert_vector: bool,
    pub upsert_batch: bool,
    pub delete_vector: bool,
    pub delete_by_filter: bool,

    pub get_vector: bool,
    pub list_vectors: bool,

    // ── Search ────────────────────────────────────────────────
    pub search_vector: bool,
    pub search_by_text: bool,       // adapter has built-in embedding
    pub hybrid_search: bool,        // vector + keyword fusion
    pub rerank: bool,

    // ── Filtering ──────────────────────────────────────────────
    pub metadata_filter: bool,      // basic key/value match
    pub advanced_filter_dsl: bool,  // AND/OR/nested expressions

    // ── Schema / indexing ──────────────────────────────────────
    pub custom_distance_metric: bool,
    pub custom_dimension: bool,
    pub scalar_index: bool,
    pub update_metadata: bool,

    // ── Operations / observability ─────────────────────────────
    pub health_check: bool,
    pub collection_stats: bool,     // count, size, etc.
    pub backup_restore: bool,

    // ── Connections ────────────────────────────────────────────
    pub requires_api_key: bool,
    pub supports_multiple_databases: bool,
}

impl Default for AdapterCapabilities {
    fn default() -> Self {
        // Minimal baseline — adapters opt-in per field.
        Self {
            create_collection: false,
            delete_collection: false,
            rename_collection: false,
            upsert_vector: true,
            upsert_batch: false,
            delete_vector: true,
            delete_by_filter: false,
            get_vector: true,
            list_vectors: true,
            search_vector: true,
            search_by_text: false,
            hybrid_search: false,
            rerank: false,
            metadata_filter: true,
            advanced_filter_dsl: false,
            custom_distance_metric: true,
            custom_dimension: true,
            scalar_index: false,
            update_metadata: false,
            health_check: true,
            collection_stats: true,
            backup_restore: false,
            requires_api_key: false,
            supports_multiple_databases: false,
        }
    }
}

impl AdapterCapabilities {
    pub fn all() -> Self {
        Self {
            create_collection: true,
            delete_collection: true,
            rename_collection: true,
            upsert_vector: true,
            upsert_batch: true,
            delete_vector: true,
            delete_by_filter: true,
            get_vector: true,
            list_vectors: true,
            search_vector: true,
            search_by_text: true,
            hybrid_search: true,
            rerank: true,
            metadata_filter: true,
            advanced_filter_dsl: true,
            custom_distance_metric: true,
            custom_dimension: true,
            scalar_index: true,
            update_metadata: true,
            health_check: true,
            collection_stats: true,
            backup_restore: true,
            requires_api_key: false,
            supports_multiple_databases: true,
        }
    }
}
