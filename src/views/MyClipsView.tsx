import { useEffect, useMemo, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, events, Job, RenderedClip } from "../lib/api";
import { confirmIfBusy } from "../lib/busy";
import { formatBytes, formatTime } from "../lib/format";
import { fileManagerName } from "../lib/platform";
import { toast } from "../lib/toast";
import { copyText } from "../lib/clipboard";
import { t, useT } from "../i18n";
import { selectClipOnOpen } from "../lib/reviewSelection";

interface Props {
  jobs: Job[];
  onOpenJob: (job: Job) => void;
}

type Filter = "all" | "outdated";
type Sort = "newest" | "oldest" | "title" | "longest" | "shortest";

const clipKey = (c: RenderedClip) => `${c.jobId}:${c.clipId}`;

/** Every rendered clip across all streams: play, find, edit or re-render. */
export default function MyClipsView({ jobs, onOpenJob }: Props) {
  const text = useT();
  const m = text.myClips;
  const [clips, setClips] = useState<RenderedClip[] | null>(null);
  const [query, setQuery] = useState("");
  const [channel, setChannel] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const [sort, setSort] = useState<Sort>("newest");
  const [selecting, setSelecting] = useState(false);
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  // Re-renders started here: the clips each job is rendering, and how far along each clip is.
  const [rendering, setRendering] = useState<Record<string, string[]>>({});
  const [progress, setProgress] = useState<Record<string, number | null>>({});
  // The same, readable from the event listener below.
  const renderingRef = useRef(rendering);
  renderingRef.current = rendering;

  useEffect(() => {
    let alive = true;
    const load = () =>
      api
        .myClips()
        .then((c) => alive && setClips(c))
        .catch((e) => {
          if (alive) setClips([]);
          toast.error(e);
        });
    load();
    // A render finishing adds or refreshes clips.
    const off = events.onJobUpdated((j) => {
      if (j.status === "review" || j.status === "failed" || j.status === "cancelled") {
        const mine = j.id in renderingRef.current;
        if (mine) {
          setRendering((r) => {
            const { [j.id]: _, ...rest } = r;
            return rest;
          });
          // A problem with a render started here (finished clips are still kept).
          if (j.error) toast.error(j.error);
        }
        if (j.status === "review") load();
      }
    });
    const offProgress = events.onJobProgress((p) => {
      if (p.stage === "render" && p.clipId) setProgress((g) => ({ ...g, [`${p.jobId}-${p.clipId}`]: p.percent }));
    });
    return () => {
      alive = false;
      off.then((f) => f());
      offProgress.then((f) => f());
    };
  }, []);

  const channels = useMemo(
    () => [...new Set((clips ?? []).map((c) => c.channel ?? ""))].sort((a, b) => a.localeCompare(b)),
    [clips],
  );
  const outdated = (clips ?? []).filter((c) => c.outdated).length;
  const q = query.trim().toLowerCase();
  const shown = useMemo(() => {
    const list = (clips ?? []).filter(
      (c) =>
        (filter === "all" || c.outdated) &&
        (!channel || (c.channel ?? "") === channel) &&
        (!q || c.title.toLowerCase().includes(q) || (c.jobTitle ?? "").toLowerCase().includes(q)),
    );
    return [...list].sort((a, b) => {
      switch (sort) {
        case "oldest":
          return a.renderedAt - b.renderedAt;
        case "title":
          return a.title.localeCompare(b.title);
        case "longest":
          return b.durationMs - a.durationMs;
        case "shortest":
          return a.durationMs - b.durationMs;
        default:
          return b.renderedAt - a.renderedAt;
      }
    });
  }, [clips, filter, channel, q, sort]);
  const totalBytes = (clips ?? []).reduce((n, c) => n + c.bytes, 0);

  const jobOf = (c: RenderedClip) => jobs.find((j) => j.id === c.jobId);
  /** A render (from here or from Review) is running for this clip's stream. */
  const busy = (jobId: string) => jobId in rendering || jobs.find((j) => j.id === jobId)?.status === "rendering";

  const edit = (c: RenderedClip) => {
    const job = jobOf(c);
    if (!job) return toast.error(m.jobGone);
    selectClipOnOpen(c.jobId, c.clipId);
    onOpenJob(job);
  };

  /** Re-render `ids` of one stream, staying on this page. */
  const start = async (jobId: string, ids: string[]) => {
    renderingRef.current = { ...renderingRef.current, [jobId]: ids };
    setRendering(renderingRef.current);
    try {
      await api.renderClips(jobId, ids);
    } catch (e) {
      setRendering((r) => {
        const { [jobId]: _, ...rest } = r;
        renderingRef.current = rest;
        return rest;
      });
      toast.error(String(e));
    }
  };

  const rerender = async (c: RenderedClip) => {
    if (!jobOf(c)) return toast.error(m.jobGone);
    if (busy(c.jobId)) return toast.error(m.waitRender);
    if (!(await confirmIfBusy("rendering", c.jobId))) return;
    await start(c.jobId, [c.clipId]);
  };

  /** Every out-of-date clip, one render per stream (streams already rendering are left for later). */
  const rerenderAll = async () => {
    const byJob = new Map<string, string[]>();
    for (const c of clips ?? []) {
      if (c.outdated && jobOf(c) && !busy(c.jobId)) byJob.set(c.jobId, [...(byJob.get(c.jobId) ?? []), c.clipId]);
    }
    if (byJob.size === 0) return;
    if (!(await confirmIfBusy("rendering"))) return;
    for (const [jobId, ids] of byJob) await start(jobId, ids);
  };

  const toggleSelect = (c: RenderedClip) => {
    const k = clipKey(c);
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(k)) next.delete(k);
      else next.add(k);
      return next;
    });
  };

  const selectedClips = (clips ?? []).filter((c) => selected.has(clipKey(c)));

  const rerenderSelected = async () => {
    const byJob = new Map<string, string[]>();
    for (const c of selectedClips) {
      if (jobOf(c) && !busy(c.jobId)) byJob.set(c.jobId, [...(byJob.get(c.jobId) ?? []), c.clipId]);
    }
    if (byJob.size === 0) return toast.error(m.waitRender);
    if (!(await confirmIfBusy("rendering"))) return;
    for (const [jobId, ids] of byJob) await start(jobId, ids);
    setSelecting(false);
    setSelected(new Set());
  };

  return (
    <div className="page wide">
      <header className="look-page-head">
        <div>
          <h1>{text.nav.myClips}</h1>
          <p className="muted">{clips && clips.length > 0 ? m.summary(clips.length, formatBytes(totalBytes)) : m.intro}</p>
        </div>
      </header>

      {clips === null ? (
        <p className="muted">{text.common.loading}</p>
      ) : clips.length === 0 ? (
        <p className="muted">{m.empty}</p>
      ) : (
        <>
          <div className="my-clips-bar">
            <input
              type="search"
              value={query}
              placeholder={m.search}
              aria-label={m.search}
              onChange={(e) => setQuery(e.target.value)}
            />
            {channels.length > 1 && (
              <select value={channel} onChange={(e) => setChannel(e.target.value)} aria-label={text.channels.channel}>
                <option value="">{m.allChannels}</option>
                {channels.map((c) => (
                  <option key={c} value={c}>
                    {c || text.look.localFiles}
                  </option>
                ))}
              </select>
            )}
            <select value={sort} onChange={(e) => setSort(e.target.value as Sort)} aria-label={m.sortLabel}>
              {(["newest", "oldest", "title", "longest", "shortest"] as Sort[]).map((s) => (
                <option key={s} value={s}>
                  {m.sorts[s]}
                </option>
              ))}
            </select>
            <div className="segmented" role="radiogroup">
              <button role="radio" aria-checked={filter === "all"} className={filter === "all" ? "active" : ""} onClick={() => setFilter("all")}>
                {m.all}
              </button>
              <button
                role="radio"
                aria-checked={filter === "outdated"}
                className={filter === "outdated" ? "active" : ""}
                onClick={() => setFilter("outdated")}
                disabled={outdated === 0 && filter !== "outdated"}
              >
                {m.outdated(outdated)}
              </button>
            </div>
            {selecting ? (
              <div className="row">
                <button className="small-btn" onClick={() => setSelected(new Set(shown.map(clipKey)))}>
                  {m.selectAll}
                </button>
                {selectedClips.length > 0 && (
                  <button className="primary small-btn" onClick={rerenderSelected}>
                    {m.rerenderSelected(selectedClips.length)}
                  </button>
                )}
                <button
                  className="small-btn"
                  onClick={() => {
                    setSelecting(false);
                    setSelected(new Set());
                  }}
                >
                  {m.clearSelect}
                </button>
              </div>
            ) : (
              <button className="small-btn" onClick={() => setSelecting(true)}>
                {m.select}
              </button>
            )}
            <button className="small-btn" onClick={() => revealItemInDir(clips[0].output).catch((e) => toast.error(String(e)))}>
              {m.openFolder}
            </button>
            {outdated > 0 && !selecting && (
              <button className="primary small-btn" onClick={rerenderAll}>
                {m.rerenderAll(outdated)}
              </button>
            )}
          </div>

          {shown.length === 0 ? (
            <p className="muted">{m.noMatch}</p>
          ) : (
            <div className="my-clips-grid">
              {shown.map((c) => {
                const isPicked = selected.has(clipKey(c));
                return (
                <article
                  key={`${c.jobId}-${c.clipId}`}
                  className={`my-clip ${isPicked ? "selected" : ""}`}
                  onClick={selecting ? () => toggleSelect(c) : undefined}
                >
                  <video src={`${convertFileSrc(c.output)}?v=${c.renderedAt}#t=0.5`} controls={!selecting} preload="metadata" playsInline />
                  <div className="my-clip-body">
                    <div className="row spread">
                      <strong className="my-clip-title" title={c.title}>
                        {c.title}
                      </strong>
                      {selecting && (
                        <input
                          type="checkbox"
                          checked={isPicked}
                          onChange={() => toggleSelect(c)}
                          onClick={(e) => e.stopPropagation()}
                          aria-label={c.title}
                        />
                      )}
                    </div>
                    <span className="hint my-clip-meta" title={c.jobTitle ?? undefined}>
                      {[c.channel, formatTime(c.durationMs), formatDay(c.renderedAt)].filter(Boolean).join(" · ")}
                    </span>
                    {c.outdated && (
                      <span className="pill warn-pill" title={m.outdatedTitle}>
                        {m.outdatedPill}
                      </span>
                    )}
                    {rendering[c.jobId]?.includes(c.clipId) && (
                      <span className="hint my-clip-progress" role="status">
                        {m.renderingPct((rendering[c.jobId]?.length ?? 0) > 1 ? null : (progress[`${c.jobId}-${c.clipId}`] ?? null))}
                      </span>
                    )}
                    <div className="my-clip-actions">
                      <button className="small-btn" onClick={() => edit(c)} title={m.editTitle} disabled={busy(c.jobId)}>
                        {m.edit}
                      </button>
                      {c.outdated && !rendering[c.jobId]?.includes(c.clipId) && (
                        <button
                          className="small-btn primary"
                          onClick={() => rerender(c)}
                          disabled={busy(c.jobId)}
                          title={busy(c.jobId) ? m.waitRender : undefined}
                        >
                          {m.rerender}
                        </button>
                      )}
                      {c.postText && (
                        <button
                          className="small-btn"
                          title={c.postText}
                          onClick={() =>
                            copyText(c.postText!)
                              .then(() => toast.ok(text.review.postCopied))
                              .catch(toast.error)
                          }
                        >
                          {m.copyPost}
                        </button>
                      )}
                      <button className="link-btn" onClick={() => revealItemInDir(c.output).catch((e) => toast.error(String(e)))}>
                        {fileManagerName()}
                      </button>
                    </div>
                  </div>
                </article>
                );
              })}
            </div>
          )}
        </>
      )}
    </div>
  );
}

function formatDay(ms: number): string {
  if (!ms) return "";
  return new Date(ms).toLocaleDateString(t().locale, { month: "short", day: "numeric" });
}
