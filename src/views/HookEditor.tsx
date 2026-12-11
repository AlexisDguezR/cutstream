import { PointerEvent, useRef } from "react";
import { CaptionStyle, CtaAnimation, Hook, HookStyle } from "../lib/api";
import { CssFont, useCaptionFont } from "../lib/fonts";
import { useT } from "../i18n";
import { ColorPicker } from "./CtaEditor";

// Keep in sync with hook.rs (shares of the font size unless said; pnpm test checks).
/** Widest a line of text may be, in clip pixels. */
const MAX_W = 900;
const MAX_LINES = 3;
const MIN_SIZE = 40;
const SHRINK_STEP = 4;
const PAD_X = 0.28;
const BOX_H = 1.22;
const RADIUS = 0.22;
const LINE_STEP = 1.18;
const OUTLINE = 0.09;

const STYLES: HookStyle[] = ["box", "outline"];
const ANIMATIONS: CtaAnimation[] = ["pop", "slide", "fade"];
/** The slide-in starts this far below (cta.rs `SLIDE_FROM`). */
const SLIDE_FROM = 90;

let canvas: HTMLCanvasElement | undefined;

/** CSS weight for the caption font, as CaptionPreview draws it. */
function weightOf(font: CssFont, bold: boolean) {
  const heavy = font.css === "Arial Black" || font.css === "Impact";
  return font.google ? 400 : heavy ? 900 : bold ? 700 : 400;
}

/** The title in lines that fit MAX_W, and the size that made them fit (hook.rs `wrap`). */
function wrap(title: string, font: CssFont, bold: boolean, size: number): { lines: string[]; fs: number } {
  canvas ??= document.createElement("canvas");
  const ctx = canvas.getContext("2d");
  const words = title.split(/\s+/).filter(Boolean);
  const width = (t: string, fs: number) => {
    if (!ctx) return t.length * fs * 0.6;
    ctx.font = `${weightOf(font, bold)} ${fs * font.em}px "${font.css}"`;
    return ctx.measureText(t).width;
  };
  let fs = size;
  for (;;) {
    const lines: string[] = [];
    for (const w of words) {
      const last = lines[lines.length - 1];
      if (last !== undefined && width(`${last} ${w}`, fs) <= MAX_W) lines[lines.length - 1] = `${last} ${w}`;
      else lines.push(w);
    }
    if (lines.length <= MAX_LINES || fs - SHRINK_STEP < MIN_SIZE) {
      if (lines.length > MAX_LINES) {
        lines.length = MAX_LINES;
        lines[MAX_LINES - 1] += "…";
      }
      return { lines, fs };
    }
    fs -= SHRINK_STEP;
  }
}

function luminance(hex: string) {
  const n = parseInt(hex.slice(1), 16);
  return (0.2126 * ((n >> 16) & 255) + 0.7152 * ((n >> 8) & 255) + 0.0722 * (n & 255)) / 255;
}

/** Settings for the hook. */
export function HookControls({
  hook,
  onChange,
  customText,
  customPlaceholder,
  onCustomText,
}: {
  hook: Hook;
  onChange: (patch: Partial<Hook>) => void;
  customText?: string;
  customPlaceholder?: string;
  onCustomText?: (text: string) => void;
}) {
  const text = useT();
  const h = text.hook;
  const c = text.cta;
  const isEs = text.locale.startsWith("es");
  return (
    <div className="cta-controls">
      <label className="check">
        <input type="checkbox" checked={hook.enabled} onChange={(e) => onChange({ enabled: e.target.checked })} />
        <span>
          {h.enable} <span className="hint">· {h.enableHint}</span>
        </span>
      </label>
      {hook.enabled && (
        <>
          {onCustomText && (
            <label>
              {isEs ? "Texto personalizado del hook (opcional)" : "Custom hook text (optional)"}
              <input
                type="text"
                value={customText ?? ""}
                placeholder={customPlaceholder}
                onChange={(e) => onCustomText(e.target.value)}
              />
            </label>
          )}
          <div className="field">
            <span>{c.style}</span>
            <div className="segmented">
              {STYLES.map((s) => (
                <button key={s} className={hook.style === s ? "active" : ""} onClick={() => onChange({ style: s })}>
                  {h.styles[s]}
                </button>
              ))}
            </div>
          </div>
          <div className="field">
            <span>{c.animation}</span>
            <div className="segmented">
              {ANIMATIONS.map((a) => (
                <button key={a} className={hook.animation === a ? "active" : ""} onClick={() => onChange({ animation: a })}>
                  {c.animations[a]}
                </button>
              ))}
            </div>
          </div>
          <div className="grid2">
            <label>
              {h.size(hook.size)}
              <input type="range" min={40} max={120} value={hook.size} onChange={(e) => onChange({ size: Number(e.target.value) })} />
            </label>
            <label>
              {h.seconds(hook.seconds)}
              <input type="range" min={1} max={8} value={hook.seconds} onChange={(e) => onChange({ seconds: Number(e.target.value) })} />
            </label>
          </div>
          <div className="layout-toggles">
            <div className="swatches" aria-label={hook.style === "box" ? h.boxColor : h.textColor}>
              <span className="hint">{hook.style === "box" ? h.boxColor : h.textColor}</span>
              <ColorPicker value={hook.color} active onChange={(color) => onChange({ color })} />
            </div>
            <label className="check">
              <input type="checkbox" checked={hook.uppercase} onChange={(e) => onChange({ uppercase: e.target.checked })} />
              {h.uppercase}
            </label>
          </div>
          <span className="hint">{h.hint}</span>
        </>
      )}
    </div>
  );
}

