//! ChromaDB adapter — supports both the v2 API (Chroma 0.6+/1.x) and the
//! legacy v1 API (<= 0.5), negotiated automatically at connect time.
//!
//! Chroma 1.0 removed v1 entirely, answering `/api/v1/*` with
//! `{"error":"Unimplemented","message":"The v1 API is deprecated..."}`.
//!
//! Differences that matter:
//! - v2 paths are `/api/v2/tenants/{tenant}/databases/{database}/collections`
//! - v2 collection-scoped operations address collections by **id**, not name
//!   (names return 400), except `DELETE`, which takes the **name**
//! - v2 expresses distance via `configuration.hnsw.space` instead of the
//!   `hnsw:space` metadata key
//!
//! Docs: <https://docs.trychroma.com/reference>

use crate::adapter::{AdapterError, AdapterFactory, VectorAdapter};
use crate::capabilities::AdapterCapabilities;
use crate::filter::{FilterExpr, FilterOp};
use crate::types::*;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::OnceCell;

pub struct ChromaFactory;

/// Users often paste a full API URL (`http://host:8000/api/v1`). Strip the
/// version suffix so path building is identical in both api modes.
fn normalize_base(uri: &str) -> String {
    let trimmed = uri.trim().trim_end_matches('/');
    for suffix in ["/api/v2", "/api/v1", "/v2", "/v1"] {
        if let Some(stripped) = trimmed.strip_suffix(suffix) {
            return stripped.trim_end_matches('/').to_string();
        }
    }
    trimmed.to_string()
}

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
            base_url: normalize_base(&config.uri),
            api_key: config.api_key.clone(),
            tenant: "default_tenant".to_string(),
            database: config
                .database
                .clone()
                .unwrap_or_else(|| "default_database".to_string()),
            client,
            mode: OnceCell::new(),
            coll_ids: parking_lot::RwLock::new(HashMap::new()),
        }))
    }
}

/// Which Chroma HTTP API the server speaks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ApiMode {
    V1,
    V2,
}

pub struct ChromaAdapter {
    base_url: String,
    api_key: Option<String>,
    tenant: String,
    database: String,
    client: reqwest::Client,
    mode: OnceCell<ApiMode>,
    /// collection name -> collection id, filled lazily from `list` (v2 only)
    coll_ids: parking_lot::RwLock<HashMap<String, String>>,
}

impl ChromaAdapter {
    fn auth(&self, mut req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some(k) = &self.api_key {
            req = req.header("X-Api-Key", k);
        }
        req
    }

    fn v1_url(&self, path: &str) -> String {
        format!("{}/api/v1/{}", self.base_url, path.trim_start_matches('/'))
    }

    fn v2_root(&self) -> String {
        format!(
            "{}/api/v2/tenants/{}/databases/{}",
            self.base_url, self.tenant, self.database
        )
    }

    /// Probe `/api/v2/heartbeat` once; fall back to v1 for older servers.
    async fn mode(&self) -> ApiMode {
        *self
            .mode
            .get_or_init(|| async {
                let v2 = format!("{}/api/v2/heartbeat", self.base_url);
                if let Ok(r) = self.auth(self.client.get(&v2)).send().await {
                    if r.status().is_success() {
                        return ApiMode::V2;
                    }
                }
                let v1 = self.v1_url("heartbeat");
                if let Ok(r) = self.auth(self.client.get(&v1)).send().await {
                    if r.status().is_success() {
                        return ApiMode::V1;
                    }
                }
                // Neither answered: assume modern and let the real error surface.
                ApiMode::V2
            })
            .await
    }

    /// URL of the collection *list* endpoint (also used for create).
    async fn collections_url(&self) -> String {
        match self.mode().await {
            ApiMode::V2 => format!("{}/collections", self.v2_root()),
            ApiMode::V1 => self.v1_url(&format!(
                "collections?tenant={}&database={}",
                self.tenant, self.database
            )),
        }
    }

    /// Resolve a collection name to the id expected by v2 paths.
    async fn coll_id(&self, name: &str) -> Result<String, AdapterError> {
        if let Some(id) = self.coll_ids.read().get(name) {
            return Ok(id.clone());
        }
        self.refresh_coll_ids().await?;
        self.coll_ids
            .read()
            .get(name)
            .cloned()
            .ok_or_else(|| AdapterError::CollectionNotFound(name.to_string()))
    }

