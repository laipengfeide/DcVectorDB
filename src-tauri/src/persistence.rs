//! 连接配置的本地持久化。
//!
//! 文件位置：`{app_data_dir}/connections.json`
//!   - Windows: `C:\Users\<you>\AppData\Roaming\com.dcvectordb.app\connections.json`
//!   - macOS:   `~/Library/Application Support/com.dcvectordb.app/connections.json`
//!   - Linux:   `~/.local/share/com.dcvectordb.app/connections.json`
//!
//! 写入用「先写 `.tmp` 再 rename」保证原子性；损坏文件会被改名成 `.bak`
//! 备份，避免启动崩溃。

use crate::types::ConnectionConfig;
use std::path::{Path, PathBuf};
use tauri::Manager;

const FILE_NAME: &str = "connections.json";

/// 解析存储文件路径，并确保父目录存在。
pub fn storage_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("app_data_dir: {e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("create_dir_all {dir:?}: {e}"))?;
    Ok(dir.join(FILE_NAME))
}

/// 读取全部连接；文件不存在时返回空列表；解析失败时备份坏文件并返回空列表。
pub fn load(path: &Path) -> Vec<ConnectionConfig> {
    if !path.exists() {
        return Vec::new();
    }
    match std::fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<Vec<ConnectionConfig>>(&text) {
            Ok(v) => v,
            Err(e) => {
                // 备份损坏文件，保留现场便于排查
                let backup = path.with_extension("json.bak");
                let _ = std::fs::copy(path, &backup);
                eprintln!("[persistence] failed to parse {path:?}: {e}; backup → {backup:?}");
                Vec::new()
            }
        },
        Err(e) => {
            eprintln!("[persistence] failed to read {path:?}: {e}");
            Vec::new()
        }
    }
}

/// 原子写入：先写 `*.tmp`，再 rename 覆盖目标文件。
pub fn save(path: &Path, conns: &[ConnectionConfig]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("create_dir_all {parent:?}: {e}"))?;
    }
    let text = serde_json::to_string_pretty(conns)
        .map_err(|e| format!("serialize: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("write tmp {tmp:?}: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("rename {tmp:?} → {path:?}: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn sample(id: &str, name: &str) -> ConnectionConfig {
        ConnectionConfig {
            id: id.into(),
            name: name.into(),
            adapter: "qdrant".into(),
            uri: "http://localhost:6333".into(),
            api_key: Some("secret".into()),
            database: None,
            extra: Value::Null,
        }
    }

    #[test]
    fn roundtrip_persists_all_fields() {
        let dir = std::env::temp_dir().join(format!("dcvd-test-{}", uuid::Uuid::new_v4()));
        let path = dir.join("connections.json");
        let original = vec![sample("a", "local"), sample("b", "prod")];

        save(&path, &original).expect("save");
        let loaded = load(&path);

        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].id, "a");
        assert_eq!(loaded[0].name, "local");
        assert_eq!(loaded[0].api_key.as_deref(), Some("secret"));
        assert_eq!(loaded[1].adapter, "qdrant");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_returns_empty() {
        let dir = std::env::temp_dir().join(format!("dcvd-test-{}", uuid::Uuid::new_v4()));
        let path = dir.join("nope.json");
        let v = load(&path);
        assert!(v.is_empty());
    }

    #[test]
    fn corrupt_file_returns_empty_and_keeps_backup() {
        let dir = std::env::temp_dir().join(format!("dcvd-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("connections.json");
        std::fs::write(&path, "{not valid json").unwrap();

        let v = load(&path);
        assert!(v.is_empty());
        assert!(dir.join("connections.json.bak").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn overwrite_is_atomic_via_tmp_rename() {
        let dir = std::env::temp_dir().join(format!("dcvd-test-{}", uuid::Uuid::new_v4()));
        let path = dir.join("connections.json");

        save(&path, &[sample("1", "first")]).unwrap();
        save(&path, &[sample("2", "second")]).unwrap();

        let loaded = load(&path);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, "2");
        // tmp 文件必须已被消费掉
        assert!(!dir.join("connections.json.tmp").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
