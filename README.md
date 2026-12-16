# DcVectorDB — Unified Vector Console

**English** | [简体中文](README.zh-CN.md)

A cross-platform desktop console that manages multiple vector databases from one
UI. Instead of jumping between Chroma's Swagger page, Qdrant's dashboard, and a
`psql` prompt, you get a single place to configure connections, browse what is
actually stored in your knowledge base, and run semantic queries — with all
embedding done locally on your machine.

Built with **Tauri v2 + Rust + React 18 + TypeScript**.

---

## Why

Knowledge-base operations are the weak spot of every RAG stack. Standard SDKs
and agent frameworks hide the raw data behind helper abstractions, so when a
retrieval result looks wrong you have no easy way to open the collection and see
what is inside.

DcVectorDB exposes that layer:

- one connection registry for every backend
- browse and audit raw chunks, embeddings and metadata
- run the same query against any backend and get the same result shape
- vectorize text locally, so no document content ever leaves your machine

## Features

| Module | What it does |
|---|---|
| **Connections** | Store backend configs, one-click health check with measured latency, and a live capability report per backend. |
| **Content Audit** | Browse collections, paginate chunks, inspect the embedding vector and metadata of a single record, delete bad records, filter by metadata. |
| **Semantic Search** | Type text (embedded locally) or paste a raw vector, pick a collection, and get unified `(id, score, text, metadata)` results. |
| **Import Text** | Paste chunks line by line, embed them locally, and write them into a collection — created automatically with the right dimension if missing. |
| **Settings** | Chinese / English UI switch, storage paths, model download mirror. |

## Supported backends

| Adapter | URI format | Auth | Protocol |
|---|---|---|---|
| ChromaDB | `http://localhost:8000` | optional `API key` | REST v1/v2 (auto-detected; a pasted `/api/v1` is stripped) |
| Qdrant | `http://localhost:6333` | optional `api-key` | REST (no `/v1` prefix — a mistakenly added `/v1` is stripped) |
| Milvus | `http://localhost:9091` | optional | REST Gateway v2 (a pasted `/v2/vectordb` is stripped) |
| pgvector | `http://localhost:8080` | optional | small REST bridge (PostgREST-style) |

## Local embedding models

Text → vector conversion runs entirely on-device via ONNX Runtime. Model files
are downloaded once into the app data directory and then work fully offline.

| Model | Dim | Download | Languages |
|---|---|---|---|
| `bge-small-zh-v1.5` | 512 | ~95 MB | Chinese |
| `multilingual-e5-small` | 384 | ~470 MB | Chinese / English / multilingual |
| `bge-small-en-v1.5` | 384 | ~133 MB | English |

**Rules that follow from this:**

1. A collection's dimension must equal the model's dimension, otherwise the
   backend rejects the query — the UI checks this before sending and explains it.
2. The stored vectors must come from **the same model** you query with.
   Switching models means re-importing the data.
3. Match the language. A Chinese model on English text retrieves noticeably
   worse, and vice versa.

Model downloads fall back automatically across sources:
`huggingface.co` → `hf-mirror.com` → `ModelScope`. A failing source is skipped,
429s and truncated transfers are retried with backoff, and every file is checked
against its `Content-Length`. No configuration is needed on networks where
HuggingFace is unreachable; to force a single source, set it in
**Settings → Model download mirror**. The downloader is implemented in-house
(rather than delegating to `hf-hub`) because `hf-hub` fails against mirrors with
`Header Content-Range is missing`.

## Architecture

```
┌────────────────────────────────────────────────────────────┐
│ React UI (src/pages)                                       │
│  Connections · Content Audit · Semantic Search ·           │
│  Import · Settings                                         │
│  i18n (zh/en) · api.ts → @tauri-apps/api  invoke()         │
└────────────────────────┬───────────────────────────────────┘
                         │ Tauri IPC (camelCase args)
┌────────────────────────┴───────────────────────────────────┐
│ Rust backend (src-tauri/src)                               │
│                                                            │
│  commands.rs   21 #[tauri::command] handlers               │
│  state.rs      AppState: connections + adapter cache       │
│  persistence.rs  atomic JSON storage                       │
│  embedding.rs  ONNX text embeddings (fastembed + ort)      │
│                                                            │
│                 ┌──────────────────┐                       │
│                 │ VectorAdapter    │  trait                 │
│                 └────────┬─────────┘                       │
│        ┌─────────────────┼─────────────────┐               │
│     chroma            qdrant           pgvector   milvus    │
│                                                            │
│  capabilities.rs  24 declared capability flags             │
│  filter/dsl.rs    FilterExpr tree, 11 operators            │
│  types.rs         Collection / VectorRecord / SearchResult  │
└────────────────────────────────────────────────────────────┘
```

### Capability-declared interface, not a lowest common denominator

The core decision: the unified interface is **rich with declared capabilities**
rather than minimal. Every adapter reports which of the 24 capabilities it
supports, and the UI renders controls accordingly — so a hybrid-search toggle
only appears for backends that actually implement it.

A minimal interface would have been simpler to write and worse to use: a
management console exists precisely to show the user what each backend can do.

