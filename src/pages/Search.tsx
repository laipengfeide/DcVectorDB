import { useEffect, useMemo, useState } from "react";
import {
  listCollections,
  searchVectors,
  listConnections,
  listEmbeddingModels,
  prepareEmbeddingModel,
  embedText,
} from "../api";
import type {
  Collection,
  ConnectionConfig,
  EmbeddingModelInfo,
  SearchResult,
} from "../types";
import { useI18n } from "../i18n";
import { useModelDownload } from "../useModelDownload";

interface Props {
  connectionId: string | null;
  onPick: (id: string) => void;
  initialCollection?: string | null;
}

export default function SearchPage({ connectionId, onPick, initialCollection }: Props) {
  const { t } = useI18n();
  const [conns, setConns] = useState<ConnectionConfig[]>([]);
  const [collections, setCollections] = useState<Collection[]>([]);
  const [activeColl, setActiveColl] = useState<string | null>(null);

  const [mode, setMode] = useState<"text" | "vector">("text");
  const [models, setModels] = useState<EmbeddingModelInfo[]>([]);
  const [model, setModel] = useState<string>("");
  const [queryText, setQueryText] = useState("");
  const [queryVector, setQueryVector] = useState("");
  const [readyDim, setReadyDim] = useState<number | null>(null);

  const [topK, setTopK] = useState(10);
  const [results, setResults] = useState<SearchResult[]>([]);
  const [loading, setLoading] = useState(false);
  const [stage, setStage] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);

  // 首次搜索会先下载模型，把下载百分比显示到按钮上。
  const download = useModelDownload(loading);
  const stageText = download
    ? `${t("search.loadingModel")} ${download.percent}%`
    : stage ?? t("search.running");

  useEffect(() => {
    listConnections().then(setConns).catch(() => {});
    listEmbeddingModels()
      .then((ms) => {
        setModels(ms);
        if (ms.length > 0) setModel((m) => m || ms[0].id);
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    if (!connectionId) return;
    listCollections(connectionId)
      .then((cs) => {
        setCollections(cs);
        // 从「知识导入」跳转过来时优先选中刚写入的集合
        if (initialCollection && cs.some((c) => c.name === initialCollection)) {
          setActiveColl(initialCollection);
        } else if (cs.length > 0 && !activeColl) {
          setActiveColl(cs[0].name);
        }
      })
      .catch((e) => setErr(String(e)));
  }, [connectionId, initialCollection]);

  const activeCollection = useMemo(
    () => collections.find((c) => c.name === activeColl) ?? null,
    [collections, activeColl],
  );

  const runSearch = async () => {
    if (!connectionId || !activeColl) return;
    setLoading(true);
    setErr(null);
    setResults([]);
    if (!activeColl) {
      setErr(t("search.noCollection"));
      return;
    }
    try {
      let vector: number[] = [];

      if (mode === "text") {
        if (!queryText.trim()) {
          setErr(t("search.badText"));
          return;
        }
        if (!model) {
          setErr(t("search.noModel"));
          return;
        }

        // 首次使用时模型需要下载，把阶段反馈出来避免用户以为卡死
        setStage(t("search.loadingModel"));
        const endpoint = localStorage.getItem("dcvd.hfEndpoint") ?? undefined;
        const info = await prepareEmbeddingModel(model, endpoint);
        setReadyDim(info.dimension);

        const collDim = activeCollection?.vector_dimension ?? null;
        if (collDim !== null && collDim !== info.dimension) {
          setErr(
            t("search.dimMismatch", {
              coll: activeColl,
              collDim,
              model,
              modelDim: info.dimension,
            }),
          );
          return;
        }

        setStage(t("search.running"));
        vector = await embedText(queryText, model, endpoint);
      } else {
        vector = queryVector
          .split(/[, \n]+/)
          .map((s) => s.trim())
          .filter(Boolean)
          .map(Number)
          .filter((n) => !Number.isNaN(n));

        if (vector.length === 0) {
          setErr(t("search.badVector"));
          return;
        }
      }

      setStage(t("search.running"));
      const out = await searchVectors(connectionId, activeColl, vector, topK);
      setResults(out);
    } catch (e) {
      setErr(String(e));
    } finally {
      setLoading(false);
      setStage(null);
    }
  };

  if (!connectionId) {
    return (
      <div className="card empty">
        <div className="icon">⚡</div>
        <h3>{t("search.noConn.title")}</h3>
        <div className="muted" style={{ marginTop: 4 }}>
          {t("search.noConn.sub")}
        </div>
        <div style={{ marginTop: 12, display: "flex", gap: 8, justifyContent: "center", flexWrap: "wrap" }}>
          {conns.map((c) => (
            <button key={c.id} className="btn" onClick={() => onPick(c.id)}>
              {c.name} <span className="muted">({c.adapter})</span>
            </button>
          ))}
          {conns.length === 0 && (
            <span className="muted">{t("search.noConn.empty")}</span>
          )}
        </div>
      </div>
    );
  }

  return (
    <div>
      {err && <div className="error-box">{err}</div>}

      <div className="card" style={{ marginBottom: 16 }}>
        <div className="form-row">
          <div className="form-field">
            <label>{t("search.targetCollection")}</label>
            <select value={activeColl ?? ""} onChange={(e) => setActiveColl(e.target.value)}>
              <option value="">{t("search.select")}</option>
              {collections.map((c) => (
                <option key={c.name} value={c.name}>
                  {c.name} · {c.vector_count} · dim {c.vector_dimension ?? "?"} · {c.distance_metric}
                </option>
              ))}
            </select>
          </div>
          <div className="form-field" style={{ maxWidth: 160 }}>
            <label>{t("search.topK")}</label>
            <input
              type="number"
              min={1}
              max={100}
              value={topK}
              onChange={(e) => setTopK(Number(e.target.value))}
            />
          </div>
        </div>

        <div className="form-field" style={{ marginBottom: 12 }}>
          <label>{t("search.modeText")} / {t("search.modeVector")}</label>
          <div className="seg">
            <button
              className={`seg-item ${mode === "text" ? "active" : ""}`}
              onClick={() => setMode("text")}
            >
              ✎ {t("search.modeText")}
            </button>
            <button
              className={`seg-item ${mode === "vector" ? "active" : ""}`}
              onClick={() => setMode("vector")}
            >
              [ ] {t("search.modeVector")}
            </button>
          </div>
        </div>

        {mode === "text" ? (
          <>
            <div className="form-field" style={{ marginBottom: 12 }}>
              <label>{t("search.queryText")}</label>
              <textarea
                rows={3}
                placeholder={t("search.queryTextPlaceholder")}
                value={queryText}
                onChange={(e) => setQueryText(e.target.value)}
              />
              <div className="hint">{t("search.textHint")}</div>
            </div>
            <div className="form-row">
              <div className="form-field" style={{ maxWidth: 420 }}>
                <label>{t("search.model")}</label>
                <select value={model} onChange={(e) => { setModel(e.target.value); setReadyDim(null); }}>
                  {models.map((m) => (
                    <option key={m.id} value={m.id}>
                      {m.display_name} · {m.dimension} dim · {m.size_mb} MB
                    </option>
                  ))}
                </select>
              </div>
            </div>
          </>
        ) : (
          <div className="form-field" style={{ marginBottom: 12 }}>
            <label>{t("search.queryVector")}</label>
            <textarea
              className="mono"
              rows={3}
              placeholder={t("search.queryPlaceholder")}
              value={queryVector}
              onChange={(e) => setQueryVector(e.target.value)}
            />
            <div className="hint">{t("search.queryHint")}</div>
          </div>
        )}

        <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
          <button className="btn btn-primary" onClick={runSearch} disabled={loading || !activeColl}>
            {loading ? stageText : t("search.run")}
          </button>
          {mode === "vector" && (
            <button
              className="btn"
              onClick={() => {
                const dim = activeCollection?.vector_dimension ?? 128;
                setQueryVector(
                  Array.from({ length: dim }, (_, i) => (Math.sin((i + 1) * 0.17) * 0.5).toFixed(3)).join(", "),
                );
              }}
              disabled={!activeColl}
            >
              {t("search.demo")}
            </button>
          )}
          {mode === "text" && readyDim !== null && (
            <span className="muted">{t("search.modelReady", { dim: readyDim })}</span>
          )}
        </div>
      </div>

      <div className="panel-header">
        <div className="panel-title">
          {t("search.results")}
          {results.length > 0 && (
            <span className="muted" style={{ marginLeft: 6 }}>
              {t("search.hits", { n: results.length })}
            </span>
          )}
        </div>
      </div>

      {results.length === 0 && !loading && !err && (
        <div className="card empty">
          <div className="icon">🔎</div>
          <h3>{t("search.empty.title")}</h3>
          <div className="muted" style={{ marginTop: 4 }}>
            {t("search.empty.sub")}
          </div>
        </div>
      )}

      {results.map((r) => (
        <div key={r.id} className="result-card">
          <div className="result-header">
            <span className="mono" style={{ fontSize: 12, color: "var(--text-muted)" }}>
              {r.id}
            </span>
            <span className="result-score">{t("search.score", { v: r.score.toFixed(4) })}</span>
          </div>
          <div className="result-text">
            {r.text ?? <span className="muted">{t("search.noText")}</span>}
          </div>
          <div className="result-meta">
            {Object.entries(r.metadata).map(([k, v]) => (
              <span key={k} className="meta-chip">
                {k}={String(v).slice(0, 80)}
              </span>
            ))}
          </div>
        </div>
      ))}
    </div>
  );
}
