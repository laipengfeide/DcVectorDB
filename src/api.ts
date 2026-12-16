// Thin IPC wrapper around the Tauri invoke API.
// Every function here maps 1:1 to a #[tauri::command] in commands.rs.
//
// Tauri 2.x convention: invoke<T>() returns T on success, throws a typed
// error with `message` on failure. We expose raw promises and let pages
// catch errors themselves.

import { invoke } from "@tauri-apps/api/core";
import type {
  Collection,
  ConnectionConfig,
  FilterExpr,
  HealthCheck,
  Pagination,
  Page,
  SearchResult,
  VectorRecord,
  VectorRecordSummary,
  AdapterCapabilities,
  DistanceMetric,
  EmbeddingModelInfo,
  IngestReport,
  ModelDownloadProgress,
} from "./types";

// ── Adapters ────────────────────────────────────────────

export interface AdapterInfo { name: string; display_name: string }

export const listAdapters = () => invoke<AdapterInfo[]>("list_adapters");

// ── Connections ──────────────────────────────────────────

export const listConnections = () => invoke<ConnectionConfig[]>("list_connections");
export const saveConnection = (cfg: ConnectionConfig) =>
  invoke<ConnectionConfig>("save_connection", { config: cfg });
export const deleteConnection = (id: string) => invoke<void>("delete_connection", { id });
export const testConnection = (cfg: ConnectionConfig) =>
  invoke<HealthCheck>("test_connection", { config: cfg });

// ── Collections ──────────────────────────────────────────

export const listCollections = (connectionId: string) =>
  invoke<Collection[]>("list_collections", { connectionId: connectionId });
export const getCollection = (connectionId: string, name: string) =>
  invoke<Collection>("get_collection", { connectionId: connectionId, name });
export const createCollection = (
  connectionId: string,
  name: string,
  dimension?: number,
  metric?: DistanceMetric,
) =>
  invoke<Collection>("create_collection", {
    connectionId,
    name,
    dimension,
    metric,
  });
export const deleteCollection = (connectionId: string, name: string) =>
  invoke<void>("delete_collection", { connectionId: connectionId, name });

// ── Vectors ──────────────────────────────────────────────

export const upsertVectors = (
  connectionId: string,
  collection: string,
  records: VectorRecord[],
) =>
  invoke<number>("upsert_vectors", {
    connectionId,
    collection,
    records,
  });

export const getVector = (connectionId: string, collection: string, id: string) =>
  invoke<VectorRecord>("get_vector", { connectionId: connectionId, collection, id });

export const listVectors = (
  connectionId: string,
  collection: string,
  pagination: Pagination,
  filter?: FilterExpr,
) =>
  invoke<Page<VectorRecordSummary>>("list_vectors", {
    connectionId,
    collection,
    pagination,
    filter,
  });

export const deleteVectors = (
  connectionId: string,
  collection: string,
  ids: string[],
) =>
  invoke<number>("delete_vectors", {
    connectionId,
    collection,
    ids,
  });

// ── Search ──────────────────────────────────────────────

export const searchVectors = (
  connectionId: string,
  collection: string,
  vector: number[],
  topK: number,
  filter?: FilterExpr,
) =>
  invoke<SearchResult[]>("search_vectors", {
    connectionId,
    collection,
    vector,
    topK,
    filter,
  });

// ── Metadata ─────────────────────────────────────────────

export const getCapabilities = (connectionId: string) =>
  invoke<AdapterCapabilities>("get_capabilities", { connectionId: connectionId });
export const healthCheck = (connectionId: string) =>
  invoke<HealthCheck>("health_check", { connectionId: connectionId });
export const getStoragePath = () => invoke<string>("get_storage_path");

// ── Local embeddings ─────────────────────────────────────

export const listEmbeddingModels = () =>
  invoke<EmbeddingModelInfo[]>("list_embedding_models");

/** 加载（必要时下载）模型，返回其维度。首次调用可能需要一段时间。 */
export const prepareEmbeddingModel = (model: string, endpoint?: string) =>
  invoke<EmbeddingModelInfo>("prepare_embedding_model", { model, endpoint });

export const embedText = (text: string, model: string, endpoint?: string) =>
  invoke<number[]>("embed_text", { text, model, endpoint });

/** 首次下载模型的进度，配合轮询显示百分比。 */
export const getModelDownloadProgress = () =>
  invoke<ModelDownloadProgress>("model_download_progress");

/** 批量导入文本：本地向量化后写入集合，集合不存在则按模型维度自动创建。 */
export const ingestTexts = (
  connectionId: string,
  collection: string,
  texts: string[],
  model: string,
  endpoint?: string,
) =>
  invoke<IngestReport>("ingest_texts", {
    connectionId,
    collection,
    texts,
    model,
    endpoint,
  });
