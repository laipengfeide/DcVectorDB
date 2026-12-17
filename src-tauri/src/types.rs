//! Unified data types shared across all adapters.
//!
//! Every adapter must translate its native types into these
//! so that the UI and command layer stay database-agnostic.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Unique identifier for a stored vector record.
pub type VectorId = String;

/// Arbitrary JSON-compatible metadata attached to a vector record.
pub type Metadata = HashMap<String, serde_json::Value>;

/// Supported vector distance metrics.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DistanceMetric {
    Cosine,
    Euclidean,
    DotProduct,
    Manhattan,
    Hamming,
    Unknown,
}

impl std::fmt::Display for DistanceMetric {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            DistanceMetric::Cosine => "cosine",
            DistanceMetric::Euclidean => "euclidean",
            DistanceMetric::DotProduct => "dot_product",
            DistanceMetric::Manhattan => "manhattan",
            DistanceMetric::Hamming => "hamming",
            DistanceMetric::Unknown => "unknown",
        };
        f.write_str(s)
    }
}

/// Schema / metadata definition for a collection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Collection {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub vector_dimension: Option<u32>,
    pub distance_metric: DistanceMetric,
    pub vector_count: u64,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    /// Adapter-native extra info, stored as raw JSON to preserve round-trip.
    #[serde(default)]
    pub extra: serde_json::Value,
}

/// A single vector record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VectorRecord {
    pub id: VectorId,
    pub vector: Vec<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default)]
    pub metadata: Metadata,
}

/// A minimal vector record without the embedding — used for audit/listing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VectorRecordSummary {
    pub id: VectorId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default)]
    pub metadata: Metadata,
}

/// Result of a similarity search.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub id: VectorId,
    pub score: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default)]
    pub metadata: Metadata,
}

/// Health check result for a connection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthCheck {
    pub ok: bool,
    pub latency_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// 本地嵌入模型的元信息，用于前端的模型下拉框。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmbeddingModelInfo {
    pub id: String,
    pub display_name: String,
    pub dimension: u32,
    pub size_mb: u32,
    pub languages: String,
}

/// 文本导入结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestReport {
    pub collection: String,
    pub dimension: u32,
    pub inserted: u64,
    /// 目标集合是否由本次导入新建
    pub created_collection: bool,
}

/// Connection configuration — serialized to JSON so every adapter
/// can deserialize its own extras without the core knowing them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionConfig {
    pub id: String,
    pub name: String,
    pub adapter: String,
    pub uri: String,
    pub api_key: Option<String>,
    pub database: Option<String>,
    /// 可选的健康检查地址。Milvus 的业务 REST 接口在 19530，而 /healthz 在
    /// 9091，两个端口对不上，所以单独给一个地址。
    #[serde(default)]
    pub health_uri: Option<String>,
    #[serde(default)]
    pub extra: serde_json::Value,
}

/// Paginated listing request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pagination {
    #[serde(default = "default_offset")]
    pub offset: u64,
    #[serde(default = "default_limit")]
    pub limit: u64,
}

fn default_offset() -> u64 {
    0
}
fn default_limit() -> u64 {
    100
}

/// Paginated listing response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: u64,
    pub offset: u64,
    pub limit: u64,
}
