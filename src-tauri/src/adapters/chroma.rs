//! ChromaDB adapter — talks to the official HTTP API (v1).
//!
//! Docs: <https://docs.trychroma.com/api-reference>

use crate::adapter::{AdapterError, AdapterFactory, VectorAdapter};
use crate::capabilities::AdapterCapabilities;
use crate::filter::{FilterExpr, FilterOp};
use crate::types::*;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

pub struct ChromaFactory;

#[async_trait]
impl AdapterFactory for ChromaFactory {
    fn name(&self) -> &'static str {
        "chroma"
    }
    fn display_name(&self) -> &'static str {
        "ChromaDB"
    }
    async fn build(
        &self,
        config: &ConnectionConfig,
    ) -> Result<Arc<dyn VectorAdapter>, AdapterError> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        Ok(Arc::new(ChromaAdapter {
            base_url: config.uri.trim_end_matches('/').to_string(),
            api_key: config.api_key.clone(),
            database: config
                .database
                .clone()
                .unwrap_or_else(|| "default".to_string()),
            client,
        }))
    }
}

pub struct ChromaAdapter {
    base_url: String,
    api_key: Option<String>,
    database: String,
    client: reqwest::Client,
}

impl ChromaAdapter {
    fn url(&self, path: &str) -> String {
        format!("{}/api/v1/{}", self.base_url, path.trim_start_matches('/'))
    }

    fn auth(&self, mut req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some(k) = &self.api_key {
            req = req.header("X-Api-Key", k);
        }
        req
    }

    /// Convert our generic filter expression into Chroma's
    /// `where_document` / `where` JSON format. Chroma uses a
    /// nested operator tree similar to ours — so translation is
    /// straightforward.
    fn to_chroma_filter(expr: &FilterExpr) -> Value {
        match expr {
            FilterExpr::And { conditions } => {
                let conds: Vec<Value> = conditions.iter().map(Self::to_chroma_filter).collect();
                json!({ "$and": conds })
            }
            FilterExpr::Or { conditions } => {
                let conds: Vec<Value> = conditions.iter().map(Self::to_chroma_filter).collect();
                json!({ "$or": conds })
            }
            FilterExpr::Not { condition } => {
                json!({ "$not": Self::to_chroma_filter(condition) })
            }
            FilterExpr::Condition { field, op, operand } => {
                let chroma_op = match op {
                    FilterOp::Eq => "$eq",
                    FilterOp::Neq => "$ne",
                    FilterOp::Gt => "$gt",
                    FilterOp::Gte => "$gte",
                    FilterOp::Lt => "$lt",
                    FilterOp::Lte => "$lte",
                    FilterOp::In => "$in",
                    FilterOp::Nin => "$nin",
                    FilterOp::Contains => "$contains",
                    FilterOp::Regex => "$regex",
                    FilterOp::Exists => "$exists",
                };
                json!({ field: { chroma_op: operand } })
            }
        }
    }
}

