import { CSSProperties, MutableRefObject, PointerEvent, useEffect, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { api, CamRect, CaptionStyle, Clip, Cta, FoundCamera, Job, Layout, LayoutKind, Watermark, WatermarkPosition } from "../lib/api";
import CaptionPreview from "./CaptionPreview";
import CaptionControls from "./CaptionControls";
import { ColorPicker, CtaControls, CtaOverlay } from "./CtaEditor";
import { HookControls, HookOverlay } from "./HookEditor";
import { t, useT } from "../i18n";
import { overlaps, SafeArea, SAFE_AREAS, SafeAreaId, savedSafeArea, saveSafeArea } from "../lib/safeAreas";
import SafeAreaOverlay from "../components/SafeAreaOverlay";

/** What the layout belongs to: one job, one clip override, or a channel's default. */
export type LookTarget =
  | { kind: "job"; job: Job }
  | { kind: "clip"; job: Job; clip: Clip; onSave: (layout: Layout) => void; onHookText?: (hookText: string | null) => void; onTrack?: () => void }
  /** `frameJob`: a job of the channel to take frames from, if there is one. */
  | { kind: "channel"; channel: string; frameJob: Job | null };

interface Props {
  target: LookTarget;
  /** Times (ms) to take frames from, best moments first. */
  frameTimes: number[];
  /** Sample caption shown in the preview. */
  caption: string;
  /** Set to a function that saves pending changes (called before rendering). */
  flushRef?: MutableRefObject<(() => Promise<void>) | null>;
  /** The layout or captions were saved (rendered clips may now be out of date). */
  onSaved?: () => void;
  onError: (msg: string) => void;
}

type Section = "layout" | "captions" | "cta" | "hook";
const SECTIONS: Section[] = ["layout", "captions", "cta", "hook"];

const KINDS: LayoutKind[] = ["blur", "center", "stacked", "circle", "rounded"];
const COLORS = ["#ffffff", "#ffd700", "#ff4d6d", "#9146ff", "#3ccf8e", "#111111"];

// Keep in sync with layout.rs.
const OUT_W = 1080;
const OUT_H = 1920;
const CORNER = 0.16;
const PREVIEW_W = 252;
const K = PREVIEW_W / OUT_W;
const PREVIEW_H = OUT_H * K;

const usesCam = (k: LayoutKind) => k === "stacked" || k === "circle" || k === "rounded";
const isFloating = (k: LayoutKind) => k === "circle" || k === "rounded";
const even = (v: number) => Math.max(2, Math.round(v / 2) * 2);
const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), hi);

/** Width/height the facecam is cropped to in the clip. */
function camAspect(l: Layout) {
  return l.kind === "stacked" ? OUT_W / even(OUT_H * l.camHeight) : 1;
}

const usesGame = (l: Layout) =>
  l.kind === "stacked" || l.kind === "center" || (isFloating(l.kind) && l.background === "center");
const gameAspect = (l: Layout) =>
  l.kind === "stacked" ? OUT_W / Math.max(2, OUT_H - even(OUT_H * l.camHeight)) : OUT_W / OUT_H;

function defaultGameRect(l: Layout, nw: number, nh: number): CamRect {
  const aspect = gameAspect(l);
  const gx = l.gameX ?? 0.5;
  let h = 1;
  let w = (aspect * nh) / nw;
  if (w > 1) {
    w = 1;
    h = (w * nw) / (aspect * nh);
  }
  return { x: clamp(gx * (1 - w), 0, 1 - w), y: clamp((1 - h) / 2, 0, 1 - h), w, h };
}

/** Reshape the facecam box to `aspect` (in pixels), keeping its center. */
function fitCam(cam: CamRect, aspect: number, nw: number, nh: number): CamRect {
  let w = cam.w;
  let h = (w * nw) / (aspect * nh);
  if (h > 1) {
    h = 1;
    w = (h * aspect * nh) / nw;
  }
  if (w > 1) {
    w = 1;
    h = (w * nw) / (aspect * nh);
  }
  const cx = cam.x + cam.w / 2;
  const cy = cam.y + cam.h / 2;
  return { w, h, x: clamp(cx - w / 2, 0, 1 - w), y: clamp(cy - h / 2, 0, 1 - h) };
}

/**
 * The biggest box of `aspect` (in pixels) inside a found camera's box,
 * centered on its faces as far as the box allows.
 */
function fitInside(cam: FoundCamera, aspect: number, nw: number, nh: number): CamRect {
  const r = cam.rect;
  let w = r.w;
  let h = (w * nw) / (aspect * nh);
  if (h > r.h) {
    h = r.h;
    w = (h * aspect * nh) / nw;
  }
  const cx = cam.faces.x + cam.faces.w / 2;
  const cy = cam.faces.y + cam.faces.h / 2;
  return {
    w,
    h,
    x: clamp(cx - w / 2, r.x, r.x + r.w - w),
    y: clamp(cy - h / 2, r.y, r.y + r.h - h),
  };
}

/** The facecam box was never moved from where layout.rs starts it. */
function untouchedCam(cam: CamRect) {
  return Math.abs(cam.x + cam.w / 2 - 0.145) < 0.005 && Math.abs(cam.y + cam.h / 2 - 0.155) < 0.005;
}

/** Floating facecam position in clip pixels, as layout.rs computes it. */
function floatGeometry(l: Layout) {
  const size = even(OUT_W * l.camSize);
  const border = l.border ? even(l.borderWidth) : 0;
  const outer = size + 2 * border;
  const x = clamp(Math.round(l.camX * OUT_W) - outer / 2, 0, OUT_W - outer);
  const y = clamp(Math.round(l.camY * OUT_H) - outer / 2, 0, OUT_H - outer);
  return { size, border, outer, x, y };
}

