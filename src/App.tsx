import { useEffect, useState } from "react";
import { api, Settings } from "./lib/api";
import NewJob from "./views/NewJob";
import SettingsView from "./views/Settings";
import "./App.css";

type View = "new" | "settings";

export default function App() {
  const [view, setView] = useState<View>("new");
  const [settings, setSettings] = useState<Settings | null>(null);
  const [hasKey, setHasKey] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    Promise.all([api.getSettings(), api.hasApiKey()])
      .then(([s, k]) => {
        setSettings(s);
        setHasKey(k);
        if (!k) setView("settings");
      })
      .catch((e) => setError(String(e)));
  }, []);

  return (
    <div className="shell">
      <aside className="sidebar">
        <div className="brand">
          <span className="brand-mark">▶</span> Clipper
        </div>
        <nav>
          <button className={view === "new" ? "active" : ""} onClick={() => setView("new")}>
            New clips
          </button>
          <button className={view === "settings" ? "active" : ""} onClick={() => setView("settings")}>
            Settings
            {!hasKey && <span className="dot" title="API key missing" />}
          </button>
        </nav>
      </aside>

      <main className="content">
        {error && <div className="banner error">{error}</div>}
        {!settings ? (
          !error && <p className="muted">Loading…</p>
        ) : view === "new" ? (
          <NewJob settings={settings} hasKey={hasKey} onOpenSettings={() => setView("settings")} />
        ) : (
          <SettingsView
            settings={settings}
            hasKey={hasKey}
            onSaved={setSettings}
            onKeyChange={setHasKey}
          />
        )}
      </main>
    </div>
  );
}
