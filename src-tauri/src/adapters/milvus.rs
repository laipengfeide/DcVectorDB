//! Milvus adapter — uses the Milvus RESTful API (v2.4+).
//!
//! Docs: <https://milvus.io/docs/restful-api.md>

use crate::adapter::{AdapterError, AdapterFactory, VectorAdapter};
use crate::capabilities::AdapterCapabilities;
use crate::filter::{FilterExpr, FilterOp};
use crate::types::*;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

pub struct MilvusFactory;

/// Milvus' REST gateway lives under `/v2/vectordb`. A pasted URL often already
/// contains that prefix (or the removed `/api/v1`), so strip known suffixes to
/// avoid doubling them.
fn normalize_base(uri: &str) -> String {
    let trimmed = uri.trim().trim_end_matches('/');
    for suffix in ["/v2/vectordb", "/api/v1", "/api/v2", "/v2", "/v1"] {
        if let Some(stripped) = trimmed.strip_suffix(suffix) {
            return stripped.trim_end_matches('/').to_string();
        }
    }
    trimmed.to_string()
}

#[async_trait]
impl AdapterFactory for MilvusFactory {
    fn name(&self) -> &'static str {
        "milvus"
    }
    fn display_name(&self) -> &'static str {
        "Milvus"
    }
    async fn build(
        &self,
        config: &ConnectionConfig,
    ) -> Result<Arc<dyn VectorAdapter>, AdapterError> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        Ok(Arc::new(MilvusAdapter {
            base_url: normalize_base(&config.uri),
            health_uri: config.health_uri.clone().map(|h| normalize_base(&h)),
            token: config.api_key.clone(),
            database: config
                .database
                .clone()
                .unwrap_or_else(|| "default".to_string()),
            client,
        }))
    }
}

pub struct MilvusAdapter {
    base_url: String,
    /// 健康检查地址；Milvus 的 /healthz 通常在 9091，业务 REST 接口在 19530。
    health_uri: Option<String>,
    token: Option<String>,
    database: String,
    client: reqwest::Client,
}

/// 把 URL 的端口替换成 `port`，主机与路径保持不变。
fn swap_port(uri: &str, port: u16) -> String {
    let base = uri.trim_end_matches('/');
    match base.find("://") {
        Some(idx) => {
            let (scheme, rest) = base.split_at(idx + 3);
            let (host_port, path) = match rest.find('/') {
                Some(i) => (&rest[..i], &rest[i..]),
                None => (rest, ""),
            };
            let host = host_port.split(':').next().unwrap_or(host_port);
            format!("{scheme}{host}:{port}{path}")
        }
        None => format!("{base}:{port}"),
    }
}

impl MilvusAdapter {
    fn url(&self, path: &str) -> String {
        format!("{}/v2/vectordb/{}", self.base_url.trim_end_matches('/'), path.trim_start_matches('/'))
    }

    fn auth(&self, mut req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some(t) = &self.token {
            req = req.header("Authorization", format!("Bearer {t}"));
        }
        req = req.header("DbName", &self.database);
        req
    }

    /// 把集合载入内存；未 load 的集合无法搜索。
    async fn load_collection(&self, name: &str) -> Result<(), AdapterError> {
        let resp = self
            .auth(
                self.client
                    .post(self.url("collections/load"))
                    .json(&json!({ "collectionName": name })),
            )
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        Self::parse(resp).await.map(|_| ())
    }

    async fn search_once(&self, body: &Value) -> Result<Value, AdapterError> {
        let resp = self
            .auth(self.client.post(self.url("entities/search")).json(body))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        Self::parse(resp).await
    }

    /// 把数据刷入存储。Milvus 是近实时的，写完立刻搜索可能什么都查不到，
    /// 导入完成后调用一次即可让结果立即可见。
    async fn flush_collection(&self, name: &str) -> Result<(), AdapterError> {
        let resp = self
            .auth(
                self.client
                    .post(self.url("collections/flush"))
                    .json(&json!({ "collectionName": name })),
            )
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        Self::parse(resp).await.map(|_| ())
    }

