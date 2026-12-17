import { createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";
import type { ReactNode } from "react";

export type Lang = "en" | "zh";

const STORAGE_KEY = "dcvd.lang";

// Flat key dictionary — simple to extend, easy to spot missing translations.
const en: Record<string, string> = {
  // ── Shell ──────────────────────────────────────────────
  "app.brandSub": "Unified Vector Console",
  "nav.workspace": "Workspace",
  "nav.system": "System",
  "nav.connections": "Connections",
  "nav.audit": "Content Audit",
  "nav.search": "Semantic Search",
  "nav.ingest": "Import Text",
  "nav.settings": "Settings",
  "header.connections.title": "Connection Manager",
  "header.connections.sub": "Configure and test vector database backends",
  "header.audit.title": "Content Audit",
  "header.audit.sub": "Browse, inspect and fix chunks across collections",
  "header.search.title": "Semantic Console",
  "header.search.sub": "Run unified similarity queries against any backend",
  "header.ingest.title": "Import Text",
  "header.ingest.sub": "Vectorize text locally, then write it into a collection",
  "header.settings.title": "Settings",
  "header.settings.sub": "Application preferences",
  "header.connected": "Connected: {name}",

  // ── Connections ────────────────────────────────────────
  "conn.title": "Vector Connections",
  "conn.new": "＋ New Connection",
  "conn.empty.title": "No connections configured",
  "conn.empty.sub": "Add your first vector backend to get started",
  "conn.ok": "OK · {ms}ms",
  "conn.fail": "Fail",
  "conn.untested": "Untested",
  "conn.cap.create": "Create collection",
  "conn.cap.hybrid": "Hybrid search",
  "conn.cap.filter": "Scalar filters",
  "conn.cap.meta": "Update metadata",
  "conn.testing": "Testing…",
  "conn.test": "Test",
  "conn.edit": "Edit",
  "conn.connect": "Connect",
  "conn.active": "✓ Active",
  "conn.deleteConfirm": "Delete this connection?",

  // ── Connection form ────────────────────────────────────
  "form.editTitle": "Edit Connection",
  "form.newTitle": "New Connection",
  "form.name": "Name",
  "form.adapter": "Adapter",
  "form.uri": "URI",
  "form.apiKey": "API Key",
  "form.database": "Database",
  "form.uriHint": "Base address of the service, e.g. http://localhost:8000",
  "form.uriHintMilvus": "Milvus REST API address — 19530, not the health port 9091",
  "form.healthUri": "Health check URI",
  "form.healthUriHint": "Milvus reports /healthz on 9091",
  "form.databaseHint": "Only for multi-database backends (Milvus, Chroma, Qdrant)",
  "form.optional": "optional",
  "form.default": "default",
  "form.namePlaceholder": "My Local Chroma",
  "form.cancel": "Cancel",
  "form.save": "Save Changes",
  "form.add": "Add Connection",

  // ── Audit ──────────────────────────────────────────────
  "audit.noConn.title": "No active connection",
  "audit.noConn.sub": "Pick one:",
  "audit.noConn.empty": "Go to Connections tab to add one first.",
  "audit.filterPlaceholder": "Filter metadata (source, status, …)",
  "audit.filterUnsupported": "Filtering not supported",
  "audit.perPage": "{n} / page",
  "audit.advDsl": "Advanced DSL",
  "audit.updateMeta": "Update metadata",
  "audit.loading": "Loading chunks…",
  "audit.pageInfo": "{shown} / {total} chunks shown · offset {offset}",
  "audit.prev": "← Prev",
  "audit.next": "Next →",
  "audit.th.id": "ID",
  "audit.th.text": "Text (truncated)",
  "audit.th.meta": "Metadata",
  "audit.th.actions": "Actions",
  "audit.inspect": "Inspect",
  "audit.selectCollection": "Select collection…",
  "audit.detail.title": "Chunk Details",
  "audit.detail.id": "ID",
  "audit.detail.dim": "Vector dim",
  "audit.detail.meta": "Metadata",
  "audit.detail.text": "Text",
  "audit.detail.embedding": "Embedding",
  "audit.noText": "— no text stored —",
  "audit.showVector": "Show vector (truncated)",
  "audit.hideVector": "Hide vector",
  "audit.more": ", … (+{n} more)",
  "audit.delete": "🗑 Delete",
  "audit.close": "Close",
  "audit.deleteConfirm": "Delete chunk {id}?",

  // ── Search ─────────────────────────────────────────────
  "search.noConn.title": "Pick a connection to begin",
  "search.noConn.sub": "A unified semantic query interface runs against any backend.",
  "search.noConn.empty": "Go to Connections tab to add one first.",
  "search.targetCollection": "Target collection",
  "search.topK": "Top K",
  "search.modeText": "Text",
  "search.modeVector": "Vector",
  "search.model": "Embedding model",
  "search.queryText": "Query text",
  "search.queryTextPlaceholder": "e.g. How do I reset my password?",
  "search.textHint":
    "Text is converted to a vector locally on this machine — no data leaves your computer.",
  "search.queryVector": "Query vector",
  "search.queryPlaceholder": "0.12, -0.03, 0.88, …  (comma-separated floats)",
  "search.queryHint":
    "Paste the embedding vector for your query text. Use the Text mode above if you'd rather just type.",
  "search.run": "▶ Run Search",
  "search.running": "Searching…",
  "search.loadingModel": "Loading model (first run downloads it)…",
  "search.modelReady": "Model ready · {dim} dims",
  "search.demo": "🎲 Generate demo vector",
  "search.results": "Results",
  "search.hits": "— {n} hits",
  "search.empty.title": "No results yet",
  "search.empty.sub":
    "Run a search above to see the unified result format (text, score, metadata).",
  "search.badVector": "Please paste a comma-separated vector (e.g. `0.12, -0.03, …`)",
  "search.badText": "Please type something to search for.",
  "search.noModel": "Please pick an embedding model first.",
  "search.noCollection": "No collection selected. Pick one above (if the list is empty, the backend could not be queried).",
  "search.dimMismatch":
    "Dimension mismatch: collection \"{coll}\" uses {collDim} dims, but model \"{model}\" outputs {modelDim} dims. Pick a collection built with this model, or choose another model.",
  "search.select": "Select…",
  "search.noText": "— no text stored —",
  "search.score": "score = {v}",

  // ── Import ─────────────────────────────────────────────
  "ingest.noConn.title": "Pick a connection to begin",
  "ingest.noConn.sub": "Text is vectorized on this machine, then written into the collection.",
  "ingest.noConn.empty": "Go to Connections tab to add one first.",
  "ingest.collection": "Target collection",
  "ingest.collectionPlaceholder": "e.g. knowledge_base",
  "ingest.collectionHint":
    "If it doesn't exist, the collection is created automatically with the model's dimension.",
  "ingest.model": "Embedding model",
  "ingest.texts": "Texts to import",
  "ingest.textsPlaceholder":
    "One chunk per line, for example:\n如何重置密码？\n退款需要几个工作日？\nHow do I cancel my subscription?",
  "ingest.textsHint": "Each line becomes one chunk. Blank lines are ignored.",
  "ingest.count": "{n} chunk(s) detected",
  "ingest.run": "▶ Import",
  "ingest.running": "Embedding and writing…",
  "ingest.loadingModel": "Loading model (first run downloads it, may take minutes)…",
  "ingest.done": "Imported {n} chunk(s) into \"{coll}\" · {dim} dims",
  "ingest.createdSuffix": " · collection created",
  "ingest.goSearch": "Go to Search →",
  "ingest.badCollection": "Please enter a collection name.",
  "ingest.badTexts": "Please paste at least one line of text.",

  // ── Settings ───────────────────────────────────────────
  "settings.languageSection": "Language",  "settings.language": "Interface language",
  "settings.languageHint": "Applies immediately and is remembered next launch.",
  "settings.storage": "Data storage",
  "settings.storagePath": "Connections file",
  "settings.storageHint":
    "Saved locally on this machine. Closing the app will not lose your connections.",
  "settings.modelSection": "Local embedding models",
  "settings.modelMirror": "Model download mirror",
  "settings.modelMirrorPlaceholder": "Auto: huggingface.co → hf-mirror.com → ModelScope",
  "settings.modelMirrorHint":
    "Models are downloaded once, then run fully offline. Left empty, the downloader tries huggingface.co, then hf-mirror.com, then ModelScope; fill in a URL only to force a specific source.",
  "settings.about": "About",
  "settings.version": "Version",
  "settings.stack": "Stack",
};

const zh: Record<string, string> = {
  // ── 外壳 ───────────────────────────────────────────────
  "app.brandSub": "统一向量控制台",
  "nav.workspace": "工作区",
  "nav.system": "系统",
  "nav.connections": "连接管理",
  "nav.audit": "内容审计",
  "nav.search": "语义搜索",
  "nav.ingest": "知识导入",
  "nav.settings": "设置",
  "header.connections.title": "连接管理",
  "header.connections.sub": "配置并测试向量数据库后端",
  "header.audit.title": "内容审计",
  "header.audit.sub": "跨集合浏览、检查并修复文本块",
  "header.search.title": "语义查询台",
  "header.search.sub": "对任意后端执行统一的相似度检索",
  "header.ingest.title": "知识导入",
  "header.ingest.sub": "在本机把文本向量化，然后写入集合",
  "header.settings.title": "设置",
  "header.settings.sub": "应用偏好设置",
  "header.connected": "已连接：{name}",

  // ── 连接管理 ───────────────────────────────────────────
  "conn.title": "向量库连接",
  "conn.new": "＋ 新建连接",
  "conn.empty.title": "尚未配置任何连接",
  "conn.empty.sub": "添加你的第一个向量数据库后端以开始使用",
  "conn.ok": "正常 · {ms}ms",
  "conn.fail": "失败",
  "conn.untested": "未测试",
  "conn.cap.create": "创建集合",
  "conn.cap.hybrid": "混合检索",
  "conn.cap.filter": "标量过滤",
  "conn.cap.meta": "更新元数据",
  "conn.testing": "测试中…",
  "conn.test": "测试",
  "conn.edit": "编辑",
  "conn.connect": "连接",
  "conn.active": "✓ 当前",
  "conn.deleteConfirm": "确定删除该连接？",

  // ── 连接表单 ───────────────────────────────────────────
  "form.editTitle": "编辑连接",
  "form.newTitle": "新建连接",
  "form.name": "名称",
  "form.adapter": "适配器",
  "form.uri": "URI",
  "form.apiKey": "API Key",
  "form.database": "数据库",
  "form.uriHint": "服务的基础地址，例如 http://localhost:8000",
  "form.uriHintMilvus": "Milvus 的 REST 接口地址，填 19530（不是健康检查端口 9091）",
  "form.healthUri": "健康检查地址",
  "form.healthUriHint": "Milvus 的 /healthz 在 9091 端口",
  "form.databaseHint": "仅多数据库后端需要（Milvus、Chroma、Qdrant）",
  "form.optional": "可选",
  "form.default": "默认",
  "form.namePlaceholder": "我的本地 Chroma",
  "form.cancel": "取消",
  "form.save": "保存修改",
  "form.add": "添加连接",

  // ── 内容审计 ───────────────────────────────────────────
  "audit.noConn.title": "当前无活动连接",
  "audit.noConn.sub": "请选择一个：",
  "audit.noConn.empty": "请先在「连接管理」中添加连接。",
  "audit.filterPlaceholder": "过滤元数据（source、status……）",
  "audit.filterUnsupported": "该后端不支持过滤",
  "audit.perPage": "{n} 条/页",
  "audit.advDsl": "高级 DSL",
  "audit.updateMeta": "更新元数据",
  "audit.loading": "正在加载文本块…",
  "audit.pageInfo": "已显示 {shown} / {total} 个文本块 · 偏移 {offset}",
  "audit.prev": "← 上一页",
  "audit.next": "下一页 →",
  "audit.th.id": "ID",
  "audit.th.text": "文本（截断）",
  "audit.th.meta": "元数据",
  "audit.th.actions": "操作",
  "audit.inspect": "查看",
  "audit.selectCollection": "选择集合…",
  "audit.detail.title": "文本块详情",
  "audit.detail.id": "ID",
  "audit.detail.dim": "向量维度",
  "audit.detail.meta": "元数据",
  "audit.detail.text": "文本",
  "audit.detail.embedding": "嵌入向量",
  "audit.noText": "— 未存储文本 —",
  "audit.showVector": "显示向量（截断）",
  "audit.hideVector": "隐藏向量",
  "audit.more": "，……（另 {n} 个）",
  "audit.delete": "🗑 删除",
  "audit.close": "关闭",
  "audit.deleteConfirm": "确定删除文本块 {id}？",

  // ── 语义搜索 ───────────────────────────────────────────
  "search.noConn.title": "请选择一个连接开始",
  "search.noConn.sub": "统一的语义查询界面，可对任意后端执行检索。",
  "search.noConn.empty": "请先在「连接管理」中添加连接。",
  "search.targetCollection": "目标集合",
  "search.topK": "返回数量（Top K）",
  "search.modeText": "文本",
  "search.modeVector": "向量",
  "search.model": "嵌入模型",
  "search.queryText": "查询文本",
  "search.queryTextPlaceholder": "例如：如何重置密码？",
  "search.textHint": "文本在本机离线转换为向量，不会上传到任何服务器。",
  "search.queryVector": "查询向量",
  "search.queryPlaceholder": "0.12, -0.03, 0.88, ……（以逗号分隔的浮点数）",
  "search.queryHint": "粘贴查询文本对应的嵌入向量；若只想输入文字，用上面的「文本」模式。",
  "search.run": "▶ 开始检索",
  "search.running": "检索中…",
  "search.loadingModel": "正在加载模型（首次使用需下载）…",
  "search.modelReady": "模型就绪 · {dim} 维",
  "search.demo": "🎲 生成示例向量",
  "search.results": "检索结果",
  "search.hits": "— 共 {n} 条命中",
  "search.empty.title": "暂无结果",
  "search.empty.sub": "在上方执行一次检索，即可查看统一的结果格式（文本、分数、元数据）。",
  "search.badVector": "请粘贴以逗号分隔的向量（例如 `0.12, -0.03, ……`）",
  "search.badText": "请输入要检索的内容。",
  "search.noModel": "请先选择一个嵌入模型。",
  "search.noCollection": "请先选择目标集合。若上方下拉是空的，说明后端连不上，无法读取集合列表。",
  "search.dimMismatch":
    "维度不匹配：集合「{coll}」是 {collDim} 维，而模型「{model}」输出 {modelDim} 维。请改用与该模型一致的集合，或换一个模型。",
  "search.select": "请选择…",
  "search.noText": "— 未存储文本 —",
  "search.score": "分数 = {v}",

  // ── 导入 ───────────────────────────────────────────────
  "ingest.noConn.title": "请选择一个连接开始",
  "ingest.noConn.sub": "文本在本机向量化后写入集合。",
  "ingest.noConn.empty": "请先在「连接管理」中添加连接。",
  "ingest.collection": "目标集合",
  "ingest.collectionPlaceholder": "例如：knowledge_base",
  "ingest.collectionHint": "集合不存在时，会按模型维度自动创建。",
  "ingest.model": "嵌入模型",
  "ingest.texts": "要导入的文本",
  "ingest.textsPlaceholder":
    "每行一个文本块，例如：\n如何重置密码？\n退款需要几个工作日？\nHow do I cancel my subscription?",
  "ingest.textsHint": "每行会成为一个文本块，空行会被忽略。",
  "ingest.count": "已识别 {n} 个文本块",
  "ingest.run": "▶ 开始导入",
  "ingest.running": "正在向量化并写入…",
  "ingest.loadingModel": "正在加载模型（首次使用需下载，可能需要几分钟）…",
  "ingest.done": "已写入 {n} 个文本块到「{coll}」· {dim} 维",
  "ingest.createdSuffix": " · 集合已新建",
  "ingest.goSearch": "去查询 →",
  "ingest.badCollection": "请输入集合名称。",
  "ingest.badTexts": "请至少粘贴一行文本。",

  // ── 设置 ───────────────────────────────────────────────
  "settings.languageSection": "语言",
  "settings.language": "界面语言",
  "settings.languageHint": "立即生效，并在下次启动时保持。",
  "settings.storage": "数据存储",
  "settings.storagePath": "连接配置文件",
  "settings.storageHint": "仅保存在本机。关闭应用不会丢失连接配置。",
  "settings.modelSection": "本地嵌入模型",
  "settings.modelMirror": "模型下载镜像",
  "settings.modelMirrorPlaceholder": "留空自动依次尝试 huggingface.co → hf-mirror.com → 魔搭",
  "settings.modelMirrorHint":
    "模型仅首次使用需下载，之后可完全离线。留空时自动回退：huggingface.co → hf-mirror.com → ModelScope（魔搭）；填写后只从该地址下载。",
  "settings.about": "关于",
  "settings.version": "版本",
  "settings.stack": "技术栈",
};

const dicts: Record<Lang, Record<string, string>> = { en, zh };

interface I18nContextValue {
  lang: Lang;
  setLang: (lang: Lang) => void;
  t: (key: string, vars?: Record<string, string | number>) => string;
}

const I18nContext = createContext<I18nContextValue | null>(null);

function readInitialLang(): Lang {
  const saved = localStorage.getItem(STORAGE_KEY);
  if (saved === "zh" || saved === "en") return saved;
  // First launch: follow the OS / browser locale.
  return navigator.language.toLowerCase().startsWith("zh") ? "zh" : "en";
}

export function I18nProvider({ children }: { children: ReactNode }) {
  const [lang, setLangState] = useState<Lang>(readInitialLang);

  useEffect(() => {
    localStorage.setItem(STORAGE_KEY, lang);
    document.documentElement.lang = lang === "zh" ? "zh-CN" : "en";
  }, [lang]);

  const setLang = useCallback((next: Lang) => setLangState(next), []);

  const t = useCallback(
    (key: string, vars?: Record<string, string | number>) => {
      let text = dicts[lang][key] ?? dicts.en[key] ?? key;
      if (vars) {
        for (const [k, v] of Object.entries(vars)) {
          text = text.split(`{${k}}`).join(String(v));
        }
      }
      return text;
    },
    [lang],
  );

  const value = useMemo(() => ({ lang, setLang, t }), [lang, setLang, t]);

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n(): I18nContextValue {
  const ctx = useContext(I18nContext);
  if (!ctx) throw new Error("useI18n must be used inside <I18nProvider>");
  return ctx;
}