#[async_trait]
impl VectorAdapter for ChromaAdapter {
    fn adapter_name(&self) -> &'static str {
        "chroma"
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
            scalar_index: false,
            update_metadata: false,
            health_check: true,
            collection_stats: true,
            backup_restore: false,
            requires_api_key: false,
            supports_multiple_databases: true,
        }
    }

    async fn health_check(&self) -> Result<HealthCheck, AdapterError> {
        let start = Instant::now();
        let req = self.auth(self.client.get(self.url("heartbeat")));
        match req.send().await {
            Ok(r) => {
                let latency = start.elapsed().as_millis() as u64;
                if r.status().is_success() {
                    Ok(HealthCheck {
                        ok: true,
                        latency_ms: latency,
                        version: None,
                        message: None,
                    })
                } else {
                    Ok(HealthCheck {
                        ok: false,
                        latency_ms: latency,
                        version: None,
                        message: Some(r.status().to_string()),
                    })
                }
            }
            Err(e) => Err(AdapterError::ConnectionFailed(e.to_string())),
        }
    }

    async fn list_collections(&self) -> Result<Vec<Collection>, AdapterError> {
        let url = self.url(&format!(
            "collections?tenant=default_tenant&database={}",
            self.database
        ));
        let req = self.auth(self.client.get(url));
        let resp = req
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
        let data: Vec<Value> = resp.json().await.map_err(|e| AdapterError::Backend(e.to_string()))?;
        let collections = data
            .into_iter()
            .map(|v| {
                let name = v["name"].as_str().unwrap_or("").to_string();
                let id = v["id"].as_str().unwrap_or(&name).to_string();
                let count = v["count"].as_u64().unwrap_or(0);
                Collection {
                    id,
                    name,
                    description: v["metadata"]["description"].as_str().map(String::from),
                    vector_dimension: None,
                    distance_metric: DistanceMetric::Cosine,
                    vector_count: count,
                    created_at: None,
                    updated_at: None,
                    extra: v,
                }
            })
            .collect();
        Ok(collections)
    }

    async fn create_collection(
        &self,
        name: &str,
        dimension: Option<u32>,
        metric: Option<DistanceMetric>,
    ) -> Result<Collection, AdapterError> {
        let mut metadata = HashMap::new();
        if let Some(m) = metric {
            let v = match m {
                DistanceMetric::Cosine => "cosine",
                DistanceMetric::Euclidean => "l2",
                DistanceMetric::DotProduct => "ip",
                _ => "cosine",
            };
            metadata.insert("hnsw:space".to_string(), Value::String(v.to_string()));
        }
        let body = json!({
            "name": name,
            "get_or_create": false,
            "metadata": metadata,
        });
        let url = self.url(&format!(
            "collections?tenant=default_tenant&database={}",
            self.database
        ));
        let resp = self
            .auth(self.client.post(url).json(&body))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        if !resp.status().is_success() {
            let code = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if code.as_u16() == 409 {
                return Err(AdapterError::CollectionAlreadyExists(name.to_string()));
            }
            return Err(AdapterError::Backend(format!("{code} {text}")));
        }
        let v: Value = resp.json().await.map_err(|e| AdapterError::Backend(e.to_string()))?;
        Ok(Collection {
            id: v["id"].as_str().unwrap_or(name).to_string(),
            name: name.to_string(),
            description: None,
            vector_dimension: dimension,
            distance_metric: metric.unwrap_or(DistanceMetric::Cosine),
            vector_count: 0,
            created_at: None,
            updated_at: None,
            extra: v,
        })
    }

    async fn delete_collection(&self, name: &str) -> Result<(), AdapterError> {
        let url = self.url(&format!(
            "collections/{}?tenant=default_tenant&database={}",
            name, self.database
        ));
        let resp = self
            .auth(self.client.delete(url))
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
        let url = self.url(&format!(
            "collections/{}?tenant=default_tenant&database={}",
            name, self.database
        ));
        let resp = self
            .auth(self.client.get(url))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        if resp.status() == 404 {
            return Err(AdapterError::CollectionNotFound(name.to_string()));
        }
        if !resp.status().is_success() {
            return Err(AdapterError::Backend(format!(
                "{} {}",
                resp.status(),
                resp.text().await.unwrap_or_default()
            )));
        }
        let v: Value = resp.json().await.map_err(|e| AdapterError::Backend(e.to_string()))?;
        let metric = v["metadata"]["hnsw:space"].as_str().map(|s| match s {
            "l2" => DistanceMetric::Euclidean,
            "ip" => DistanceMetric::DotProduct,
            _ => DistanceMetric::Cosine,
        }).unwrap_or(DistanceMetric::Cosine);
        Ok(Collection {
            id: v["id"].as_str().unwrap_or(name).to_string(),
            name: name.to_string(),
            description: None,
            vector_dimension: None,
            distance_metric: metric,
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
        let ids: Vec<Value> = records.iter().map(|r| Value::String(r.id.clone())).collect();
        let embeddings: Vec<Value> = records
            .iter()
            .map(|r| Value::Array(r.vector.iter().map(|f| Value::from(*f as f64)).collect()))
            .collect();
        let documents: Vec<Option<Value>> = records
            .iter()
            .map(|r| r.text.as_ref().map(|t| Value::String(t.clone())))
            .collect();
        let metadatas: Vec<Option<Value>> = records
            .iter()
            .map(|r| Some(serde_json::to_value(&r.metadata).unwrap_or(Value::Object(Default::default()))))
            .collect();

        // Chroma requires either all documents or none — we filter out None.
        let has_docs = documents.iter().any(|d| d.is_some());
        let documents = if has_docs {
            Some(documents)
        } else {
            None
        };

        let body = json!({
            "ids": ids,
            "embeddings": embeddings,
            "documents": documents,
            "metadatas": metadatas,
        });
        let url = self.url(&format!(
            "collections/{}/upsert?tenant=default_tenant&database={}",
            collection, self.database
        ));
        let resp = self
            .auth(self.client.post(url).json(&body))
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
        let url = self.url(&format!(
            "collections/{}/get?ids=[\"{}\"]&include=embeddings,metadatas,documents&tenant=default_tenant&database={}",
            collection, id, self.database
        ));
        let resp = self
            .auth(self.client.get(url))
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
        let v: Value = resp.json().await.map_err(|e| AdapterError::Backend(e.to_string()))?;
        let ids = v["ids"].as_array().ok_or_else(|| AdapterError::VectorNotFound(id.clone()))?;
        if ids.is_empty() {
            return Err(AdapterError::VectorNotFound(id.clone()));
        }
        let embeddings = v["embeddings"].as_array().and_then(|a| a.get(0));
        let vector: Vec<f32> = embeddings
            .and_then(|e| e.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_f64().map(|f| f as f32))
                    .collect()
            })
            .unwrap_or_default();
        let text = v["documents"]
            .as_array()
            .and_then(|a| a.get(0))
            .and_then(|d| d.as_str())
            .map(String::from);
        let metadata: Metadata = v["metadatas"]
            .as_array()
            .and_then(|a| a.get(0))
            .and_then(|m| serde_json::from_value(m.clone()).ok())
            .unwrap_or_default();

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
        let include = json!(["metadatas", "documents"]);
        let where_doc = Value::Null;
        let mut where_meta = Value::Null;
        if let Some(f) = filter {
            // Chroma distinguishes where_document (text) and where (metadata).
            // We route everything to `where` for now and let adapters be refined.
            where_meta = Self::to_chroma_filter(f);
        }
        let body = json!({
            "limit": pagination.limit,
            "offset": pagination.offset,
            "include": include,
            "where": where_meta,
            "where_document": where_doc,
        });
        let url = self.url(&format!(
            "collections/{}/get?tenant=default_tenant&database={}",
            collection, self.database
        ));
        let resp = self
            .auth(self.client.post(url).json(&body))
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
        let v: Value = resp.json().await.map_err(|e| AdapterError::Backend(e.to_string()))?;
        let ids = v["ids"].as_array().cloned().unwrap_or_default();
        let documents = v["documents"].as_array().cloned().unwrap_or_default();
        let metadatas = v["metadatas"].as_array().cloned().unwrap_or_default();

        let mut items = Vec::with_capacity(ids.len());
        for (i, id) in ids.iter().enumerate() {
            let id_str = id.as_str().unwrap_or("").to_string();
            let text = documents
                .get(i)
                .and_then(|d| d.as_str())
                .map(String::from);
            let metadata: Metadata = metadatas
                .get(i)
                .and_then(|m| serde_json::from_value(m.clone()).ok())
                .unwrap_or_default();
            items.push(VectorRecordSummary {
                id: id_str,
                text,
                metadata,
            });
        }

        let total = self
            .get_collection(collection)
            .await
            .map(|c| c.vector_count)
            .unwrap_or(items.len() as u64);

        Ok(Page {
            items,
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
        let url = self.url(&format!(
            "collections/{}/delete?tenant=default_tenant&database={}",
            collection, self.database
        ));
        let resp = self
            .auth(self.client.post(url).json(&body))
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

    async fn delete_by_filter(
        &self,
        collection: &str,
        filter: &FilterExpr,
    ) -> Result<u64, AdapterError> {
        let body = json!({ "where": Self::to_chroma_filter(filter) });
        let url = self.url(&format!(
            "collections/{}/delete?tenant=default_tenant&database={}",
            collection, self.database
        ));
        let resp = self
            .auth(self.client.post(url).json(&body))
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
        // Chroma doesn't return count on delete — return 0 as unknown.
        Ok(0)
    }

    async fn search(
        &self,
        collection: &str,
        vector: &[f32],
        top_k: u32,
        filter: Option<&FilterExpr>,
    ) -> Result<Vec<SearchResult>, AdapterError> {
        let emb = Value::Array(
            vector
                .iter()
                .map(|f| Value::from(*f as f64))
                .collect(),
        );
        let mut body = json!({
            "query_embeddings": [emb],
            "n_results": top_k,
            "include": ["metadatas", "documents", "distances"],
        });
        if let Some(f) = filter {
            body["where"] = Self::to_chroma_filter(f);
        }
        let url = self.url(&format!(
            "collections/{}/query?tenant=default_tenant&database={}",
            collection, self.database
        ));
        let resp = self
            .auth(self.client.post(url).json(&body))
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
        let v: Value = resp.json().await.map_err(|e| AdapterError::Backend(e.to_string()))?;
        let ids = v["ids"].as_array().and_then(|a| a.first()).cloned().unwrap_or(Value::Null);
        let dists = v["distances"].as_array().and_then(|a| a.first()).cloned().unwrap_or(Value::Null);
        let docs = v["documents"].as_array().and_then(|a| a.first()).cloned().unwrap_or(Value::Null);
        let metas = v["metadatas"].as_array().and_then(|a| a.first()).cloned().unwrap_or(Value::Null);

        let ids = ids.as_array().cloned().unwrap_or_default();
        let dists = dists.as_array().cloned().unwrap_or_default();
        let docs = docs.as_array().cloned().unwrap_or_default();
        let metas = metas.as_array().cloned().unwrap_or_default();

        let mut results = Vec::with_capacity(ids.len());
        for (i, id) in ids.iter().enumerate() {
            let id_str = id.as_str().unwrap_or("").to_string();
            let score = dists
                .get(i)
                .and_then(|d| d.as_f64())
                .map(|d| 1.0 - d as f32) // Chroma returns distance, invert to similarity
                .unwrap_or(0.0);
            let text = docs.get(i).and_then(|d| d.as_str()).map(String::from);
            let metadata: Metadata = metas
                .get(i)
                .and_then(|m| serde_json::from_value(m.clone()).ok())
                .unwrap_or_default();
            results.push(SearchResult {
                id: id_str,
                score,
                text,
                metadata,
            });
        }
        Ok(results)
    }
}
