import { useEffect, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, events, Home, Job, JobStatus, Settings } from "../lib/api";
import { confirmIfBusy } from "../lib/busy";
import { formatDuration, formatTime } from "../lib/format";
import { toast } from "../lib/toast";
import { fileManagerName } from "../lib/platform";
import LatestStreams from "./LatestStreams";
import { t, useT } from "../i18n";
import { selectClipOnOpen } from "../lib/reviewSelection";

const thumbSrc = (t: string) => (/^https?:\/\//i.test(t) ? t : convertFileSrc(t));

interface Props {
  settings: Settings;
  jobs: Job[];
  statusLabels: Record<JobStatus, string>;
  onNewClips: () => void;
  onOpenJob: (job: Job) => void;
  onSeeAllClips: () => void;
}

const RUNNING: JobStatus[] = ["downloading", "transcribing", "picking", "rendering"];

/** "20261205" → "Dec 5" */
function shortDate(d: string | null, createdAt: number) {
  const date =
    d && d.length === 8 ? new Date(+d.slice(0, 4), +d.slice(4, 6) - 1, +d.slice(6, 8)) : new Date(createdAt);
  return date.toLocaleDateString(t().locale, { month: "short", day: "numeric" });
}

export default function HomeView({ settings, jobs, statusLabels, onNewClips, onOpenJob, onSeeAllClips }: Props) {
  const text = useT();
  const h = text.home;
  const [home, setHome] = useState<Home | null>(null);
  const [percent, setPercent] = useState<Record<string, number>>({});
  const [starting, setStarting] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [statusFilter, setStatusFilter] = useState<"all" | "review" | "failed">("all");

  // Counts and clips refresh whenever a job changes (a render finishing, a
  // new job, a deletion).
  const statusKey = jobs.map((j) => `${j.id}:${j.status}`).join(",");
  useEffect(() => {
    api.getHome(12).then(setHome).catch((e) => toast.error(e));
  }, [statusKey]);

  // Live progress for jobs that are running.
  useEffect(() => {
    const off = events.onJobProgress((p) => {
      if (p.percent != null) setPercent((m) => ({ ...m, [p.jobId]: p.percent! }));
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  async function start(url: string) {
    if (starting || !(await confirmIfBusy("newJob"))) return;
    setStarting(url);
    try {
      const job = await api.createJob(
        { kind: "url", url },
        {
          prompt: settings.defaultPrompt,
          clipCount: settings.clipCount,
          minClipSeconds: settings.minClipSeconds,
          maxClipSeconds: settings.maxClipSeconds,
          subtitleLanguage: settings.subtitleLanguage,
          cropMode: settings.cropMode,
        },
      );
      onOpenJob(job);
    } catch (e) {
      toast.error(e);
      setStarting(null);
    }
  }

  const running = jobs.filter((j) => RUNNING.includes(j.status));
  const projects = home?.projects ?? [];

  return (
    <div className="page home">
      <header className="home-head">
        <div>
          <h1>{projects.length ? h.welcomeBack : h.welcome}</h1>
          <p className="muted">
            {projects.length ? h.summary(projects.length, home?.totalRendered ?? 0) : h.tagline}
          </p>
        </div>
        <button className="primary big-btn" onClick={onNewClips}>
          {text.common.newClips}
        </button>
      </header>

      <LatestStreams
        channels={settings.channels}
        jobs={jobs}
        statusLabels={statusLabels}
        starting={starting}
        disabled={!!starting}
        onPick={start}
        onOpenJob={onOpenJob}
      />

      {running.length > 0 && (
        <section className="card">
          <h2>{h.inProgress}</h2>
          <ul className="running-list">
            {running.map((j) => (
              <li key={j.id}>
                <button className="running-row" onClick={() => onOpenJob(j)}>
                  {j.thumbnail ? <img src={thumbSrc(j.thumbnail)} alt="" className="running-thumb" /> : <span className="running-thumb" />}
                  <span className="running-info">
                    <span className="running-title">{j.title ?? text.common.untitled}</span>
                    <span className="hint">
                      {statusLabels[j.status]}
                      {percent[j.id] != null ? ` · ${percent[j.id].toFixed(0)}%` : ""}
                    </span>
                    <span className="progress thin">
                      <span style={{ width: `${percent[j.id] ?? 0}%` }} />
                    </span>
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}

      {home && home.clips.length > 0 && (
        <section className="home-section">
          <div className="row spread">
            <h2>{h.recentClips}</h2>
            <span className="hint">
              {h.hoverToPlay} ·{" "}
              <button className="link-btn" onClick={onSeeAllClips}>
                {h.seeAllClips(home.totalRendered)}
              </button>
            </span>
          </div>
          <div className="clip-shelf">
            {home.clips.map((c) => (
              <div key={`${c.jobId}-${c.clipId}`} className="shelf-tile">
                <video
                  src={`${convertFileSrc(c.output)}?v=${c.renderedAt}#t=0.5`}
                  muted
                  loop
                  playsInline
                  preload="metadata"
                  onMouseEnter={(e) => e.currentTarget.play().catch(() => {})}
                  onMouseLeave={(e) => {
                    e.currentTarget.pause();
                    e.currentTarget.currentTime = 0.5;
                  }}
                />
                <span className="shelf-title" title={c.title}>
                  {c.title}
                </span>
                <span className="shelf-meta">
                  <button
                    className="link-btn"
                    title={c.jobTitle ?? undefined}
                    onClick={() => {
                      const job = jobs.find((j) => j.id === c.jobId);
                      if (job) {
                        selectClipOnOpen(c.jobId, c.clipId);
                        onOpenJob(job);
                      }
                    }}
                  >
                    {formatTime(c.durationMs)} · {h.openStream}
                  </button>
                  <button className="link-btn" onClick={() => revealItemInDir(c.output).catch((e) => toast.error(e))}>
                    {fileManagerName()}
                  </button>
                </span>
              </div>
            ))}
          </div>
        </section>
      )}

      {projects.length > 0 && (() => {
        const q = query.trim().toLowerCase();
        const filtered = projects.filter(
          (p) =>
            (statusFilter === "all" || p.job.status === statusFilter) &&
            (!q || (p.job.title ?? "").toLowerCase().includes(q) || (p.job.channel ?? "").toLowerCase().includes(q)),
        );
        return (
        <section className="home-section">
          <div className="row spread home-filter-bar">
            <h2>{h.recentProjects}</h2>
            <div className="row home-filter-controls">
              <input
                type="search"
                value={query}
                placeholder={text.myClips.search}
                aria-label={text.myClips.search}
                onChange={(e) => setQuery(e.target.value)}
              />
              <div className="segmented" role="radiogroup">
                <button role="radio" aria-checked={statusFilter === "all"} className={statusFilter === "all" ? "active" : ""} onClick={() => setStatusFilter("all")}>
                  {text.myClips.all}
                </button>
                <button role="radio" aria-checked={statusFilter === "review"} className={statusFilter === "review" ? "active" : ""} onClick={() => setStatusFilter("review")}>
                  {statusLabels.review}
                </button>
                <button role="radio" aria-checked={statusFilter === "failed"} className={statusFilter === "failed" ? "active" : ""} onClick={() => setStatusFilter("failed")}>
                  {statusLabels.failed}
                </button>
              </div>
            </div>
          </div>
          {filtered.length === 0 ? (
            <p className="muted">{text.myClips.noMatch}</p>
          ) : (
          <div className="project-grid">
            {filtered.slice(0, 9).map((p) => (
              <button key={p.job.id} className="project-card" onClick={() => onOpenJob(p.job)}>
                {p.job.thumbnail ? (
                  <img src={thumbSrc(p.job.thumbnail)} alt="" className="project-thumb" loading="lazy" />
                ) : (
                  <span className="project-thumb empty" />
                )}
                <span className="project-body">
                  <span className="project-title clamp2" title={p.job.title ?? undefined}>
                    {p.job.title ?? text.common.untitled}
                  </span>
                  <span className="hint">
                    {shortDate(p.job.uploadDate, p.job.createdAt)}
                    {p.job.durationMs ? ` · ${formatDuration(p.job.durationMs)}` : ""}
                  </span>
                  <span className="project-stats">
                    {p.moments > 0 ? (
                      <>
                        <span>{h.moments(p.moments)}</span>
                        <span>{h.picked(p.kept)}</span>
                        <span className={p.rendered ? "ok" : ""}>{h.rendered(p.rendered)}</span>
                      </>
                    ) : (
                      <span className={`recent-status ${p.job.status}`}>{statusLabels[p.job.status]}</span>
                    )}
                  </span>
                </span>
              </button>
            ))}
          </div>
          )}
        </section>
        );
      })()}

      {home && projects.length === 0 && (
        <section className="card home-empty">
          <h2>{h.firstTitle}</h2>
          <p className="muted">{h.firstText}</p>
          <div>
            <button className="primary" onClick={onNewClips}>
              {text.common.newClips}
            </button>
          </div>
        </section>
      )}
    </div>
  );
}
