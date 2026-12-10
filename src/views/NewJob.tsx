import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { toast } from "../lib/toast";
import LatestStreams from "./LatestStreams";
import { confirmIfBusy } from "../lib/busy";
import { api, JobStatus, SystemInfo, Job, Settings, LANGUAGES, CROP_MODES } from "../lib/api";

interface Props {
  /** A link to start with (from My channels). */
  initialUrl?: string;
  settings: Settings;
  /** Cloud picking is selected but its API key is missing. */
  needsKey: boolean;
  onOpenSettings: () => void;
  onOpenChannels: () => void;
  /** Jobs so far, to mark streams already clipped. */
  jobs: Job[];
  statusLabels: Record<JobStatus, string>;
  onOpenJob: (job: Job) => void;
  onStarted: (job: Job) => void;
}

type SourceKind = "url" | "file";

const VIDEO_EXTENSIONS = ["mp4", "mkv", "mov", "webm", "flv", "ts"];
const isVideo = (path: string) => VIDEO_EXTENSIONS.includes(path.split(".").pop()?.toLowerCase() ?? "");

/** A number field that can be typed freely and is put in range when left. */
function NumberField({ value, min, max, onChange }: { value: number; min: number; max: number; onChange: (n: number) => void }) {
  const [text, setText] = useState(String(value));
  useEffect(() => setText(String(value)), [value]);
  function commit() {
    const n = Math.round(Number(text));
    const next = text.trim() === "" || !Number.isFinite(n) ? value : Math.min(max, Math.max(min, n));
    setText(String(next));
    if (next !== value) onChange(next);
  }
  return (
    <input
      type="number"
      min={min}
      max={max}
      value={text}
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => e.key === "Enter" && commit()}
    />
  );
}

