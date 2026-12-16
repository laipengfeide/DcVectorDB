//! 本地文本嵌入（离线）。
//!
//! 文本在本机通过 ONNX Runtime 转成向量，不上传任何数据。
//!
//! 模型文件的下载由本模块自己完成（而不是交给 hf-hub），原因有两个：
//!   1. hf-hub 与国内镜像在 `Content-Range` 响应头上不兼容，会直接下载失败；
//!   2. 自己下载可以把「下载源」做成可配置项，用户能填镜像地址。
//!
//! 文件一次性下载到 `{app_data_dir}/models/<model-id>/`，之后完全离线可用。

use crate::types::EmbeddingModelInfo;
use fastembed::{
    InitOptionsUserDefined, Pooling, TextEmbedding, TokenizerFiles, UserDefinedEmbeddingModel,
};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// 默认下载源；用户可在设置里改成镜像（如 https://hf-mirror.com）。
const DEFAULT_ENDPOINT: &str = "https://huggingface.co";

/// 一个模型需要的远程文件 → 本地文件名。
const FILES: &[(&str, &str)] = &[
    ("onnx/model.onnx", "model.onnx"),
    ("tokenizer.json", "tokenizer.json"),
    ("config.json", "config.json"),
    ("special_tokens_map.json", "special_tokens_map.json"),
    ("tokenizer_config.json", "tokenizer_config.json"),
];

struct Spec {
    id: &'static str,
    display_name: &'static str,
    dimension: u32,
    size_mb: u32,
    languages: &'static str,
    /// HuggingFace 仓库名
    repo: &'static str,
    /// BGE 系列用 CLS 池化，E5 / MiniLM 系列用 Mean
    pooling: Pooling,
}

const SPECS: &[Spec] = &[
    Spec {
        id: "bge-small-zh-v1.5",
        display_name: "BGE Small 中文 v1.5",
        dimension: 512,
        size_mb: 95,
        languages: "中文",
        repo: "Xenova/bge-small-zh-v1.5",
        pooling: Pooling::Cls,
    },
    Spec {
        id: "multilingual-e5-small",
        display_name: "Multilingual E5 Small",
        dimension: 384,
        size_mb: 470,
        languages: "中 / 英 / 多语",
        repo: "intfloat/multilingual-e5-small",
        pooling: Pooling::Mean,
    },
    Spec {
        id: "bge-small-en-v1.5",
        display_name: "BGE Small 英文 v1.5",
        dimension: 384,
        size_mb: 133,
        languages: "英文",
        repo: "Xenova/bge-small-en-v1.5",
        pooling: Pooling::Cls,
    },
];

fn spec(id: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|s| s.id == id)
}

pub fn catalog() -> Vec<EmbeddingModelInfo> {
    SPECS
        .iter()
        .map(|s| EmbeddingModelInfo {
            id: s.id.to_string(),
            display_name: s.display_name.to_string(),
            dimension: s.dimension,
            size_mb: s.size_mb,
            languages: s.languages.to_string(),
        })
        .collect()
}

/// 持有已加载模型，避免每次查询都重新初始化 ONNX 会话。
pub struct EmbeddingService {
    cache_dir: PathBuf,
    loaded: Mutex<HashMap<&'static str, Arc<Mutex<TextEmbedding>>>>,
}

