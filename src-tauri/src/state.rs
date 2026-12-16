//! Global application state — lives in the Tauri managed state.

use crate::adapter::{AdapterError, AdapterRegistry, VectorAdapter};
use crate::embedding::EmbeddingService;
use crate::persistence;
use crate::types::ConnectionConfig;
use parking_lot::RwLock;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// Per-connection entry: config + live adapter handle (if connected).
struct ConnectionEntry {
    config: ConnectionConfig,
    adapter: Option<Arc<dyn VectorAdapter>>,
}

/// Full app state shared across Tauri commands.
///
/// 连接配置由 [`persistence`] 落到 `app_data_dir/connections.json`。
/// 未初始化存储路径时（例如单元测试），save/delete 只动内存、不落盘。
pub struct AppState {
    pub registry: AdapterRegistry,
    connections: RwLock<HashMap<String, ConnectionEntry>>,
    storage_path: RwLock<Option<PathBuf>>,
    embedding: RwLock<Option<Arc<EmbeddingService>>>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            registry: AdapterRegistry::default(),
            connections: RwLock::new(HashMap::new()),
            storage_path: RwLock::new(None),
            embedding: RwLock::new(None),
        }
    }

    /// 初始化本地嵌入服务，模型缓存在 `models_dir` 下。
    pub fn init_embedding(&self, models_dir: PathBuf) {
        *self.embedding.write() = Some(Arc::new(EmbeddingService::new(models_dir)));
    }

    pub fn embedding_service(&self) -> Result<Arc<EmbeddingService>, String> {
        self.embedding
            .read()
            .clone()
            .ok_or_else(|| "embedding service not initialized".to_string())
    }

    /// 在 Tauri setup 阶段调用：设置持久化路径并从磁盘加载已有配置。
    ///
    /// 调用时机早于任何前端命令，因此直接覆盖内存中的（空）状态是安全的。
    pub fn init_storage(&self, path: PathBuf) -> Result<usize, String> {
        let existing = persistence::load(&path);
        let count = existing.len();
        {
            let mut guard = self.connections.write();
            for cfg in existing {
                guard.insert(
                    cfg.id.clone(),
                    ConnectionEntry {
                        config: cfg,
                        adapter: None,
                    },
                );
            }
        }
        *self.storage_path.write() = Some(path);
        Ok(count)
    }

    /// 仅供单元测试使用：注入一个临时路径而不依赖 Tauri。
    #[cfg(test)]
    pub fn with_storage_path(self, path: PathBuf) -> Self {
        *self.storage_path.write() = Some(path);
        self
    }

    fn flush(&self) -> Result<(), String> {
        let path = self.storage_path.read().clone();
        let Some(path) = path else {
            // 未初始化（测试环境）：跳过落盘
            return Ok(());
        };
        let snapshot: Vec<ConnectionConfig> = {
            let guard = self.connections.read();
            guard.values().map(|e| e.config.clone()).collect()
        };
        persistence::save(&path, &snapshot)
    }

    // ── Connection bookkeeping ─────────────────────────────

    pub fn save_connection(&self, config: ConnectionConfig) -> Result<(), String> {
        {
            let mut guard = self.connections.write();
            guard.insert(
                config.id.clone(),
                ConnectionEntry {
                    config,
                    adapter: None,
                },
            );
        }
        self.flush()
    }

    pub fn delete_connection(&self, id: &str) -> Result<(), String> {
        {
            let mut guard = self.connections.write();
            guard.remove(id);
        }
        self.flush()
    }

    pub fn list_connections(&self) -> Vec<ConnectionConfig> {
        let guard = self.connections.read();
        let mut list: Vec<_> = guard.values().map(|e| e.config.clone()).collect();
        // 按名称排序，保证前端每次启动顺序稳定
        list.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        list
    }

    pub fn get_config(&self, id: &str) -> Option<ConnectionConfig> {
        let guard = self.connections.read();
        guard.get(id).map(|e| e.config.clone())
    }

    // ── Adapter instance lifecycle ──────────────────────────

    pub async fn ensure_connected(
        &self,
        connection_id: &str,
    ) -> Result<Arc<dyn VectorAdapter>, AdapterError> {
        // Fast path: already connected.
        {
            let guard = self.connections.read();
            if let Some(entry) = guard.get(connection_id) {
                if let Some(a) = &entry.adapter {
                    return Ok(a.clone());
                }
            }
        }
        // Slow path: build from scratch and store.
        let (clone_config, adapter_name) = {
            let guard = self.connections.read();
            let entry = guard
                .get(connection_id)
                .ok_or_else(|| AdapterError::InvalidInput(format!("unknown connection '{connection_id}'")))?;
            (entry.config.clone(), entry.config.adapter.clone())
        };
        let adapter = self.registry.build(&adapter_name, &clone_config).await?;
        let mut guard = self.connections.write();
        if let Some(entry) = guard.get_mut(connection_id) {
            entry.adapter = Some(adapter.clone());
        }
        Ok(adapter)
    }

    pub fn disconnect(&self, connection_id: &str) {
        let mut guard = self.connections.write();
        if let Some(entry) = guard.get_mut(connection_id) {
            entry.adapter = None;
        }
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn sample(id: &str) -> ConnectionConfig {
        ConnectionConfig {
            id: id.into(),
            name: format!("conn-{id}"),
            adapter: "qdrant".into(),
            uri: "http://localhost:6333".into(),
            api_key: None,
            database: None,
            extra: Value::Null,
        }
    }

    #[test]
    fn save_and_delete_flush_to_disk() {
        let dir = std::env::temp_dir().join(format!("dcvd-state-{}", uuid::Uuid::new_v4()));
        let path = dir.join("connections.json");

        let state = AppState::new().with_storage_path(path.clone());

        state.save_connection(sample("a")).expect("save a");
        state.save_connection(sample("b")).expect("save b");
        assert_eq!(persistence::load(&path).len(), 2);

        state.delete_connection("a").expect("delete a");
        let remaining = persistence::load(&path);
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, "b");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn init_storage_loads_existing() {
        let dir = std::env::temp_dir().join(format!("dcvd-state-{}", uuid::Uuid::new_v4()));
        let path = dir.join("connections.json");
        persistence::save(&path, &[sample("x"), sample("y")]).unwrap();

        let state = AppState::new();
        let n = state.init_storage(path.clone()).expect("init");
        assert_eq!(n, 2);
        assert_eq!(state.list_connections().len(), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn list_is_sorted_by_name() {
        let state = AppState::new();
        state.save_connection(sample("1")).unwrap();
        let mut c2 = sample("2");
        c2.name = "aaa".into();
        state.save_connection(c2).unwrap();

        let names: Vec<_> = state.list_connections().into_iter().map(|c| c.name).collect();
        assert_eq!(names, vec!["aaa".to_string(), "conn-1".to_string()]);
    }
}
