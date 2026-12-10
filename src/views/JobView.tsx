import { useEffect, useMemo, useRef, useState } from "react";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { ask } from "@tauri-apps/plugin-dialog";
import { api, events, Job, JobProgress, Stage, Transcript, Word } from "../lib/api";
import { formatBytes, formatDuration, formatEta, formatTime, languageName } from "../lib/format";
import ReviewView from "./ReviewView";
import { toast } from "../lib/toast";
import { isWindows, revealLabel } from "../lib/platform";
import RenderGrid from "./RenderGrid";

interface Props {
  initial: Job;
  onNew: () => void;
  onDeleted: () => void;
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
  model: "Downloading a model (first time only)",
  prepare: "Preparing audio",
  speech: "Finding speech in the audio",
  transcribe: "Transcribing",
  analyze: "Finding the best moments",
  render: "Rendering clips",
  ai: "Picking clips with AI",
};

/** Which progress stages belong to each running status. */
const STATUS_STAGES: Record<string, Stage[]> = {
  downloading: ["download"],
  transcribing: ["model", "prepare", "speech", "transcribe"],
  picking: ["analyze", "model", "ai"],
  rendering: ["render"],
};

const STEPS = [
  { label: "Audio", statuses: ["downloading"] },
  { label: "Transcript", statuses: ["transcribing", "transcribed"] },
  { label: "Moments", statuses: ["picking"] },
  { label: "Review", statuses: ["review"] },
  { label: "Clips", statuses: ["rendering"] },
];

/** "20261205" → "Dec 5, 2026" */
function formatDate(d: string | null): string | null {
  if (!d || d.length !== 8) return null;
  const date = new Date(+d.slice(0, 4), +d.slice(4, 6) - 1, +d.slice(6, 8));
  return date.toLocaleDateString("en", { month: "short", day: "numeric", year: "numeric" });
}

function StepTracker({ job }: { job: Job }) {
  const current = STEPS.findIndex((s) => s.statuses.includes(job.status));
  // Failed/cancelled: show how far it got from what exists.
  const reached = current >= 0 ? current : job.wordCount != null ? 2 : job.audioPath || job.videoPath ? 1 : 0;
  const stopped = current < 0;
  return (
    <ol className="steps">
      {STEPS.map((s, i) => {
        const state = i < reached ? "done" : i === reached ? (stopped ? "stopped" : "current") : "todo";
        return (
          <li key={s.label} className={state}>
            <span className="step-dot">{state === "done" ? "✓" : i + 1}</span>
            {s.label}
          </li>
        );
      })}
    </ol>
  );
}

