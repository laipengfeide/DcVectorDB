//! pgvector adapter — communicates via a REST bridge.
//!
//! Real pgvector lives inside PostgreSQL, so a full adapter would
//! use `tokio-postgres`. For the MVP we speak to a tiny HTTP bridge
//! (e.g. PostgREST or a custom wrapper) that exposes the vector
//! table as JSON endpoints.
//!
//! If `extra.sql_mode: true` is set on the connection config, the
//! adapter will later be upgraded to use native PostgreSQL directly
//! — the unified interface remains the same.

use crate::adapter::{AdapterError, AdapterFactory, VectorAdapter};
use crate::capabilities::AdapterCapabilities;
use crate::filter::{FilterExpr, FilterOp};
use crate::types::*;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Instant;

pub struct PgVectorFactory;

#[async_trait]
impl AdapterFactory for PgVectorFactory {
    fn name(&self) -> &'static str {
        "pgvector"
    }
    fn display_name(&self) -> &'static str {
        "PostgreSQL (pgvector)"
    }
    async fn build(
        &self,
        config: &ConnectionConfig,
    ) -> Result<Arc<dyn VectorAdapter>, AdapterError> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        Ok(Arc::new(PgVectorAdapter {
            base_url: config.uri.trim_end_matches('/').to_string(),
            api_key: config.api_key.clone(),
            default_table: config
                .extra
                .get("default_table")
                .and_then(|v| v.as_str())
                .unwrap_or("vectors")
                .to_string(),
            client,
        }))
    }
}

pub struct PgVectorAdapter {
    base_url: String,
    api_key: Option<String>,
    default_table: String,
    client: reqwest::Client,
}

impl PgVectorAdapter {
    fn url(&self, path: &str) -> String {
        format!("{}/{}", self.base_url.trim_end_matches('/'), path.trim_start_matches('/'))
    }

    fn auth(&self, mut req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some(k) = &self.api_key {
            req = req.header("Authorization", format!("Bearer {k}"));
        }
        req
    }

    /// Build a SQL WHERE clause from the generic filter tree.
    ///
    /// This is the heart of the pgvector adapter — every operator
    /// becomes a SQL predicate and we bind metadata fields as JSONB
    /// accessors (so the table only needs `(id UUID, vector vector,
    /// text TEXT, metadata JSONB)` columns).
    fn to_sql_where(expr: &FilterExpr) -> String {
        match expr {
            FilterExpr::And { conditions } => {
                let parts: Vec<String> = conditions.iter().map(Self::to_sql_where).collect();
                if parts.is_empty() {
                    "TRUE".to_string()
                } else {
                    format!("({})", parts.join(" AND "))
                }
            }
            FilterExpr::Or { conditions } => {
                let parts: Vec<String> = conditions.iter().map(Self::to_sql_where).collect();
                if parts.is_empty() {
                    "FALSE".to_string()
                } else {
                    format!("({})", parts.join(" OR "))
                }
            }
            FilterExpr::Not { condition } => {
                format!("NOT ({})", Self::to_sql_where(condition))
            }
            FilterExpr::Condition { field, op, .. } => {
                // metadata->>'field' for text, metadata->'field' for JSON
                let sql_field = if field == "_text" {
                    "text".to_string()
                } else if field == "id" {
                    "id".to_string()
                } else {
                    format!("metadata->>'{}'", field)
                };
                match op {
                    FilterOp::Eq => format!("{} = ?", sql_field),
                    FilterOp::Neq => format!("{} != ?", sql_field),
                    FilterOp::Gt => format!("{} > ?", sql_field),
                    FilterOp::Gte => format!("{} >= ?", sql_field),
                    FilterOp::Lt => format!("{} < ?", sql_field),
                    FilterOp::Lte => format!("{} <= ?", sql_field),
                    FilterOp::In => format!("{} = ANY(?)", sql_field),
                    FilterOp::Nin => format!("{} != ALL(?)", sql_field),
                    FilterOp::Contains => format!("{} LIKE '%' || ? || '%'", sql_field),
                    FilterOp::Regex => format!("{} ~ ?", sql_field),
                    FilterOp::Exists => format!("metadata ? {}", field),
                }
            }
        }
    }
}