    /// 用 count(*) 取集合内的条目数，describe 本身不返回行数。
    async fn count_entities(&self, name: &str) -> Result<u64, AdapterError> {
        let resp = self
            .auth(
                self.client
                    .post(self.url("entities/query"))
                    .json(&json!({
                        "collectionName": name,
                        "filter": "",
                        "outputFields": ["count(*)"],
                    })),
            )
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        let v = Self::parse(resp).await?;
        Ok(v["data"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(|row| row["count(*)"].as_u64())
            .unwrap_or(0))
    }

    /// 解析 REST 响应。Milvus 用 `HTTP 200 + code != 0` 表示业务失败，只看
    /// 状态码会把「建集合失败」「写入失败」统统当成成功，所以这里必须校验 code。
    async fn parse(resp: reqwest::Response) -> Result<Value, AdapterError> {
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| AdapterError::Backend(e.to_string()))?;
        if text.trim() == "404 page not found" {
            return Err(AdapterError::Backend(
                "Milvus 业务接口不在这个端口：/v2/vectordb/* 返回 404。Milvus 通常把 REST API 放在 19530，\
                 而 /healthz 在 9091。请把连接地址改成 19530，健康检查地址填 9091。"
                    .to_string(),
            ));
        }
        let v: Value = serde_json::from_str(&text).map_err(|e| {
            AdapterError::Backend(format!("{status} 响应解析失败：{e}；正文：{text}"))
        })?;
        if let Some(code) = v["code"].as_i64() {
            if code != 0 {
                let msg = v["message"].as_str().unwrap_or("").trim();
                return Err(AdapterError::Backend(format!("Milvus {code}: {msg}")));
            }
        }
        if !status.is_success() {
            return Err(AdapterError::Backend(format!("{status} {text}")));
        }
        Ok(v)
    }

    /// Convert generic filter tree to Milvus' scalar filter expression
    /// — Milvus uses a SQL-like string (see `filter` param in search).
    fn to_milvus_expr(expr: &FilterExpr) -> String {
        match expr {
            FilterExpr::And { conditions } => {
                let parts: Vec<String> = conditions.iter().map(Self::to_milvus_expr).collect();
                if parts.is_empty() {
                    "1==1".to_string()
                } else {
                    format!("({})", parts.join(" && "))
                }
            }
            FilterExpr::Or { conditions } => {
                let parts: Vec<String> = conditions.iter().map(Self::to_milvus_expr).collect();
                if parts.is_empty() {
                    "1==0".to_string()
                } else {
                    format!("({})", parts.join(" || "))
                }
            }
            FilterExpr::Not { condition } => {
                format!("!({})", Self::to_milvus_expr(condition))
            }
            FilterExpr::Condition { field, op, operand } => {
                let val = match operand {
                    Value::String(s) => format!("\"{}\"", s.replace('"', "\\\"")),
                    Value::Number(n) => n.to_string(),
                    Value::Bool(b) => b.to_string(),
                    _ => "NULL".to_string(),
                };
                match op {
                    FilterOp::Eq => format!("{} == {}", field, val),
                    FilterOp::Neq => format!("{} != {}", field, val),
                    FilterOp::Gt => format!("{} > {}", field, val),
                    FilterOp::Gte => format!("{} >= {}", field, val),
                    FilterOp::Lt => format!("{} < {}", field, val),
                    FilterOp::Lte => format!("{} <= {}", field, val),
                    FilterOp::In => format!("{} in {}", field, val),
                    FilterOp::Nin => format!("{} not in {}", field, val),
                    FilterOp::Contains => format!("like({}, \"%{}%\")", field, val),
                    FilterOp::Exists => format!("{} != null", field),
                    _ => format!("{} == {}", field, val),
                }
            }
        }
    }

    fn metric_type(m: DistanceMetric) -> &'static str {
        match m {
            DistanceMetric::Cosine => "COSINE",
            DistanceMetric::Euclidean => "L2",
            DistanceMetric::DotProduct => "IP",
            DistanceMetric::Manhattan => "HAMMING",
            _ => "COSINE",
        }
    }
}