export default function JobView({ initial, onNew, onDeleted }: Props) {
  const [job, setJob] = useState(initial);
  const [progress, setProgress] = useState<JobProgress | null>(null);
  const [transcript, setTranscript] = useState<Transcript | null>(null);
  const [live, setLive] = useState<Word[]>([]);
  const liveBox = useRef<HTMLDivElement>(null);
  const following = useRef(true);

  useEffect(() => {
    const id = initial.id;
    const unlisten = [
      events.onJobUpdated((j) => j.id === id && setJob(j)),
      events.onLiveWords((p) => p.jobId === id && setLive((prev) => [...prev, ...p.words].slice(-6000))),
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
    // Catch up on anything that happened before we subscribed: status, the
    // current step's progress (with its start time) and recent live words.
    api.getJob(id).then(setJob).catch((e) => toast.error(e));
    api
      .getLive(id)
      .then((l) => {
        if (l.progress) setProgress((prev) => prev ?? l.progress);
        if (l.words.length) setLive((prev) => (prev.length ? prev : l.words));
      })
      .catch(() => {});
    return () => unlisten.forEach((u) => u.then((f) => f()));
  }, [initial.id]);

  useEffect(() => {
    if ((job.status === "transcribed" || job.status === "review") && !transcript) {
      api.getTranscript(job.id).then(setTranscript).catch((e) => toast.error(e));
    }
  }, [job.status, job.id, transcript]);

  const lines = useMemo(() => (transcript ? toLines(transcript.words) : []), [transcript]);
  const liveLines = useMemo(() => toLines(live), [live]);

  // Keep the live transcript scrolled to the newest line, unless the user
  // scrolled up to read; scrolling back to the bottom resumes following.
  useEffect(() => {
    const el = liveBox.current;
    if (el && following.current) el.scrollTop = el.scrollHeight;
  }, [liveLines]);

  async function run(action: () => Promise<unknown>) {
    
    try {
      await action();
    } catch (e) {
      toast.error(e);
    }
  }

  const running = ["downloading", "transcribing", "picking", "rendering"].includes(job.status);
  const defaultStage: Record<string, Stage> = {
    downloading: "download",
    transcribing: "prepare",
    picking: "analyze",
    rendering: "render",
  };
  // Ignore progress left over from a previous step.
  const reportedStage: Stage | null =
    progress && STATUS_STAGES[job.status]?.includes(progress.stage) ? progress.stage : (defaultStage[job.status] ?? null);
  const done = job.status === "transcribed" || job.status === "review";
  const current = progress?.stage === reportedStage ? progress : null;

  // whisper reports progress only every 5% (22 minutes of a 7-hour stream),
  // so it can look stuck on "finding speech" while words already arrive.
  // The newest live word says how far it really is.
  // On Windows whisper-cli's words reach us only in bursts (its piped stdout
  // is block-buffered and flushes when it exits), so they'd show a frozen,
  // stale position: there the live transcript is hidden and progress comes
  // from whisper's own reports.
  const liveWords = !isWindows;
  const lastWord = liveWords && job.status === "transcribing" && live.length ? live[live.length - 1] : null;
  const wordsPercent = lastWord && job.durationMs ? Math.min(99, (lastWord.end / job.durationMs) * 100) : null;
  const stage: Stage | null =
    (reportedStage === "speech" || reportedStage === "transcribe") && wordsPercent != null ? "transcribe" : reportedStage;
  // Pace since the first live word, for a time-left estimate.
  const firstWord = useRef<{ at: number; percent: number } | null>(null);
  if (wordsPercent != null && !firstWord.current) firstWord.current = { at: Date.now(), percent: wordsPercent };

  // Time spent in the current step, ticking every second while it runs. The
  // start time comes from the backend, so it survives switching pages.
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!running) return;
    const t = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(t);
  }, [running]);
  const elapsed = current?.startedAt ? `${formatDuration(now - current.startedAt)} elapsed` : null;
  // Rendering reports no time left; estimate it from the pace so far.
  const renderEta =
    stage === "render" && current?.startedAt && current.percent != null && current.percent > 2
      ? Math.round((((now - current.startedAt) / 1000) * (100 - current.percent)) / current.percent)
      : null;
  const renderingId = stage === "render" ? (current?.clipId ?? null) : null;
  // The backend sends the speech-scan estimate once, when the scan starts; if
  // this page opened later, work it out the same way (~27 s per hour of audio).
  const speechEstimate =
    current?.eta ?? (job.durationMs != null ? Math.floor(job.durationMs / 3_600_000) * 27 + 5 : null);
  const percent =
    stage === "transcribe" && wordsPercent != null ? Math.max(current?.percent ?? 0, wordsPercent) : (current?.percent ?? null);
  const wordsEta =
    stage === "transcribe" && wordsPercent != null && firstWord.current && wordsPercent - firstWord.current.percent > 1
      ? Math.round(
          (((now - firstWord.current.at) / 1000) * (100 - wordsPercent)) / (wordsPercent - firstWord.current.percent),
        )
      : null;
  // Smoothly count down the backend's ETA every second between 5% progress
  // jumps so "left" ticks alongside "elapsed" instead of looking frozen.
  const rawBackendEta = reportedStage === stage ? (current?.eta ?? null) : null;
  const etaAnchor = useRef<{ stage: Stage | null; eta: number; at: number } | null>(null);
  if (rawBackendEta == null) {
    etaAnchor.current = null;
  } else if (!etaAnchor.current || etaAnchor.current.stage !== stage || etaAnchor.current.eta !== rawBackendEta) {
    etaAnchor.current = { stage, eta: rawBackendEta, at: Date.now() };
  }
  const liveBackendEta = etaAnchor.current
    ? Math.max(1, etaAnchor.current.eta - Math.max(0, Math.floor((now - etaAnchor.current.at) / 1000)))
    : null;
  const displayEta = liveBackendEta ?? renderEta ?? wordsEta;
  const meta = [job.channel, formatDate(job.uploadDate), job.durationMs != null ? formatTime(job.durationMs) : null].filter(
    Boolean,
  );
  const source = job.source.kind === "url" ? job.source.url : job.source.path;
  const media = job.audioPath ?? job.videoPath;

  async function retry() {
    await run(async () => {
      setProgress(null);
      setJob(await api.retryJob(job.id));
    });
  }

  async function cancel() {
    const ok = await ask("Stop this job? You can retry it later.", {
      title: "Cancel job",
      kind: "warning",
      okLabel: "Stop job",
      cancelLabel: "Keep going",
    });
    if (ok) await run(() => api.cancelJob(job.id));
  }

  async function remove() {
    await run(async () => {
      const size = await api.jobsDiskUsage([job.id]);
      const ok = await ask(
        `Delete this job? Its downloaded audio, transcript and clips (${formatBytes(size)}) are removed.` +
          (job.videoPath ? " Your original video file is not touched." : ""),
        { title: "Delete job", kind: "warning", okLabel: "Delete" },
      );
      if (!ok) return;
      await api.deleteJob(job.id);
      onDeleted();
    });
  }

  return (
    <div className={`page ${job.status === "review" ? "wide" : ""}`}>
      <header className="job-header">
        {job.thumbnail && <img className="thumb" src={job.thumbnail} alt="" />}
        <div className="job-heading">
          <h1 className="clamp2" title={job.title ?? undefined}>
            {job.title ?? "New job"}
          </h1>
          {meta.length > 0 ? (
            <p className="muted" title={source}>
              {meta.join(" · ")}
            </p>
          ) : (
            <p className="muted path small" title={source}>
              {source}
            </p>
          )}
        </div>
        {!running && (
          <div className="job-header-actions">
            <button className="small-btn" onClick={onNew}>
              New clips
            </button>
            <button className="small-btn danger" onClick={remove}>
              Delete job
            </button>
          </div>
        )}
      </header>

      <StepTracker job={job} />

      {job.status === "failed" && (
        <div className="banner error banner-action">
          <span>{job.error ?? "Something went wrong."}</span>
          <button className="primary small-btn" onClick={retry}>
            Retry
          </button>
        </div>
      )}
      {job.status === "cancelled" && (
        <div className="banner warn banner-action">
          <span>Cancelled.</span>
          <button className="primary small-btn" onClick={retry}>
            Retry
          </button>
        </div>
      )}

      {running && stage && (
        <section className="card">
          <div className="row spread">
            <h2>{STAGE_TITLES[stage]}</h2>
            <span className="muted">
              {percent != null ? `${percent.toFixed(stage === "transcribe" ? 0 : 1)}%` : stage === "speech" || stage === "ai" ? "" : "Starting…"}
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
                ? current?.downloadedBytes != null
                  ? `${formatBytes(current.downloadedBytes)} of ${formatBytes(current.totalBytes)}` +
                    (current.speed ? ` · ${formatBytes(current.speed)}/s` : "") +
                    (current.detail ? ` · ${current.detail}` : "")
                  : "Connecting…"
                : stage === "prepare"
                  ? (current?.detail ? `${current.detail}…` : "Converting the audio for transcription…")
                  : stage === "speech"
                    ? "Scanning the whole video for speech before transcribing."
                  : stage === "analyze"
                    ? "Listening for loud reactions and bursts of speech…"
                    : stage === "render"
                      ? (current?.detail ?? "Starting…")
                    : stage === "ai"
                      ? `${current?.detail ?? "Starting"}…`
                    : "Runs on this computer; nothing is uploaded."}
            </span>
            <span className="muted small">
              {[
                elapsed,
                stage === "speech" && speechEstimate != null
                  ? `usually about ${formatDuration(speechEstimate * 1000)}`
                  : stage === "ai"
                    ? "usually about a minute"
                    : formatEta(displayEta),
              ]
                .filter(Boolean)
                .join(" · ")}
            </span>
          </div>
          <div className="actions">
            <button onClick={cancel}>Cancel</button>
          </div>
        </section>
      )}

      {job.status === "rendering" && (
        <RenderGrid jobId={job.id} currentId={renderingId} only={job.renderOnly} onError={toast.error} />
      )}

      {liveWords && job.status === "transcribing" && liveLines.length > 0 && (
        <section className="card">
          <div className="row spread">
            <h2>Live transcript</h2>
            <span className="hint">Misheard words? Add word fixes in Settings.</span>
          </div>
          <div
            className="transcript"
            ref={liveBox}
            onScroll={(e) => {
              const el = e.currentTarget;
              following.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
            }}
          >
            {liveLines.map((l, i) => (
              <p key={i}>
                <span className="ts">{formatTime(l.start)}</span>
                {l.text}
              </p>
            ))}
          </div>
        </section>
      )}

      {done && (
        <section className="card">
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
          <div className="actions">
            {job.status === "transcribed" && (
              <button className="primary" onClick={() => run(async () => setJob(await api.retryJob(job.id)))}>
                Find moments
              </button>
            )}
            {media && <button onClick={() => run(() => revealItemInDir(media))}>{revealLabel}</button>}
          </div>
        </section>
      )}

      {job.status === "review" && job.error && <div className="banner warn">{job.error}</div>}

      {job.status === "review" && <ReviewView job={job} transcript={transcript} onTranscript={setTranscript} onError={toast.error} />}

      {done && (
        <details className="card">
          <summary>
            <h2>Full transcript</h2>
          </summary>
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
        </details>
      )}
    </div>
  );
}
