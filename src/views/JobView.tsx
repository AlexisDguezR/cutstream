import { useEffect, useState } from "react";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, events, DownloadProgress, Job } from "../lib/api";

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

export default function JobView({ initial, onNew }: Props) {
  const [job, setJob] = useState(initial);
  const [progress, setProgress] = useState<DownloadProgress | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const id = initial.id;
    const unlisten = [
      events.onJobUpdated((j) => j.id === id && setJob(j)),
      events.onDownloadProgress((p) => {
        if (p.jobId !== id) return;
        // Never let the bar move backwards when an estimate is revised.
        setProgress((prev) =>
          prev?.percent != null && p.percent != null && p.percent < prev.percent
            ? { ...p, percent: prev.percent }
            : p,
        );
      }),
    ];
    // Catch up on anything that happened before we subscribed.
    api.getJob(id).then(setJob).catch((e) => setError(String(e)));
    return () => unlisten.forEach((u) => u.then((f) => f()));
  }, [initial.id]);

  async function cancel() {
    try {
      await api.cancelJob(job.id);
    } catch (e) {
      setError(String(e));
    }
  }

  const source = job.source.kind === "url" ? job.source.url : job.source.path;
  const percent = progress?.percent ?? null;

  return (
    <div className="page">
      <header>
        <h1>{job.title ?? "New job"}</h1>
        <p className="muted path">{source}</p>
      </header>

      {error && <div className="banner error">{error}</div>}

      {job.status === "downloading" && (
        <section className="card">
          <div className="row spread">
            <h2>Downloading audio</h2>
            <span className="muted">{percent != null ? `${percent.toFixed(1)}%` : "Starting…"}</span>
          </div>
          {percent == null ? (
            <div className="progress indeterminate">
              <div />
            </div>
          ) : (
            // A separate element, so the bar grows from 0 instead of
            // shrinking from the placeholder's width.
            <div className="progress">
              <div style={{ width: `${percent}%` }} />
            </div>
          )}
          <div className="row spread">
            <span className="muted small">
              {progress
                ? `${formatBytes(progress.downloadedBytes)} of ${formatBytes(progress.totalBytes)}` +
                  (progress.speed ? ` · ${formatBytes(progress.speed)}/s` : "")
                : "Contacting the site…"}
            </span>
            <span className="muted small">{formatEta(progress?.eta ?? null)}</span>
          </div>
          <div className="actions">
            <button onClick={cancel}>Cancel</button>
          </div>
        </section>
      )}

      {job.status === "ready" && (
        <section className="card">
          <div className="banner ok">
            {job.audioPath ? "The audio is ready." : "The video is ready."}
          </div>
          {(job.audioPath ?? job.videoPath) && (
            <div className="actions">
              <button onClick={() => revealItemInDir(job.audioPath ?? job.videoPath!).catch((e) => setError(String(e)))}>
                Show in Finder
              </button>
            </div>
          )}
          {job.audioPath && (
            <p className="muted small">The video for each clip is downloaded when it's rendered.</p>
          )}
          <p className="muted">Transcription is the next milestone.</p>
        </section>
      )}

      {job.status === "failed" && (
        <div className="banner error">{job.error ?? "Something went wrong."}</div>
      )}

      {job.status === "cancelled" && <div className="banner warn">Download cancelled.</div>}

      {job.status !== "downloading" && (
        <div className="actions">
          <button onClick={onNew}>New clips</button>
        </div>
      )}
    </div>
  );
}