#[async_trait]
impl VectorAdapter for MilvusAdapter {
    fn adapter_name(&self) -> &'static str {
        "milvus"
    }

    fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities {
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
            requires_api_key: true,
            supports_multiple_databases: true,
        }
    }

    async fn health_check(&self) -> Result<HealthCheck, AdapterError> {
        let start = Instant::now();
        // Milvus 的端口分工不唯一：常见部署里 REST 业务接口在 19530，
        // /healthz 只在 9091 上有。依次尝试显式配置的地址、9091、业务地址。
        let mut bases: Vec<String> = Vec::new();
        if let Some(h) = &self.health_uri {
            bases.push(h.clone());
        }
        let alt = swap_port(&self.base_url, 9091);
        if alt != self.base_url {
            bases.push(alt);
        }
        bases.push(self.base_url.clone());

        let mut last = String::new();
        for base in &bases {
            for path in ["healthz", "health"] {
                let url = format!("{}/{path}", base.trim_end_matches('/'));
                let resp = self.auth(self.client.get(&url)).send().await;
                match resp {
                    Ok(r) => {
                        let status = r.status();
                        let body = r.text().await.unwrap_or_default();
                        if status.is_success() {
                            return Ok(HealthCheck {
                                ok: true,
                                latency_ms: start.elapsed().as_millis() as u64,
                                version: None,
                                message: Some(format!("{url} {}", body.trim())),
                            });
                        }
                        last = format!("{url} -> {status}");
                        if status.as_u16() != 404 {
                            break;
                        }
                    }
                    Err(e) => last = format!("{url} -> {e}"),
                }
            }
        }

        // 所有健康端点都不通时，退一步看业务接口：有些部署没暴露 /healthz，
        // 但 /v2/vectordb/* 可用，这同样说明服务是活的。
        let probe = self.url("collections/list");
        if let Ok(r) = self
            .auth(self.client.post(&probe))
            .json(&json!({}))
            .send()
            .await
        {
            let status = r.status();
            let body = r.text().await.unwrap_or_default();
            if status.is_success() && body.contains("\"code\":0") {
                return Ok(HealthCheck {
                    ok: true,
                    latency_ms: start.elapsed().as_millis() as u64,
                    version: None,
                    message: Some(format!("{probe} (rest api)")),
                });
            }
            last = format!("{probe} -> {status}");
        }

        Ok(HealthCheck {
            ok: false,
            latency_ms: start.elapsed().as_millis() as u64,
            version: None,
            message: Some(last),
        })
    }

    async fn list_collections(&self) -> Result<Vec<Collection>, AdapterError> {
        let body = json!({});
        let resp = self
            .auth(self.client.post(self.url("collections/list")).json(&body))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        let v: Value = Self::parse(resp).await?;
        // 2.6 返回 data: ["a","b"]，早期版本返回 data: {"collectionNames":[...]}
        let names: Vec<String> = match v["data"].as_array() {
            Some(arr) => arr
                .iter()
                .filter_map(|n| n.as_str().map(String::from))
                .collect(),
            None => v["data"]["collectionNames"]
                .as_array()
                .map(|v| v.as_slice())
                .unwrap_or(&[])
                .iter()
                .filter_map(|n| n.as_str().map(String::from))
                .collect(),
        };
        let mut out = Vec::with_capacity(names.len());
        for name in names {
            // Fetch each — best effort
            if let Ok(c) = self.get_collection(&name).await {
                out.push(c);
            } else {
                out.push(Collection {
                    id: name.clone(),
                    name: name.clone(),
                    description: None,
                    vector_dimension: None,
                    distance_metric: DistanceMetric::Unknown,
                    vector_count: 0,
                    created_at: None,
                    updated_at: None,
                    extra: Value::Null,
                });
            }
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
            AdapterError::InvalidInput("Milvus requires vector dimension".to_string())
        })?;
        let metric = metric.unwrap_or(DistanceMetric::Cosine);

        // Minimal schema: id (INT64 or VARCHAR), vector (FLOAT_VECTOR), text/metadata via dynamic fields.
        let schema = json!({
            "autoId": false,
            "enableDynamicField": true,
            "fields": [
                {
                    "fieldName": "id",
                    "dataType": "VarChar",
                    "elementTypeParams": { "max_length": 65535 },
                    "isPrimary": true
                },
                {
                    "fieldName": "vector",
                    "dataType": "FloatVector",
                    "elementTypeParams": { "dim": dim }
                }
            ]
        });
        let body = json!({
            "collectionName": name,
            "schema": schema,
            "indexParams": [{
                "metricType": Self::metric_type(metric),
                "fieldName": "vector",
                "indexName": "vector_idx",
                "params": { "index_type": "IVF_FLAT", "nlist": 1024 }
            }]
        });
        let resp = self
            .auth(self.client.post(self.url("collections/create")).json(&body))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        match Self::parse(resp).await {
            Ok(_) => {}
            Err(AdapterError::Backend(msg)) if msg.contains("already exist") => {
                return Err(AdapterError::CollectionAlreadyExists(name.to_string()))
            }
            Err(e) => return Err(e),
        }
        // 新建集合默认未 load，先载入内存，否则紧接着的写入/搜索会被拒绝
        let _ = self.load_collection(name).await;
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
        let body = json!({ "collectionName": name });
        let resp = self
            .auth(self.client.post(self.url("collections/drop")).json(&body))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        Self::parse(resp).await?;
        Ok(())
    }

    async fn get_collection(&self, name: &str) -> Result<Collection, AdapterError> {
        let body = json!({ "collectionName": name });
        let resp = self
            .auth(self.client.post(self.url("collections/describe")).json(&body))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        if resp.status() == 404 {
            return Err(AdapterError::CollectionNotFound(name.to_string()));
        }
        let v: Value = Self::parse(resp).await?;
        let schema = &v["data"]["schema"];
        let fields = v["data"]["fields"]
            .as_array()
            .or_else(|| schema["fields"].as_array());
        let dim = fields
            .and_then(|fields| fields.iter().find(|f| f["name"].as_str() == Some("vector")))
            .and_then(|f| {
                // 新版本把 dim 放在 params: [{key:"dim", value:"3"}]（字符串）
                if let Some(params) = f["params"].as_array() {
                    return params
                        .iter()
                        .find(|p| p["key"].as_str() == Some("dim"))
                        .and_then(|p| p["value"].as_str())
                        .and_then(|s| s.parse::<u32>().ok());
                }
                let d = &f["elementTypeParams"]["dim"];
                d.as_u64()
                    .or_else(|| d.as_str().and_then(|s| s.parse::<u64>().ok()))
                    .map(|d| d as u32)
            });
        let metric = v["data"]["indexes"]
            .as_array()
            .and_then(|idxs| {
                idxs.first()
                    .and_then(|i| i["metricType"].as_str())
                    .map(|s| match s {
                        "COSINE" => DistanceMetric::Cosine,
                        "L2" => DistanceMetric::Euclidean,
                        "IP" => DistanceMetric::DotProduct,
                        _ => DistanceMetric::Unknown,
                    })
            })
            .unwrap_or(DistanceMetric::Unknown);
        // describe 不返回行数，单独查一次 count(*)（失败就当 0）
        let count = self.count_entities(name).await.unwrap_or(0);
        Ok(Collection {
            id: name.to_string(),
            name: name.to_string(),
            description: v["data"]["description"].as_str().map(String::from),
            vector_dimension: dim,
            distance_metric: metric,
            vector_count: count,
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
        let mut data = Vec::with_capacity(records.len());
        for r in &records {
            let mut row = json!({
                "id": r.id,
                "vector": r.vector,
            });
            if let Some(t) = &r.text {
                row["text"] = Value::String(t.clone());
            }
            for (k, v) in &r.metadata {
                row[k] = v.clone();
            }
            data.push(row);
        }
        let body = json!({
            "collectionName": collection,
            "data": data,
        });
        let resp = self
            .auth(self.client.post(self.url("entities/insert")).json(&body))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        Self::parse(resp).await?;
        let _ = self.flush_collection(collection).await;
        Ok(records.len() as u64)
    }

    async fn get(
        &self,
        collection: &str,
        id: &VectorId,
    ) -> Result<VectorRecord, AdapterError> {
        let body = json!({
            "collectionName": collection,
            "filter": format!("id == \"{}\"", id),
            "outputFields": ["id", "vector", "text"],
        });
        let resp = self
            .auth(self.client.post(self.url("entities/query")).json(&body))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        let v: Value = Self::parse(resp).await?;
        let rows = v["data"].as_array().cloned().unwrap_or_default();
        let row = rows.first().ok_or_else(|| AdapterError::VectorNotFound(id.clone()))?;
        let vector: Vec<f32> = row["vector"]
            .as_array()
            .map(|arr| arr.iter().filter_map(|x| x.as_f64().map(|f| f as f32)).collect())
            .unwrap_or_default();
        let text = row["text"].as_str().map(String::from);
        let mut metadata: Metadata = HashMap::new();
        for (k, v) in row.as_object().unwrap_or(&serde_json::Map::new()) {
            if k != "id" && k != "vector" && k != "text" {
                metadata.insert(k.clone(), v.clone());
            }
        }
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
            "collectionName": collection,
            "outputFields": ["id", "text"],
            "limit": pagination.limit,
            "offset": pagination.offset,
        });
        // 与 search 同理：空过滤条件、"1==1" 都会让 Milvus 的 FilterBitsNode 报错
        if let Some(f) = filter {
            body["filter"] = json!(Self::to_milvus_expr(f));
        }
        let resp = self
            .auth(self.client.post(self.url("entities/query")).json(&body))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        let v: Value = Self::parse(resp).await?;
        let rows = v["data"].as_array().cloned().unwrap_or_default();
        let mut items = Vec::with_capacity(rows.len());
        for row in rows {
            let id = row["id"].as_str().unwrap_or("").to_string();
            let text = row["text"].as_str().map(String::from);
            let mut metadata: Metadata = HashMap::new();
            for (k, v) in row.as_object().unwrap_or(&serde_json::Map::new()) {
                if k != "id" && k != "vector" && k != "text" {
                    metadata.insert(k.clone(), v.clone());
                }
            }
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
        let filter = ids
            .iter()
            .map(|id| format!("id == \"{}\"", id.replace('"', "\\\"")))
            .collect::<Vec<_>>()
            .join(" || ");
        let body = json!({
            "collectionName": collection,
            "filter": filter,
        });
        let resp = self
            .auth(self.client.post(self.url("entities/delete")).json(&body))
            .send()
            .await
            .map_err(|e| AdapterError::ConnectionFailed(e.to_string()))?;
        Self::parse(resp).await?;
        Ok(ids.len() as u64)
    }

    async fn search(
        &self,
        collection: &str,
        vector: &[f32],
        top_k: u32,
        filter: Option<&FilterExpr>,
    ) -> Result<Vec<SearchResult>, AdapterError> {
        let collection_info = self.get_collection(collection).await.ok();
        let metric = collection_info
            .as_ref()
            .map(|c| Self::metric_type(c.distance_metric))
            .unwrap_or("COSINE");

        let mut body = json!({
            "collectionName": collection,
            "data": [vector],
            "annsField": "vector",
            "limit": top_k,
            "metricType": metric,
            "outputFields": ["id", "text"],
            // Milvus 默认 Bounded 一致性，刚写入的数据可能还搜不到
            "consistencyLevel": "Strong",
        });
        // 没有过滤条件时不能传 filter：Milvus 对 "1==1" 这类恒真表达式在
        // FilterBitsNode 里会内部报错。
        if let Some(f) = filter {
            body["filter"] = json!(Self::to_milvus_expr(f));
        }
        let v: Value = match self.search_once(&body).await {
            Ok(v) => v,
            // 集合没 load 时 Milvus 会拒绝搜索，载入后重试一次
            Err(AdapterError::Backend(msg)) if msg.contains("not loaded") => {
                self.load_collection(collection).await?;
                self.search_once(&body).await?
            }
            Err(e) => return Err(e),
        };
        let all_results = v["data"].as_array().cloned().unwrap_or_default();
        // Milvus REST 把命中项直接放在 data 数组里；只有多向量查询才嵌套一层
        let hits = match all_results.first() {
            Some(first) if first.is_array() => first.as_array().cloned().unwrap_or_default(),
            _ => all_results,
        };
        let mut results = Vec::with_capacity(hits.len());
        for hit in hits {
            let id = hit["id"]
                .as_str()
                .map(String::from)
                .or_else(|| hit["id"].as_i64().map(|n| n.to_string()))
                .unwrap_or_default();
            let score = hit["distance"].as_f64().unwrap_or(0.0) as f32;
            let text = hit["text"].as_str().map(String::from);
            let mut metadata: Metadata = HashMap::new();
            for (k, v) in hit.as_object().unwrap_or(&serde_json::Map::new()) {
                if k != "id" && k != "distance" && k != "text" && k != "entity" {
                    metadata.insert(k.clone(), v.clone());
                }
            }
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
