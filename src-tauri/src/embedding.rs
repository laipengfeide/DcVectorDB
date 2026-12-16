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
use serde::Serialize;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// 默认下载源；用户可在设置里改成镜像（如 https://hf-mirror.com）。
const DEFAULT_ENDPOINT: &str = "https://huggingface.co";

/// 国内直连 huggingface.co 基本不可用，未显式配置镜像时依次兜底。
const MIRROR_ENDPOINT: &str = "https://hf-mirror.com";
const MODELSCOPE_ENDPOINT: &str = "https://www.modelscope.cn/models";

/// 一个可用的模型下载源（各站点的仓库路径格式与分支名不同）。
struct Source {
    base: &'static str,
    branch: &'static str,
}

const SOURCES: &[Source] = &[
    Source {
        base: DEFAULT_ENDPOINT,
        branch: "main",
    },
    Source {
        base: MIRROR_ENDPOINT,
        branch: "main",
    },
    // 魔搭对国内不限流，放在最后兜底（hf-mirror 对大文件会间歇 429）。
    Source {
        base: MODELSCOPE_ENDPOINT,
        branch: "master",
    },
];

/// 单个文件下载失败的原因，决定是重试、换源还是放弃。
struct FetchFail {
    msg: String,
    /// 429 / 5xx / 传输中断：同一源值得再试。
    retryable: bool,
    /// 连接层失败：该源当前不可达，后续文件直接跳过。
    source_dead: bool,
}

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

/// 模型下载进度，前端轮询它来显示百分比。
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDownloadProgress {
    pub model: String,
    pub downloaded: u64,
    pub total: u64,
    pub percent: u8,
    /// 正在下载中；加载 ONNX 会话时为 false。
    pub active: bool,
}

/// 持有已加载模型，避免每次查询都重新初始化 ONNX 会话。
pub struct EmbeddingService {
    cache_dir: PathBuf,
    loaded: Mutex<HashMap<&'static str, Arc<Mutex<TextEmbedding>>>>,
    progress: Mutex<ModelDownloadProgress>,
}