#[async_trait]
impl VectorAdapter for PgVectorAdapter {
    fn adapter_name(&self) -> &'static str {
        "pgvector"
    }

    fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities {
            create_collection: true,
            delete_collection: true,
            rename_collection: false,
            upsert_vector: true,
            upsert_batch: true,
            delete_vector: true,
            delete_by_filter: true,
            get_vector: true,
            list_vectors: true,
            search_vector: true,
            search_by_text: false,
            hybrid_search: false,
            rerank: false,
            metadata_filter: true,
            advanced_filter_dsl: true,
            custom_distance_metric: true,
            custom_dimension: true,
            scalar_index: true,
            update_metadata: true,
            health_check: true,
            collection_stats: true,
            backup_restore: false,
            requires_api_key: false,
            supports_multiple_databases: true,
        }
    }

    async fn health_check(&self) -> Result<HealthCheck, AdapterError> {
        let start = Instant::now();
        let resp = self
            .auth(self.client.get(self.url("health")))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        let latency = start.elapsed().as_millis() as u64;
        Ok(HealthCheck {
            ok: resp.status().is_success(),
            latency_ms: latency,
            version: None,
            message: if resp.status().is_success() {
                None
            } else {
                Some(resp.status().to_string())
            },
        })
    }

    async fn list_collections(&self) -> Result<Vec<Collection>, AdapterError> {
        // pgvector stores "collections" as tables — we list them via the REST bridge.
        let resp = self
            .auth(self.client.get(self.url("collections")))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        let v: Value = resp
            .json()
            .await
            .map_err(|e| AdapterError::Backend(e.to_string()))?;
        let items = v.as_array().cloned().unwrap_or_default();
        Ok(items
            .into_iter()
            .map(|c| Collection {
                id: c["name"].as_str().unwrap_or("").to_string(),
                name: c["name"].as_str().unwrap_or("").to_string(),
                description: None,
                vector_dimension: c["dimension"].as_u64().map(|d| d as u32),
                distance_metric: c["metric"]
                    .as_str()
                    .map(|s| match s {
                        "l2" => DistanceMetric::Euclidean,
                        "cosine" => DistanceMetric::Cosine,
                        "ip" => DistanceMetric::DotProduct,
                        _ => DistanceMetric::Cosine,
                    })
                    .unwrap_or(DistanceMetric::Cosine),
                vector_count: c["count"].as_u64().unwrap_or(0),
                created_at: None,
                updated_at: None,
                extra: c,
            })
            .collect())
    }

    async fn create_collection(
        &self,
        name: &str,
        dimension: Option<u32>,
        metric: Option<DistanceMetric>,
    ) -> Result<Collection, AdapterError> {
        let dim = dimension.ok_or_else(|| {
            AdapterError::InvalidInput("pgvector requires vector dimension".to_string())
        })?;
        let m = match metric.unwrap_or(DistanceMetric::Cosine) {
            DistanceMetric::Cosine => "cosine",
            DistanceMetric::Euclidean => "l2",
            DistanceMetric::DotProduct => "ip",
            _ => "cosine",
        };
        let body = json!({
            "name": name,
            "dimension": dim,
            "metric": m,
        });
        let resp = self
            .auth(self.client.post(self.url("collections")).json(&body))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(AdapterError::Backend(format!(
                "{} {}",
                resp.status(),
                resp.text().await.unwrap_or_default()
            )));
        }
        Ok(Collection {
            id: name.to_string(),
            name: name.to_string(),
            description: None,
            vector_dimension: Some(dim),
            distance_metric: metric.unwrap_or(DistanceMetric::Cosine),
            vector_count: 0,
            created_at: None,
            updated_at: None,
            extra: Value::Null,
        })
    }

    async fn delete_collection(&self, name: &str) -> Result<(), AdapterError> {
        let resp = self
            .auth(self.client.delete(self.url(&format!("collections/{name}"))))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(AdapterError::Backend(format!(
                "{} {}",
                resp.status(),
                resp.text().await.unwrap_or_default()
            )));
        }
        Ok(())
    }

    async fn get_collection(&self, name: &str) -> Result<Collection, AdapterError> {
        let resp = self
            .auth(self.client.get(self.url(&format!("collections/{name}"))))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        if resp.status() == 404 {
            return Err(AdapterError::CollectionNotFound(name.to_string()));
        }
        let v: Value = resp
            .json()
            .await
            .map_err(|e| AdapterError::Backend(e.to_string()))?;
        Ok(Collection {
            id: name.to_string(),
            name: name.to_string(),
            description: None,
            vector_dimension: v["dimension"].as_u64().map(|d| d as u32),
            distance_metric: v["metric"]
                .as_str()
                .map(|s| match s {
                    "l2" => DistanceMetric::Euclidean,
                    "cosine" => DistanceMetric::Cosine,
                    "ip" => DistanceMetric::DotProduct,
                    _ => DistanceMetric::Cosine,
                })
                .unwrap_or(DistanceMetric::Cosine),
            vector_count: v["count"].as_u64().unwrap_or(0),
            created_at: None,
            updated_at: None,
            extra: v,
        })
    }

    async fn upsert(
        &self,
        collection: &str,
        records: Vec<VectorRecord>,
    ) -> Result<u64, AdapterError> {
        let rows: Vec<Value> = records
            .iter()
            .map(|r| {
                json!({
                    "id": r.id,
                    "vector": r.vector,
                    "text": r.text,
                    "metadata": r.metadata,
                })
            })
            .collect();
        let body = json!({ "records": rows });
        let resp = self
            .auth(self.client.post(self.url(&format!("collections/{collection}/upsert"))).json(&body))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(AdapterError::Backend(format!(
                "{} {}",
                resp.status(),
                resp.text().await.unwrap_or_default()
            )));
        }
        Ok(records.len() as u64)
    }

    async fn get(
        &self,
        collection: &str,
        id: &VectorId,
    ) -> Result<VectorRecord, AdapterError> {
        let resp = self
            .auth(self.client.get(self.url(&format!("collections/{collection}/vectors/{id}"))))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        if resp.status() == 404 {
            return Err(AdapterError::VectorNotFound(id.clone()));
        }
        let v: Value = resp
            .json()
            .await
            .map_err(|e| AdapterError::Backend(e.to_string()))?;
        let vector: Vec<f32> = v["vector"]
            .as_array()
            .map(|arr| arr.iter().filter_map(|x| x.as_f64().map(|f| f as f32)).collect())
            .unwrap_or_default();
        let text = v["text"].as_str().map(String::from);
        let metadata: Metadata = serde_json::from_value(v["metadata"].clone()).unwrap_or_default();
        Ok(VectorRecord {
            id: id.clone(),
            vector,
            text,
            metadata,
        })
    }

    async fn list(
        &self,
        collection: &str,
        pagination: Pagination,
        filter: Option<&FilterExpr>,
    ) -> Result<Page<VectorRecordSummary>, AdapterError> {
        let mut params = vec![
            format!("offset={}", pagination.offset),
            format!("limit={}", pagination.limit),
        ];
        if let Some(f) = filter {
            if !f.is_match_all() {
                // For the REST bridge we serialize the filter as JSON and let it translate.
                params.push(format!("filter={}", urlencoding::encode(&serde_json::to_string(f).unwrap_or_default())));
            }
        }
        let resp = self
            .auth(self.client.get(self.url(&format!(
                "collections/{collection}/vectors?{}",
                params.join("&")
            ))))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        let v: Value = resp
            .json()
            .await
            .map_err(|e| AdapterError::Backend(e.to_string()))?;
        let items = v["items"].as_array().cloned().unwrap_or_default();
        let total = v["total"].as_u64().unwrap_or(items.len() as u64);
        let summaries: Vec<VectorRecordSummary> = items
            .into_iter()
            .map(|it| VectorRecordSummary {
                id: it["id"].as_str().unwrap_or("").to_string(),
                text: it["text"].as_str().map(String::from),
                metadata: serde_json::from_value(it["metadata"].clone()).unwrap_or_default(),
            })
            .collect();
        Ok(Page {
            items: summaries,
            total,
            offset: pagination.offset,
            limit: pagination.limit,
        })
    }

    async fn delete(
        &self,
        collection: &str,
        ids: Vec<VectorId>,
    ) -> Result<u64, AdapterError> {
        let body = json!({ "ids": ids });
        let resp = self
            .auth(self.client.post(self.url(&format!("collections/{collection}/vectors/delete"))).json(&body))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(AdapterError::Backend(format!(
                "{} {}",
                resp.status(),
                resp.text().await.unwrap_or_default()
            )));
        }
        Ok(ids.len() as u64)
    }

    async fn search(
        &self,
        collection: &str,
        vector: &[f32],
        top_k: u32,
        filter: Option<&FilterExpr>,
    ) -> Result<Vec<SearchResult>, AdapterError> {
        let mut body = json!({
            "vector": vector,
            "top_k": top_k,
        });
        if let Some(f) = filter {
            if !f.is_match_all() {
                body["filter"] = serde_json::to_value(f).unwrap_or(Value::Null);
            }
        }
        let resp = self
            .auth(self.client.post(self.url(&format!("collections/{collection}/search"))).json(&body))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(AdapterError::Backend(format!(
                "{} {}",
                resp.status(),
                resp.text().await.unwrap_or_default()
            )));
        }
        let v: Value = resp
            .json()
            .await
            .map_err(|e| AdapterError::Backend(e.to_string()))?;
        let results = v["results"].as_array().cloned().unwrap_or_default();
        Ok(results
            .into_iter()
            .map(|r| SearchResult {
                id: r["id"].as_str().unwrap_or("").to_string(),
                score: r["score"].as_f64().unwrap_or(0.0) as f32,
                text: r["text"].as_str().map(String::from),
                metadata: serde_json::from_value(r["metadata"].clone()).unwrap_or_default(),
            })
            .collect())
    }
}

// Tiny URL encoder — avoid adding a dep for one call.
mod urlencoding {
    pub fn encode(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for b in s.as_bytes() {
            match b {
                b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' | b'-' | b'_' | b'.' | b'~' => {
                    out.push(*b as char)
                }
                _ => out.push_str(&format!("%{:02X}", b)),
            }
        }
        out
    }
}
