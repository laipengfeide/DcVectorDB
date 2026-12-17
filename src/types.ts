// Frontend mirror of Rust-side types.
// Keep these in sync — they deserialize directly from Tauri.

export type DistanceMetric = "cosine" | "euclidean" | "dot_product" | "manhattan" | "hamming" | "unknown";

export interface Collection {
  id: string;
  name: string;
  description?: string;
  vector_dimension?: number;
  distance_metric: DistanceMetric;
  vector_count: number;
  created_at?: string;
  updated_at?: string;
  extra: unknown;
}

export interface VectorRecord {
  id: string;
  vector: number[];
  text?: string;
  metadata: Record<string, unknown>;
}

export interface VectorRecordSummary {
  id: string;
  text?: string;
  metadata: Record<string, unknown>;
}

export interface SearchResult {
  id: string;
  score: number;
  text?: string;
  metadata: Record<string, unknown>;
}

export interface HealthCheck {
  ok: boolean;
  latency_ms: number;
  version?: string;
  message?: string;
}

export interface ConnectionConfig {
  id: string;
  name: string;
  adapter: string;
  uri: string;
  api_key?: string;
  database?: string;
  /** 可选健康检查地址（Milvus 的 /healthz 在 9091，业务接口在 19530）。 */
  health_uri?: string;
  extra?: Record<string, unknown>;
}

export interface Pagination {
  offset: number;
  limit: number;
}

/** 本地嵌入模型的可选信息，用于「文本」模式的模型下拉框。 */
export interface EmbeddingModelInfo {
  id: string;
  display_name: string;
  dimension: number;
  size_mb: number;
  languages: string;
}

/** 模型下载进度（首次使用时才有意义）。 */
export interface ModelDownloadProgress {
  model: string;
  downloaded: number;
  total: number;
  percent: number;
  active: boolean;
}

/** 文本导入结果。 */
export interface IngestReport {
  collection: string;
  dimension: number;
  inserted: number;
  created_collection: boolean;
}

export interface Page<T> {
  items: T[];
  total: number;
  offset: number;
  limit: number;
}

// ── Filter DSL ──────────────────────────────────────────

export type FilterOp = "eq" | "neq" | "gt" | "gte" | "lt" | "lte" | "in" | "nin" | "contains" | "regex" | "exists";

export type FilterExpr =
  | { type: "and"; conditions: FilterExpr[] }
  | { type: "or"; conditions: FilterExpr[] }
  | { type: "not"; condition: FilterExpr }
  | { type: "condition"; field: string; op: FilterOp; value: unknown };

// ── Capabilities ────────────────────────────────────────

export interface AdapterCapabilities {
  create_collection: boolean;
  delete_collection: boolean;
  rename_collection: boolean;
  upsert_vector: boolean;
  upsert_batch: boolean;
  delete_vector: boolean;
  delete_by_filter: boolean;
  get_vector: boolean;
  list_vectors: boolean;
  search_vector: boolean;
  search_by_text: boolean;
  hybrid_search: boolean;
  rerank: boolean;
  metadata_filter: boolean;
  advanced_filter_dsl: boolean;
  custom_distance_metric: boolean;
  custom_dimension: boolean;
  scalar_index: boolean;
  update_metadata: boolean;
  health_check: boolean;
  collection_stats: boolean;
  backup_restore: boolean;
  requires_api_key: boolean;
  supports_multiple_databases: boolean;
}

// ── Generic response envelope ──────────────────────────

export type CmdResult<T> =
  | { status: "ok"; data: T }
  | { status: "err"; message: string; code?: string };