export default function NewJob({
  initialUrl = "",
  settings,
  needsKey,
  onOpenSettings,
  onOpenChannels,
  jobs,
  statusLabels,
  onOpenJob,
  onStarted,
}: Props) {
  const [kind, setKind] = useState<SourceKind>("url");
  const [url, setUrl] = useState(initialUrl);
  const [file, setFile] = useState<string | null>(null);
  const [prompt, setPrompt] = useState(settings.defaultPrompt);
  const [clipCount, setClipCount] = useState(settings.clipCount);
  const [minLen, setMinLen] = useState(settings.minClipSeconds);
  const [maxLen, setMaxLen] = useState(settings.maxClipSeconds);
  const [language, setLanguage] = useState(settings.subtitleLanguage);
  const [crop, setCrop] = useState(settings.cropMode);
  const [starting, setStarting] = useState(false);
  const [startingUrl, setStartingUrl] = useState<string | null>(null);

  async function pickFile() {
    const picked = await open({
      multiple: false,
      filters: [{ name: "Video", extensions: VIDEO_EXTENSIONS }],
    });
    if (typeof picked === "string") setFile(picked);
  }

  // Drop a video anywhere on the window to use it.
  const [dragging, setDragging] = useState(false);
  useEffect(() => {
    const off = getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === "enter") setDragging(p.paths.some(isVideo));
      else if (p.type === "leave") setDragging(false);
      else if (p.type === "drop") {
        setDragging(false);
        const video = p.paths.find(isVideo);
        if (video) {
          setKind("file");
          setFile(video);
        } else if (p.paths.length) {
          toast.error("That isn't a video CutStream can read (MP4, MKV, MOV, WebM, FLV or TS).");
        }
      }
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  const hasSource = kind === "url" ? url.trim().length > 0 : !!file;
  const lengthsValid = minLen > 0 && minLen <= maxLen;

  /** Start finding clips; `streamUrl` starts a stream from the list directly. */
  async function start(streamUrl?: string) {
    if (starting) return;
    if (!(await confirmIfBusy("a new job"))) return;
    setStarting(true);
    setStartingUrl(streamUrl ?? null);
    try {
      const job = await api.createJob(
        streamUrl
          ? { kind: "url", url: streamUrl }
          : kind === "url"
            ? { kind: "url", url: url.trim() }
            : { kind: "file", path: file! },
        {
          prompt,
          clipCount,
          minClipSeconds: minLen,
          maxClipSeconds: maxLen,
          subtitleLanguage: language,
          cropMode: crop,
        },
      );
      onStarted(job);
    } catch (e) {
      toast.error(e);
      setStarting(false);
      setStartingUrl(null);
    }
  }

  // A note for modest machines (shown until dismissed, once per run).
  const [system, setSystem] = useState<SystemInfo | null>(null);
  const [hideNote, setHideNote] = useState(() => sessionStorage.getItem("hide-system-note") === "1");
  useEffect(() => {
    api.systemInfo().then(setSystem).catch(() => {});
  }, []);

  const languageLabel = LANGUAGES.find((l) => l.id === language)?.label ?? language;
  const summary = `${clipCount} clip${clipCount === 1 ? "" : "s"} · ${minLen}–${maxLen} s · captions: ${languageLabel.toLowerCase()}`;
  const canStart = hasSource && lengthsValid && !starting;

  return (
    <div className="page">
      <header>
        <h1>New clips</h1>
        <p className="muted">
          Paste a stream link or pick a video. CutStream finds the best moments and turns them into vertical clips with
          captions.
        </p>
      </header>

      {needsKey && (
        <div className="banner warn">
          Cloud AI is selected but has no API key. Add one, or switch to free picking.{" "}
          <button className="link" onClick={onOpenSettings}>Open settings</button>
        </div>
      )}

      {system && system.level !== "ok" && !hideNote && (
        <div className="system-note" role="note">
          <span>
            {system.level === "low"
              ? `This computer (${Math.round(system.memoryGb)} GB of memory, ${system.cores} cores) is on the slow side for transcribing and AI. CutStream works, but your computer may lag during those steps: avoid gaming or streaming while it runs.`
              : `With ${Math.round(system.memoryGb)} GB of memory, CutStream runs heavy steps side by side only when there's room, so some jobs may wait their turn. Closing big apps (games, browsers with many tabs) helps, especially with Local AI.`}
          </span>
          <button
            className="toast-close"
            aria-label="Dismiss"
            onClick={() => {
              sessionStorage.setItem("hide-system-note", "1");
              setHideNote(true);
            }}
          >
            ×
          </button>
        </div>
      )}

      <LatestStreams
        channels={settings.channels}
        jobs={jobs}
        statusLabels={statusLabels}
        starting={startingUrl}
        disabled={starting || !lengthsValid}
        onPick={(u) => start(u)}
        onOpenJob={onOpenJob}
      />

      <section className={`card new-source ${dragging ? "drop-target" : ""}`}>
        <div className="segmented">
          <button className={kind === "url" ? "active" : ""} onClick={() => setKind("url")}>Stream link</button>
          <button className={kind === "file" ? "active" : ""} onClick={() => setKind("file")}>Video file</button>
        </div>
        <div className="row new-source-row">
          {kind === "url" ? (
            <input
              type="url"
              autoFocus
              className="big-input"
              placeholder="https://www.twitch.tv/videos/…"
              value={url}
              onChange={(e) => setUrl(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && canStart && start()}
            />
          ) : (
            <>
              <button onClick={pickFile}>Choose video…</button>
              <span className="muted path">{file ?? "No file selected"}</span>
            </>
          )}
          <button className="primary big-btn" disabled={!canStart} onClick={() => start()}>
            {starting ? "Starting…" : "Find clips"}
          </button>
        </div>
        <span className="hint">
          {kind === "url" ? (
            <>
              Twitch, YouTube and Kick links work.{" "}
              <button className="link" onClick={onOpenChannels}>
                {settings.channels.length ? "See all in My channels" : "Or add your channel in My channels"}
              </button>
            </>
          ) : (
            "MP4, MKV, MOV, WebM, FLV or TS. The file is read in place, never copied."
          )}
          {" · Or drop a video file onto this window."}
        </span>
        {!lengthsValid && <span className="warn-text small">The shortest clip can't be longer than the longest.</span>}
      </section>

      <details className="card more-options">
        <summary>
          <span>More options</span>
          <span className="hint">{summary}</span>
        </summary>
        <div className="grid3">
          <label>
            Clips
            <NumberField value={clipCount} min={1} max={30} onChange={setClipCount} />
          </label>
          <label>
            Shortest (s)
            <NumberField value={minLen} min={5} max={180} onChange={setMinLen} />
          </label>
          <label>
            Longest (s)
            <NumberField value={maxLen} min={5} max={180} onChange={setMaxLen} />
          </label>
        </div>
        <div className="grid2">
          <label>
            Caption language
            <select value={language} onChange={(e) => setLanguage(e.target.value)}>
              {LANGUAGES.map((l) => <option key={l.id} value={l.id}>{l.label}</option>)}
            </select>
          </label>
          <label>
            Layout if the channel has none saved
            <select value={crop} onChange={(e) => setCrop(e.target.value as Settings["cropMode"])}>
              {CROP_MODES.map((c) => <option key={c.id} value={c.id}>{c.label}</option>)}
            </select>
          </label>
        </div>
        <label>
          What to look for
          <textarea rows={3} value={prompt} onChange={(e) => setPrompt(e.target.value)} />
          <span className="hint">Used when an AI picks the clips (Settings → Clip picking). Defaults live in Settings → Defaults.</span>
        </label>
      </details>
    </div>
  );
}
