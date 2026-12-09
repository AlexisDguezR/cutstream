import { useEffect, useMemo, useState } from "react";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, events, Job, JobProgress, Stage, Transcript, Word } from "../lib/api";

interface Props {
  initial: Job;
  onNew: () => void;
}

function formatBytes(n: number | null): string {
  if (n == null) return "?";
  const units = ["B", "KB", "MB", "GB"];
  let i = 0;
  while (n >= 1024 && i < units.length - 1) {
    n /= 1024;
    i++;
  }
  return `${n.toFixed(i === 0 ? 0 : 1)} ${units[i]}`;
}

function formatEta(s: number | null): string {
  if (s == null) return "";
  const m = Math.floor(s / 60);
  const h = Math.floor(m / 60);
  if (h > 0) return `${h}h ${m % 60}m left`;
  if (m > 0) return `${m}m ${s % 60}s left`;
  return `${s}s left`;
}

/** 3725000 → "1:02:05" */
function formatTime(ms: number): string {
  const total = Math.floor(ms / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const mm = h > 0 ? String(m).padStart(2, "0") : String(m);
  return `${h > 0 ? `${h}:` : ""}${mm}:${String(s).padStart(2, "0")}`;
}

function languageName(code: string | null): string {
  if (!code) return "Unknown language";
  try {
    return new Intl.DisplayNames(["en"], { type: "language" }).of(code) ?? code;
  } catch {
    return code;
  }
}

/** Group words into readable lines: break on pauses, sentence ends and length. */
function toLines(words: Word[]): { start: number; text: string }[] {
  const lines: { start: number; text: string }[] = [];
  let current: Word[] = [];
  const flush = () => {
    if (current.length) lines.push({ start: current[0].start, text: current.map((w) => w.text).join(" ") });
    current = [];
  };
  for (const w of words) {
    const prev = current[current.length - 1];
    if (prev && (w.start - prev.end > 1200 || current.length >= 16)) flush();
    current.push(w);
    if (/[.!?…]$/.test(w.text) && current.length >= 4) flush();
  }
  flush();
  return lines;
}

const STAGE_TITLES: Record<Stage, string> = {
  download: "Downloading audio",
  model: "Downloading speech model (first time only)",
  prepare: "Preparing audio",
  transcribe: "Transcribing",
};

export default function JobView({ initial, onNew }: Props) {
  const [job, setJob] = useState(initial);
  const [progress, setProgress] = useState<JobProgress | null>(null);
  const [transcript, setTranscript] = useState<Transcript | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const id = initial.id;
    const unlisten = [
      events.onJobUpdated((j) => j.id === id && setJob(j)),
      events.onJobProgress((p) => {
        if (p.jobId !== id) return;
        // Never let the bar move backwards within a stage when an estimate is revised.
        setProgress((prev) =>
          prev?.stage === p.stage && prev.percent != null && p.percent != null && p.percent < prev.percent
            ? { ...p, percent: prev.percent }
            : p,
        );
      }),
    ];
    // Catch up on anything that happened before we subscribed.
    api.getJob(id).then(setJob).catch((e) => setError(String(e)));
    return () => unlisten.forEach((u) => u.then((f) => f()));
  }, [initial.id]);

  useEffect(() => {
    if (job.status === "transcribed" && !transcript) {
      api.getTranscript(job.id).then(setTranscript).catch((e) => setError(String(e)));
    }
  }, [job.status, job.id, transcript]);

  const lines = useMemo(() => (transcript ? toLines(transcript.words) : []), [transcript]);

  async function run(action: () => Promise<unknown>) {
    setError(null);
    try {
      await action();
    } catch (e) {
      setError(String(e));
    }
  }

  const running = job.status === "downloading" || job.status === "transcribing";
  const stage: Stage | null =
    progress?.stage ?? (job.status === "downloading" ? "download" : job.status === "transcribing" ? "prepare" : null);
  const percent = progress?.percent ?? null;
  const source = job.source.kind === "url" ? job.source.url : job.source.path;
  const media = job.audioPath ?? job.videoPath;

  return (
    <div className="page">
      <header>
        <h1>{job.title ?? "New job"}</h1>
        <p className="muted path">{source}</p>
      </header>

      {error && <div className="banner error">{error}</div>}

      {running && stage && (
        <section className="card">
          <div className="row spread">
            <h2>{STAGE_TITLES[stage]}</h2>
            <span className="muted">
              {percent != null ? `${percent.toFixed(stage === "transcribe" ? 0 : 1)}%` : "Starting…"}
            </span>
          </div>
          {percent == null ? (
            <div className="progress indeterminate">
              <div />
            </div>
          ) : (
            // A separate element per stage, so the bar grows from 0 instead
            // of shrinking from the placeholder or the previous stage.
            <div className="progress" key={stage}>
              <div style={{ width: `${percent}%` }} />
            </div>
          )}
          <div className="row spread">
            <span className="muted small">
              {stage === "download" || stage === "model"
                ? progress?.downloadedBytes != null
                  ? `${formatBytes(progress.downloadedBytes)} of ${formatBytes(progress.totalBytes)}` +
                    (progress.speed ? ` · ${formatBytes(progress.speed)}/s` : "")
                  : "Connecting…"
                : stage === "prepare"
                  ? "Converting the audio for transcription…"
                  : "Runs on this computer; nothing is uploaded."}
            </span>
            <span className="muted small">{formatEta(progress?.eta ?? null)}</span>
          </div>
          <div className="actions">
            <button onClick={() => run(() => api.cancelJob(job.id))}>Cancel</button>
          </div>
        </section>
      )}

      {job.status === "transcribed" && (
        <section className="card">
          <div className="banner ok">Transcript ready.</div>
          <div className="stats">
            <div>
              <span className="stat-value">{job.durationMs != null ? formatTime(job.durationMs) : "?"}</span>
              <span className="hint">Length</span>
            </div>
            <div>
              <span className="stat-value">{languageName(job.language)}</span>
              <span className="hint">Language</span>
            </div>
            <div>
              <span className="stat-value">{job.wordCount?.toLocaleString("en") ?? "?"}</span>
              <span className="hint">Words</span>
            </div>
          </div>
          <p className="muted">Picking the best moments is the next milestone.</p>
          {media && (
            <div className="actions">
              <button onClick={() => run(() => revealItemInDir(media))}>Show in Finder</button>
            </div>
          )}
        </section>
      )}

      {job.status === "transcribed" && (
        <section className="card">
          <h2>Transcript</h2>
          {!transcript ? (
            <p className="muted">Loading…</p>
          ) : lines.length === 0 ? (
            <p className="muted">No speech was found in this video.</p>
          ) : (
            <div className="transcript">
              {lines.map((l, i) => (
                <p key={i}>
                  <span className="ts">{formatTime(l.start)}</span>
                  {l.text}
                </p>
              ))}
            </div>
          )}
        </section>
      )}

      {job.status === "failed" && <div className="banner error">{job.error ?? "Something went wrong."}</div>}
      {job.status === "cancelled" && <div className="banner warn">Cancelled.</div>}

      {!running && (
        <div className="actions">
          {(job.status === "failed" || job.status === "cancelled") && (
            <button
              className="primary"
              onClick={() =>
                run(async () => {
                  setProgress(null);
                  setJob(await api.retryJob(job.id));
                })
              }
            >
              Retry
            </button>
          )}
          <button onClick={onNew}>New clips</button>
        </div>
      )}
    </div>
  );
}