    async fn refresh_coll_ids(&self) -> Result<(), AdapterError> {
        let url = self.collections_url().await;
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
        let data: Vec<Value> = resp
            .json()
            .await
            .map_err(|e| AdapterError::Backend(e.to_string()))?;
        let mut map = self.coll_ids.write();
        map.clear();
        for v in data {
            if let (Some(name), Some(id)) = (v["name"].as_str(), v["id"].as_str()) {
                map.insert(name.to_string(), id.to_string());
            }
        }
        Ok(())
    }

    /// URL for an operation scoped to a single collection, e.g. `query`.
    async fn scoped_url(&self, collection: &str, action: &str) -> Result<String, AdapterError> {
        match self.mode().await {
            ApiMode::V2 => {
                let id = self.coll_id(collection).await?;
                Ok(format!("{}/collections/{}/{}", self.v2_root(), id, action))
            }
            ApiMode::V1 => Ok(self.v1_url(&format!(
                "collections/{}/{}?tenant={}&database={}",
                collection, action, self.tenant, self.database
            ))),
        }
    }

    /// Chroma reports a distance; the console shows similarity.
    fn metric_space(metric: Option<DistanceMetric>) -> &'static str {
        match metric {
            Some(DistanceMetric::Euclidean) => "l2",
            Some(DistanceMetric::DotProduct) => "ip",
            _ => "cosine",
        }
    }

    fn parse_metric(v: &Value) -> DistanceMetric {
        let space = v["configuration_json"]["hnsw"]["space"]
            .as_str()
            .or_else(|| v["metadata"]["hnsw:space"].as_str())
            .unwrap_or("cosine");
        match space {
            "l2" => DistanceMetric::Euclidean,
            "ip" => DistanceMetric::DotProduct,
            _ => DistanceMetric::Cosine,
        }
    }

    /// Server version, reported verbatim by `/api/v2/version` (a JSON string).
    async fn fetch_version(&self) -> Option<String> {
        let url = format!("{}/api/v2/version", self.base_url);
        let resp = self.auth(self.client.get(&url)).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let v: Value = resp.json().await.ok()?;
        v.as_str().map(String::from)
    }

    /// Vector count of one collection. `/count` returns a bare number, not JSON.
    async fn count_of(&self, collection: &str) -> Result<u64, AdapterError> {
        let url = self.scoped_url(collection, "count").await?;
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
        Ok(resp
            .text()
            .await
            .unwrap_or_default()
            .trim()
            .parse::<u64>()
            .unwrap_or(0))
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
        let mode = self.mode().await;
        let url = match mode {
            ApiMode::V2 => format!("{}/api/v2/heartbeat", self.base_url),
            ApiMode::V1 => self.v1_url("heartbeat"),
        };
        match self.auth(self.client.get(&url)).send().await {
            Ok(r) => {
                let latency = start.elapsed().as_millis() as u64;
                if r.status().is_success() {
                    let version = if mode == ApiMode::V2 {
                        self.fetch_version().await
                    } else {
                        None
                    };
                    Ok(HealthCheck {
                        ok: true,
                        latency_ms: latency,
                        version,
                        message: Some(format!("api v{}", if mode == ApiMode::V2 { 2 } else { 1 })),
                    })
                } else {
                    Ok(HealthCheck {
                        ok: false,
                        latency_ms: latency,
                        version: None,
                        message: Some(format!(
                            "{} {}",
                            r.status(),
                            r.text().await.unwrap_or_default()
                        )),
                    })
                }
            }
            Err(e) => Err(AdapterError::ConnectionFailed(e.to_string())),
        }
    }

    async fn list_collections(&self) -> Result<Vec<Collection>, AdapterError> {
        let url = self.collections_url().await;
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

        // Keep the name -> id cache warm; v2 paths need ids.
        {
            let mut ids = self.coll_ids.write();
            ids.clear();
            for v in &data {
                if let (Some(name), Some(id)) = (v["name"].as_str(), v["id"].as_str()) {
                    ids.insert(name.to_string(), id.to_string());
                }
            }
        }

        let mut collections: Vec<Collection> = data
            .into_iter()
            .map(|v| {
                let name = v["name"].as_str().unwrap_or("").to_string();
                let id = v["id"].as_str().unwrap_or(&name).to_string();
                let count = v["count"].as_u64().unwrap_or(0);
                Collection {
                    id,
                    name,
                    description: v["metadata"]["description"].as_str().map(String::from),
                    // v2 reports the dimension directly; v1 does not.
                    vector_dimension: v["dimension"]
                        .as_u64()
                        .map(|d| d as u32)
                        .filter(|d| *d > 0),
                    distance_metric: Self::parse_metric(&v),
                    vector_count: count,
                    created_at: None,
                    updated_at: None,
                    extra: v,
                }
            })
            .collect();

        // The v2 list payload no longer carries `count`; ask per collection so
        // the audit view shows real sizes instead of zeroes.
        if self.mode().await == ApiMode::V2 {
            for c in collections.iter_mut() {
                if let Ok(n) = self.count_of(&c.name).await {
                    c.vector_count = n;
                }
            }
        }
        Ok(collections)
    }

    async fn create_collection(
        &self,
        name: &str,
        dimension: Option<u32>,
        metric: Option<DistanceMetric>,
    ) -> Result<Collection, AdapterError> {
        let space = Self::metric_space(metric);
        // v2 moved the distance setting from the `hnsw:space` metadata key to
        // `configuration.hnsw.space`. Send it explicitly in both modes so the
        // server never silently falls back to its default (l2).
        let body = match self.mode().await {
            ApiMode::V2 => json!({
                "name": name,
                "get_or_create": false,
                "configuration": { "hnsw": { "space": space } },
            }),
            ApiMode::V1 => {
                let mut metadata = HashMap::new();
                metadata.insert("hnsw:space".to_string(), Value::String(space.to_string()));
                json!({
                    "name": name,
                    "get_or_create": false,
                    "metadata": metadata,
                })
            }
        };
        let url = self.collections_url().await;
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
        let id = v["id"].as_str().unwrap_or(name).to_string();
        // Freshly created collections need an id for every later v2 call.
        self.coll_ids.write().insert(name.to_string(), id.clone());
        Ok(Collection {
            id,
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
        // v2 deletes collections by **name**; passing the id returns 404.
        let url = match self.mode().await {
            ApiMode::V2 => format!("{}/collections/{}", self.v2_root(), name),
            ApiMode::V1 => self.v1_url(&format!(
                "collections/{}?tenant={}&database={}",
                name, self.tenant, self.database
            )),
        };
        let resp = self
            .auth(self.client.delete(url))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        if !resp.status().is_success() {
            if resp.status() == 404 {
                return Err(AdapterError::CollectionNotFound(name.to_string()));
            }
            return Err(AdapterError::Backend(format!(
                "{} {}",
                resp.status(),
                resp.text().await.unwrap_or_default()
            )));
        }
        self.coll_ids.write().remove(name);
        Ok(())
    }

    async fn get_collection(&self, name: &str) -> Result<Collection, AdapterError> {
        match self.mode().await {
            // v2 has no "get one by name" endpoint; list and match instead.
            ApiMode::V2 => {
                let found = self
                    .list_collections()
                    .await?
                    .into_iter()
                    .find(|c| c.name == name)
                    .ok_or_else(|| AdapterError::CollectionNotFound(name.to_string()))?;
                let count = self.count_of(name).await.unwrap_or(found.vector_count);
                Ok(Collection {
                    vector_count: count,
                    ..found
                })
            }
            ApiMode::V1 => {
                let url = self.v1_url(&format!(
                    "collections/{}?tenant={}&database={}",
                    name, self.tenant, self.database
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
                let v: Value = resp
                    .json()
                    .await
                    .map_err(|e| AdapterError::Backend(e.to_string()))?;
                Ok(Collection {
                    id: v["id"].as_str().unwrap_or(name).to_string(),
                    name: name.to_string(),
                    description: None,
                    vector_dimension: v["dimension"]
                        .as_u64()
                        .map(|d| d as u32)
                        .filter(|d| *d > 0),
                    distance_metric: Self::parse_metric(&v),
                    vector_count: v["count"].as_u64().unwrap_or(0),
                    created_at: None,
                    updated_at: None,
                    extra: v,
                })
            }
        }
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
        let url = self.scoped_url(collection, "upsert").await?;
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
        // Both api versions accept `POST /get` with a JSON body; v1 also
        // accepted the query-string form, which broke on ids containing quotes.
        let url = self.scoped_url(collection, "get").await?;
        let body = json!({
            "ids": [id],
            "include": ["embeddings", "metadatas", "documents"],
        });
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
        let mut body = json!({
            "limit": pagination.limit,
            "offset": pagination.offset,
            "include": ["metadatas", "documents"],
        });
        if let Some(f) = filter {
            // Chroma splits text filters (`where_document`) from metadata
            // filters (`where`); the DSL only addresses metadata today.
            body["where"] = Self::to_chroma_filter(f);
        }
        let url = self.scoped_url(collection, "get").await?;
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

        // `/get` does not report a total, so ask `/count` separately.
        let total = self
            .count_of(collection)
            .await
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
        let url = self.scoped_url(collection, "delete").await?;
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
        let url = self.scoped_url(collection, "delete").await?;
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
        let url = self.scoped_url(collection, "query").await?;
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
