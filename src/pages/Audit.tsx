import { useEffect, useState } from "react";
import {
  listCollections,
  listVectors,
  getVector,
  deleteVectors,
  listConnections,
  getCapabilities,
} from "../api";
import type {
  Collection,
  ConnectionConfig,
  FilterExpr,
  Page,
  VectorRecord,
  VectorRecordSummary,
  AdapterCapabilities,
} from "../types";
import { useI18n } from "../i18n";

interface Props {
  connectionId: string | null;
  onPick: (id: string) => void;
}

export default function AuditPage({ connectionId, onPick }: Props) {
  const { t } = useI18n();
  const [conns, setConns] = useState<ConnectionConfig[]>([]);
  const [collections, setCollections] = useState<Collection[]>([]);
  const [activeColl, setActiveColl] = useState<string | null>(null);
  const [page, setPage] = useState<Page<VectorRecordSummary> | null>(null);
  const [pagination, setPagination] = useState({ offset: 0, limit: 50 });
  const [filterText, setFilterText] = useState("");
  const [selected, setSelected] = useState<VectorRecord | null>(null);
  const [loading, setLoading] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [caps, setCaps] = useState<AdapterCapabilities | null>(null);

  useEffect(() => {
    listConnections().then(setConns).catch(() => {});
  }, []);

  useEffect(() => {
    if (!connectionId) return;
    getCapabilities(connectionId).then(setCaps).catch(() => setCaps(null));
  }, [connectionId]);

  useEffect(() => {
    if (!connectionId) return;
    setErr(null);
    listCollections(connectionId)
      .then((cs) => {
        setCollections(cs);
        if (cs.length > 0 && !activeColl) setActiveColl(cs[0].name);
      })
      .catch((e) => setErr(String(e)));
  }, [connectionId]);

  useEffect(() => {
    if (!connectionId || !activeColl) return;
    setLoading(true);
    setErr(null);

    let filter: FilterExpr | undefined;
    if (filterText.trim() && caps?.metadata_filter) {
      // naive search: match any metadata value OR text
      filter = {
        type: "or",
        conditions: [
          { type: "condition", field: "source", op: "contains", value: filterText },
          { type: "condition", field: "status", op: "eq", value: filterText },
        ],
      };
    }

    listVectors(connectionId, activeColl, pagination, filter)
      .then((p) => setPage(p))
      .catch((e) => setErr(String(e)))
      .finally(() => setLoading(false));
  }, [connectionId, activeColl, pagination.offset, pagination.limit, filterText]);

  const openChunk = async (id: string) => {
    if (!connectionId || !activeColl) return;
    try {
      setSelected(await getVector(connectionId, activeColl, id));
    } catch (e) {
      setErr(String(e));
    }
  };

  const deleteSelected = async () => {
    if (!connectionId || !activeColl || !selected) return;
    if (!confirm(t("audit.deleteConfirm", { id: selected.id }))) return;
    try {
      await deleteVectors(connectionId, activeColl, [selected.id]);
      setSelected(null);
      // refresh page
      listVectors(connectionId, activeColl, pagination)
        .then(setPage)
        .catch((e) => setErr(String(e)));
    } catch (e) {
      setErr(String(e));
    }
  };

  if (!connectionId) {
    return (
      <div className="card empty">
        <div className="icon">🔗</div>
        <h3>{t("audit.noConn.title")}</h3>
        <div className="muted" style={{ marginTop: 4 }}>
          {t("audit.noConn.sub")}
        </div>
        <div style={{ marginTop: 12, display: "flex", gap: 8, justifyContent: "center", flexWrap: "wrap" }}>
          {conns.map((c) => (
            <button key={c.id} className="btn" onClick={() => onPick(c.id)}>
              {c.name} <span className="muted">({c.adapter})</span>
            </button>
          ))}
          {conns.length === 0 && (
            <span className="muted">{t("audit.noConn.empty")}</span>
          )}
        </div>
      </div>
    );
  }

  return (
    <div>
      {err && <div className="error-box">{err}</div>}

      <div className="audit-toolbar">
        <select value={activeColl ?? ""} onChange={(e) => { setActiveColl(e.target.value); setPagination({ offset: 0, limit: pagination.limit }); setSelected(null); }}>
          <option value="">{t("audit.selectCollection")}</option>
          {collections.map((c) => (
            <option key={c.name} value={c.name}>
              {c.name} · {c.vector_count} · dim {c.vector_dimension ?? "?"}
            </option>
          ))}
        </select>

        <input
          type="text"
          placeholder={caps?.metadata_filter ? t("audit.filterPlaceholder") : t("audit.filterUnsupported")}
          value={filterText}
          disabled={!caps?.metadata_filter}
          onChange={(e) => { setFilterText(e.target.value); setPagination({ offset: 0, limit: pagination.limit }); }}
        />

        <select
          value={pagination.limit}
          onChange={(e) => setPagination((p) => ({ ...p, limit: Number(e.target.value), offset: 0 }))}
        >
          <option value={25}>{t("audit.perPage", { n: 25 })}</option>
          <option value={50}>{t("audit.perPage", { n: 50 })}</option>
          <option value={100}>{t("audit.perPage", { n: 100 })}</option>
        </select>

        {caps && (
          <span className="muted">
            {t("audit.advDsl")} {caps.advanced_filter_dsl ? "✓" : "✗"} ·{" "}
            {t("audit.updateMeta")} {caps.update_metadata ? "✓" : "✗"}
          </span>
        )}
      </div>

      {loading && <div className="loading">{t("audit.loading")}</div>}

      {page && !loading && (
        <>
          <div className="card" style={{ marginBottom: 16 }}>
            <div className="panel-header">
              <div className="panel-title">
                {t("audit.pageInfo", {
                  shown: page.items.length,
                  total: page.total,
                  offset: page.offset,
                })}
              </div>
              <div style={{ display: "flex", gap: 8 }}>
                <button
                  className="btn btn-sm"
                  disabled={page.offset === 0}
                  onClick={() => setPagination((p) => ({ ...p, offset: Math.max(0, p.offset - p.limit) }))}
                >
                  {t("audit.prev")}
                </button>
                <button
                  className="btn btn-sm"
                  disabled={page.offset + page.limit >= page.total}
                  onClick={() => setPagination((p) => ({ ...p, offset: p.offset + p.limit }))}
                >
                  {t("audit.next")}
                </button>
              </div>
            </div>

            <table>
              <thead>
                <tr>
                  <th>{t("audit.th.id")}</th>
                  <th>{t("audit.th.text")}</th>
                  <th>{t("audit.th.meta")}</th>
                  <th style={{ width: 100 }}>{t("audit.th.actions")}</th>
                </tr>
              </thead>
              <tbody>
                {page.items.map((v) => (
                  <tr key={v.id}>
                    <td className="mono" style={{ maxWidth: 200, overflow: "hidden", textOverflow: "ellipsis" }}>
                      {v.id}
                    </td>
                    <td style={{ maxWidth: 400, color: "var(--text-secondary)" }}>
                      {v.text?.slice(0, 120) ?? <span className="muted">—</span>}
                      {v.text && v.text.length > 120 ? "…" : ""}
                    </td>
                    <td>
                      <div style={{ display: "flex", flexWrap: "wrap", gap: 4 }}>
                        {Object.entries(v.metadata).map(([k, val]) => (
                          <span key={k} className="meta-chip">
                            {k}={JSON.stringify(val)}
                          </span>
                        ))}
                        {Object.keys(v.metadata).length === 0 && <span className="muted">—</span>}
                      </div>
                    </td>
                    <td>
                      <button className="btn btn-sm btn-ghost" onClick={() => openChunk(v.id)}>
                        {t("audit.inspect")}
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>

          {selected && <ChunkDetail record={selected} onClose={() => setSelected(null)} onDelete={deleteSelected} />}
        </>
      )}
    </div>
  );
}

function ChunkDetail({
  record,
  onClose,
  onDelete,
}: {
  record: VectorRecord;
  onClose: () => void;
  onDelete: () => void;
}) {
  const { t } = useI18n();
  const [showVector, setShowVector] = useState(false);
  const preview = record.vector.slice(0, Math.min(record.vector.length, 64));

  return (
    <div className="modal-overlay" onClick={onClose}>
      <div className="modal" style={{ width: 720 }} onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h3>{t("audit.detail.title")}</h3>
          <button className="btn btn-ghost btn-sm" onClick={onClose}>✕</button>
        </div>
        <div className="modal-body">
          <div className="chunk-detail">
            <div className="label">{t("audit.detail.id")}</div>
            <div className="value mono">{record.id}</div>
            <div className="label">{t("audit.detail.dim")}</div>
            <div className="value">{record.vector.length}</div>
            <div className="label">{t("audit.detail.meta")}</div>
            <div className="value">
              <pre className="mono" style={{ fontSize: 11, background: "var(--bg-0)", padding: 8, borderRadius: 4 }}>
                {JSON.stringify(record.metadata, null, 2)}
              </pre>
            </div>
            <div className="label">{t("audit.detail.text")}</div>
            <div className="value" style={{ whiteSpace: "pre-wrap", maxHeight: 300, overflow: "auto" }}>
              {record.text ?? <span className="muted">{t("audit.noText")}</span>}
            </div>
            <div className="label">{t("audit.detail.embedding")}</div>
            <div className="value">
              <button className="btn btn-sm" onClick={() => setShowVector((s) => !s)}>
                {showVector ? t("audit.hideVector") : t("audit.showVector")}
              </button>
              {showVector && (
                <div className="vector-preview" style={{ marginTop: 8 }}>
                  [
                  {preview.map((f) => f.toFixed(4)).join(", ")}
                  {record.vector.length > 64
                    ? t("audit.more", { n: record.vector.length - 64 })
                    : ""}
                  ]
                </div>
              )}
            </div>
          </div>
        </div>
        <div className="modal-footer">
          <button className="btn btn-danger" onClick={onDelete}>{t("audit.delete")}</button>
          <button className="btn" onClick={onClose}>{t("audit.close")}</button>
        </div>
      </div>
    </div>
  );
}
