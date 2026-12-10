import { useEffect, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, Clip } from "../lib/api";
import { formatTime } from "../lib/format";
import { revealLabel } from "../lib/platform";
import { useT } from "../i18n";

interface Props {
  jobId: string;
  /** The clip being rendered now, if known. */
  currentId: string | null;
  /** The clips this render was asked for; null for every kept clip. */
  only: string[] | null;
  onError: (msg: string) => void;
}

/** Clips appear here as they finish rendering. */
export default function RenderGrid({ jobId, currentId, only, onError }: Props) {
  const text = useT().renderGrid;
  const [clips, setClips] = useState<Clip[]>([]);

  // The backend saves clips.json after each clip; check for new ones.
  useEffect(() => {
    const load = () =>
      api
        .getClips(jobId)
        .then(setClips)
        .catch(() => {});
    load();
    const t = window.setInterval(load, 2500);
    return () => window.clearInterval(t);
  }, [jobId]);

  // "Render this clip" shows just that clip, not the others waiting for a later render.
  const allKept = clips.filter((c) => c.keep);
  const kept = allKept.filter((c) => !only || only.includes(c.id));
  if (kept.length === 0) return null;
  // The clip being rendered isn't ready yet, even if an older file of it is.
  const done = kept.filter((c) => c.id !== currentId && c.output && c.renderedKey).length;

  return (
    <section className="card">
      <div className="row spread">
        <h2>{text.ready(done, kept.length)}</h2>
        <span className="hint">{text.playHint}</span>
      </div>
      <div className="render-grid">
        {kept.map((clip) => {
          // A clip being re-rendered shows "Rendering…" instead of its old video.
          const state = currentId === clip.id ? "rendering" : clip.output && clip.renderedKey ? "ready" : "waiting";
          const ready = state === "ready";
          return (
            <div key={clip.id} className={`render-tile ${state}`}>
              {ready ? (
                // "#t=0.5" makes the player show a frame instead of black.
                <video key={clip.renderedKey} src={`${convertFileSrc(clip.output!)}?v=${clip.renderedKey}#t=0.5`} controls preload="metadata" />
              ) : (
                <div className="render-placeholder">
                  <span>{state === "rendering" ? text.rendering : text.waiting}</span>
                </div>
              )}
              <div className="render-meta">
                <span className="render-title" title={clip.title}>
                  {allKept.indexOf(clip) + 1}. {clip.title}
                </span>
                <span className="hint">
                  {formatTime(clip.start)} · {Math.round((clip.end - clip.start) / 1000)}s
                </span>
                {ready && (
                  <button
                    className="link-btn"
                    onClick={() => revealItemInDir(clip.output!).catch((e) => onError(String(e)))}
                  >
                    {revealLabel()}
                  </button>
                )}
              </div>
            </div>
          );
        })}
      </div>
    </section>
  );
}
