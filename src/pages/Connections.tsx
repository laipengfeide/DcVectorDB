import { useEffect, useState } from "react";
import {
  listAdapters,
  listConnections,
  saveConnection,
  deleteConnection,
  testConnection,
  getCapabilities,
} from "../api";
import type {
  AdapterCapabilities,
  ConnectionConfig,
  HealthCheck,
} from "../types";
import type { AdapterInfo } from "../api";
import { useI18n } from "../i18n";

interface Props {
  onSelect: (id: string) => void;
  activeId: string | null;
}

function uid() {
  return Math.random().toString(36).slice(2, 10);
}

/** 各后端的默认地址，切换适配器时据此改写端口。 */
const ADAPTER_DEFAULT_URI: Record<string, string> = {
  chroma: "http://localhost:8000",
  qdrant: "http://localhost:6333",
  // Milvus 的业务 REST 接口在 19530，健康检查 /healthz 另外在 9091
  milvus: "http://localhost:19530",
  pgvector: "http://localhost:8080",
};

/** Milvus 需要单独的健康检查地址（9091），其它后端留空由适配器自己推导。 */
function defaultHealthUri(adapter: string, uri: string): string | undefined {
  return adapter === "milvus"
    ? withDefaultPort(uri, "http://localhost:9091")
    : undefined;
}

/**
 * 把 URI 的端口换成目标适配器的默认端口，host 与是否带 scheme 保持原样。
 * 空 URI 直接用该适配器的默认地址。
 */
