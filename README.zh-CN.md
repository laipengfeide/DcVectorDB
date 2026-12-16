# DcVectorDB — 统一向量库控制台

[English](README.md) | **简体中文**

一个跨平台桌面控制台，用同一套界面管理多种向量数据库。不用再在 Chroma 的
Swagger 页面、Qdrant 的 Dashboard 和 `psql` 命令行之间来回切换——连接配置、
知识库内容审计、语义检索都集中在一处，且文本向量化完全在本机完成。

技术栈：**Tauri v2 + Rust + React 18 + TypeScript**。

---

## 为什么做这个

知识库运维是每个 RAG 方案里最薄弱的一环。标准 SDK 和 Agent 框架把原始数据藏在
辅助抽象后面，检索结果不对时，你很难直接打开集合看看里面到底存了什么。

DcVectorDB 就是把这一层暴露出来：

- 一个连接注册表管理所有后端
- 浏览并审计原始文本块、嵌入向量与元数据
- 同一个查询对任意后端执行，返回统一结构的结果
- 文本在本机向量化，文档内容不出本地

## 功能

| 模块 | 说明 |
|---|---|
| **连接管理** | 保存后端配置、一键健康检查并测量延迟、展示该后端的能力清单。 |
| **内容审计** | 浏览集合、分页查看文本块、查看单条记录的向量与元数据、删除问题数据、按元数据过滤。 |
| **语义搜索** | 输入文本（本地向量化）或粘贴原始向量，选择集合，得到统一的 `(id, 分数, 文本, 元数据)` 结果。 |
| **知识导入** | 按行粘贴文本块，本地向量化后写入集合；集合不存在时按模型维度自动创建。 |
| **设置** | 中英文切换、存储路径展示、模型下载镜像。 |

## 支持的后端

| 适配器 | URI 格式 | 鉴权 | 协议 |
|---|---|---|---|
| ChromaDB | `http://localhost:8000` | 可选 `API Key` | REST v1/v2（自动探测，误填 `/api/v1` 会自动剥离） |
| Qdrant | `http://localhost:6333` | 可选 `api-key` | REST（**无 `/v1` 前缀**，误填会自动剥离） |
| Milvus | `http://localhost:9091` | 可选 | REST Gateway v2（误填 `/v2/vectordb` 会自动剥离） |
| pgvector | `http://localhost:8080` | 可选 | 轻量 REST 桥（PostgREST 风格） |

## 本地嵌入模型

文本→向量的转换完全在本机通过 ONNX Runtime 完成。模型文件首次使用时下载到应用
数据目录，之后可完全离线使用。

| 模型 | 维度 | 下载体积 | 语言 |
|---|---|---|---|
| `bge-small-zh-v1.5` | 512 | 约 95 MB | 中文 |
| `multilingual-e5-small` | 384 | 约 470 MB | 中 / 英 / 多语 |
| `bge-small-en-v1.5` | 384 | 约 133 MB | 英文 |

**由此产生的三条硬规则：**

1. 集合维度必须等于模型维度，否则后端会拒绝查询——界面在发送前就会校验并说明原因。
2. 集合中的向量必须由**同一个模型**生成。换模型等于要重新导入数据。
3. 语言要匹配。中文模型查英文文本（或反之）召回质量会明显下降。

模型下载默认**自动多源回退**：`huggingface.co` → `hf-mirror.com` →
`ModelScope（魔搭）`，单个源失败会自动换下一个，源内遇到 429/断流会退避重试，
文件按 `Content-Length` 校验完整性。国内网络下无需任何配置即可下载；若想强制
指定来源，在 **设置 → 模型下载镜像** 填写地址即可（填写后只从该地址下载）。
下载逻辑是自己实现的（没有交给 `hf-hub`），因为 `hf-hub` 对接镜像会报
`Header Content-Range is missing` 而直接失败。

## 架构

```
┌────────────────────────────────────────────────────────────┐
│ React 前端（src/pages）                                     │
│  连接管理 · 内容审计 · 语义搜索 · 知识导入 · 设置            │
│  i18n（中/英）· api.ts → @tauri-apps/api  invoke()          │
└────────────────────────┬───────────────────────────────────┘
                         │ Tauri IPC（参数为驼峰命名）
┌────────────────────────┴───────────────────────────────────┐
│ Rust 后端（src-tauri/src）                                  │
│                                                            │
│  commands.rs   21 个 #[tauri::command] 处理函数             │
│  state.rs      AppState：连接表 + 适配器实例缓存             │
│  persistence.rs  原子化 JSON 存储                           │
│  embedding.rs  本地 ONNX 文本嵌入（fastembed + ort）         │
│                                                            │
│                 ┌──────────────────┐                       │
│                 │ VectorAdapter    │  trait                │
│                 └────────┬─────────┘                       │
│        ┌─────────────────┼─────────────────┐               │
│     chroma            qdrant           pgvector   milvus    │
│                                                            │
│  capabilities.rs  24 项能力声明                             │
│  filter/dsl.rs    FilterExpr 表达式树，11 种操作符           │
│  types.rs         Collection / VectorRecord / SearchResult  │
└────────────────────────────────────────────────────────────┘
```

### 富接口 + 能力声明，而不是最小公约数

核心决策：统一接口采用**带能力声明的富接口**，而不是只保留所有后端都支持的功能。
每个适配器上报自己支持的 24 项能力，界面据此动态渲染控件——混合检索开关只会在真正
实现了它的后端上出现。

最小接口写起来更省事，但用起来更差：管理控制台的价值恰恰在于让用户看清每个后端能做什么。

```rust
async fn create_collection(&self, ...) -> Result<Collection, AdapterError> {
    Err(AdapterError::Unsupported("create_collection")) // 默认桩，按需覆盖
}
fn capabilities(&self) -> AdapterCapabilities { ... }   // 24 个开关
```