impl EmbeddingService {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            loaded: Mutex::new(HashMap::new()),
            progress: Mutex::new(ModelDownloadProgress::default()),
        }
    }

    /// 当前下载进度（前端每几百毫秒取一次）。
    pub fn progress(&self) -> ModelDownloadProgress {
        self.progress.lock().clone()
    }

    fn begin_progress(&self, model: &str, total: u64) {
        *self.progress.lock() = ModelDownloadProgress {
            model: model.to_string(),
            downloaded: 0,
            total,
            percent: 0,
            active: true,
        };
    }

    fn bump_progress(&self, bytes: u64) {
        let mut p = self.progress.lock();
        p.downloaded += bytes;
        if p.total > 0 {
            // 留 1% 给后面的 ONNX 加载，避免进度先到 100 却还在等。
            p.percent = (p.downloaded.saturating_mul(100) / p.total).min(99) as u8;
        }
    }

    fn end_progress(&self, ok: bool) {
        let mut p = self.progress.lock();
        p.active = false;
        if ok {
            p.downloaded = p.total;
            p.percent = 100;
        }
    }

    /// 重试同一个文件前回退计数，避免重复累加把百分比推虚。
    fn restore_progress(&self, downloaded: u64) {
        let mut p = self.progress.lock();
        p.downloaded = downloaded;
        if p.total > 0 {
            p.percent = (downloaded.saturating_mul(100) / p.total).min(99) as u8;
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
            let downloaded = self.download(s, &dir, endpoint);
            // 失败也要收尾，否则前端轮询会一直停在「下载中」。
            self.end_progress(downloaded.is_ok());
            downloaded?;
        }

        let model = Self::load(s, &dir)?;
        let handle = Arc::new(Mutex::new(model));
        self.loaded.lock().insert(s.id, handle.clone());
        Ok(handle)
    }

    /// 下载缺失的模型文件，逐个写 `.part` 再改名，避免中断留下半个文件。
    ///
    /// 未配置镜像时按 huggingface.co → hf-mirror.com → 魔搭 依次尝试：官方源
    /// 在国内基本连不上，hf-mirror 对大文件又会间歇 429，只靠单一源会让首次
    /// 导入必然失败（表现为「error sending request」或 429）。
    fn download(&self, s: &Spec, dir: &Path, endpoint: Option<&str>) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("创建模型目录 {dir:?} 失败：{e}"))?;

        let ends_with = |e: &str| e.trim_end_matches('/').to_string();
        let custom = endpoint
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .map(ends_with)
            .or_else(|| std::env::var("HF_ENDPOINT").ok().map(|e| ends_with(&e)));
        // 用户显式指定了就只认它，不做静默替换。
        let sources: Vec<(String, &str)> = match custom {
            Some(b) => vec![(b, "main")],
            None => SOURCES
                .iter()
                .map(|s| (s.base.to_string(), s.branch))
                .collect(),
        };

        let client = reqwest::blocking::Client::builder()
            // 直连 huggingface.co 若被墙会长时间挂起，单独限制建连时间以便尽快回退镜像。
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(900))
            .build()
            .map_err(|e| format!("创建下载客户端失败：{e}"))?;

        // 某个源一旦不可达就不再重复试探；下载成功的源在后续文件里优先使用。
        let mut dead: Vec<usize> = Vec::new();
        let mut preferred: Option<usize> = None;
        // 用模型标称大小当分母，比逐个 HEAD 探测总字节更省事也够准。
        self.begin_progress(&s.id, s.size_mb as u64 * 1024 * 1024);

        for (remote, local) in FILES {
            let target = dir.join(local);
            if target.is_metadata_ok() {
                // 已存在的文件不重下，但要把它的体积算进进度，否则百分比会跳。
                if let Ok(m) = std::fs::metadata(&target) {
                    self.bump_progress(m.len());
                }
                continue;
            }
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("创建目录 {parent:?} 失败：{e}"))?;
            }

            let order: Vec<usize> = match preferred {
                Some(p) => std::iter::once(p)
                    .chain((0..sources.len()).filter(|i| *i != p))
                    .collect(),
                None => (0..sources.len()).collect(),
            };

            let part = target.with_extension("part");
            let mut last_err = String::new();
            let mut saved = false;
            // 该文件开始下载前的已下载字节数，用作重试回退点。
            let before = self.progress.lock().downloaded;
            for idx in order {
                if dead.contains(&idx) {
                    continue;
                }
                let (base, branch) = &sources[idx];
                let url = format!("{base}/{}/resolve/{branch}/{remote}", s.repo);
                for attempt in 0..3u64 {
                    if attempt > 0 {
                        std::thread::sleep(Duration::from_secs(3 * attempt));
                    }
                    self.restore_progress(before);
                    match Self::fetch_to(&client, &url, &part, &|n| self.bump_progress(n)) {
                        Ok(()) => {
                            saved = true;
                            break;
                        }
                        Err(f) => {
                            last_err = f.msg;
                            if !f.retryable {
                                break;
                            }
                        }
                    }
                }
                if saved {
                    preferred = Some(idx);
                    break;
                }
                // 这个源对当前文件始终没成功：不再浪费后续文件的时间。
                if !dead.contains(&idx) {
                    dead.push(idx);
                }
            }
            if !saved {
                return Err(format!(
                    "{last_err}\n模型文件 {remote} 下载不完整。若所在网络无法访问 huggingface.co，\
                     请在「设置 → 模型下载镜像」填写 {MIRROR_ENDPOINT} 后重试。"
                ));
            }
            std::fs::rename(&part, &target)
                .map_err(|e| format!("重命名 {part:?} 失败：{e}"))?;
        }
        Ok(())
    }

    /// 把单个远程文件拉到本地 `.part`，边写边回报已下载字节，并按
    /// `Content-Length` 校验完整性。
    fn fetch_to(
        client: &reqwest::blocking::Client,
        url: &str,
        part: &Path,
        on_bytes: &dyn Fn(u64),
    ) -> Result<(), FetchFail> {
        let resp = client
            .get(url)
            .header(reqwest::header::USER_AGENT, "dcvectordb/0.1")
            .send()
            .map_err(|e| FetchFail {
                msg: format!("下载 {url} 失败：{e}"),
                retryable: false,
                source_dead: true,
            })?;

        let status = resp.status();
        if !status.is_success() {
            return Err(FetchFail {
                msg: format!("下载 {url} 失败（HTTP {status}）"),
                // 429 限流与 5xx 是暂时性的，值得退避重试。
                retryable: status.as_u16() == 429 || status.is_server_error(),
                source_dead: false,
            });
        }

        let expected = resp.content_length();
        let mut f = std::fs::File::create(part).map_err(|e| FetchFail {
            msg: format!("创建 {part:?} 失败：{e}"),
            retryable: false,
            source_dead: false,
        })?;
        let got = {
            let mut src = resp;
            let mut buf = vec![0u8; 128 * 1024];
            let mut got = 0u64;
            loop {
                let n = src.read(&mut buf).map_err(|e| FetchFail {
                    msg: format!("读取 {url} 失败：{e}"),
                    retryable: true,
                    source_dead: false,
                })?;
                if n == 0 {
                    break;
                }
                f.write_all(&buf[..n]).map_err(|e| FetchFail {
                    msg: format!("写入 {part:?} 失败：{e}"),
                    retryable: false,
                    source_dead: false,
                })?;
                got += n as u64;
                on_bytes(n as u64);
            }
            got
        };
        f.flush().ok();

        // 连接中途断开时 io::copy 不一定报错，按 Content-Length 兜底校验。
        if let Some(exp) = expected {
            if got != exp {
                return Err(FetchFail {
                    msg: format!("下载 {url} 中断（仅收到 {got}/{exp} 字节）"),
                    retryable: true,
                    source_dead: false,
                });
            }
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