function withDefaultPort(uri: string, defaultUri?: string): string {
  if (!defaultUri) return uri;
  const port = defaultUri.split(":")[2]?.replace(/\/.*$/, "") ?? "";
  const raw = uri.trim();
  if (!raw) return defaultUri;

  const hasScheme = /^[a-z][a-z0-9+.-]*:\/\//i.test(raw);
  try {
    const u = new URL(hasScheme ? raw : `http://${raw}`);
    if (!port) {
      u.port = "";
    } else {
      u.port = port;
    }
    const out = u.toString().replace(/\/$/, "");
    return hasScheme ? out : out.replace(/^http:\/\//i, "");
  } catch {
    return raw;
  }
}

export default function ConnectionsPage({ onSelect, activeId }: Props) {
  const { t } = useI18n();
  const [conns, setConns] = useState<ConnectionConfig[]>([]);
  const [adapters, setAdapters] = useState<AdapterInfo[]>([]);
  const [showForm, setShowForm] = useState(false);
  const [editing, setEditing] = useState<ConnectionConfig | null>(null);
  const [testing, setTesting] = useState<string | null>(null);
  const [healthMap, setHealthMap] = useState<Record<string, HealthCheck>>({});
  const [capsMap, setCapsMap] = useState<Record<string, AdapterCapabilities>>({});
  const [err, setErr] = useState<string | null>(null);

  const refresh = async () => {
    try {
      setConns(await listConnections());
      setErr(null);
    } catch (e) {
      setErr(String(e));
    }
  };

  useEffect(() => {
    refresh();
    listAdapters().then(setAdapters).catch(() => {});
  }, []);

  const handleTest = async (cfg: ConnectionConfig) => {
    setTesting(cfg.id);
    try {
      const hc = await testConnection(cfg);
      setHealthMap((m) => ({ ...m, [cfg.id]: hc }));
    } catch (e) {
      setHealthMap((m) => ({
        ...m,
        [cfg.id]: {
          ok: false,
          latency_ms: 0,
          message: String(e),
        },
      }));
    }
    setTesting(null);
  };

  const handleDelete = async (id: string) => {
    if (!confirm(t("conn.deleteConfirm"))) return;
    try {
      await deleteConnection(id);
      refresh();
    } catch (e) {
      setErr(String(e));
    }
  };

  const handleSave = async (cfg: ConnectionConfig) => {
    try {
      await saveConnection(cfg);
      setShowForm(false);
      setEditing(null);
      refresh();
    } catch (e) {
      setErr(String(e));
    }
  };

  const handleSelect = async (id: string) => {
    onSelect(id);
    // eagerly fetch capabilities so the Audit/Search pages can gate UI
    try {
      const caps = await getCapabilities(id);
      setCapsMap((m) => ({ ...m, [id]: caps }));
    } catch {}
  };

  return (
    <div>
      {err && <div className="error-box">{err}</div>}

      <div className="panel-header">
        <div className="panel-title">{t("conn.title")}</div>
        <button className="btn btn-primary" onClick={() => { setEditing(null); setShowForm(true); }}>
          {t("conn.new")}
        </button>
      </div>

      {conns.length === 0 ? (
        <div className="card empty">
          <div className="icon">🔌</div>
          <h3>{t("conn.empty.title")}</h3>
          <div className="muted" style={{ marginTop: 4 }}>
            {t("conn.empty.sub")}
          </div>
        </div>
      ) : (
        <div className="connection-grid">
          {conns.map((c) => {
            const hc = healthMap[c.id];
            const caps = capsMap[c.id];
            const isActive = activeId === c.id;
            return (
              <div key={c.id} className="conn-card" style={isActive ? { borderColor: "var(--accent)" } : undefined}>
                <div className="conn-card-header">
                  <div>
                    <div className="conn-name">{c.name}</div>
                    <div className="conn-adapter">{c.adapter}</div>
                  </div>
                  {hc ? (
                    hc.ok ? (
                      <span className="badge badge-ok">
                        <span className="dot dot-ok" /> {t("conn.ok", { ms: hc.latency_ms })}
                      </span>
                    ) : (
                      <span className="badge badge-err" title={hc.message ?? ""}>
                        <span className="dot dot-err" /> {t("conn.fail")}
                      </span>
                    )
                  ) : (
                    <span className="badge badge-default">
                      <span className="dot dot-off" /> {t("conn.untested")}
                    </span>
                  )}
                </div>
                <div className="conn-uri" title={c.uri}>{c.uri}</div>
                {hc && !hc.ok && hc.message && (
                  <div
                    className="mono"
                    style={{ fontSize: 11, color: "var(--danger)", marginBottom: 10, wordBreak: "break-all" }}
                  >
                    {hc.message}
                  </div>
                )}

                {caps && (
                  <div className="cap-grid" style={{ marginBottom: 12 }}>
                    <Cap label={t("conn.cap.create")} ok={caps.create_collection} />
                    <Cap label={t("conn.cap.hybrid")} ok={caps.hybrid_search} />
                    <Cap label={t("conn.cap.filter")} ok={caps.advanced_filter_dsl} />
                    <Cap label={t("conn.cap.meta")} ok={caps.update_metadata} />
                  </div>
                )}

                <div className="conn-actions">
                  <button
                    className="btn btn-sm btn-ghost"
                    disabled={testing === c.id}
                    onClick={() => handleTest(c)}
                  >
                    {testing === c.id ? t("conn.testing") : t("conn.test")}
                  </button>
                  <button
                    className="btn btn-sm btn-ghost"
                    onClick={() => { setEditing(c); setShowForm(true); }}
                  >
                    {t("conn.edit")}
                  </button>
                  <button
                    className={`btn btn-sm ${isActive ? "btn-primary" : "btn-ghost"}`}
                    onClick={() => handleSelect(c.id)}
                  >
                    {isActive ? t("conn.active") : t("conn.connect")}
                  </button>
                  <button
                    className="btn btn-sm btn-ghost"
                    onClick={() => handleDelete(c.id)}
                  >
                    🗑
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}

      {showForm && (
        <ConnectionForm
          adapters={adapters}
          initial={editing}
          onSave={handleSave}
          onCancel={() => { setShowForm(false); setEditing(null); }}
        />
      )}
    </div>
  );
}

function Cap({ label, ok }: { label: string; ok: boolean }) {
  return (
    <div className="cap-item">
      <span className={ok ? "tick" : "cross"}>{ok ? "✓" : "✗"}</span>
      <span style={{ opacity: ok ? 1 : 0.6 }}>{label}</span>
    </div>
  );
}

// ── Connection form modal ────────────────────────────────

function ConnectionForm({
  adapters,
  initial,
  onSave,
  onCancel,
}: {
  adapters: AdapterInfo[];
  initial: ConnectionConfig | null;
  onSave: (c: ConnectionConfig) => void;
  onCancel: () => void;
}) {
  const { t } = useI18n();
  const initAdapter = adapters[0]?.name ?? "chroma";
  const initUri = ADAPTER_DEFAULT_URI[initAdapter] ?? "";
  const [form, setForm] = useState<ConnectionConfig>(
    initial ?? {
      id: uid(),
      name: "",
      adapter: initAdapter,
      uri: initUri,
      api_key: undefined,
      database: undefined,
      health_uri: defaultHealthUri(initAdapter, initUri),
    }
  );

  // 切换适配器时只换端口，保留用户已填的 host（多数人主机不变、端口不同）。
  const switchAdapter = (next: string) => {
    const uri = withDefaultPort(form.uri, ADAPTER_DEFAULT_URI[next]);
    setForm({
      ...form,
      adapter: next,
      uri,
      health_uri: defaultHealthUri(next, uri),
    });
  };

  return (
    <div className="modal-overlay" onClick={onCancel}>
      <div className="modal" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h3>{initial ? t("form.editTitle") : t("form.newTitle")}</h3>
          <button className="btn btn-ghost btn-sm" onClick={onCancel}>✕</button>
        </div>
        <div className="modal-body">
          <div className="form-row">
            <div className="form-field">
              <label>{t("form.name")}</label>
              <input
                value={form.name}
                placeholder={t("form.namePlaceholder")}
                onChange={(e) => setForm({ ...form, name: e.target.value })}
              />
            </div>
            <div className="form-field">
              <label>{t("form.adapter")}</label>
              <select
                value={form.adapter}
                onChange={(e) => switchAdapter(e.target.value)}
              >
                {adapters.map((a) => (
                  <option key={a.name} value={a.name}>
                    {a.display_name} ({a.name})
                  </option>
                ))}
              </select>
            </div>
          </div>
          <div className="form-row">
            <div className="form-field">
              <label>{t("form.uri")}</label>
              <input
                className="mono"
                value={form.uri}
                placeholder={ADAPTER_DEFAULT_URI[form.adapter]}
                onChange={(e) =>
                  setForm({
                    ...form,
                    uri: e.target.value,
                    health_uri:
                      form.adapter === "milvus"
                        ? withDefaultPort(e.target.value, "http://localhost:9091")
                        : undefined,
                  })
                }
              />
              <div className="hint">
                {form.adapter === "milvus"
                  ? t("form.uriHintMilvus")
                  : t("form.uriHint")}
              </div>
            </div>
            {form.adapter === "milvus" && (
              <div className="form-field">
                <label>{t("form.healthUri")}</label>
                <input
                  className="mono"
                  value={form.health_uri ?? ""}
                  placeholder="http://localhost:9091"
                  onChange={(e) =>
                    setForm({ ...form, health_uri: e.target.value || undefined })
                  }
                />
                <div className="hint">{t("form.healthUriHint")}</div>
              </div>
            )}
          </div>
          <div className="form-row">
            <div className="form-field">
              <label>{t("form.apiKey")}</label>
              <input
                type="password"
                value={form.api_key ?? ""}
                placeholder={t("form.optional")}
                onChange={(e) => setForm({ ...form, api_key: e.target.value || undefined })}
              />
            </div>
            <div className="form-field">
              <label>{t("form.database")}</label>
              <input
                value={form.database ?? ""}
                placeholder={t("form.default")}
                onChange={(e) => setForm({ ...form, database: e.target.value || undefined })}
              />
              <div className="hint">{t("form.databaseHint")}</div>
            </div>
          </div>
        </div>
        <div className="modal-footer">
          <button className="btn" onClick={onCancel}>{t("form.cancel")}</button>
          <button
            className="btn btn-primary"
            disabled={!form.name || !form.uri}
            onClick={() => onSave(form)}
          >
            {initial ? t("form.save") : t("form.add")}
          </button>
        </div>
      </div>
    </div>
  );
}
