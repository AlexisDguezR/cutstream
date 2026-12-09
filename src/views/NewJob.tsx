import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, Job, Settings, LANGUAGES, CROP_MODES } from "../lib/api";

interface Props {
  /** A link to start with (from My channels). */
  initialUrl?: string;
  settings: Settings;
  /** Cloud picking is selected but its API key is missing. */
  needsKey: boolean;
  onOpenSettings: () => void;
  onStarted: (job: Job) => void;
}

type SourceKind = "url" | "file";

export default function NewJob({ initialUrl = "", settings, needsKey, onOpenSettings, onStarted }: Props) {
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
  const [error, setError] = useState<string | null>(null);

  async function pickFile() {
    const picked = await open({
      multiple: false,
      filters: [{ name: "Video", extensions: ["mp4", "mkv", "mov", "webm", "flv", "ts"] }],
    });
    if (typeof picked === "string") setFile(picked);
  }

  const hasSource = kind === "url" ? url.trim().length > 0 : !!file;
  const lengthsValid = minLen > 0 && minLen <= maxLen;

  async function start() {
    setStarting(true);
    setError(null);
    try {
      const job = await api.createJob(
        kind === "url" ? { kind: "url", url: url.trim() } : { kind: "file", path: file! },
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
      setError(String(e));
      setStarting(false);
    }
  }

  return (
    <div className="page">
      <header>
        <h1>New clips</h1>
        <p className="muted">Paste a VOD link or pick a video, tell Claude what to look for, and get vertical clips with burned-in captions.</p>
      </header>

      {needsKey && (
        <div className="banner warn">
          Cloud AI is selected but has no API key. Add one, or switch to free picking.{" "}
          <button className="link" onClick={onOpenSettings}>Open settings</button>
        </div>
      )}

      <section className="card">
        <h2>1. Source</h2>
        <div className="segmented">
          <button className={kind === "url" ? "active" : ""} onClick={() => setKind("url")}>VOD link</button>
          <button className={kind === "file" ? "active" : ""} onClick={() => setKind("file")}>Video file</button>
        </div>
        {kind === "url" ? (
          <input
            type="url"
            placeholder="https://www.twitch.tv/videos/…  ·  YouTube  ·  Kick"
            value={url}
            onChange={(e) => setUrl(e.target.value)}
          />
        ) : (
          <div className="row">
            <button onClick={pickFile}>Choose video…</button>
            <span className="muted path">{file ?? "No file selected"}</span>
          </div>
        )}
      </section>

      <section className="card">
        <h2>2. What to look for</h2>
        <textarea rows={4} value={prompt} onChange={(e) => setPrompt(e.target.value)} />
        <div className="grid3">
          <label>
            Clips
            <input type="number" min={1} max={30} value={clipCount} onChange={(e) => setClipCount(+e.target.value)} />
          </label>
          <label>
            Min length (s)
            <input type="number" min={5} max={180} value={minLen} onChange={(e) => setMinLen(+e.target.value)} />
          </label>
          <label>
            Max length (s)
            <input type="number" min={5} max={180} value={maxLen} onChange={(e) => setMaxLen(+e.target.value)} />
          </label>
        </div>
      </section>

      <section className="card">
        <h2>3. Output</h2>
        <div className="grid2">
          <label>
            Subtitle language
            <select value={language} onChange={(e) => setLanguage(e.target.value)}>
              {LANGUAGES.map((l) => <option key={l.id} value={l.id}>{l.label}</option>)}
            </select>
          </label>
          <label>
            Vertical layout
            <select value={crop} onChange={(e) => setCrop(e.target.value as Settings["cropMode"])}>
              {CROP_MODES.map((c) => <option key={c.id} value={c.id}>{c.label}</option>)}
            </select>
            <span className="hint">{CROP_MODES.find((c) => c.id === crop)?.hint}</span>
          </label>
        </div>
      </section>

      {error && <div className="banner error">{error}</div>}

      <div className="actions">
        <button
          className="primary"
          disabled={!hasSource || !lengthsValid || starting}
          onClick={start}
        >
          {starting ? "Starting…" : "Find clips"}
        </button>
        <span className="muted">
          {!hasSource
            ? "Add a source to continue."
            : !lengthsValid
              ? "Min length must be less than or equal to max length."
              : ""}
        </span>
      </div>
    </div>
  );
}