/** Styles that show `rect` of the frame filling a box, like ffmpeg's scale + crop. */
function cover(src: string, nw: number, nh: number, rect: CamRect, bw: number, bh: number, panX = 0.5): CSSProperties {
  const rw = rect.w * nw;
  const rh = rect.h * nh;
  const s = Math.max(bw / rw, bh / rh);
  return {
    width: bw,
    height: bh,
    backgroundImage: `url("${src}")`,
    backgroundSize: `${nw * s}px ${nh * s}px`,
    backgroundPosition: `${-(rect.x * nw * s) - (rw * s - bw) * panX}px ${-(rect.y * nh * s) - (rh * s - bh) / 2}px`,
  };
}

const FULL: CamRect = { x: 0, y: 0, w: 1, h: 1 };

export default function LayoutEditor({ target, frameTimes, caption, flushRef, onSaved, onError }: Props) {
  const job = target.kind === "channel" ? target.frameJob : target.job;
  const targetKey =
    target.kind === "clip"
      ? `clip:${target.job.id}:${target.clip.id}`
      : target.kind === "job"
        ? `job:${target.job.id}`
        : `channel:${target.channel}`;
  const text = useT();
  const lt = text.layout;
  const [section, setSection] = useState<Section>("layout");
  const [layout, setLayout] = useState<Layout | null>(null);
  const [frame, setFrame] = useState<{ src: string; w: number; h: number } | null>(null);
  const [frameIndex, setFrameIndex] = useState(0);
  const [loadingFrame, setLoadingFrame] = useState(false);
  const [remember, setRemember] = useState(true);
  const [replay, setReplay] = useState(0);
  // Showing the exit: the pill leaves, then comes back in.
  const [leaving, setLeaving] = useState(false);
  const exitTimer = useRef<number | null>(null);
  const clearExitTimer = () => {
    if (exitTimer.current !== null) {
      window.clearTimeout(exitTimer.current);
      exitTimer.current = null;
    }
  };
  useEffect(() => {
    clearExitTimer();
    setLeaving(false);
    return clearExitTimer;
  }, [targetKey]);
  const previewExit = () => {
    clearExitTimer();
    setLeaving(true);
    exitTimer.current = window.setTimeout(() => {
      exitTimer.current = null;
      setLeaving(false);
      setReplay((n) => n + 1);
    }, 700);
  };
  // The platform whose buttons and text the preview shades, if any.
  const [safeId, setSafeId] = useState<SafeAreaId | null>(savedSafeArea);
  const safe = SAFE_AREAS.find((a) => a.id === safeId) ?? null;
  const pickSafe = (id: SafeAreaId | null) => {
    setSafeId(id);
    saveSafeArea(id);
  };
  // The call to action's box in clip pixels, measured from the preview
  // (its width depends on the text), to check it against the safe area.
  const previewCol = useRef<HTMLDivElement>(null);
  const [ctaBox, setCtaBox] = useState<Box | null>(null);
  const [hookBox, setHookBox] = useState<Box | null>(null);
  useEffect(() => {
    const id = requestAnimationFrame(() => {
      const measure = (selector: string): Box | null => {
        const el = previewCol.current?.querySelector<HTMLElement>(selector);
        return el ? { x: el.offsetLeft / K, y: el.offsetTop / K, w: el.offsetWidth / K, h: el.offsetHeight / K } : null;
      };
      const cta = measure(".cta-pill-pos");
      const hook = measure(".hook-pos");
      setCtaBox((prev) => (sameBox(prev, cta) ? prev : cta));
      setHookBox((prev) => (sameBox(prev, hook) ? prev : hook));
    });
    return () => cancelAnimationFrame(id);
  });
  const [captionStyle, setCaptionStyle] = useState<CaptionStyle | null>(null);
  // Facecam search: running, its result (the camera shown, and the layout
  // before it was applied, for Undo), or nothing found.
  const [finding, setFinding] = useState(false);
  // `fresh`: just found, not shown yet (shown from the current layout).
  const [found, setFound] = useState<
    | { cameras: FoundCamera[]; index: number; before: { kind: LayoutKind; cam: CamRect } | null; fresh?: boolean }
    | "none"
    | null
  >(null);
  // The search runs by itself once per editor, in a layout with a camera
  // whose box was never placed.
  const autoFound = useRef<string | null>(null);
  // The editor's target now, to drop a search result for another one.
  const currentTarget = useRef(targetKey);
  currentTarget.current = targetKey;

  useEffect(() => {
    api.getSettings().then((s) => setCaptionStyle(s.captionStyle)).catch(() => {});
  }, []);
  // Saves waiting for a pause in the changes, by what they save.
  const pending = useRef<{ timer?: number; saves: Map<string, () => Promise<boolean>> }>({ saves: new Map() });
  // "Saving…" while changes wait to be saved, then "Saved" for a moment
  // (`saves` counts them, to restart its fade).
  const [saveState, setSaveState] = useState<{ state: "idle" | "saving" | "saved"; saves: number }>({ state: "idle", saves: 0 });

  const [hookText, setHookText] = useState(target.kind === "clip" ? target.clip.hookText ?? "" : "");
  useEffect(() => {
    setHookText(target.kind === "clip" ? target.clip.hookText ?? "" : "");
  }, [targetKey]);

  useEffect(() => {
    setLayout(null);
    setFound(null);
    const load =
      target.kind === "clip"
        ? target.clip.layout
          ? Promise.resolve(target.clip.layout)
          : api.getLayout(target.job.id)
        : target.kind === "job"
          ? api.getLayout(target.job.id)
          : api.getChannelLayout(target.channel);
    load.then(setLayout).catch((e) => onError(String(e)));
  }, [targetKey]);

  // A frame of the stream, to draw the facecam box on and preview with.
  useEffect(() => {
    if (!job || frameTimes.length === 0) {
      setFrame(null);
      return;
    }
    const at = frameTimes[frameIndex % frameTimes.length];
    let alive = true;
    setLoadingFrame(true);
    api
      .layoutFrame(job.id, at)
      .then((path) => {
        const src = convertFileSrc(path);
        const img = new Image();
        img.onload = () => alive && setFrame({ src, w: img.naturalWidth, h: img.naturalHeight });
        img.onerror = () => alive && onError(t().layout.frameFailed);
        img.src = src;
      })
      .catch((e) => alive && onError(String(e)))
      .finally(() => alive && setLoadingFrame(false));
    return () => {
      alive = false;
    };
  }, [job?.id, frameIndex, frameTimes.join()]);

  // Save shortly after the last change; rendering flushes it first, and so
  // does leaving the editor.
  async function flush() {
    window.clearTimeout(pending.current.timer);
    const saves = [...pending.current.saves.values()];
    pending.current.saves.clear();
    if (saves.length === 0) return;
    const ok = (await Promise.all(saves.map((save) => save()))).every(Boolean);
    // Still waiting on newer changes: keep saying "Saving…".
    if (pending.current.saves.size > 0) return;
    setSaveState((s) => ({ state: ok ? "saved" : "idle", saves: s.saves + 1 }));
  }
  const flushNow = useRef(flush);
  flushNow.current = flush;
  useEffect(() => {
    if (flushRef) flushRef.current = () => flushNow.current();
    return () => {
      if (flushRef) flushRef.current = null;
      flushNow.current();
    };
  }, [flushRef, targetKey]);

  function queue(what: string, save: () => Promise<boolean>) {
    pending.current.saves.set(what, save);
    setSaveState((s) => ({ ...s, state: "saving" }));
    window.clearTimeout(pending.current.timer);
    pending.current.timer = window.setTimeout(() => flushNow.current(), 400);
  }

  function changeStyle(patch: Partial<CaptionStyle>) {
    if (!captionStyle) return;
    const next = { ...captionStyle, ...patch };
    setCaptionStyle(next);
    queue("captions", () =>
      api
        .saveCaptionStyle(next)
        .then(() => {
          onSaved?.();
          return true;
        })
        .catch((e) => {
          onError(String(e));
          return false;
        }),
    );
  }

  function change(patch: Partial<Layout>, keepRemember = remember) {
    if (!layout) return;
    const next = { ...layout, ...patch };
    if (usesCam(next.kind) && frame) next.cam = fitCam(next.cam, camAspect(next), frame.w, frame.h);
    setLayout(next);
    const save = () =>
      target.kind === "clip"
        ? Promise.resolve(target.onSave(next))
        : target.kind === "job"
          ? api.saveLayout(target.job.id, next, keepRemember).then(() => {})
          : api.saveChannelLayout(target.channel, next);
    queue("layout", () =>
      save()
        .then(() => {
          onSaved?.();
          return true;
        })
        .catch((e) => {
          onError(String(e));
          return false;
        }),
    );
  }

  // Fit the box to the layout's shape once the frame size is known.
  useEffect(() => {
    if (layout && frame && usesCam(layout.kind)) {
      const fitted = fitCam(layout.cam, camAspect(layout), frame.w, frame.h);
      if (Math.abs(fitted.h - layout.cam.h) > 0.002 || Math.abs(fitted.w - layout.cam.w) > 0.002) {
        setLayout({ ...layout, cam: fitted });
      }
    }
  }, [frame?.w, frame?.h, layout?.kind]);

  // Look for the facecam: shown at once in a layout with a camera,
  // offered for the others. `auto`: quietly, saying nothing if none is found.
  async function findCam(auto: boolean) {
    if (!job || !layout || frameTimes.length === 0) return;
    const key = targetKey;
    setFinding(true);
    setFound(null);
    try {
      const result = await api.findFacecam(job.id, frameTimes.slice(0, 5));
      if (key !== currentTarget.current) return;
      if (result.cameras.length > 0) {
        setFound({ cameras: result.cameras, index: 0, before: null, fresh: true });
      } else if (!auto) {
        setFound("none");
      }
    } catch (e) {
      if (!auto && key === currentTarget.current) onError(String(e));
    } finally {
      setFinding(false);
    }
  }

  // A camera just found: shown at once in a layout with a camera (Undo puts
  // the box back), offered for the others.
  useEffect(() => {
    if (!found || found === "none" || !found.fresh || !layout) return;
    const shows = usesCam(layout.kind);
    setFound({ ...found, fresh: false, before: shows ? { kind: layout.kind, cam: layout.cam } : null });
    if (shows) showCam(found.cameras[0], layout.kind);
  }, [found]);

  /** Put the facecam box on a found camera, in `kind`'s shape. */
  function showCam(cam: FoundCamera, kind: LayoutKind) {
    if (!layout || !frame) return;
    const aspect = camAspect({ ...layout, kind });
    change({ kind, cam: fitInside(cam, aspect, frame.w, frame.h) });
  }

  // Once per editor: a camera layout whose box was never placed gets it
  // looked for as soon as there's a frame.
  useEffect(() => {
    if (!layout || !frame || !job || finding || autoFound.current === targetKey) return;
    if (!usesCam(layout.kind) || !untouchedCam(layout.cam)) return;
    autoFound.current = targetKey;
    findCam(true);
  }, [layout, frame, job?.id, targetKey]);

  if (!layout) return null;
  const covered = safe
    ? safeWarnings(safe, captionStyle, layout.cta.enabled ? ctaBox : null, layout.hook.enabled ? hookBox : null, lt)
    : [];
  const kind = lt.kinds[layout.kind] ?? lt.kinds.blur;
  const channel = target.kind === "channel" ? target.channel || null : target.job.channel;
  const language = job?.language ?? null;
  const who = channel ? lt.everyStreamFrom(channel) : lt.everyLocal;
  const hint =
    section === "captions"
      ? lt.hintCaptions
      : target.kind === "job"
        ? lt.hintJob
        : lt.hintChannel(channel ?? lt.localVideos);

  return (
    <section className="card layout-card">
      <div className="look-head">
        <div className="segmented look-sections" role="tablist" aria-label={lt.whatToChange}>
          {SECTIONS.map((s) => (
            <button
              key={s}
              role="tab"
              aria-selected={section === s}
              className={section === s ? "active" : ""}
              onClick={() => setSection(s)}
            >
              {lt.sections[s]}
            </button>
          ))}
        </div>
        <span className="hint">{hint}</span>
        {saveState.state !== "idle" && (
          <span
            key={`${saveState.state}:${saveState.saves}`}
            className={`save-state ${saveState.state}`}
            role="status"
          >
            {saveState.state === "saving" ? lt.saving : lt.saved}
          </span>
        )}
      </div>

      <div className="layout-body">
        <div className="layout-source">
          {section === "layout" && (
            <>
              <div className="segmented layout-kinds" role="radiogroup" aria-label={lt.sections.layout}>
                {KINDS.map((k) => (
                  <button
                    key={k}
                    role="radio"
                    aria-checked={layout.kind === k}
                    className={layout.kind === k ? "active" : ""}
                    onClick={() => change({ kind: k })}
                  >
                    {lt.kinds[k].label}
                  </button>
                ))}
              </div>
              <p className="hint">{kind.hint}</p>

              {frame ? (
                usesCam(layout.kind) || usesGame(layout) ? (
                  <CamPicker
                    frame={frame}
                    cam={usesCam(layout.kind) ? layout.cam : null}
                    aspect={camAspect(layout)}
                    onChange={(cam) => change({ cam })}
                    game={usesGame(layout) ? (layout.game ?? defaultGameRect(layout, frame.w, frame.h)) : null}
                    gameAspect={gameAspect(layout)}
                    onGameChange={(game) => change({ game })}
                  />
                ) : (
                  <img className="layout-frame" src={frame.src} alt={lt.frameAlt} />
                )
              ) : (
                <div className="layout-frame placeholder">
                  {loadingFrame
                    ? lt.gettingFrame
                    : job
                      ? lt.noFrame
                      : lt.makeClipsFirst}
                </div>
              )}
              <div className="row spread">
                <span className="hint">
                  {usesCam(layout.kind)
                    ? lt.dragCam
                    : lt.pickCam}
                </span>
                <span className="row">
                  {target.kind === "clip" && target.onTrack && usesGame(layout) && (
                    <button className="link-btn" onClick={target.onTrack}>
                      {t().review.track}
                    </button>
                  )}
                  {job && frame && (
                    <button className="link-btn" disabled={finding} onClick={() => findCam(false)}>
                      {finding ? lt.findingCam : lt.findCam}
                    </button>
                  )}
                  <button
                    className="link-btn"
                    disabled={loadingFrame || frameTimes.length < 2}
                    onClick={() => setFrameIndex((i) => i + 1)}
                  >
                    {loadingFrame && frame ? text.common.loading : lt.anotherFrame}
                  </button>
                </span>
              </div>
              {found === "none" && <p className="hint cam-found">{lt.noCamFound}</p>}
              {found && found !== "none" && (() => {
                const cam = found.cameras[found.index];
                const total = found.cameras.length;
                const next = () => {
                  const index = (found.index + 1) % total;
                  setFound({ ...found, index });
                  showCam(found.cameras[index], layout.kind);
                };
                return (
                  <p className="hint cam-found" role="status">
                    {found.before || usesCam(layout.kind) ? (
                      <>
                        {lt.camFound(cam.people)}
                        {total > 1 && (
                          <>
                            {" "}{lt.camOf(found.index + 1, total)} ·{" "}
                            <button className="link-btn" onClick={next}>{lt.nextCam}</button>
                          </>
                        )}
                        {found.before && (
                          <>
                            {" "}·{" "}
                            <button
                              className="link-btn"
                              onClick={() => {
                                change({ kind: found.before!.kind, cam: found.before!.cam });
                                setFound(null);
                              }}
                            >
                              {lt.undo}
                            </button>
                          </>
                        )}
                      </>
                    ) : (
                      <>
                        {lt.camFoundUse(cam.people)}{" "}
                        <button
                          className="link-btn"
                          onClick={() => {
                            setFound({ ...found, before: { kind: layout.kind, cam: layout.cam } });
                            showCam(cam, "stacked");
                          }}
                        >
                          {lt.useStacked}
                        </button>
                      </>
                    )}
                  </p>
                );
              })()}

              {layout.kind === "stacked" && (
                <label>
                  <span>{lt.camHeight(Math.round(layout.camHeight * 100))}</span>
                  <input
                    type="range"
                    min={20}
                    max={60}
                    value={Math.round(layout.camHeight * 100)}
                    onChange={(e) => change({ camHeight: Number(e.target.value) / 100 })}
                  />
                </label>
              )}

              {(layout.kind === "stacked" ||
                layout.kind === "center" ||
                (isFloating(layout.kind) && layout.background === "center")) && (
                <label>
                  <span className="row spread">
                    <span>
                      {t().locale.startsWith("es") ? "Recorte del juego" : "Gameplay crop"} (
                      {Math.round((layout.gameX ?? 0.5) * 100)}%)
                    </span>
                    {(layout.game || Math.abs((layout.gameX ?? 0.5) - 0.5) > 0.01) && (
                      <button type="button" className="link-btn" onClick={() => change({ game: null, gameX: 0.5 })}>
                        {t().locale.startsWith("es") ? "Centrar" : "Center"}
                      </button>
                    )}
                  </span>
                  <input
                    type="range"
                    min={0}
                    max={100}
                    value={Math.round((layout.gameX ?? 0.5) * 100)}
                    onChange={(e) => change({ game: null, gameX: Number(e.target.value) / 100 })}
                  />
                </label>
              )}

              {isFloating(layout.kind) && (
                <div className="layout-options">
                  <label>
                    <span>{lt.camSize(Math.round(layout.camSize * 100))}</span>
                    <input
                      type="range"
                      min={15}
                      max={80}
                      value={Math.round(layout.camSize * 100)}
                      onChange={(e) => change({ camSize: Number(e.target.value) / 100 })}
                    />
                  </label>
                  <div className="field">
                    <span>{lt.gameplay}</span>
                    <div className="segmented">
                      <button
                        className={layout.background === "blur" ? "active" : ""}
                        onClick={() => change({ background: "blur" })}
                      >
                        {lt.wholeBlurred}
                      </button>
                      <button
                        className={layout.background === "center" ? "active" : ""}
                        onClick={() => change({ background: "center" })}
                      >
                        {lt.fill}
                      </button>
                    </div>
                  </div>
                  <div className="layout-toggles">
                    <label className="check">
                      <input type="checkbox" checked={layout.border} onChange={(e) => change({ border: e.target.checked })} />
                      {lt.border}
                    </label>
                    {layout.border && (
                      <div className="swatches" role="radiogroup" aria-label={lt.borderColor}>
                        {COLORS.map((c) => (
                          <button
                            key={c}
                            role="radio"
                            aria-checked={layout.borderColor.toLowerCase() === c}
                            aria-label={c}
                            className={`swatch ${layout.borderColor.toLowerCase() === c ? "active" : ""}`}
                            style={{ background: c }}
                            onClick={() => change({ borderColor: c })}
                          />
                        ))}
                        <ColorPicker
                          value={layout.borderColor}
                          active={!COLORS.includes(layout.borderColor.toLowerCase())}
                          onChange={(borderColor) => change({ borderColor })}
                        />
                      </div>
                    )}
                    {layout.border && (
                      <label className="border-width">
                        <span>{lt.thickness(layout.borderWidth)}</span>
                        <input
                          type="range"
                          min={2}
                          max={40}
                          step={2}
                          value={layout.borderWidth}
                          onChange={(e) => change({ borderWidth: Number(e.target.value) })}
                        />
                      </label>
                    )}
                    <label className="check">
                      <input type="checkbox" checked={layout.shadow} onChange={(e) => change({ shadow: e.target.checked })} />
                      {lt.shadow}
                    </label>
                  </div>
                  <span className="hint">{lt.dragPreview}</span>
                </div>
              )}

              <div className="layout-extras">
                <label className="check">
                  <input
                    type="checkbox"
                    checked={!!layout.progressBar}
                    onChange={(e) => change({ progressBar: e.target.checked })}
                  />
                  {t().locale.startsWith("es") ? "Barra de progreso abajo" : "Bottom progress bar"}
                </label>
                {layout.progressBar && (
                  <div className="swatches">
                    <ColorPicker
                      value={layout.progressBarColor || "#ff2a85"}
                      active
                      onChange={(progressBarColor) => change({ progressBarColor })}
                    />
                  </div>
                )}

                <label className="check">
                  <input
                    type="checkbox"
                    checked={!!layout.watermark?.enabled}
                    onChange={(e) =>
                      change({
                        watermark: {
                          ...(layout.watermark ?? { enabled: false, text: "", position: "bottom-right", opacity: 0.45 }),
                          enabled: e.target.checked,
                        },
                      })
                    }
                  />
                  {t().locale.startsWith("es") ? "Marca de agua" : "Watermark"}
                </label>
                {layout.watermark?.enabled && (
                  <div className="layout-options">
                    <input
                      type="text"
                      placeholder="@tuusuario"
                      value={layout.watermark.text}
                      onChange={(e) =>
                        change({ watermark: { ...layout.watermark, text: e.target.value } })
                      }
                    />
                    <div className="segmented">
                      {(["top-left", "top-right", "bottom-left", "bottom-right"] as WatermarkPosition[]).map((pos) => (
                        <button
                          key={pos}
                          className={layout.watermark.position === pos ? "active" : ""}
                          onClick={() => change({ watermark: { ...layout.watermark, position: pos } })}
                        >
                          {pos === "top-left" ? "↖" : pos === "top-right" ? "↗" : pos === "bottom-left" ? "↙" : "↘"}
                        </button>
                      ))}
                    </div>
                    <label>
                      <span>{t().locale.startsWith("es") ? "Opacidad" : "Opacity"} ({Math.round((layout.watermark.opacity ?? 0.45) * 100)}%)</span>
                      <input
                        type="range"
                        min={15}
                        max={90}
                        value={Math.round((layout.watermark.opacity ?? 0.45) * 100)}
                        onChange={(e) =>
                          change({ watermark: { ...layout.watermark, opacity: Number(e.target.value) / 100 } })
                        }
                      />
                    </label>
                  </div>
                )}
              </div>
            </>
          )}

          {section === "captions" && captionStyle && <CaptionControls style={captionStyle} onChange={changeStyle} />}

          {section === "cta" && (
            <CtaControls
              cta={layout.cta}
              language={language}
              channel={channel}
              onChange={(patch: Partial<Cta>) => change({ cta: { ...layout.cta, ...patch } })}
            />
          )}

          {section === "hook" && (
            <HookControls
              hook={layout.hook}
              onChange={(patch) => change({ hook: { ...layout.hook, ...patch } })}
              customText={target.kind === "clip" ? hookText : undefined}
              customPlaceholder={target.kind === "clip" ? target.clip.title : undefined}
              onCustomText={
                target.kind === "clip" && target.onHookText
                  ? (v) => {
                      setHookText(v);
                      target.onHookText?.(v.trim() ? v : null);
                    }
                  : undefined
              }
            />
          )}

          {target.kind === "job" && section !== "captions" && (
            <label className="check">
              <input
                type="checkbox"
                checked={remember}
                onChange={(e) => {
                  setRemember(e.target.checked);
                  change({}, e.target.checked);
                }}
              />
              {lt.useFor(who)}
            </label>
          )}
        </div>

        <div className="layout-preview-col" ref={previewCol}>
          <Preview
            safeArea={safe}
            layout={layout}
            frame={frame}
            caption={caption}
            hookTitle={target.kind === "clip" ? hookText.trim() || caption : caption}
            language={language}
            captionStyle={captionStyle}
            replay={replay}
            leaving={leaving}
            onMove={(camX, camY) => change({ camX, camY })}
            onMoveCta={(x, y) => change({ cta: { ...layout.cta, x, y } })}
            onMoveHook={(y) => change({ hook: { ...layout.hook, y } })}
          />
          {(layout.cta.enabled || layout.hook.enabled) && (
            <div className="row">
              <button className="link-btn" onClick={() => setReplay((n) => n + 1)}>
                {lt.replay}
              </button>
              {layout.cta.mode === "bar" && layout.cta.exit && (
                <button className="link-btn" onClick={previewExit} disabled={leaving}>
                  {lt.replayExit}
                </button>
              )}
            </div>
          )}
          <div className="safe-area">
            <span className="hint">{lt.safeArea}</span>
            <div className="segmented safe-pick" role="radiogroup" aria-label={lt.safeArea}>
              <button role="radio" aria-checked={!safe} className={!safe ? "active" : ""} onClick={() => pickSafe(null)}>
                {lt.safeOff}
              </button>
              {SAFE_AREAS.map((a) => (
                <button
                  key={a.id}
                  role="radio"
                  aria-checked={safeId === a.id}
                  className={safeId === a.id ? "active" : ""}
                  onClick={() => pickSafe(a.id)}
                >
                  {a.name}
                </button>
              ))}
            </div>
            {safe && <span className="hint">{lt.safeHint(safe.name)}</span>}
            {covered.map((w) => (
              <span key={w} className="hint warn-text" role="status">
                {w}
              </span>
            ))}
          </div>
        </div>
      </div>
    </section>
  );
}

