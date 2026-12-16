//! Qdrant adapter — talks to the official REST API (v1).
//!
//! Docs: <https://qdrant.tech/documentation/guides/search/>

use crate::adapter::{AdapterError, AdapterFactory, VectorAdapter};
use crate::capabilities::AdapterCapabilities;
use crate::filter::{FilterExpr, FilterOp};
use crate::types::*;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

pub struct QdrantFactory;

#[async_trait]
impl AdapterFactory for QdrantFactory {
    fn name(&self) -> &'static str {
        "qdrant"
    }
    fn display_name(&self) -> &'static str {
        "Qdrant"
    }
    async fn build(
        &self,
        config: &ConnectionConfig,
    ) -> Result<Arc<dyn VectorAdapter>, AdapterError> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        // Qdrant 的 REST API 没有 /v1 前缀，全部挂在根路径下。
        // 这里兼容用户误填的 ".../v1"，避免再次出现 404。
        let mut uri = config.uri.trim_end_matches('/').to_string();
        if let Some(stripped) = uri.strip_suffix("/v1") {
            uri = stripped.trim_end_matches('/').to_string();
        }
        Ok(Arc::new(QdrantAdapter {
            base_url: uri,
            api_key: config.api_key.clone(),
            client,
        }))
    }
}

pub struct QdrantAdapter {
    base_url: String,
    api_key: Option<String>,
    client: reqwest::Client,
}

impl QdrantAdapter {
    fn url(&self, path: &str) -> String {
        format!("{}/{}", self.base_url.trim_end_matches('/'), path.trim_start_matches('/'))
    }

    fn auth(&self, mut req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some(k) = &self.api_key {
            req = req.header("api-key", k);
        }
        req
    }

    /// Qdrant 的点 ID 可能是数字也可能是 UUID 字符串，统一转成字符串展示。
    fn id_to_string(v: &Value) -> String {
        match v {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        }
    }

    /// 回写时还原成 Qdrant 期望的类型：纯数字用 Number，其它用 String。
    fn id_to_json(id: &str) -> Value {
        match id.parse::<u64>() {
            Ok(n) => Value::Number(n.into()),
            Err(_) => Value::String(id.to_string()),
        }
    }

    /// 从 payload 中拆出正文和元数据。
    /// 兼容两种约定：常规的 `text` 字段，以及本应用写入的 `_text` 字段。
    fn split_payload(payload: Value) -> (Option<String>, Metadata) {
        let text = payload
            .get("text")
            .and_then(|v| v.as_str())
            .or_else(|| payload.get("_text").and_then(|v| v.as_str()))
            .map(String::from);

        let mut metadata = HashMap::new();
        if let Value::Object(o) = payload {
            for (k, v) in o {
                if k == "text" || k == "_text" {
                    continue;
                }
                metadata.insert(k, v);
            }
        }
        (text, metadata)
    }

    /// Translate our filter tree to Qdrant's `must`/`should`/`must_not` format.
    fn to_qdrant_filter(expr: &FilterExpr) -> Value {
        match expr {
            FilterExpr::And { conditions } => json!({
                "must": conditions.iter().map(Self::to_qdrant_condition).collect::<Vec<_>>()
            }),
            FilterExpr::Or { conditions } => json!({
                "should": conditions.iter().map(Self::to_qdrant_condition).collect::<Vec<_>>()
            }),
            FilterExpr::Not { condition } => json!({
                "must_not": [Self::to_qdrant_condition(condition)]
            }),
            FilterExpr::Condition { .. } => json!({
                "must": [Self::to_qdrant_condition(expr)]
            }),
        }
    }

    fn to_qdrant_condition(expr: &FilterExpr) -> Value {
        match expr {
            FilterExpr::Condition { field, op, operand } => {
                let field_path = field; // Qdrant supports nested fields with dots
                match op {
                    FilterOp::Eq => json!({ "key": field_path, "match": { "value": operand } }),
                    FilterOp::Neq => json!({ "key": field_path, "match": { "except": [operand] } }),
                    FilterOp::Gt => json!({ "key": field_path, "range": { "gt": operand } }),
                    FilterOp::Gte => json!({ "key": field_path, "range": { "gte": operand } }),
                    FilterOp::Lt => json!({ "key": field_path, "range": { "lt": operand } }),
                    FilterOp::Lte => json!({ "key": field_path, "range": { "lte": operand } }),
                    FilterOp::In => json!({ "key": field_path, "match": { "any": operand } }),
                    FilterOp::Nin => json!({ "key": field_path, "match": { "except": operand } }),
                    FilterOp::Contains => json!({ "key": field_path, "match": { "text": operand } }),
                    FilterOp::Exists => json!({ "key": field_path, "is_empty": { } }),
                    _ => json!({ "key": field_path, "match": { "value": operand } }),
                }
            }
            _ => json!({ "is_empty": {} }),
        }
    }