impl EmbeddingService {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            loaded: Mutex::new(HashMap::new()),
        }
    }

    fn model_dir(&self, s: &Spec) -> PathBuf {
        self.cache_dir.join(s.id)
    }

    fn is_ready(dir: &Path) -> bool {
        FILES
            .iter()
            .all(|(_, local)| dir.join(local).is_metadata_ok())
    }

    /// 取模型（必要时下载并加载）。
    pub fn get(
        &self,
        id: &str,
        endpoint: Option<&str>,
    ) -> Result<Arc<Mutex<TextEmbedding>>, String> {
        let s = spec(id).ok_or_else(|| format!("unknown embedding model '{id}'"))?;

        if let Some(existing) = self.loaded.lock().get(&s.id) {
            return Ok(existing.clone());
        }

        let dir = self.model_dir(s);
        if !Self::is_ready(&dir) {
            self.download(s, &dir, endpoint)?;
        }

        let model = Self::load(s, &dir)?;
        let handle = Arc::new(Mutex::new(model));
        self.loaded.lock().insert(s.id, handle.clone());
        Ok(handle)
    }

    /// 下载缺失的模型文件，逐个写 `.part` 再改名，避免中断留下半个文件。
    fn download(&self, s: &Spec, dir: &Path, endpoint: Option<&str>) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("创建模型目录 {dir:?} 失败：{e}"))?;

        let base = endpoint
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .map(|e| e.trim_end_matches('/').to_string())
            .or_else(|| std::env::var("HF_ENDPOINT").ok())
            .unwrap_or_else(|| DEFAULT_ENDPOINT.to_string());

        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(900))
            .build()
            .map_err(|e| format!("创建下载客户端失败：{e}"))?;

        for (remote, local) in FILES {
            let target = dir.join(local);
            if target.is_metadata_ok() {
                continue;
            }
            let url = format!("{base}/{}/resolve/main/{remote}", s.repo);
            let mut resp = client
                .get(&url)
                .send()
                .map_err(|e| format!("下载 {url} 失败：{e}"))?
                .error_for_status()
                .map_err(|e| format!("下载 {url} 失败（HTTP）：{e}"))?;

            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("创建目录 {parent:?} 失败：{e}"))?;
            }
            let part = target.with_extension("part");
            {
                let mut f = std::fs::File::create(&part)
                    .map_err(|e| format!("创建  {part:?} 失败：{e}"))?;
                std::io::copy(&mut resp, &mut f)
                    .map_err(|e| format!("写入 {part:?} 失败：{e}"))?;
                f.flush().ok();
            }
            std::fs::rename(&part, &target)
                .map_err(|e| format!("重命名 {part:?} 失败：{e}"))?;
        }
        Ok(())
    }

    /// 从本地文件构建 ONNX 会话。
    fn load(s: &Spec, dir: &Path) -> Result<TextEmbedding, String> {
        let read = |name: &str| -> Result<Vec<u8>, String> {
            std::fs::read(dir.join(name)).map_err(|e| format!("读取 {name} 失败：{e}"))
        };

        let files = TokenizerFiles {
            tokenizer_file: read("tokenizer.json")?,
            config_file: read("config.json")?,
            special_tokens_map_file: read("special_tokens_map.json")?,
            tokenizer_config_file: read("tokenizer_config.json")?,
        };

        let model = UserDefinedEmbeddingModel::new(read("model.onnx")?, files)
            .with_pooling(s.pooling.clone());

        TextEmbedding::try_new_from_user_defined(model, InitOptionsUserDefined::new())
            .map_err(|e| format!("初始化模型 '{}' 失败：{e}", s.id))
    }

    /// 同步嵌入单条文本（CPU 密集，调用方应放到 blocking 线程）。
    pub fn embed_one(
        &self,
        text: &str,
        id: &str,
        endpoint: Option<&str>,
    ) -> Result<Vec<f32>, String> {
        let handle = self.get(id, endpoint)?;
        let mut model = handle.lock();
        let mut out = model
            .embed(vec![text.to_string()], None)
            .map_err(|e| format!("嵌入失败：{e}"))?;
        out.pop().ok_or_else(|| format!("模型 '{id}' 未返回向量"))
    }
}

/// 判断文件是否存在且非空——用于跳过已完成下载。
trait MetaOk {
    fn is_metadata_ok(&self) -> bool;
}

impl MetaOk for Path {
    fn is_metadata_ok(&self) -> bool {
        std::fs::metadata(self)
            .map(|m| m.is_file() && m.len() > 0)
            .unwrap_or(false)
    }
}