type Box = { x: number; y: number; w: number; h: number };

const sameBox = (a: Box | null, b: Box | null) =>
  a === b || (!!a && !!b && Math.abs(a.x - b.x) < 1 && Math.abs(a.y - b.y) < 1 && Math.abs(a.w - b.w) < 1 && Math.abs(a.h - b.h) < 1);

/**
 * What the safe area covers. Captions are checked against the top bar and the
 * bottom text (their lines' width changes word by word, so not the buttons);
 * the call to action against everything.
 */
function safeWarnings(
  safe: SafeArea,
  style: CaptionStyle | null,
  cta: Box | null,
  hook: Box | null,
  lt: ReturnType<typeof useT>["layout"],
) {
  const out: string[] = [];
  if (style) {
    // The last line's bottom sits at the caption position (captions.rs); one line above it.
    const bottom = OUT_H - style.position * OUT_H;
    const lines: Box = { x: 0, y: bottom - style.size * 1.2, w: OUT_W, h: style.size * 1.2 };
    if (safe.zones.some((z) => z.kind !== "side" && overlaps(lines, z))) out.push(lt.captionsCovered(safe.name));
  }
  if (cta && safe.zones.some((z) => overlaps(cta, z))) out.push(lt.ctaCovered(safe.name));
  // The hook is centered and narrower than the frame; like captions, not checked against the buttons.
  if (hook && safe.zones.some((z) => z.kind !== "side" && overlaps(hook, z))) out.push(lt.hookCovered(safe.name));
  return out;
}

