import { useEffect, useState } from "react";
import { api, events, Job, Settings } from "./lib/api";
import NewJob from "./views/NewJob";
import JobView from "./views/JobView";
import SettingsView from "./views/Settings";
import "./App.css";

type View = "new" | "job" | "settings";

const STATUS_LABELS: Record<Job["status"], string> = {
  downloading: "Downloading",
  transcribing: "Transcribing",
  transcribed: "Transcribed",
  picking: "Finding moments",
  review: "Ready to review",
  failed: "Failed",
  cancelled: "Cancelled",
};

export default function App() {
  const [view, setView] = useState<View>("new");
  const [settings, setSettings] = useState<Settings | null>(null);
  const [hasKey, setHasKey] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [job, setJob] = useState<Job | null>(null);
  const [recent, setRecent] = useState<Job[]>([]);

  // Recent jobs in the sidebar, kept fresh as jobs change.
  useEffect(() => {
    const refresh = () => api.listJobs().then(setRecent).catch(() => {});
    refresh();
    const unlisten = events.onJobUpdated(refresh);
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  useEffect(() => {
    api
      .getSettings()
      .then(setSettings)
      .catch((e) => setError(String(e)));
  }, []);

  // Only cloud picking needs a key; recheck when the provider changes.
  useEffect(() => {
    if (!settings) return;
    api.hasApiKey(settings.cloudProvider).then(setHasKey).catch(() => setHasKey(false));
  }, [settings?.cloudProvider]);

  const needsKey = settings?.pickMode === "cloud" && !hasKey;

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
            {needsKey && <span className="dot" title="API key missing" />}
          </button>
        </nav>
        {recent.length > 0 && (
          <div className="recent">
            <span className="recent-label">Recent</span>
            {recent.slice(0, 12).map((j) => (
              <button
                key={j.id}
                className={view === "job" && job?.id === j.id ? "active" : ""}
                title={j.title ?? undefined}
                onClick={() => {
                  setJob(j);
                  setView("job");
                }}
              >
                <span className="recent-title">{j.title ?? "Untitled"}</span>
                <span className={`recent-status ${j.status}`}>{STATUS_LABELS[j.status]}</span>
              </button>
            ))}
          </div>
        )}
      </aside>

      <main className="content">
        {error && <div className="banner error">{error}</div>}
        {!settings ? (
          !error && <p className="muted">Loading…</p>
        ) : view === "new" ? (
          <NewJob
            settings={settings}
            needsKey={needsKey}
            onOpenSettings={() => setView("settings")}
            onStarted={(j) => {
              setJob(j);
              setView("job");
            }}
          />
        ) : view === "job" && job ? (
          <JobView key={job.id} initial={job} onNew={() => setView("new")} />
        ) : (
          <SettingsView
            settings={settings}
            onSaved={setSettings}
            onKeyChange={() => api.hasApiKey(settings.cloudProvider).then(setHasKey)}
          />
        )}
      </main>
    </div>
  );
}
