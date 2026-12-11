import { useEffect, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { api, events, Job, Settings } from "./lib/api";
import { formatBytes } from "./lib/format";
import NewJob from "./views/NewJob";
import JobView from "./views/JobView";
import SettingsView from "./views/Settings";
import ChannelsView from "./views/ChannelsView";
import MyClipsView from "./views/MyClipsView";
import LookView from "./views/LookView";
import Welcome from "./views/Welcome";
import HomeView from "./views/HomeView";
import Toaster from "./components/Toaster";
import UpdateBanner from "./components/UpdateBanner";
import ShortcutsModal from "./components/ShortcutsModal";
import { checkForUpdate } from "./lib/updates";
import { warn as logWarn } from "@tauri-apps/plugin-log";
import { isPermissionGranted, requestPermission } from "@tauri-apps/plugin-notification";
import { setUiLanguage, useT } from "./i18n";
import logo from "./assets/logo.png";
import "./App.css";

type View = "home" | "new" | "channels" | "clips" | "look" | "job" | "settings";

export default function App() {
  const text = useT();
  const STATUS_LABELS = text.status;
  const [view, setView] = useState<View>("home");
  const [settings, setSettings] = useState<Settings | null>(null);
  // Bumped each time Settings opens, so it starts from fresh values.
  const [settingsOpened, setSettingsOpened] = useState(0);
  const [lookOpened, setLookOpened] = useState(0);
  // A link from My channels to start New clips with.
  const [prefillUrl, setPrefillUrl] = useState("");
  // Bumped by the sidebar link, so My channels opens on the hub.
  const [channelsOpened, setChannelsOpened] = useState(0);
  const [hasKey, setHasKey] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [job, setJob] = useState<Job | null>(null);
  const [recent, setRecent] = useState<Job[]>([]);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);

  // Recent jobs in the sidebar, kept fresh as jobs change.
  const refreshRecent = () => api.listJobs().then(setRecent).catch(() => {});
  useEffect(() => {
    const refresh = refreshRecent;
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

  // The UI language follows the setting ("auto": the system's).
  useEffect(() => {
    if (settings) setUiLanguage(settings.uiLanguage);
  }, [settings?.uiLanguage]);
  // Notifications (notify.rs) need the system's permission, asked once.
  useEffect(() => {
    if (!settings?.notifications) return;
    isPermissionGranted()
      .then((ok) => (ok ? undefined : requestPermission()))
      .catch(() => {});
  }, [settings?.notifications]);

  // A new version of CutStream, looked for once at startup (Settings → Tools
  // turns it off). Offline or not published yet: just logged. Not in
  // `pnpm tauri dev`: development carries an older version number than the
  // latest release (the release bot bumps it on main), so it would always
  // offer to replace itself. Settings → Tools can still check by hand.
  const autoUpdate = settings?.appAutoUpdate;
  useEffect(() => {
    if (!autoUpdate || import.meta.env.DEV) return;
    const t = window.setTimeout(() => {
      checkForUpdate().catch((e) => logWarn(`update check: ${e}`).catch(() => {}));
    }, 5000);
    return () => window.clearTimeout(t);
  }, [autoUpdate]);

  // Only cloud picking needs a key; recheck when the provider changes.
  useEffect(() => {
    if (!settings) return;
    api.hasApiKey(settings.cloudProvider).then(setHasKey).catch(() => setHasKey(false));
  }, [settings?.cloudProvider]);

  // Local OpenAI-compatible servers (Ollama) need no key.
  const localServer =
    settings?.cloudProvider === "openai" && /:\/\/(localhost|127\.0\.0\.1)/.test(settings.openaiBaseUrl);
  const needsKey = settings?.pickMode === "cloud" && !hasKey && !localServer;

  const stale = recent.filter((j) => j.status === "failed" || j.status === "cancelled");
  async function clearStale() {
    try {
      const ids = stale.map((j) => j.id);
      const size = await api.jobsDiskUsage(ids);
      const ok = await ask(text.nav.clearAsk(ids.length, formatBytes(size)), {
        title: text.nav.clearTitle,
        kind: "warning",
        okLabel: text.nav.delete,
        cancelLabel: text.common.notNow,
      });
      if (!ok) return;
      for (const id of ids) await api.deleteJob(id);
      if (job && ids.includes(job.id)) {
        setJob(null);
        setView("new");
      }
    } catch (e) {
      setError(String(e));
    }
    refreshRecent();
  }

  const openNew = () => {
    setPrefillUrl("");
    setView("new");
  };
  const openChannels = () => {
    setChannelsOpened((n) => n + 1);
    setView("channels");
  };
  const openLook = () => {
    // Captions and channel layouts may have changed in a job: start from the latest.
    api
      .getSettings()
      .then(setSettings)
      .catch(() => {})
      .finally(() => {
        setLookOpened((n) => n + 1);
        setView("look");
      });
  };
  const openSettings = () => {
    // Other screens save settings too (word fixes); start from the latest.
    api
      .getSettings()
      .then(setSettings)
      .catch(() => {})
      .finally(() => {
        setSettingsOpened((n) => n + 1);
        setView("settings");
      });
  };

  // Global navigation shortcuts (Cmd on Mac, Ctrl on Windows/Linux).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const typing = target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.tagName === "SELECT" || target.isContentEditable);
      if (!typing && e.key === "?" && !e.metaKey && !e.ctrlKey && !e.altKey) {
        e.preventDefault();
        setShortcutsOpen((v) => !v);
        return;
      }
      if (!(e.metaKey || e.ctrlKey) || e.altKey || e.shiftKey) return;
      if (e.key === "/") {
        e.preventDefault();
        setShortcutsOpen((v) => !v);
        return;
      }
      if (!settings?.welcomed) return;
      const k = e.key.toLowerCase();
      if (k === "1") {
        e.preventDefault();
        setView("home");
      } else if (k === "2" || k === "n") {
        e.preventDefault();
        openNew();
      } else if (k === "3") {
        e.preventDefault();
        openChannels();
      } else if (k === "4") {
        e.preventDefault();
        setView("clips");
      } else if (k === "5") {
        e.preventDefault();
        openLook();
      } else if (k === "6" || k === ",") {
        e.preventDefault();
        openSettings();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [settings?.welcomed]);

  const mod = /mac/i.test(navigator.platform) ? "⌘" : "Ctrl+";

  return (
    <div className="shell">
      <aside className="sidebar">
        <div className="brand">
          <img src={logo} alt="" className="brand-logo" />
          <span className="brand-name">
            Cut<span className="brand-gradient">Stream</span>
          </span>
        </div>
        <nav>
          <button className={view === "home" ? "active" : ""} aria-current={view === "home" ? "page" : undefined} onClick={() => setView("home")}>
            <span>{text.nav.home}</span>
            <kbd className="nav-kbd">{mod}1</kbd>
          </button>
          <button className={view === "new" ? "active" : ""} aria-current={view === "new" ? "page" : undefined} onClick={openNew}>
            <span>{text.common.newClips}</span>
            <kbd className="nav-kbd">{mod}2</kbd>
          </button>
          <button className={view === "channels" ? "active" : ""} aria-current={view === "channels" ? "page" : undefined} onClick={openChannels}>
            <span>{text.nav.channels}</span>
            <kbd className="nav-kbd">{mod}3</kbd>
          </button>
          <button className={view === "clips" ? "active" : ""} aria-current={view === "clips" ? "page" : undefined} onClick={() => setView("clips")}>
            <span>{text.nav.myClips}</span>
            <kbd className="nav-kbd">{mod}4</kbd>
          </button>
          <button className={view === "look" ? "active" : ""} aria-current={view === "look" ? "page" : undefined} onClick={openLook}>
            <span>{text.nav.look}</span>
            <kbd className="nav-kbd">{mod}5</kbd>
          </button>

          <button className={view === "settings" ? "active" : ""} aria-current={view === "settings" ? "page" : undefined} onClick={openSettings}>
            <span>{text.nav.settings}</span>
            {needsKey && <span className="dot" title={text.nav.apiKeyMissing} />}
            <kbd className="nav-kbd">{mod},</kbd>
          </button>
          <button onClick={() => setShortcutsOpen(true)}>
            <span>{text.locale.startsWith("es") ? "Atajos" : "Shortcuts"}</span>
            <kbd className="nav-kbd">?</kbd>
          </button>
        </nav>
        {recent.length > 0 && (
          <div className="recent">
            <div className="recent-head">
              <span className="recent-label">{text.nav.recent}</span>
              {stale.length > 0 && (
                <button className="link-btn" onClick={clearStale} title={text.nav.clearFailedTitle}>
                  {text.nav.clearFailed}
                </button>
              )}
            </div>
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
                <span className="recent-title">{j.title ?? text.common.untitled}</span>
                <span className={`recent-status ${j.status}`}>{STATUS_LABELS[j.status]}</span>
              </button>
            ))}
          </div>
        )}
      </aside>

      <main className="content">
        <UpdateBanner />
        {error && <div className="banner error">{error}</div>}
        {!settings ? (
          !error && <p className="muted">{text.common.loading}</p>
        ) : !settings.welcomed ? (
          <Welcome
            onDone={(fresh, next) => {
              setSettings(fresh);
              setChannelsOpened((n) => n + 1);
              setPrefillUrl("");
              setView(next);
            }}
          />
        ) : view === "home" ? (
          <HomeView
            settings={settings}
            jobs={recent}
            statusLabels={STATUS_LABELS}
            onNewClips={() => {
              setPrefillUrl("");
              setView("new");
            }}
            onOpenJob={(j) => {
              setJob(j);
              setView("job");
            }}
            onSeeAllClips={() => setView("clips")}
          />
        ) : view === "clips" ? (
          <MyClipsView
            jobs={recent}
            onOpenJob={(j) => {
              setJob(j);
              setView("job");
            }}
          />
        ) : view === "new" ? (
          <NewJob
            key={prefillUrl}
            initialUrl={prefillUrl}
            settings={settings}
            needsKey={needsKey}
            onOpenSettings={() => setView("settings")}
            jobs={recent}
            statusLabels={STATUS_LABELS}
            onOpenJob={(j) => {
              setJob(j);
              setView("job");
            }}
            onOpenChannels={() => {
              setChannelsOpened((n) => n + 1);
              setView("channels");
            }}
            onStarted={(j) => {
              setJob(j);
              setView("job");
            }}
          />
        ) : view === "channels" ? (
          <ChannelsView
            key={channelsOpened}
            channels={settings.channels}
            onChannels={(channels) => setSettings({ ...settings, channels })}
            jobs={recent}
            statusLabels={STATUS_LABELS}
            onMakeClips={(url) => {
              setPrefillUrl(url);
              setView("new");
            }}
            onOpenJob={(j) => {
              setJob(j);
              setView("job");
            }}
          />
        ) : view === "look" ? (
          <LookView key={lookOpened} settings={settings} jobs={recent} />
        ) : view === "job" && job ? (
          <JobView
            key={job.id}
            initial={job}
            debugMode={settings.debugMode}
            onNew={() => setView("new")}
            onDeleted={() => {
              setJob(null);
              setView("home");
              refreshRecent();
            }}
          />
        ) : (
          <SettingsView
            key={settingsOpened}
            settings={settings}
            onSaved={setSettings}
            onKeyChange={() => api.hasApiKey(settings.cloudProvider).then(setHasKey)}
          />
        )}
      </main>
      <Toaster />
      <ShortcutsModal open={shortcutsOpen} onClose={() => setShortcutsOpen(false)} />
    </div>
  );
}