/** The frame with draggable, resizable boxes over the facecam (magenta) and gameplay (cyan). */
function CamPicker({
  frame,
  cam,
  aspect,
  onChange,
  game,
  gameAspect: gAspect,
  onGameChange,
}: {
  frame: { src: string; w: number; h: number };
  cam: CamRect | null;
  aspect: number;
  onChange: (cam: CamRect) => void;
  game?: CamRect | null;
  gameAspect?: number;
  onGameChange?: (game: CamRect) => void;
}) {
  const lt = useT().layout;
  const box = useRef<HTMLDivElement>(null);
  const drag = useRef<{ which: "cam" | "game"; mode: "move" | "resize"; px: number; py: number; rect: CamRect } | null>(null);

  function down(e: PointerEvent, which: "cam" | "game", mode: "move" | "resize", rect: CamRect) {
    e.preventDefault();
    e.stopPropagation();
    (e.target as Element).setPointerCapture(e.pointerId);
    drag.current = { which, mode, px: e.clientX, py: e.clientY, rect };
  }

  function move(e: PointerEvent) {
    const d = drag.current;
    const el = box.current?.getBoundingClientRect();
    if (!d || !el) return;
    const dx = (e.clientX - d.px) / el.width;
    const dy = (e.clientY - d.py) / el.height;
    const targetAspect = d.which === "cam" ? aspect : (gAspect ?? 9 / 16);
    const apply = d.which === "cam" ? onChange : (onGameChange ?? onChange);
    if (d.mode === "move") {
      apply({ ...d.rect, x: clamp(d.rect.x + dx, 0, 1 - d.rect.w), y: clamp(d.rect.y + dy, 0, 1 - d.rect.h) });
    } else {
      // Width follows the pointer; height follows the shape.
      const ratio = frame.w / (targetAspect * frame.h);
      const maxW = Math.min(1 - d.rect.x, (1 - d.rect.y) / ratio);
      const w = clamp(d.rect.w + dx, 0.04, maxW);
      apply({ ...d.rect, w, h: w * ratio });
    }
  }

  const up = () => (drag.current = null);
  const two = !!(cam && game);

  return (
    <div className={`cam-picker ${two ? "two-boxes" : ""}`} ref={box} onPointerMove={move} onPointerUp={up} onPointerCancel={up}>
      <img className="layout-frame" src={frame.src} alt={lt.frameAlt} draggable={false} />
      {game && (
        <div
          className="cam-box game-box"
          style={{ left: `${game.x * 100}%`, top: `${game.y * 100}%`, width: `${game.w * 100}%`, height: `${game.h * 100}%` }}
          onPointerDown={(e) => down(e, "game", "move", game)}
        >
          <span className="cam-label game-label">{lt.gameplay}</span>
          <div className="cam-handle game-handle" onPointerDown={(e) => down(e, "game", "resize", game)} aria-label={lt.resize} />
        </div>
      )}
      {cam && (
        <div
          className="cam-box"
          style={{ left: `${cam.x * 100}%`, top: `${cam.y * 100}%`, width: `${cam.w * 100}%`, height: `${cam.h * 100}%` }}
          onPointerDown={(e) => down(e, "cam", "move", cam)}
        >
          <span className="cam-label">{lt.facecam}</span>
          <div className="cam-handle" onPointerDown={(e) => down(e, "cam", "resize", cam)} aria-label={lt.resize} />
        </div>
      )}
    </div>
  );
}

