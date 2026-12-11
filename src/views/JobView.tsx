import { useEffect, useMemo, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { ask } from "@tauri-apps/plugin-dialog";
import { api, events, Job, JobProgress, Stage, Transcript, Word } from "../lib/api";
import { formatBytes, formatDuration, formatEta, formatTime, languageName } from "../lib/format";
import ReviewView from "./ReviewView";
import { toast } from "../lib/toast";
import { isWindows, revealLabel } from "../lib/platform";
import RenderGrid from "./RenderGrid";
import StageVisual from "../components/StageVisual";
import { t, useT } from "../i18n";

interface Props {
  initial: Job;
  /** Show what a failed helper said under the error (Settings → Tools). */
  debugMode?: boolean;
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

/** Which progress stages belong to each running status. */
const STATUS_STAGES: Record<string, Stage[]> = {
  downloading: ["download"],
  transcribing: ["model", "prepare", "speech", "transcribe"],
  picking: ["analyze", "model", "ai"],
  rendering: ["render"],
};

const STEPS = [
  { id: "audio", statuses: ["downloading"] },
  { id: "transcript", statuses: ["transcribing", "transcribed"] },
  { id: "moments", statuses: ["picking"] },
  { id: "review", statuses: ["review"] },
  { id: "clips", statuses: ["rendering"] },
] as const;

/** "20261205" → "Dec 5, 2026" */
function formatDate(d: string | null): string | null {
  if (!d || d.length !== 8) return null;
  const date = new Date(+d.slice(0, 4), +d.slice(4, 6) - 1, +d.slice(6, 8));
  return date.toLocaleDateString(t().locale, { month: "short", day: "numeric", year: "numeric" });
}

function StepTracker({ job, finished }: { job: Job; finished: boolean }) {
  const steps = useT().job.steps;
  const current = STEPS.findIndex((s) => (s.statuses as readonly string[]).includes(job.status));
  // Failed/cancelled: show how far it got from what exists. Every kept clip
  // rendered and up to date: all steps are done.
  const reached = finished
    ? STEPS.length
    : current >= 0
      ? current
      : job.wordCount != null
        ? 2
        : job.audioPath || job.videoPath
          ? 1
          : 0;
  const stopped = current < 0;
  return (
    <ol className="steps">
      {STEPS.map((s, i) => {
        const state = i < reached ? "done" : i === reached ? (stopped ? "stopped" : "current") : "todo";
        return (
          <li key={s.id} className={state}>
            <span className="step-dot">{state === "done" ? "✓" : i + 1}</span>
            {steps[s.id]}
          </li>
        );
      })}
    </ol>
  );
}

export default function JobView({ initial, debugMode = false, onNew, onDeleted }: Props) {
  const text = useT();
  const jt = text.job;
  const [job, setJob] = useState(initial);
  const [progress, setProgress] = useState<JobProgress | null>(null);
  const [transcript, setTranscript] = useState<Transcript | null>(null);
  const [live, setLive] = useState<Word[]>([]);
  // Every kept clip is rendered and up to date (reported by the review).
  const [allRendered, setAllRendered] = useState(false);
  // A render just ended here: the review brings the finished clips into view.
  const [justRendered, setJustRendered] = useState(false);
  const lastStatus = useRef(initial.status);
  useEffect(() => {
    if (lastStatus.current === "rendering" && job.status === "review") setJustRendered(true);
    else if (job.status !== "review") setJustRendered(false);
    lastStatus.current = job.status;
  }, [job.status]);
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
  // On Windows the live words stalled in testing while progress kept
  // climbing (not stdout buffering: whisper-cli flushes after each segment;
  // the cause is unknown, see FINDINGS.md). There the live transcript is
  // hidden and progress comes from whisper's own reports, except in debug
  // mode, to watch it next to the log.
  const liveWords = !isWindows || debugMode;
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
  const elapsed = current?.startedAt ? text.time.elapsed(formatDuration(now - current.startedAt)) : null;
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
    const ok = await ask(jt.cancelAsk, {
      title: jt.cancelTitle,
      kind: "warning",
      okLabel: jt.stopJob,
      cancelLabel: jt.keepGoing,
    });
    if (ok) await run(() => api.cancelJob(job.id));
  }

  async function remove() {
    await run(async () => {
      const size = await api.jobsDiskUsage([job.id]);
      const ok = await ask(jt.deleteAsk(formatBytes(size), !!job.videoPath), {
        title: jt.deleteTitle,
        kind: "warning",
        okLabel: jt.delete,
        cancelLabel: text.common.notNow,
      });
      if (!ok) return;
      await api.deleteJob(job.id);
      onDeleted();
    });
  }

  return (
    <div className={`page ${job.status === "review" ? "wide" : ""}`}>
      <header className="job-header">
        {job.thumbnail && (
          <img
            className="thumb"
            src={/^https?:\/\//i.test(job.thumbnail) ? job.thumbnail : convertFileSrc(job.thumbnail)}
            alt=""
          />
        )}
        <div className="job-heading">
          <h1 className="clamp2" title={job.title ?? undefined}>
            {job.title ?? jt.newJob}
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
              {text.common.newClips}
            </button>
            <button className="small-btn danger" onClick={remove}>
              {jt.deleteJob}
            </button>
          </div>
        )}
      </header>

      <StepTracker job={job} finished={job.status === "review" && allRendered} />

      {job.status === "failed" && (
        <div className="banner error banner-action">
          <span>{job.error ?? jt.somethingWrong}</span>
          <button className="primary small-btn" onClick={retry}>
            {jt.retry}
          </button>
        </div>
      )}
      {debugMode && job.errorDetail && (job.status === "failed" || job.status === "review") && (
        <details className="error-detail">
          <summary>{jt.technicalDetails}</summary>
          <pre>{job.errorDetail}</pre>
        </details>
      )}
      {job.status === "cancelled" && (
        <div className="banner warn banner-action">
          <span>{jt.cancelled}</span>
          <button className="primary small-btn" onClick={retry}>
            {jt.retry}
          </button>
        </div>
      )}

      {running && stage && (
        <section className="card">
          <div className="row spread">
            <h2>{jt.stages[stage]}</h2>
            <span className="muted">
              {percent != null ? `${percent.toFixed(stage === "transcribe" ? 0 : 1)}%` : stage === "speech" || stage === "ai" ? "" : text.common.starting}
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
                  ? jt.downloaded(formatBytes(current.downloadedBytes), formatBytes(current.totalBytes)) +
                    (current.speed ? ` · ${formatBytes(current.speed)}/s` : "") +
                    (current.detail ? ` · ${current.detail}` : "")
                  : jt.connecting
                : stage === "prepare"
                  ? (current?.detail ? `${current.detail}…` : jt.converting)
                  : stage === "speech"
                    ? jt.scanning
                  : stage === "analyze"
                    ? jt.listening
                    : stage === "render"
                      ? (current?.detail ?? text.common.starting)
                    : stage === "ai"
                      ? (current?.detail ? `${current.detail}…` : text.common.starting)
                    : jt.localOnly}
            </span>
            <span className="muted small">
              {[
                elapsed,
                stage === "speech" && speechEstimate != null
                  ? jt.usuallyAbout(formatDuration(speechEstimate * 1000))
                  : stage === "ai"
                    ? jt.usuallyMinute
                    : formatEta(displayEta),
              ]
                .filter(Boolean)
                .join(" · ")}
            </span>
          </div>
          <div className="actions">
            <button onClick={cancel}>{jt.cancel}</button>
          </div>
        </section>
      )}

      {running && stage && (
        <StageVisual
          stage={stage}
          hasLiveTranscript={liveWords && job.status === "transcribing" && liveLines.length > 0}
        />
      )}

      {job.status === "rendering" && (
        <RenderGrid jobId={job.id} currentId={renderingId} only={job.renderOnly} onError={toast.error} />
      )}

      {liveWords && job.status === "transcribing" && liveLines.length > 0 && (
        <section className="card live-transcript-card">
          <div className="row spread">
            <h2>{jt.liveTitle}</h2>
            <span className="hint">{jt.liveHint}</span>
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

      {job.status === "transcribed" && (
        <section className="card">
          <div className="stats">
            <div>
              <span className="stat-value">{job.durationMs != null ? formatTime(job.durationMs) : "?"}</span>
              <span className="hint">{jt.length}</span>
            </div>
            <div>
              <span className="stat-value">{languageName(job.language)}</span>
              <span className="hint">{jt.language}</span>
            </div>
            <div>
              <span className="stat-value">{job.wordCount?.toLocaleString(text.locale) ?? "?"}</span>
              <span className="hint">{jt.words}</span>
            </div>
          </div>
          <div className="actions">
            {job.status === "transcribed" && (
              <button className="primary" onClick={() => run(async () => setJob(await api.retryJob(job.id)))}>
                {jt.findMoments}
              </button>
            )}
            {media && <button onClick={() => run(() => revealItemInDir(media))}>{revealLabel()}</button>}
          </div>
        </section>
      )}

      {job.status === "review" && job.error && <div className="banner warn">{job.error}</div>}

      {job.status === "review" && (
        <ReviewView
          job={job}
          transcript={transcript}
          onTranscript={setTranscript}
          onError={toast.error}
          justRendered={justRendered}
          onAllRendered={setAllRendered}
        />
      )}

      {done && (
        <details className="card about-stream">
          <summary>
            <h2>{job.status === "review" ? jt.aboutStream : jt.fullTranscript}</h2>
          </summary>
          {job.status === "review" && (
            <>
              <div className="stats">
                <div>
                  <span className="stat-value">{job.durationMs != null ? formatTime(job.durationMs) : "?"}</span>
                  <span className="hint">{jt.length}</span>
                </div>
                <div>
                  <span className="stat-value">{languageName(job.language)}</span>
                  <span className="hint">{jt.language}</span>
                </div>
                <div>
                  <span className="stat-value">{job.wordCount?.toLocaleString(text.locale) ?? "?"}</span>
                  <span className="hint">{jt.words}</span>
                </div>
              </div>
              {media && (
                <div className="actions">
                  <button onClick={() => run(() => revealItemInDir(media))}>{revealLabel()}</button>
                </div>
              )}
              <h2>{jt.fullTranscript}</h2>
            </>
          )}
          {!transcript ? (
            <p className="muted">{text.common.loading}</p>
          ) : lines.length === 0 ? (
            <p className="muted">{jt.noSpeech}</p>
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
