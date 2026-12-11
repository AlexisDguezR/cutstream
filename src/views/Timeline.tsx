import { PointerEvent, useEffect, useRef, useState } from "react";
import { formatTime } from "../lib/format";
import { useT } from "../i18n";

/** Loudness is measured every this many ms (scoring.rs FRAME_MS). */
const FRAME_MS = 500;
/** Shown on each side of the clip, so edges can move outward. */
const CONTEXT_MS = 15_000;
const MIN_CLIP_MS = 3_000;
const HEIGHT = 64;

interface Props {
  start: number;
  end: number;
  /** Stream length, to keep edges inside it. */
  durationMs: number;
  /** dB every 0.5 s for the whole stream, or null while loading. */
  loudness: number[] | null;
  /** Playback position from the clip's start (ms), or null when stopped. */
  playhead: number | null;
  onChange: (start: number, end: number) => void;
  /** The edges while one is being dragged, then null. */
  onDraft?: (range: { start: number; end: number } | null) => void;
}

/** dB → bar height; voices sit around -35, shouts reach -10. */
function barHeight(db: number) {
  const t = Math.min(1, Math.max(0, (db + 55) / 45));
  return 2 + t * (HEIGHT - 6);
}

/** The stream's loudness around a clip, with handles to drag its edges. */
export default function Timeline({ start, end, durationMs, loudness, playhead, onChange, onDraft }: Props) {
  const tl = useT().timeline;
  // The visible window follows the clip, but not while dragging (it would
  // slide under the pointer).
  const [view, setView] = useState(() => window_(start, end, durationMs));
  const [draft, setDraftState] = useState<{ start: number; end: number } | null>(null);
  const setDraft = (d: { start: number; end: number } | null) => {
    setDraftState(d);
    onDraft?.(d);
  };
  const box = useRef<HTMLDivElement>(null);
  const drag = useRef<{ edge: "start" | "end"; x: number; value: number } | null>(null);

  useEffect(() => {
    if (!drag.current) setView(window_(start, end, durationMs));
  }, [start, end, durationMs]);

  const s = draft?.start ?? start;
  const e = draft?.end ?? end;
  const span = view.to - view.from;
  const pct = (ms: number) => ((ms - view.from) / span) * 100;

  function down(ev: PointerEvent, edge: "start" | "end") {
    ev.preventDefault();
    ev.stopPropagation();
    (ev.target as Element).setPointerCapture(ev.pointerId);
    drag.current = { edge, x: ev.clientX, value: edge === "start" ? s : e };
    setDraft({ start: s, end: e });
  }

  function move(ev: PointerEvent) {
    const d = drag.current;
    const rect = box.current?.getBoundingClientRect();
    if (!d || !rect || !draft) return;
    // Snap to 100 ms.
    const raw = d.value + ((ev.clientX - d.x) / rect.width) * span;
    const ms = Math.round(raw / 100) * 100;
    if (d.edge === "start") {
      setDraft({ ...draft, start: Math.min(Math.max(0, ms, view.from), draft.end - MIN_CLIP_MS) });
    } else {
      setDraft({ ...draft, end: Math.max(Math.min(durationMs, ms, view.to), draft.start + MIN_CLIP_MS) });
    }
  }

  function up() {
    if (drag.current && draft && (draft.start !== start || draft.end !== end)) onChange(draft.start, draft.end);
    drag.current = null;
    setDraft(null);
  }

  // Bars for the visible window.
  const first = Math.floor(view.from / FRAME_MS);
  const last = Math.ceil(view.to / FRAME_MS);
  const bars = loudness ? loudness.slice(first, last) : [];
  const nudge = (edge: "start" | "end", by: number) => {
    if (edge === "start") onChange(Math.min(Math.max(0, start + by), end - MIN_CLIP_MS), end);
    else onChange(start, Math.max(Math.min(durationMs, end + by), start + MIN_CLIP_MS));
  };

  return (
    <div className="timeline">
      <div className="timeline-track" ref={box} onPointerMove={move} onPointerUp={up} onPointerCancel={up}>
        <svg viewBox={`0 0 ${Math.max(1, bars.length)} ${HEIGHT}`} preserveAspectRatio="none" aria-hidden="true">
          {bars.map((db, i) => {
            const t = first * FRAME_MS + i * FRAME_MS;
            const inside = t + FRAME_MS > s && t < e;
            const h = barHeight(db);
            return (
              <rect
                key={i}
                x={i + 0.15}
                y={(HEIGHT - h) / 2}
                width={0.7}
                height={h}
                className={inside ? "bar in" : "bar"}
              />
            );
          })}
        </svg>
        {!loudness && <div className="timeline-loading skeleton-block" />}
        <div className="timeline-shade" style={{ left: 0, width: `${pct(s)}%` }} />
        <div className="timeline-shade" style={{ left: `${pct(e)}%`, right: 0 }} />
        <div className="timeline-range" style={{ left: `${pct(s)}%`, width: `${pct(e) - pct(s)}%` }} />
        {playhead != null && !draft && (
          <div className="timeline-playhead" style={{ left: `${pct(start + playhead)}%` }} />
        )}
        {(["start", "end"] as const).map((edge) => (
          <div
            key={edge}
            className={`timeline-handle ${edge}`}
            style={{ left: `${pct(edge === "start" ? s : e)}%` }}
            onPointerDown={(ev) => down(ev, edge)}
            role="slider"
            tabIndex={0}
            aria-label={edge === "start" ? tl.clipStart : tl.clipEnd}
            aria-valuemin={0}
            aria-valuemax={durationMs}
            aria-valuenow={Math.round(edge === "start" ? s : e)}
            aria-valuetext={formatTime(edge === "start" ? s : e)}
            onKeyDown={(ev) => {
              // Arrows nudge 1 s; with Shift, 5 s.
              const step = ev.shiftKey ? 5000 : 1000;
              if (ev.key === "ArrowLeft") nudge(edge, -step);
              if (ev.key === "ArrowRight") nudge(edge, step);
            }}
          />
        ))}
      </div>
      <div className="timeline-labels">
        <span className="timeline-edge">
          <button type="button" className="nudge-btn" onClick={() => nudge("start", -1000)} title={tl.startEarlier} aria-label={tl.startEarlier}>
            −1s
          </button>
          <span>{formatTime(s)}</span>
          <button type="button" className="nudge-btn" onClick={() => nudge("start", 1000)} title={tl.startLater} aria-label={tl.startLater}>
            +1s
          </button>
        </span>
        <span className="timeline-length">{((e - s) / 1000).toFixed(draft ? 1 : 0)} s</span>
        <span className="timeline-edge">
          <button type="button" className="nudge-btn" onClick={() => nudge("end", -1000)} title={tl.endEarlier} aria-label={tl.endEarlier}>
            −1s
          </button>
          <span>{formatTime(e)}</span>
          <button type="button" className="nudge-btn" onClick={() => nudge("end", 1000)} title={tl.endLater} aria-label={tl.endLater}>
            +1s
          </button>
        </span>
      </div>
    </div>
  );
}

/** The visible stretch of the stream around a clip. */
function window_(start: number, end: number, durationMs: number) {
  return { from: Math.max(0, start - CONTEXT_MS), to: Math.min(durationMs, end + CONTEXT_MS) };
}
