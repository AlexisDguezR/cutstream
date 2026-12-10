import { PointerEvent, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Cta, CtaMode } from "../lib/api";
import { Platform, PLATFORMS } from "../lib/platforms";

// Keep in sync with cta.rs (clip pixels, 1080×1920).
const PILL_H = 144;
const PILL_PAD = 18;
const PILL_ICON_D = 108;
const PILL_ICON = 60;
const PILL_GAP = 22;
const PILL_RIGHT = 44;
const PILL_LABEL_FS = 40;
const PILL_HANDLE_FS = 64;
/** libass sizes fonts by ascent + descent; Arial Black's em is 0.709 of that. */
export const ASS_EM = 2048 / 2888;

const MODES: { id: CtaMode; label: string }[] = [
  { id: "end", label: "End card" },
  { id: "bar", label: "Whole clip" },
];

const LEADS: Record<string, string> = {
  es: "Sígueme en",
  pt: "Me siga no",
  fr: "Suis-moi sur",
  it: "Seguimi su",
  de: "Folge mir auf",
};

export function platformOf(cta: Cta): Platform {
  return PLATFORMS.find((p) => p.id === cta.platform) ?? PLATFORMS[0];
}

/** The line above the handle when the user leaves it empty. */
export function defaultLabel(cta: Cta, language: string | null) {
  return `${LEADS[language ?? ""] ?? "Follow me on"} ${platformOf(cta).name}`;
}

function luminance(hex: string) {
  const n = parseInt(hex.slice(1), 16);
  return (0.2126 * ((n >> 16) & 255) + 0.7152 * ((n >> 8) & 255) + 0.0722 * (n & 255)) / 255;
}

function Logo({ platform, size, color }: { platform: Platform; size: number; color: string }) {
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} aria-hidden="true">
      <path d={platform.path} fill={color} />
    </svg>
  );
}

interface ControlsProps {
  cta: Cta;
  language: string | null;
  channel: string | null;
  onChange: (patch: Partial<Cta>) => void;
}

/** Settings for the call to action. */
export function CtaControls({ cta, language, channel, onChange }: ControlsProps) {
  const platform = platformOf(cta);
  return (
    <div className="cta-controls">
      <label className="check">
        <input
          type="checkbox"
          checked={cta.enabled}
          onChange={(e) =>
            onChange({
              enabled: e.target.checked,
              // First time on: start from the channel name.
              handle: cta.handle || (channel ? `@${channel.toLowerCase()}` : ""),
            })
          }
        />
        <span>
          Call to action <span className="hint">· “{defaultLabel(cta, language)}” with your handle</span>
        </span>
      </label>

      {cta.enabled && (
        <>
          <div className="platforms" role="radiogroup" aria-label="Platform">
            {PLATFORMS.map((p) => (
              <button
                key={p.id}
                role="radio"
                aria-checked={cta.platform === p.id}
                className={`platform ${cta.platform === p.id ? "active" : ""}`}
                onClick={() => onChange({ platform: p.id })}
                title={p.name}
              >
                <Logo platform={p} size={16} color="currentColor" />
                {p.name}
              </button>
            ))}
          </div>
          <div className="grid2">
            <label>
              Handle
              <input value={cta.handle} placeholder="@yourname" onChange={(e) => onChange({ handle: e.target.value })} />
            </label>
            <label>
              Text
              <input
                value={cta.text}
                placeholder={defaultLabel(cta, language)}
                onChange={(e) => onChange({ text: e.target.value })}
              />
            </label>
          </div>
          <div className="field">
            <span>When</span>
            <div className="segmented">
              {MODES.map((m) => (
                <button key={m.id} className={cta.mode === m.id ? "active" : ""} onClick={() => onChange({ mode: m.id })}>
                  {m.label}
                </button>
              ))}
            </div>
          </div>
          <div className="layout-toggles">
            {cta.mode === "end" && (
              <label className="border-width">
                <span>Hold the last frame {cta.seconds} s</span>
                <input
                  type="range"
                  min={1}
                  max={10}
                  value={cta.seconds}
                  onChange={(e) => onChange({ seconds: Number(e.target.value) })}
                />
              </label>
            )}
            <div className="swatches" aria-label="Color">
              <button
                className={`swatch ${cta.color === "" ? "active" : ""}`}
                style={{ background: platform.color }}
                title={`${platform.name} color`}
                aria-label={`${platform.name} color`}
                onClick={() => onChange({ color: "" })}
              />
              <ColorPicker
                value={cta.color || platform.color}
                active={cta.color !== ""}
                onChange={(color) => onChange({ color })}
              />
            </div>
          </div>
          <span className="hint">
            {cta.mode === "end"
              ? "The clip ends, then its last frame stays on screen with this. "
              : ""}
            Drag it in the preview to move it.
          </span>
        </>
      )}
    </div>
  );
}

