import { useEffect, useState } from "react";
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
const PILL_TOP_Y = 150;
const PILL_BOTTOM_Y = 1512;
const END_CIRCLE_D = 240;
const END_ICON = 132;
const END_CIRCLE_Y = 640;
const END_LABEL_Y = 944;
const END_LABEL_FS = 52;
const END_HANDLE_Y = 1024;
const END_HANDLE_FS = 96;
/** libass sizes fonts by ascent + descent; Arial Black's em is 0.709 of that. */
export const ASS_EM = 2048 / 2888;

const MODES: { id: CtaMode; label: string }[] = [
  { id: "end", label: "End card" },
  { id: "start", label: "First seconds" },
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
            {cta.mode !== "bar" && (
              <label className="border-width">
                <span>
                  {cta.mode === "end" ? "Last" : "First"} {cta.seconds} s
                </span>
                <input
                  type="range"
                  min={1}
                  max={10}
                  value={cta.seconds}
                  onChange={(e) => onChange({ seconds: Number(e.target.value) })}
                />
              </label>
            )}
            {cta.mode !== "end" && (
              <div className="segmented" aria-label="Position">
                <button className={cta.position === "top" ? "active" : ""} onClick={() => onChange({ position: "top" })}>
                  Top
                </button>
                <button
                  className={cta.position === "bottom" ? "active" : ""}
                  onClick={() => onChange({ position: "bottom" })}
                >
                  Bottom
                </button>
              </div>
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

/** The call to action drawn over the 9:16 preview, at scale `k`. */
export function CtaOverlay({ cta, language, k }: { cta: Cta; language: string | null; k: number }) {
  // Pops in like the render (cta.rs): grows past full size, then settles.
  if (!cta.enabled || !cta.handle.trim()) return null;
  const platform = platformOf(cta);
  const color = cta.color || platform.color;
  const lum = luminance(color);
  const fg = lum > 0.6 ? "#000" : "#fff";
  const edge = lum < 0.15 ? `0 0 0 ${3 * k}px rgba(255,255,255,0.44)` : "";
  const label = (cta.text.trim() || defaultLabel(cta, language)).toUpperCase();
  const font = (fs: number) => fs * ASS_EM * k;

  if (cta.mode === "end") {
    return (
      <div className="cta-end">
        <div className="cta-pop" style={{ position: "absolute", inset: 0, transformOrigin: `50% ${((END_CIRCLE_Y + END_HANDLE_Y + 50) / 2) * k}px` }}>
        <div
          className="cta-end-circle"
          style={{
            top: END_CIRCLE_Y * k,
            width: END_CIRCLE_D * k,
            height: END_CIRCLE_D * k,
            background: color,
            boxShadow: [edge, `0 ${10 * k}px ${28 * k}px rgba(0,0,0,0.45)`].filter(Boolean).join(","),
          }}
        >
          <Logo platform={platform} size={END_ICON * k} color={fg} />
        </div>
        <div className="cta-end-line" style={{ top: END_LABEL_Y * k, fontSize: font(END_LABEL_FS), opacity: 0.87 }}>
          {label}
        </div>
        <div className="cta-end-line" style={{ top: END_HANDLE_Y * k, fontSize: font(END_HANDLE_FS) }}>
          {cta.handle}
        </div>
        </div>
      </div>
    );
  }

  const top = (cta.position === "top" ? PILL_TOP_Y : PILL_BOTTOM_Y) * k;
  return (
    <div className="cta-pill-row" style={{ top }}>
      <div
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