/** A 9:16 preview built from the frame with CSS, matching the ffmpeg render. */
function Preview({
  layout,
  frame,
  caption,
  hookTitle,
  language,
  captionStyle,
  replay,
  leaving,
  onMove,
  onMoveCta,
  onMoveHook,
  safeArea,
}: {
  safeArea: SafeArea | null;
  layout: Layout;
  frame: { src: string; w: number; h: number } | null;
  caption: string;
  hookTitle: string;
  language: string | null;
  captionStyle: CaptionStyle | null;
  replay: number;
  leaving: boolean;
  onMove: (camX: number, camY: number) => void;
  onMoveCta: (x: number, y: number) => void;
  onMoveHook: (y: number) => void;
}) {
  const lt = useT().layout;
  const drag = useRef<{ px: number; py: number; x: number; y: number } | null>(null);
  // The caption steps through its words like a real one.
  const [beat, setBeat] = useState(0);
  useEffect(() => {
    const t = window.setInterval(() => setBeat((b) => b + 1), 450);
    return () => window.clearInterval(t);
  }, []);
  const baseWords = caption.split(/\s+/).filter(Boolean);
  const fillWords = ["esto", "va", "a", "ser", "épico"];
  while (baseWords.length < 5) baseWords.push(fillWords[baseWords.length]);
  const maxW = captionStyle ? Math.max(1, captionStyle.maxWords) : 1;
  const wordPos = beat % baseWords.length;
  const chunkStart = Math.floor(wordPos / maxW) * maxW;
  const words = captionStyle ? baseWords.slice(chunkStart, chunkStart + maxW) : [];
  const activeWord = wordPos - chunkStart;
  const overlays = (
    <>
      {captionStyle && words.length > 0 && (
        <CaptionPreview key={maxW === 1 ? `w1:${beat}` : `c:${chunkStart}`} style={captionStyle} words={words} active={activeWord} k={K} />
      )}
      {layout.cta.enabled && layout.cta.mode === "page" && (
        /\.(mp4|mov|mkv|webm|m4v)$/i.test(layout.cta.pageImage ?? "") ? (
          <video
            className="pv-layer"
            src={convertFileSrc(layout.cta.pageImage)}
            style={{ inset: 0, width: "100%", height: "100%", objectFit: "cover" }}
            muted
            autoPlay
            loop
            playsInline
          />
        ) : (
          <div
            className="pv-layer"
            style={{
              inset: 0,
              background: layout.cta.pageImage
                ? `url("${convertFileSrc(layout.cta.pageImage)}") center / cover no-repeat`
                : layout.cta.pageBg || "#111216",
            }}
          />
        )
      )}
      {/* A new key replays the pop (not on every keystroke in the handle). */}
      <CtaOverlay
        key={`${replay}:${layout.cta.enabled}:${layout.cta.mode}:${layout.cta.platform}:${layout.cta.layout}:${layout.cta.style}:${layout.cta.animation}:${layout.cta.more.length}`}
        cta={layout.cta}
        language={language}
        k={K}
        onMove={onMoveCta}
        leaving={leaving}
      />
      {captionStyle && (
        <HookOverlay
          key={`hook:${replay}:${layout.hook.enabled}:${layout.hook.style}:${layout.hook.animation}`}
          hook={layout.hook}
          title={hookTitle}
          captionStyle={captionStyle}
          k={K}
          onMove={onMoveHook}
        />
      )}
      {layout.progressBar && <ProgressBarOverlay color={layout.progressBarColor} fraction={0.62} k={K} />}
      {layout.watermark && <WatermarkOverlay watermark={layout.watermark} k={K} />}
      {/* On top, so what it covers shows; clicks go through to the CTA. */}
      {safeArea && <SafeAreaOverlay safeArea={safeArea} k={K} />}
    </>
  );
  // No frame of this channel yet: captions and the call to action on a plain background.
  if (!frame)
    return (
      <div className="layout-preview pv-empty" style={{ width: PREVIEW_W, height: PREVIEW_H }} aria-label={lt.preview}>
        {overlays}
      </div>
    );

  const { src, w: nw, h: nh } = frame;
  const gx = layout.gameX ?? 0.5;
  const gameFill = layout.game
    ? cover(src, nw, nh, layout.game, PREVIEW_W, PREVIEW_H)
    : cover(src, nw, nh, FULL, PREVIEW_W, PREVIEW_H, gx);
  const fullFill = cover(src, nw, nh, FULL, PREVIEW_W, PREVIEW_H, 0.5);
  const blurred = (
    <>
      <div className="pv-layer pv-blur" style={fullFill} />
      <div
        className="pv-layer"
        style={{ ...cover(src, nw, nh, FULL, PREVIEW_W, (PREVIEW_W * nh) / nw), top: (PREVIEW_H - (PREVIEW_W * nh) / nw) / 2 }}
      />
    </>
  );

  let content;
  if (layout.kind === "center") {
    content = <div className="pv-layer" style={gameFill} />;
  } else if (layout.kind === "stacked") {
    const camH = even(OUT_H * layout.camHeight) * K;
    content = (
      <>
        <div className="pv-layer" style={cover(src, nw, nh, layout.cam, PREVIEW_W, camH)} />
        <div
          className="pv-layer"
          style={{
            ...(layout.game
              ? cover(src, nw, nh, layout.game, PREVIEW_W, PREVIEW_H - camH)
              : cover(src, nw, nh, FULL, PREVIEW_W, PREVIEW_H - camH, gx)),
            top: camH,
          }}
        />
      </>
    );
  } else if (isFloating(layout.kind)) {
    const g = floatGeometry(layout);
    const radius = layout.kind === "circle" ? "50%" : `${g.outer * CORNER * K}px`;
    const innerRadius = layout.kind === "circle" ? "50%" : `${Math.max(g.outer * CORNER - g.border, 0) * K}px`;
    content = (
      <>
        {layout.background === "center" ? <div className="pv-layer" style={gameFill} /> : blurred}
        <div
          className="pv-cam"
          style={{
            left: g.x * K,
            top: g.y * K,
            width: g.outer * K,
            height: g.outer * K,
            padding: g.border * K,
            borderRadius: radius,
            background: layout.border ? layout.borderColor : "transparent",
            boxShadow: layout.shadow ? `0 ${14 * K}px ${30 * K}px rgba(0,0,0,0.55)` : "none",
          }}
          onPointerDown={(e) => {
            e.preventDefault();
            e.currentTarget.setPointerCapture(e.pointerId);
            drag.current = { px: e.clientX, py: e.clientY, x: layout.camX, y: layout.camY };
          }}
          onPointerMove={(e) => {
            const d = drag.current;
            if (!d) return;
            onMove(clamp(d.x + (e.clientX - d.px) / PREVIEW_W, 0, 1), clamp(d.y + (e.clientY - d.py) / PREVIEW_H, 0, 1));
          }}
          onPointerUp={() => (drag.current = null)}
          onPointerCancel={() => (drag.current = null)}
        >
          <div
            style={{ ...cover(src, nw, nh, layout.cam, g.size * K, g.size * K), borderRadius: innerRadius }}
          />
        </div>
      </>
    );
  } else {
    content = blurred;
  }

  return (
    <div className="layout-preview" style={{ width: PREVIEW_W, height: PREVIEW_H }} aria-label={lt.preview}>
      {content}
      {overlays}
    </div>
  );
}