/** A swatch that opens the system color picker, plus a hex field. */
export function ColorPicker({
  value,
  active,
  onChange,
}: {
  value: string;
  active: boolean;
  onChange: (hex: string) => void;
}) {
  const [text, setText] = useState(value);
  useEffect(() => setText(value), [value]);
  const valid = /^#[0-9a-f]{6}$/i;
  return (
    <>
      <label className={`swatch picker ${active ? "active" : ""}`} title="Pick any color">
        <input type="color" value={value} onChange={(e) => onChange(e.target.value)} aria-label="Pick any color" />
      </label>
      <input
        className={`hex ${valid.test(text) ? "" : "invalid"}`}
        value={text}
        maxLength={7}
        spellCheck={false}
        aria-label="Hex color"
        onChange={(e) => {
          let v = e.target.value.trim();
          if (v && !v.startsWith("#")) v = `#${v}`;
          setText(v);
          if (valid.test(v)) onChange(v.toLowerCase());
        }}
        onBlur={() => setText(value)}
      />
    </>
  );
}

/** Clip pixels from the center of the pill to the frame's edges (cta.rs). */
function pillBox(cta: Cta, w: number) {
  const left = Math.min(Math.max(cta.x * 1080 - w / 2, 0), 1080 - w);
  const top = Math.min(Math.max(cta.y * 1920 - PILL_H / 2, 0), 1920 - PILL_H);
  return { left, top };
}

/** Within this of the middle, a dragged pill snaps to it. */
const SNAP = 0.02;

/** The call to action drawn over the 9:16 preview, at scale `k`; drag to move. */
export function CtaOverlay({
  cta,
  language,
  k,
  onMove,
}: {
  cta: Cta;
  language: string | null;
  k: number;
  onMove?: (x: number, y: number) => void;
}) {
  // Pops in like the render (cta.rs): grows past full size, then settles.
  const pill = useRef<HTMLDivElement>(null);
  const drag = useRef<{ px: number; py: number; x: number; y: number } | null>(null);
  // Width in clip pixels, measured, so the pill stays inside like the render.
  const [w, setW] = useState(0);
  useLayoutEffect(() => {
    if (pill.current) setW(pill.current.offsetWidth / k);
  });
  if (!cta.enabled || !cta.handle.trim()) return null;
  const platform = platformOf(cta);
  const color = cta.color || platform.color;
  const lum = luminance(color);
  const fg = lum > 0.6 ? "#000" : "#fff";
  const edge = lum < 0.15 ? `0 0 0 ${3 * k}px rgba(255,255,255,0.44)` : "";
  const label = (cta.text.trim() || defaultLabel(cta, language)).toUpperCase();
  const font = (fs: number) => fs * ASS_EM * k;
  const { left, top } = pillBox(cta, w);

  function down(e: PointerEvent<HTMLDivElement>) {
    if (!onMove) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { px: e.clientX, py: e.clientY, x: (left + w / 2) / 1080, y: (top + PILL_H / 2) / 1920 };
  }
  function move(e: PointerEvent<HTMLDivElement>) {
    const d = drag.current;
    if (!d || !onMove) return;
    let x = d.x + (e.clientX - d.px) / (1080 * k);
    const y = d.y + (e.clientY - d.py) / (1920 * k);
    if (Math.abs(x - 0.5) < SNAP) x = 0.5;
    // Store where it shows: dragging past an edge doesn't build up.
    const half = w / 2 / 1080;
    const halfH = PILL_H / 2 / 1920;
    onMove(Math.min(Math.max(x, half), 1 - half), Math.min(Math.max(y, halfH), 1 - halfH));
  }
  const up = () => (drag.current = null);

  return (
    <div
      className={`cta-pill-pos ${onMove ? "movable" : ""}`}
      style={{ left: left * k, top: top * k }}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
      title={onMove ? "Drag to move" : undefined}
    >
      <div
        ref={pill}
        className="cta-pill cta-pop"
        style={{
          height: PILL_H * k,
          borderRadius: (PILL_H / 2) * k,
          padding: `0 ${PILL_RIGHT * k}px 0 ${PILL_PAD * k}px`,
          gap: PILL_GAP * k,
          background: color,
          color: fg,
          boxShadow: [edge, `0 ${8 * k}px ${24 * k}px rgba(0,0,0,0.5)`].filter(Boolean).join(","),
        }}
      >
        <div className="cta-pill-icon" style={{ width: PILL_ICON_D * k, height: PILL_ICON_D * k }}>
          <Logo platform={platform} size={PILL_ICON * k} color={lum > 0.85 ? "#000" : color} />
        </div>
        <div className="cta-pill-text">
          <span style={{ fontSize: font(PILL_LABEL_FS), opacity: 0.81 }}>{label}</span>
          <span style={{ fontSize: font(PILL_HANDLE_FS) }}>{cta.handle}</span>
        </div>
      </div>
    </div>
  );
}
