import { useEffect, useState } from "react";
import { useI18n } from "../i18n";
import type { Lang } from "../i18n";
import { getStoragePath } from "../api";

export default function SettingsPage() {
  const { lang, setLang, t } = useI18n();
  const [storagePath, setStoragePath] = useState<string>("…");
  const [mirror, setMirror] = useState<string>(
    () => localStorage.getItem("dcvd.hfEndpoint") ?? "",
  );

  useEffect(() => {
    getStoragePath()
      .then(setStoragePath)
      .catch(() => setStoragePath("—"));
  }, []);

  useEffect(() => {
    if (mirror.trim()) localStorage.setItem("dcvd.hfEndpoint", mirror.trim());
    else localStorage.removeItem("dcvd.hfEndpoint");
  }, [mirror]);

  return (
    <div>
      <div className="card">
        <div className="panel-header">
          <div className="panel-title">{t("settings.languageSection")}</div>
        </div>
        <div className="form-row">
          <div className="form-field" style={{ maxWidth: 320 }}>
            <label>{t("settings.language")}</label>
            <select value={lang} onChange={(e) => setLang(e.target.value as Lang)}>
              <option value="en">English</option>
              <option value="zh">中文（简体）</option>
            </select>
            <div className="hint">{t("settings.languageHint")}</div>
          </div>
        </div>
      </div>

      <div className="card">
        <div className="panel-header">
          <div className="panel-title">{t("settings.storage")}</div>
        </div>
        <div className="chunk-detail" style={{ gridTemplateColumns: "120px 1fr" }}>
          <div className="label">{t("settings.storagePath")}</div>
          <div className="value mono" style={{ wordBreak: "break-all" }}>{storagePath}</div>
        </div>
        <div className="hint" style={{ marginTop: 8 }}>{t("settings.storageHint")}</div>
      </div>

      <div className="card">
        <div className="panel-header">
          <div className="panel-title">{t("settings.modelSection")}</div>
        </div>
        <div className="form-field" style={{ maxWidth: 520 }}>
          <label>{t("settings.modelMirror")}</label>
          <input
            className="mono"
            value={mirror}
            placeholder={t("settings.modelMirrorPlaceholder")}
            onChange={(e) => setMirror(e.target.value)}
          />
          <div className="hint">{t("settings.modelMirrorHint")}</div>
        </div>
      </div>

      <div className="card">
        <div className="panel-header">
          <div className="panel-title">{t("settings.about")}</div>
        </div>
        <div className="chunk-detail" style={{ gridTemplateColumns: "120px 1fr" }}>
          <div className="label">{t("settings.version")}</div>
          <div className="value mono">0.1.0</div>
          <div className="label">{t("settings.stack")}</div>
          <div className="value">Tauri 2 · Rust · React 18 · TypeScript</div>
        </div>
      </div>
    </div>
  );
}