```rust
async fn create_collection(&self, ...) -> Result<Collection, AdapterError> {
    Err(AdapterError::Unsupported("create_collection")) // opt-in override
}
fn capabilities(&self) -> AdapterCapabilities { ... }   // 24 flags
```

### Generic filter DSL

One expression tree, translated per backend:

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

Operators: `eq`, `neq`, `gt`, `gte`, `lt`, `lte`, `in`, `nin`, `contains`,
`regex`, `exists`. Each adapter maps the tree to its native syntax
(Chroma `where`, Qdrant `must`, pgvector SQL, Milvus expression).

## Getting started

### Prerequisites

- **Node.js 18+** (Node 16 fails — Vite 5 needs the global `crypto`)
- **Rust 1.89+** (limited by `ort` 2.0.0-rc.13, which requires 1.88)
- Tauri v2 [system prerequisites](https://tauri.app/v2/guides/getting-started/prerequisites/)
- On Windows: WebView2 runtime (preinstalled on Windows 10/11)

### Run in development

```bash
npm install
npm run tauri dev
```

### Build a release binary

```bash
npm run tauri build
# output: src-tauri/target/release/dcvectordb.exe
```

The release binary is a single self-contained executable (frontend assets and
ONNX Runtime are both statically embedded, ~35 MB). No installer is produced —
`bundle.active` is `false` in `tauri.conf.json`; flip it on to generate MSI/NSIS.

### First run

1. **Connections → New Connection**, pick an adapter, enter the URI, hit
   **Test**, then **Connect**.
2. **Import** → paste some text lines, pick a model, choose a collection name →
   **Import**. The collection is created with the model's dimension.
3. **Semantic Search** → the imported collection is preselected → type a query →
   results come back with score, text and metadata.

## Local data

| What | Where |
|---|---|
| Connection configs | `<appDataDir>/connections.json` |
| Downloaded models | `<appDataDir>/models/<model-id>/` |
| UI language, active connection | WebView `localStorage` |

`appDataDir` is `%APPDATA%\com.dcvectordb.app` on Windows,
`~/Library/Application Support/com.dcvectordb.app` on macOS, and
`~/.local/share/com.dcvectordb.app` on Linux.

Connection configs are written atomically (temp file + rename). An unparsable
file is backed up to `connections.json.bak` instead of crashing the app.

## Project layout

```
src/                      React frontend
  pages/                  Connections · Audit · Search · Ingest · Settings
  i18n.tsx                zh/en dictionaries + provider
  api.ts                  one wrapper per Tauri command
  types.ts                frontend mirror of Rust types
src-tauri/src/
  main.rs                 entry (GUI subsystem in release → no console window)
  commands.rs             all #[tauri::command] handlers
  adapter/mod.rs          VectorAdapter trait, AdapterError, AdapterRegistry
  adapters/               chroma.rs · qdrant.rs · pgvector.rs · milvus.rs
  capabilities.rs         24 capability flags
  filter/dsl.rs           FilterExpr tree + operators
  embedding.rs            local ONNX embeddings + model downloader
  persistence.rs          atomic JSON storage
  state.rs                shared AppState
  types.rs                unified data types
src-tauri/icons/          generated icon set (7-frame .ico incl. 128 px)
```

## Adding a new adapter

1. Create `src-tauri/src/adapters/<name>.rs` implementing `VectorAdapter`.
2. Register it in `AdapterRegistry::default()`.
3. Done — the UI discovers it through `list_adapters` and gates features by its
   `capabilities()` report.

The trait ships default stubs for every method, so you only override what your
backend supports. Unimplemented calls return `AdapterError::Unsupported`
instead of panicking.

## Dependency notes

Some versions are pinned for a reason and should not be bumped casually:

| Crate | Pin | Why |
|---|---|---|
| `tauri` | `=2.10.0` | Newer releases pull `tauri-utils` requiring a newer rustc than 1.89 |
| `fastembed` | `=6.1.0` | 7.x depends on `ort` rc.15 (MSRV 1.92) and fails to compile on rustc 1.89 |
| `ort` (transitive) | `2.0.0-rc.13` | Pulled by fastembed 6.1.0; MSRV 1.88 |

## Roadmap

- [x] Unified `VectorAdapter` trait + capability flags
- [x] Generic filter DSL (11 operators)
- [x] Four built-in adapters (Chroma, Qdrant, pgvector, Milvus)
- [x] Connection manager with latency health check
- [x] Content audit: paginated chunks, vector/metadata inspection, delete
- [x] Semantic search console with unified result format
- [x] Local ONNX embeddings (3 models, offline, mirror-configurable)
- [x] Import text → auto-create collection → upsert
- [x] Connection persistence + zh/en UI
- [ ] Metadata editing (fix a wrong field in place)
- [ ] Dynamic adapter loading (out-of-process / WASM plugins)
- [ ] Federated search across multiple backends
- [ ] Batch import from files (TXT / Markdown / PDF) with chunking
- [ ] Connection import/export

## License

[MIT](LICENSE) © 2026 飞羽凌空 (laipengfeide)
