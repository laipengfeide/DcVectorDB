import { useEffect, useMemo, useState } from "react";
import { ingestTexts, listConnections, listEmbeddingModels } from "../api";
import type { ConnectionConfig, EmbeddingModelInfo, IngestReport } from "../types";
import { useI18n } from "../i18n";
import { useModelDownload } from "../useModelDownload";

interface Props {
  connectionId: string | null;
  onPick: (id: string) => void;
  onImported: (collection: string) => void;
}

export default function IngestPage({ connectionId, onPick, onImported }: Props) {
  const { t } = useI18n();
  const [conns, setConns] = useState<ConnectionConfig[]>([]);
  const [models, setModels] = useState<EmbeddingModelInfo[]>([]);
  const [model, setModel] = useState("");
  const [collection, setCollection] = useState("knowledge_base");
  const [raw, setRaw] = useState("");

  const [running, setRunning] = useState(false);
  const [stage, setStage] = useState<string | null>(null);
  const [report, setReport] = useState<IngestReport | null>(null);
  const [err, setErr] = useState<string | null>(null);

  // 首次导入会先下载模型，这里把百分比显示到按钮上。
  const download = useModelDownload(running);
  const stageText = download
    ? `${t("ingest.loadingModel")} ${download.percent}%`
    : stage ?? t("ingest.running");

  useEffect(() => {
    listConnections().then(setConns).catch(() => {});
    listEmbeddingModels()
      .then((ms) => {
        setModels(ms);
        if (ms.length > 0) setModel((m) => m || ms[0].id);
      })
      .catch(() => {});
  }, []);

  const lines = useMemo(
    () => raw.split(/\r?\n/).map((s) => s.trim()).filter(Boolean),
    [raw],
  );

  const run = async () => {
    if (!connectionId) return;
    setErr(null);
    setReport(null);

    if (!collection.trim()) {
      setErr(t("ingest.badCollection"));
      return;
    }
    if (lines.length === 0) {
      setErr(t("ingest.badTexts"));
      return;
    }

    setRunning(true);
    try {
      setStage(t("ingest.loadingModel"));
      const endpoint = localStorage.getItem("dcvd.hfEndpoint") ?? undefined;
      setStage(t("ingest.running"));
      const r = await ingestTexts(
        connectionId,
        collection.trim(),
        lines,
        model,
        endpoint,
      );
      setReport(r);
    } catch (e) {
      setErr(String(e));
    } finally {
      setRunning(false);
      setStage(null);
    }
  };

  if (!connectionId) {
    return (
      <div className="card empty">
        <div className="icon">📥</div>
        <h3>{t("ingest.noConn.title")}</h3>
        <div className="muted" style={{ marginTop: 4 }}>
          {t("ingest.noConn.sub")}
        </div>
        <div style={{ marginTop: 12, display: "flex", gap: 8, justifyContent: "center", flexWrap: "wrap" }}>
          {conns.map((c) => (
            <button key={c.id} className="btn" onClick={() => onPick(c.id)}>
              {c.name} <span className="muted">({c.adapter})</span>
            </button>
          ))}
          {conns.length === 0 && (
            <span className="muted">{t("ingest.noConn.empty")}</span>
          )}
        </div>
      </div>
    );
  }

  return (
    <div>
      {err && <div className="error-box">{err}</div>}
      {report && (
        <div className="success-box">
          {t("ingest.done", {
            n: report.inserted,
            coll: report.collection,
            dim: report.dimension,
          })}
          {report.created_collection ? t("ingest.createdSuffix") : ""}
          <button
            className="btn btn-sm"
            style={{ marginLeft: 12 }}
            onClick={() => onImported(report.collection)}
          >
            {t("ingest.goSearch")}
          </button>
        </div>
      )}

      <div className="card">
        <div className="form-row">
          <div className="form-field">
            <label>{t("ingest.collection")}</label>
            <input
              className="mono"
              value={collection}
              placeholder={t("ingest.collectionPlaceholder")}
              onChange={(e) => setCollection(e.target.value)}
            />
            <div className="hint">{t("ingest.collectionHint")}</div>
          </div>
          <div className="form-field">
            <label>{t("ingest.model")}</label>
            <select value={model} onChange={(e) => setModel(e.target.value)}>
              {models.map((m) => (
                <option key={m.id} value={m.id}>
                  {m.display_name} · {m.dimension} dim · {m.size_mb} MB
                </option>
              ))}
            </select>
          </div>
        </div>

        <div className="form-field" style={{ marginBottom: 12 }}>
          <label>{t("ingest.texts")}</label>
          <textarea
            rows={9}
            placeholder={t("ingest.textsPlaceholder")}
            value={raw}
            onChange={(e) => setRaw(e.target.value)}
          />
          <div className="hint">
            {t("ingest.textsHint")}
            {lines.length > 0 && (
              <span style={{ marginLeft: 8 }}>{t("ingest.count", { n: lines.length })}</span>
            )}
          </div>
        </div>

        <button className="btn btn-primary" onClick={run} disabled={running}>
          {running ? stageText : t("ingest.run")}
        </button>
      </div>
    </div>
  );
}
