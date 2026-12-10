import { useEffect, useMemo, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, events, Job, RenderedClip } from "../lib/api";
import { confirmIfBusy } from "../lib/busy";
import { formatBytes, formatTime } from "../lib/format";
import { fileManagerName } from "../lib/platform";
import { toast } from "../lib/toast";
import { copyText } from "../lib/clipboard";
import { t, useT } from "../i18n";
import { selectClipOnOpen } from "./ReviewView";

interface Props {
  jobs: Job[];
  onOpenJob: (job: Job) => void;
}

type Filter = "all" | "outdated";

/** Every rendered clip across all streams: play, find, edit or re-render. */
export default function MyClipsView({ jobs, onOpenJob }: Props) {
  const text = useT();
  const m = text.myClips;
  const [clips, setClips] = useState<RenderedClip[] | null>(null);
  const [query, setQuery] = useState("");
  const [channel, setChannel] = useState("");
  const [filter, setFilter] = useState<Filter>("all");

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
      if (j.status === "review") load();
    });
    return () => {
      alive = false;
      off.then((f) => f());
    };
  }, []);

  const channels = useMemo(
    () => [...new Set((clips ?? []).map((c) => c.channel ?? ""))].sort((a, b) => a.localeCompare(b)),
    [clips],
  );
  const outdated = (clips ?? []).filter((c) => c.outdated).length;
  const q = query.trim().toLowerCase();
  const shown = (clips ?? []).filter(
    (c) =>
      (filter === "all" || c.outdated) &&
      (!channel || (c.channel ?? "") === channel) &&
      (!q || c.title.toLowerCase().includes(q) || (c.jobTitle ?? "").toLowerCase().includes(q)),
  );
  const totalBytes = (clips ?? []).reduce((n, c) => n + c.bytes, 0);

  const jobOf = (c: RenderedClip) => jobs.find((j) => j.id === c.jobId);

  const edit = (c: RenderedClip) => {
    const job = jobOf(c);
    if (!job) return toast.error(m.jobGone);
    selectClipOnOpen(c.jobId, c.clipId);
    onOpenJob(job);
  };

  const rerender = async (c: RenderedClip) => {
    if (!jobOf(c)) return toast.error(m.jobGone);
    if (!(await confirmIfBusy("rendering", c.jobId))) return;
    try {
      const job = await api.renderClips(c.jobId, [c.clipId]);
      selectClipOnOpen(c.jobId, c.clipId);
      onOpenJob(job);
    } catch (e) {
      toast.error(String(e));
    }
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
          </div>

          {shown.length === 0 ? (
            <p className="muted">{m.noMatch}</p>
          ) : (
            <div className="my-clips-grid">
              {shown.map((c) => (
                <article key={`${c.jobId}-${c.clipId}`} className="my-clip">
                  <video src={`${convertFileSrc(c.output)}?v=${c.renderedAt}#t=0.5`} controls preload="metadata" playsInline />
                  <div className="my-clip-body">
                    <strong className="my-clip-title" title={c.title}>
                      {c.title}
                    </strong>
                    <span className="hint my-clip-meta" title={c.jobTitle ?? undefined}>
                      {[c.channel, formatTime(c.durationMs), formatDay(c.renderedAt)].filter(Boolean).join(" · ")}
                    </span>
                    {c.outdated && (
                      <span className="pill warn-pill" title={m.outdatedTitle}>
                        {m.outdatedPill}
                      </span>
                    )}
                    <div className="my-clip-actions">
                      <button className="small-btn" onClick={() => edit(c)} title={m.editTitle}>
                        {m.edit}
                      </button>
                      {c.outdated && (
                        <button className="small-btn primary" onClick={() => rerender(c)}>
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
              ))}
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