/** The hook drawn over the 9:16 preview at scale `k`, like hook.rs; drag up or down to move. */
export function HookOverlay({
  hook,
  title,
  captionStyle,
  k,
  onMove,
}: {
  hook: Hook;
  title: string;
  captionStyle: CaptionStyle;
  k: number;
  onMove?: (y: number) => void;
}) {
  const font = useCaptionFont(captionStyle.font, captionStyle.bold);
  const drag = useRef<{ py: number; y: number } | null>(null);
  const dragTitle = useT().cta.dragToMove;
  const text = (hook.uppercase ? title.toUpperCase() : title).trim();
  if (!hook.enabled || !text) return null;
  const { lines, fs } = wrap(text, font, captionStyle.bold, hook.size);
  const boxH = BOX_H * fs;
  const step = LINE_STEP * fs;
  const blockH = (lines.length - 1) * step + boxH;
  const top = Math.min(Math.max(hook.y * 1920 - blockH / 2, 0), 1920 - blockH);
  const lum = luminance(hook.color);
  const box = hook.style === "box";

  function down(e: PointerEvent<HTMLDivElement>) {
    if (!onMove) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { py: e.clientY, y: (top + blockH / 2) / 1920 };
  }
  function move(e: PointerEvent<HTMLDivElement>) {
    const d = drag.current;
    if (!d || !onMove) return;
    const half = blockH / 2 / 1920;
    onMove(Math.min(Math.max(d.y + (e.clientY - d.py) / (1920 * k), half), 1 - half));
  }
  const up = () => (drag.current = null);
  function onKey(e: React.KeyboardEvent<HTMLDivElement>) {
    if (!onMove || (e.key !== "ArrowUp" && e.key !== "ArrowDown")) return;
    e.preventDefault();
    const step = e.shiftKey ? 0.005 : 0.02;
    const half = blockH / 2 / 1920;
    const cur = (top + blockH / 2) / 1920;
    const next = cur + (e.key === "ArrowDown" ? step : -step);
    onMove(Math.min(Math.max(next, half), 1 - half));
  }

  return (
    <div
      className={`hook-pos cta-${hook.animation} ${onMove ? "movable" : ""}`}
      style={{ top: top * k, height: blockH * k, "--cta-slide": `${SLIDE_FROM * k}px` } as React.CSSProperties}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
      onKeyDown={onKey}
      tabIndex={onMove ? 0 : undefined}
      aria-label={onMove ? dragTitle : undefined}
      title={onMove ? dragTitle : undefined}
    >
      {lines.map((line, i) => (
        <div
          key={i}
          className="hook-line"
          style={{
            top: i * step * k,
            height: boxH * k,
            lineHeight: `${boxH * k}px`,
            padding: `0 ${PAD_X * fs * k}px`,
            borderRadius: RADIUS * fs * k,
            fontFamily: `"${font.css}", sans-serif`,
            fontWeight: weightOf(font, captionStyle.bold),
            fontSize: fs * font.em * k,
            background: box ? hook.color : "transparent",
            color: box ? (lum > 0.6 ? "#000" : "#fff") : hook.color,
            WebkitTextStroke: box ? undefined : `${Math.max(OUTLINE * fs, 2) * 2 * k}px ${lum < 0.15 ? "#fff" : "#000"}`,
            textShadow: box ? undefined : `${3 * k}px ${3 * k}px 0 rgba(0,0,0,0.5)`,
          }}
        >
          {line}
        </div>
      ))}
    </div>
  );
}
