//! Tauri command handlers — thin glue between the frontend and
//! the adapter layer. All I/O (HTTP/SQL) lives inside adapters;
//! commands only marshal types and manage connection lifecycles.
//!
//! All commands return `Result<T, String>` — Tauri's default
//! error serialization maps `Err(e)` to a typed frontend error
//! with `message` set to the Display impl of `e`.

use crate::filter::FilterExpr;
use crate::state::AppState;
use crate::types::*;
use serde::{Deserialize, Serialize};
use tauri::{Manager, State};

type CmdResult<T> = Result<T, String>;

// ── Adapter introspection ──────────────────────────────────

#[tauri::command]
pub fn list_adapters(state: State<'_, AppState>) -> CmdResult<Vec<AdapterInfo>> {
    let infos: Vec<AdapterInfo> = state
        .registry
        .display_names()
        .iter()
        .map(|(n, d)| AdapterInfo {
            name: n.to_string(),
            display_name: d.to_string(),
        })
        .collect();
    Ok(infos)
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AdapterInfo {
    pub name: String,
    pub display_name: String,
}

// ── Connection management ──────────────────────────────────

#[tauri::command]
pub fn list_connections(state: State<'_, AppState>) -> CmdResult<Vec<ConnectionConfig>> {
    Ok(state.list_connections())
}

#[tauri::command]
pub fn save_connection(
    config: ConnectionConfig,
    state: State<'_, AppState>,
) -> CmdResult<ConnectionConfig> {
    if state.registry.names().iter().any(|n| *n == config.adapter) {
        state.save_connection(config.clone())?;
        Ok(config)
    } else {
        Err(format!("unknown adapter '{}'", config.adapter))
    }
}

#[tauri::command]
pub fn delete_connection(id: String, state: State<'_, AppState>) -> CmdResult<()> {
    state.delete_connection(&id)?;
    Ok(())
}

#[tauri::command]
pub async fn test_connection(
    config: ConnectionConfig,
    state: State<'_, AppState>,
) -> CmdResult<HealthCheck> {
    let adapter = state
        .registry
        .build(&config.adapter, &config)
        .await
        .map_err(|e| e.to_string())?;
    adapter.health_check().await.map_err(|e| e.to_string())
}

// ── Collection operations ──────────────────────────────────

#[tauri::command]
pub async fn list_collections(
    connection_id: String,
    state: State<'_, AppState>,
) -> CmdResult<Vec<Collection>> {
    let adapter = state.ensure_connected(&connection_id).await.map_err(|e| e.to_string())?;
    adapter.list_collections().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_collection(
    connection_id: String,
    name: String,
    dimension: Option<u32>,
    metric: Option<DistanceMetric>,
    state: State<'_, AppState>,
) -> CmdResult<Collection> {
    let adapter = state.ensure_connected(&connection_id).await.map_err(|e| e.to_string())?;
    adapter
        .create_collection(&name, dimension, metric)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_collection(
    connection_id: String,
    name: String,
    state: State<'_, AppState>,
) -> CmdResult<()> {
    let adapter = state.ensure_connected(&connection_id).await.map_err(|e| e.to_string())?;
    adapter.delete_collection(&name).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_collection(
    connection_id: String,
    name: String,
    state: State<'_, AppState>,
) -> CmdResult<Collection> {
    let adapter = state.ensure_connected(&connection_id).await.map_err(|e| e.to_string())?;
    adapter.get_collection(&name).await.map_err(|e| e.to_string())
}

// ── Vector operations ──────────────────────────────────────

#[tauri::command]
pub async fn upsert_vectors(
    connection_id: String,
    collection: String,
    records: Vec<VectorRecord>,
    state: State<'_, AppState>,
) -> CmdResult<u64> {
    let adapter = state.ensure_connected(&connection_id).await.map_err(|e| e.to_string())?;
    adapter.upsert(&collection, records).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_vector(
    connection_id: String,
    collection: String,
    id: String,
    state: State<'_, AppState>,
) -> CmdResult<VectorRecord> {
    let adapter = state.ensure_connected(&connection_id).await.map_err(|e| e.to_string())?;
    adapter.get(&collection, &id).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_vectors(
    connection_id: String,
    collection: String,
    pagination: Pagination,
    filter: Option<FilterExpr>,
    state: State<'_, AppState>,
) -> CmdResult<Page<VectorRecordSummary>> {
    let adapter = state.ensure_connected(&connection_id).await.map_err(|e| e.to_string())?;
    adapter
        .list(&collection, pagination, filter.as_ref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_vectors(
    connection_id: String,
    collection: String,
    ids: Vec<String>,
    state: State<'_, AppState>,
) -> CmdResult<u64> {
    let adapter = state.ensure_connected(&connection_id).await.map_err(|e| e.to_string())?;
    adapter.delete(&collection, ids).await.map_err(|e| e.to_string())
}

// ── Search ──────────────────────────────────────────────────

#[tauri::command]
pub async fn search_vectors(
    connection_id: String,
    collection: String,
    vector: Vec<f32>,
    top_k: u32,
    filter: Option<FilterExpr>,
    state: State<'_, AppState>,
) -> CmdResult<Vec<SearchResult>> {
    let adapter = state.ensure_connected(&connection_id).await.map_err(|e| e.to_string())?;
    adapter
        .search(&collection, &vector, top_k, filter.as_ref())
        .await
        .map_err(|e| e.to_string())
}

// ── Capability introspection for the UI ─────────────────────

#[tauri::command]
pub async fn get_capabilities(
    connection_id: String,
    state: State<'_, AppState>,
) -> CmdResult<crate::capabilities::AdapterCapabilities> {
    let adapter = state.ensure_connected(&connection_id).await.map_err(|e| e.to_string())?;
    Ok(adapter.capabilities())
}

// ── Health ──────────────────────────────────────────────────

#[tauri::command]
pub async fn health_check(
    connection_id: String,
    state: State<'_, AppState>,
) -> CmdResult<HealthCheck> {
    let adapter = state.ensure_connected(&connection_id).await.map_err(|e| e.to_string())?;
    adapter.health_check().await.map_err(|e| e.to_string())
}

// ── Storage introspection ──────────────────────────────────

/// 返回连接配置实际落盘的路径，让设置页可以展示给用户。
#[tauri::command]
pub fn get_storage_path(app: tauri::AppHandle) -> CmdResult<String> {
    let path = crate::persistence::storage_path(&app)?;
    Ok(path.to_string_lossy().to_string())
}

// ── Local embeddings ───────────────────────────────────────

#[tauri::command]
pub fn list_embedding_models() -> CmdResult<Vec<EmbeddingModelInfo>> {
    Ok(crate::embedding::catalog())
}

/// 加载（必要时下载）模型并返回其元信息。首次调用会较慢。
#[tauri::command]
pub async fn prepare_embedding_model(
    model: String,
    endpoint: Option<String>,
    state: State<'_, AppState>,
) -> CmdResult<EmbeddingModelInfo> {
    let info = crate::embedding::catalog()
        .into_iter()
        .find(|m| m.id == model)
        .ok_or_else(|| format!("unknown embedding model '{model}'"))?;

    let svc = state.embedding_service()?;
    let load_model = model.clone();
    tokio::task::spawn_blocking(move || {
        svc.get(&load_model, endpoint.as_deref()).map(|_| ())
    })
    .await
    .map_err(|e| format!("task join error: {e}"))??;

    Ok(info)
}

/// 首次下载模型的进度，前端轮询它显示百分比。
#[tauri::command]
pub fn model_download_progress(
    state: State<'_, AppState>,
) -> CmdResult<crate::embedding::ModelDownloadProgress> {
    Ok(state.embedding_service()?.progress())
}

/// 把文本转换为向量（纯本地计算）。
#[tauri::command]
pub async fn embed_text(
    text: String,
    model: String,
    endpoint: Option<String>,
    state: State<'_, AppState>,
) -> CmdResult<Vec<f32>> {
    if text.trim().is_empty() {
        return Err("query text is empty".to_string());
    }
    let svc = state.embedding_service()?;
    tokio::task::spawn_blocking(move || svc.embed_one(&text, &model, endpoint.as_deref()))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

/// 批量导入文本：本地向量化后写入集合；集合不存在则按模型维度自动创建。
#[tauri::command]
pub async fn ingest_texts(
    connection_id: String,
    collection: String,
    texts: Vec<String>,
    model: String,
    endpoint: Option<String>,
    state: State<'_, AppState>,
) -> CmdResult<IngestReport> {
    let texts: Vec<String> = texts
        .into_iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    if texts.is_empty() {
        return Err("没有可导入的文本".to_string());
    }

    let info = crate::embedding::catalog()
        .into_iter()
        .find(|m| m.id == model)
        .ok_or_else(|| format!("unknown embedding model '{model}'"))?;

    let adapter = state
        .ensure_connected(&connection_id)
        .await
        .map_err(|e| e.to_string())?;

    // 集合已存在时先校验维度，避免写入后才发现不兼容。
    let existing = adapter
        .list_collections()
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|c| c.name == collection);

    let mut created_collection = false;
    match &existing {
        Some(c) => {
            if let Some(dim) = c.vector_dimension {
                if dim != info.dimension {
                    return Err(format!(
                        "集合「{collection}」是 {dim} 维，模型「{model}」输出 {} 维，无法写入。请换一个集合名新建，或改选其他模型。",
                        info.dimension
                    ));
                }
            }
        }
        None => {
            adapter
                .create_collection(
                    &collection,
                    Some(info.dimension),
                    Some(DistanceMetric::Cosine),
                )
                .await
                .map_err(|e| e.to_string())?;
            created_collection = true;
        }
    }

    let svc = state.embedding_service()?;
    let embed_model = model.clone();
    let (texts, vectors) = tokio::task::spawn_blocking(
        move || -> Result<(Vec<String>, Vec<Vec<f32>>), String> {
            let handle = svc.get(&embed_model, endpoint.as_deref())?;
            let mut mdl = handle.lock();
            let vectors = mdl
                .embed(texts.clone(), None)
                .map_err(|e| format!("嵌入失败：{e}"))?;
            Ok((texts, vectors))
        },
    )
    .await
    .map_err(|e| format!("task join error: {e}"))??;

    let records: Vec<VectorRecord> = texts
        .into_iter()
        .zip(vectors)
        .map(|(text, vector)| {
            let mut metadata = Metadata::new();
            metadata.insert(
                "source".to_string(),
                serde_json::Value::String("manual-import".to_string()),
            );
            VectorRecord {
                id: uuid::Uuid::new_v4().to_string(),
                vector,
                text: Some(text),
                metadata,
            }
        })
        .collect();

    let inserted = adapter
        .upsert(&collection, records)
        .await
        .map_err(|e| e.to_string())?;

    Ok(IngestReport {
        collection,
        dimension: info.dimension,
        inserted,
        created_collection,
    })
}

// ── Entry point for lib.rs ──────────────────────────────────

pub fn run() {
    tauri::Builder::default()
        .manage(AppState::new())
        .setup(|app| {
            // 启动时从磁盘恢复连接配置。失败仅打日志，不阻塞应用启动。
            match crate::persistence::storage_path(app.handle()) {
                Ok(path) => {
                    // 模型缓存放在数据目录下的 models/，与配置文件同级
                    if let Some(dir) = path.parent() {
                        app.state::<AppState>().init_embedding(dir.join("models"));
                    }
                    match app.state::<AppState>().init_storage(path) {
                        Ok(n) => eprintln!("[persistence] restored {n} connection(s) from disk"),
                        Err(e) => eprintln!("[persistence] init_storage failed: {e}"),
                    }
                }
                Err(e) => eprintln!("[persistence] storage_path failed: {e}"),
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_adapters,
            list_connections,
            save_connection,
            delete_connection,
            test_connection,
            list_collections,
            create_collection,
            delete_collection,
            get_collection,
            upsert_vectors,
            get_vector,
            list_vectors,
            delete_vectors,
            search_vectors,
            get_capabilities,
            health_check,
            get_storage_path,
            list_embedding_models,
            prepare_embedding_model,
            model_download_progress,
            embed_text,
            ingest_texts,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