### 通用过滤 DSL

一套表达式树，各适配器自行翻译：

```ts
const filter: FilterExpr = {
  type: "and",
  conditions: [
    { type: "condition", field: "source", op: "eq", value: "api" },
    { type: "or", conditions: [
      { type: "condition", field: "status", op: "eq", value: "active" },
      { type: "condition", field: "status", op: "eq", value: "pending" },
    ]},
  ],
};
```

操作符：`eq`、`neq`、`gt`、`gte`、`lt`、`lte`、`in`、`nin`、`contains`、
`regex`、`exists`。各适配器把表达式树映射为原生语法（Chroma `where`、
Qdrant `must`、pgvector SQL、Milvus 表达式）。

## 快速开始

### 环境要求

- **Node.js 18+**（Node 16 会失败——Vite 5 需要全局 `crypto`）
- **Rust 1.89+**（受 `ort` 2.0.0-rc.13 限制，其 MSRV 为 1.88）
- Tauri v2 [系统依赖](https://tauri.app/v2/guides/getting-started/prerequisites/)
- Windows 需 WebView2 运行时（Win10/11 已内置）

### 开发模式

```bash
npm install
npm run tauri dev
```

### 构建发布版

```bash
npm run tauri build
# 产物：src-tauri/target/release/dcvectordb.exe
```

发布版是单个自包含可执行文件（前端资源与 ONNX Runtime 均静态内嵌，约 35 MB）。
当前 `tauri.conf.json` 中 `bundle.active` 为 `false`，不生成安装包；需要 MSI/NSIS
时把它打开即可。

### 首次使用

1. **连接管理 → 新建连接**，选择适配器、填写 URI，点 **测试**，再点 **连接**。
2. **知识导入** → 按行粘贴文本、选模型、填集合名 → **开始导入**，集合会按模型维度自动创建。
3. **语义搜索** → 该集合已自动选中 → 输入查询文本 → 得到带分数、文本、元数据的结果。

## 本地数据

| 内容 | 位置 |
|---|---|
| 连接配置 | `<appDataDir>/connections.json` |
| 已下载模型 | `<appDataDir>/models/<模型 ID>/` |
| 界面语言、当前连接 | WebView `localStorage` |

`appDataDir` 在 Windows 为 `%APPDATA%\com.dcvectordb.app`，macOS 为
`~/Library/Application Support/com.dcvectordb.app`，Linux 为
`~/.local/share/com.dcvectordb.app`。

连接配置采用原子写入（临时文件 + 重命名）。文件损坏时会备份为
`connections.json.bak`，而不是让应用启动崩溃。

## 目录结构

```
src/                      React 前端
  pages/                  连接管理 · 内容审计 · 语义搜索 · 知识导入 · 设置
  i18n.tsx                中英文字典 + Provider
  api.ts                  每个 Tauri 命令一个封装
  types.ts                与 Rust 类型对应的前端定义
src-tauri/src/
  main.rs                 入口（release 使用 GUI 子系统，不弹控制台）
  commands.rs             全部 #[tauri::command] 处理函数
  adapter/mod.rs          VectorAdapter trait、AdapterError、AdapterRegistry
  adapters/               chroma.rs · qdrant.rs · pgvector.rs · milvus.rs
  capabilities.rs         24 项能力声明
  filter/dsl.rs           FilterExpr 表达式树与操作符
  embedding.rs            本地 ONNX 嵌入 + 模型下载器
  persistence.rs          原子化 JSON 存储
  state.rs                共享 AppState
  types.rs                统一数据类型
src-tauri/icons/          生成的图标集（7 帧 .ico，含 128px）
```

## 新增一个适配器

1. 在 `src-tauri/src/adapters/<name>.rs` 实现 `VectorAdapter`。
2. 在 `AdapterRegistry::default()` 中注册。
3. 完成——界面通过 `list_adapters` 自动发现它，并按 `capabilities()` 决定显示哪些控件。

trait 为每个方法都提供了默认桩，只需覆盖你的后端真正支持的部分；未实现的方法返回
`AdapterError::Unsupported`，不会 panic。

## 依赖版本说明

以下版本是有意锁定的，不要随手升级：

| 依赖 | 锁定版本 | 原因 |
|---|---|---|
| `tauri` | `=2.10.0` | 更新版本会拉入要求更高 rustc 的 `tauri-utils`，超出本机 1.89 |
| `fastembed` | `=6.1.0` | 7.x 依赖 `ort` rc.15（MSRV 1.92），在 rustc 1.89 下无法编译 |
| `ort`（传递依赖） | `2.0.0-rc.13` | 由 fastembed 6.1.0 决定，MSRV 1.88 |

## 路线图

- [x] 统一的 `VectorAdapter` trait 与能力声明
- [x] 通用过滤 DSL（11 种操作符）
- [x] 四个内置适配器（Chroma、Qdrant、pgvector、Milvus）
- [x] 带延迟测量的连接健康检查
- [x] 内容审计：分页、向量/元数据查看、删除
- [x] 语义搜索台与统一结果格式
- [x] 本地 ONNX 嵌入（3 个模型，离线可用，支持镜像）
- [x] 文本导入 → 自动建集合 → 写入
- [x] 连接持久化 + 中英文界面
- [ ] 元数据就地编辑（修正错误的字段值）
- [ ] 适配器动态加载（独立进程 / WASM 插件）
- [ ] 跨库联邦检索
- [ ] 从文件批量导入（TXT / Markdown / PDF）并自动切块
- [ ] 连接配置导入导出

## 许可证

[MIT](LICENSE) © 2026 飞羽凌空 (laipengfeide)