/** Bottom retention progress bar mirrored from render.rs `add_progress_bar`. */
export function ProgressBarOverlay({ color, fraction, k }: { color: string; fraction: number; k: number }) {
  const pct = Math.min(1, Math.max(0, fraction)) * 100;
  return (
    <div
      style={{
        position: "absolute",
        left: 0,
        bottom: 0,
        width: `${pct}%`,
        height: Math.max(2, 10 * k),
        background: color || "#ff2a85",
        opacity: 0.92,
        pointerEvents: "none",
        zIndex: 4,
      }}
    />
  );
}

/** Watermark preview mirrored from watermark.rs (static corner). */
export function WatermarkOverlay({ watermark, k }: { watermark: Watermark; k: number }) {
  const text = watermark.text?.trim();
  if (!watermark.enabled || !text) return null;
  const base: CSSProperties = {
    position: "absolute",
    fontFamily: "Arial, sans-serif",
    fontWeight: 700,
    fontSize: 40 * 0.72 * k,
    color: "#fff",
    opacity: watermark.opacity ?? 0.45,
    textShadow: `0 ${1 * k}px ${3 * k}px rgba(0,0,0,0.9)`,
    whiteSpace: "nowrap",
    pointerEvents: "none",
    zIndex: 4,
  };
  const posStyle: CSSProperties =
    watermark.position === "top-left"
      ? { left: 36 * k, top: 48 * k }
      : watermark.position === "top-right"
        ? { right: 36 * k, top: 48 * k }
        : watermark.position === "bottom-left"
          ? { left: 36 * k, bottom: 64 * k }
          : { right: 36 * k, bottom: 64 * k };
  return <div style={{ ...base, ...posStyle }}>{text}</div>;
}