    fn metric_name(m: DistanceMetric) -> &'static str {
        match m {
            DistanceMetric::Cosine => "Cosine",
            DistanceMetric::Euclidean => "Euclid",
            DistanceMetric::DotProduct => "Dot",
            DistanceMetric::Manhattan => "Manhattan",
            _ => "Cosine",
        }
    }
}

#[async_trait]
impl VectorAdapter for QdrantAdapter {
    fn adapter_name(&self) -> &'static str {
        "qdrant"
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

    async fn health_check(&self) -> Result<HealthCheck, AdapterError> {
        let start = Instant::now();
        let resp = self
            .auth(self.client.get(self.url("collections")))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        let latency = start.elapsed().as_millis() as u64;
        let status = resp.status();
        let ok = status.is_success();
        // 失败时把状态码和响应体带回去，便于用户判断是路径、鉴权还是版本问题。
        let message = if ok {
            None
        } else {
            let body = resp.text().await.unwrap_or_default();
            let body = body.trim();
            let body = if body.len() > 300 { &body[..300] } else { body };
            Some(format!("{status} {body}"))
        };
        Ok(HealthCheck {
            ok,
            latency_ms: latency,
            version: if ok { Some("qdrant".to_string()) } else { None },
            message,
        })
    }

    async fn list_collections(&self) -> Result<Vec<Collection>, AdapterError> {
        let resp = self
            .auth(self.client.get(self.url("collections")))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        let v: Value = resp
            .json()
            .await
            .map_err(|e| AdapterError::Backend(e.to_string()))?;
        let cols = v["result"]["collections"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mut out = Vec::with_capacity(cols.len());
        for c in cols {
            let name = c["name"].as_str().unwrap_or("").to_string();
            // Fetch full info for each to get vector count/dim
            let full = self.get_collection(&name).await.unwrap_or(Collection {
                id: name.clone(),
                name: name.clone(),
                description: None,
                vector_dimension: None,
                distance_metric: DistanceMetric::Unknown,
                vector_count: 0,
                created_at: None,
                updated_at: None,
                extra: c,
            });
            out.push(full);
        }
        Ok(out)
    }

    async fn create_collection(
        &self,
        name: &str,
        dimension: Option<u32>,
        metric: Option<DistanceMetric>,
    ) -> Result<Collection, AdapterError> {
        let dim = dimension.ok_or_else(|| {
            AdapterError::InvalidInput("Qdrant requires vector dimension".to_string())
        })?;
        let metric = metric.unwrap_or(DistanceMetric::Cosine);
        let body = json!({
            "vectors": {
                "size": dim,
                "distance": Self::metric_name(metric)
            }
        });
        let resp = self
            .auth(self.client.put(self.url(&format!("collections/{name}"))).json(&body))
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
            distance_metric: metric,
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
        let result = &v["result"];
        let vectors_cfg = &result["config"]["params"]["vectors"];
        // 单向量集合的 vectors 是 {size, distance}；
        // 命名向量集合则是 {"name": {size, distance}, ...}，这里取第一个。
        let (dim, distance) = if vectors_cfg["size"].is_number() {
            (
                vectors_cfg["size"].as_u64(),
                vectors_cfg["distance"].as_str().map(String::from),
            )
        } else {
            let first = vectors_cfg.as_object().and_then(|o| o.values().next());
            (
                first.and_then(|f| f["size"].as_u64()),
                first.and_then(|f| f["distance"].as_str()).map(String::from),
            )
        };
        let dim = dim.map(|d| d as u32);
        let metric = distance
            .as_deref()
            .map(|s| match s {
                "Cosine" => DistanceMetric::Cosine,
                "Euclid" => DistanceMetric::Euclidean,
                "Dot" => DistanceMetric::DotProduct,
                "Manhattan" => DistanceMetric::Manhattan,
                _ => DistanceMetric::Unknown,
            })
            .unwrap_or(DistanceMetric::Unknown);

        Ok(Collection {
            id: name.to_string(),
            name: name.to_string(),
            description: None,
            vector_dimension: dim,
            distance_metric: metric,
            vector_count: result["points_count"].as_u64().unwrap_or(0),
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
        let points: Vec<Value> = records
            .iter()
            .map(|r| {
                let payload = serde_json::to_value(&r.metadata).unwrap_or(Value::Object(Default::default()));
                let mut payload = match payload {
                    Value::Object(o) => o,
                    _ => serde_json::Map::new(),
                };
                if let Some(t) = &r.text {
                    payload.insert("_text".to_string(), Value::String(t.clone()));
                }
                json!({
                    "id": r.id,
                    "vector": r.vector,
                    "payload": payload,
                })
            })
            .collect();
        let body = json!({ "points": points });
        let resp = self
            .auth(self.client.put(self.url(&format!("collections/{collection}/points"))).json(&body))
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
            .auth(self.client.get(self.url(&format!("collections/{collection}/points/{id}"))))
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
        let result = &v["result"];
        let vector: Vec<f32> = result["vector"]
            .as_array()
            .map(|arr| arr.iter().filter_map(|x| x.as_f64().map(|f| f as f32)).collect())
            .unwrap_or_default();
        let payload = result["payload"].clone();
        let (text, metadata) = Self::split_payload(payload);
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
        // Qdrant 的 scroll 用「游标」而不是数字偏移，因此这里多取一些点，
        // 再在本地跳过 offset 条，保证统一接口的 offset/limit 语义一致。
        let need = pagination.offset.saturating_add(pagination.limit).min(10_000);
        let mut body = json!({
            "limit": need,
            "with_payload": true,
            "with_vector": false,
        });
        if let Some(f) = filter {
            if !f.is_match_all() {
                body["filter"] = Self::to_qdrant_filter(f);
            }
        }
        let resp = self
            .auth(self.client.post(self.url(&format!("collections/{collection}/points/scroll"))).json(&body))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(AdapterError::Backend(format!("{status} {text}")));
        }
        let v: Value = resp
            .json()
            .await
            .map_err(|e| AdapterError::Backend(e.to_string()))?;
        let points = v["result"]["points"].as_array().cloned().unwrap_or_default();
        let mut items = Vec::with_capacity(points.len());
        for p in points
            .iter()
            .skip(pagination.offset as usize)
            .take(pagination.limit as usize)
        {
            let id = Self::id_to_string(&p["id"]);
            let (text, metadata) = Self::split_payload(p["payload"].clone());
            items.push(VectorRecordSummary { id, text, metadata });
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
        // 删除接口的字段名是 "points"（值即 ID 列表），数字 ID 需保持数字类型。
        let json_ids: Vec<Value> = ids.iter().map(|id| Self::id_to_json(id)).collect();
        let body = json!({
            "points": json_ids
        });
        let resp = self
            .auth(self.client.post(self.url(&format!("collections/{collection}/points/delete"))).json(&body))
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
        let body = json!({
            "points": { "filter": Self::to_qdrant_filter(filter) }
        });
        let resp = self
            .auth(self.client.post(self.url(&format!("collections/{collection}/points/delete"))).json(&body))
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
        Ok(0)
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
            "limit": top_k,
            "with_payload": true,
        });
        if let Some(f) = filter {
            if !f.is_match_all() {
                body["filter"] = Self::to_qdrant_filter(f);
            }
        }
        let resp = self
            .auth(self.client.post(self.url(&format!("collections/{collection}/points/search"))).json(&body))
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
        let points = v["result"].as_array().cloned().unwrap_or_default();
        let mut results = Vec::with_capacity(points.len());
        for p in points {
            let id = Self::id_to_string(&p["id"]);
            let score = p["score"].as_f64().unwrap_or(0.0) as f32;
            let (text, metadata) = Self::split_payload(p["payload"].clone());
            results.push(SearchResult {
                id,
                score,
                text,
                metadata,
            });
        }
        Ok(results)
    }
}
