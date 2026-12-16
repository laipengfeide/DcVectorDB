import { useEffect, useState } from "react";
import ConnectionsPage from "./pages/Connections";
import AuditPage from "./pages/Audit";
import SearchPage from "./pages/Search";
import IngestPage from "./pages/Ingest";
import SettingsPage from "./pages/Settings";
import { useI18n } from "./i18n";
import { listConnections } from "./api";
import type { ConnectionConfig } from "./types";
import appIcon from "./assets/app-icon.png";

type View = "connections" | "audit" | "search" | "ingest" | "settings";

export default function App() {
  const { t } = useI18n();

  const [view, setView] = useState<View>(() => {
    const saved = localStorage.getItem("dcvd.view");
    return (saved as View) || "connections";
  });

  useEffect(() => {
    localStorage.setItem("dcvd.view", view);
  }, [view]);

  const [activeConnId, setActiveConnId] = useState<string | null>(() =>
    localStorage.getItem("dcvd.activeConn")
  );

  useEffect(() => {
    if (activeConnId) localStorage.setItem("dcvd.activeConn", activeConnId);
  }, [activeConnId]);

  // 导入完成后跳到语义查询页，并聚焦到刚写入的集合。
  const [focusCollection, setFocusCollection] = useState<string | null>(null);

  // 顶栏要显示「已连接」的是哪一条连接，需要名称而不是内部 id。
  // 连接可能在连接管理页被新建/改名/删除，所以每次切换页面都重新拉一次。
  const [conns, setConns] = useState<ConnectionConfig[]>([]);
  useEffect(() => {
    listConnections()
      .then(setConns)
      .catch(() => {});
  }, [view]);

  const activeConn = conns.find((c) => c.id === activeConnId);

  const headerKey: Record<View, string> = {
    connections: "connections",
    audit: "audit",
    search: "search",
    ingest: "ingest",
    settings: "settings",
  };
  const hk = headerKey[view];

  return (
    <div className="app">
      <aside className="sidebar">
        <div className="sidebar-brand">
          <div className="brand-row">
            <img className="brand-logo" src={appIcon} alt="" />
            <h1>DcVectorDB</h1>
          </div>
          <div className="sub">{t("app.brandSub")}</div>
        </div>
        <nav className="nav-group">
          <div className="nav-section">{t("nav.workspace")}</div>
          <button
            className={`nav-item ${view === "connections" ? "active" : ""}`}
            onClick={() => setView("connections")}
          >
            <span className="icon">🔌</span> {t("nav.connections")}
          </button>
          <button
            className={`nav-item ${view === "audit" ? "active" : ""}`}
            onClick={() => setView("audit")}
          >
            <span className="icon">🔍</span> {t("nav.audit")}
          </button>
          <button
            className={`nav-item ${view === "search" ? "active" : ""}`}
            onClick={() => setView("search")}
          >
            <span className="icon">⚡</span> {t("nav.search")}
          </button>
          <button
            className={`nav-item ${view === "ingest" ? "active" : ""}`}
            onClick={() => setView("ingest")}
          >
            <span className="icon">📥</span> {t("nav.ingest")}
          </button>

          <div className="nav-section">{t("nav.system")}</div>
          <button
            className={`nav-item ${view === "settings" ? "active" : ""}`}
            onClick={() => setView("settings")}
          >
            <span className="icon">⚙</span> {t("nav.settings")}
          </button>
        </nav>
      </aside>

      <main className="main">
        <header className="main-header">
          <h2>{t(`header.${hk}.title`)}</h2>
          <span className="breadcrumb">
            <span className="dot dot-off" />
            {t(`header.${hk}.sub`)}
          </span>
          {activeConnId && view !== "connections" && (
            <div
              className="connected-info"
              style={{ marginLeft: "auto" }}
              title={
                activeConn
                  ? `${activeConn.adapter} · ${activeConn.uri}`
                  : activeConnId
              }
            >
              <span className="dot dot-ok" />
              <span>
                {t("header.connected", {
                  name: activeConn?.name || activeConnId,
                })}
              </span>
            </div>
          )}
        </header>
        <div className="main-content">
          {view === "connections" && (
            <ConnectionsPage onSelect={(id) => setActiveConnId(id)} activeId={activeConnId} />
          )}
          {view === "audit" && (
            <AuditPage connectionId={activeConnId} onPick={setActiveConnId} />
          )}
          {view === "search" && (
            <SearchPage
              connectionId={activeConnId}
              onPick={setActiveConnId}
              initialCollection={focusCollection}
            />
          )}
          {view === "ingest" && (
            <IngestPage
              connectionId={activeConnId}
              onPick={setActiveConnId}
              onImported={(coll) => {
                setFocusCollection(coll);
                setView("search");
              }}
            />
          )}
          {view === "settings" && <SettingsPage />}
        </div>
      </main>
    </div>
  );
}
