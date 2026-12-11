import { PointerEvent, useEffect, useLayoutEffect, useRef, useState } from "react";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { api, Cta, CtaAnimation, CtaLayout, CtaLink, CtaMode, CtaPreset, CtaStyle } from "../lib/api";
import { toast } from "../lib/toast";
import { Platform, PLATFORMS } from "../lib/platforms";
import { useT } from "../i18n";

// Keep in sync with cta.rs `PILL` and `BADGE` (clip pixels, 1080×1920).
const PILL = { h: 144, pad: 18, iconD: 108, icon: 60, gap: 22, right: 44, labelFs: 40, handleFs: 64 };
const BADGE = { h: 104, pad: 14, iconD: 76, icon: 44, gap: 18, right: 36, labelFs: 0, handleFs: 52 };
const geoOf = (cta: Cta) => (cta.style === "badge" ? BADGE : PILL);
const CARD_PAD_Y = 28;
const CARD_PAD_X = 48;
const CARD_RADIUS = 36;
const CARD_MIN_W = 420;
const BANNER_W = 980;
const BANNER_RADIUS = 22;
const BANNER_STRIPE = 12;
/** The slide-in starts this far below (cta.rs `SLIDE_FROM`). */
const SLIDE_FROM = 90;
/** Stacked pills: the space between them and how much later each comes in (cta.rs). */
const STACK_GAP = 24;
const STAGGER_MS = 120;
const MAX_MORE = 2;
/** libass sizes fonts by ascent + descent; Arial Black's em is 0.709 of that. */
export const ASS_EM = 2048 / 2888;

const MODES: CtaMode[] = ["end", "page", "bar"];
const LAYOUTS: CtaLayout[] = ["pill", "card", "banner", "minimal", "float"];
const STYLES: CtaStyle[] = ["solid", "glass", "neon", "badge"];
const ANIMATIONS: CtaAnimation[] = ["pop", "slide", "fade"];

/** A style's colors (cta.rs `Look`): pill, edge, text, logo circle and logo. */
function look(cta: Cta, platform: Platform, k: number) {
  const color = cta.color || platform.color;
  const lum = luminance(color);
  const onAccent = lum > 0.6 ? "#000" : "#fff";
  const drop = `0 ${8 * k}px ${24 * k}px rgba(0,0,0,0.5)`;
  switch (cta.style) {
    case "glass":
      return { background: "rgba(0,0,0,0.62)", shadow: `0 0 0 ${2 * k}px rgba(255,255,255,0.37),${drop}`, fg: "#fff", circle: color, logo: onAccent };
    case "neon":
      return {
        background: "rgba(10,10,18,0.87)",
        shadow: `0 0 0 ${4 * k}px ${color},0 0 ${20 * k}px ${4 * k}px ${color}bf`,
        fg: "#fff",
        circle: color,
        logo: onAccent,
      };
    default: {
      // A pill of the color; the logo keeps its brand color on white.
      const edge = lum < 0.15 ? `0 0 0 ${3 * k}px rgba(255,255,255,0.44),` : "";
      return {
        background: color,
        shadow: edge + drop,
        fg: lum > 0.6 ? "#000" : "#fff",
        circle: "#fff",
        logo: luminance(platform.color) > 0.85 ? "#000" : platform.color,
      };
    }
  }
}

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
  return followLabel(platformOf(cta).name, language);
}

function followLabel(platform: string, language: string | null) {
  return `${LEADS[language ?? ""] ?? "Follow me on"} ${platform}`;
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

/** A call to action as a comparable string (key order, whitespace and `enabled` aside). */
function ctaKey(cta: Cta) {
  const clean = {
    ...cta,
    layout: cta.layout ?? "pill",
    pageBg: cta.pageBg ?? "#111216",
    pageImage: (cta.pageImage ?? "").trim(),
    handle: cta.handle.trim(),
    text: cta.text.trim(),
    more: (cta.more ?? []).map((l) => ({ ...l, handle: l.handle.trim() })),
    enabled: true,
  };
  return JSON.stringify(clean, [...Object.keys(clean), "platform", "handle"].sort());
}

const STARTERS: { id: "streamPill" | "neonCard" | "lowerBanner" | "openCard" | "minimalBar"; patch: Partial<Cta> }[] = [
  { id: "streamPill", patch: { layout: "pill", style: "solid", animation: "pop", mode: "end", exit: false } },
  { id: "neonCard", patch: { layout: "card", style: "neon", animation: "pop", mode: "end", exit: false } },
  { id: "lowerBanner", patch: { layout: "banner", style: "glass", animation: "slide", mode: "bar", exit: true } },
  { id: "openCard", patch: { layout: "float", style: "solid", animation: "fade", mode: "end", exit: false } },
  { id: "minimalBar", patch: { layout: "minimal", style: "solid", animation: "slide", mode: "bar", exit: false } },
];

/** Saved calls to action: click one to use it here; save this one under a name. */
function Presets({ cta, onChange }: { cta: Cta; onChange: (patch: Partial<Cta>) => void }) {
  const c = useT().cta;
  const [presets, setPresets] = useState<CtaPreset[]>([]);
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    api.ctaPresets().then(setPresets).catch(() => {});
  }, []);
  const current = ctaKey(cta);
  const save = () => {
    const n = name.trim();
    if (!n || busy) return;
    setBusy(true);
    api
      .saveCtaPreset(n, cta)
      .then((list) => {
        setPresets(list);
        setName("");
        toast.ok(c.presetSaved(n));
      })
      .catch(toast.error)
      .finally(() => setBusy(false));
  };
  const remove = async (p: CtaPreset) => {
    const ok = await ask(c.presetDeleteAsk(p.name), { title: c.presetDeleteTitle, kind: "warning", okLabel: c.presetDelete });
    if (ok) api.deleteCtaPreset(p.name).then(setPresets).catch(toast.error);
  };
  return (
    <div className="field cta-presets">
      <span>{c.starters}</span>
      <div className="preset-chips">
        {STARTERS.map((s) => {
          const active =
            cta.enabled &&
            (cta.layout ?? "pill") === s.patch.layout &&
            cta.style === s.patch.style &&
            cta.animation === s.patch.animation &&
            cta.mode === s.patch.mode;
          return (
            <span key={s.id} className={`preset-chip ${active ? "active" : ""}`}>
              <button onClick={() => onChange({ ...s.patch, enabled: true })}>{c.starterNames[s.id]}</button>
            </span>
          );
        })}
      </div>
      <span>{c.presets}</span>
      {presets.length > 0 ? (
        <div className="preset-chips">
          {presets.map((p) => (
            <span key={p.name} className={`preset-chip ${cta.enabled && ctaKey(p.cta) === current ? "active" : ""}`}>
              <button onClick={() => onChange({ ...p.cta, enabled: true })} title={c.presetUse}>
                <Logo platform={platformOf(p.cta)} size={12} color="currentColor" />
                {p.name}
              </button>
              <button className="preset-x" onClick={() => remove(p)} aria-label={c.presetDeleteTitle} title={c.presetDeleteTitle}>
                ×
              </button>
            </span>
          ))}
        </div>
      ) : (
        <span className="hint">{c.presetsNone}</span>
      )}
      {cta.enabled && cta.handle.trim() && (
        <div className="row">
          <input
            value={name}
            maxLength={40}
            placeholder={c.presetName}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && save()}
            disabled={busy}
          />
          <button onClick={save} disabled={!name.trim() || busy}>
            {c.presetSave}
          </button>
        </div>
      )}
    </div>
  );
}

/** Settings for the call to action. */
const isVideo = (path: string) => /\.(mp4|mov|mkv|webm|m4v)$/i.test(path);

export function CtaControls({ cta, language, channel, onChange }: ControlsProps) {
  const platform = platformOf(cta);
  const c = useT().cta;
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
          {c.title} <span className="hint">{c.withHandle(defaultLabel(cta, language))}</span>
        </span>
      </label>

      <Presets cta={cta} onChange={onChange} />

      {cta.enabled && (
        <>
          <div className="platforms" role="radiogroup" aria-label={c.platform}>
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
              {c.handle}
              <input value={cta.handle} placeholder={c.handlePlaceholder} onChange={(e) => onChange({ handle: e.target.value })} />
            </label>
            <label>
              {c.text}
              <input
                value={cta.text}
                placeholder={defaultLabel(cta, language)}
                onChange={(e) => onChange({ text: e.target.value })}
              />
            </label>
          </div>
          {cta.more.map((link, i) => {
            const set = (patch: Partial<CtaLink>) =>
              onChange({ more: cta.more.map((l, j) => (j === i ? { ...l, ...patch } : l)) });
            return (
              <div key={i} className="cta-more">
                <select
                  value={link.platform}
                  aria-label={c.platform}
                  onChange={(e) => set({ platform: e.target.value as CtaLink["platform"] })}
                >
                  {PLATFORMS.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name}
                    </option>
                  ))}
                </select>
                <input
                  value={link.handle}
                  placeholder={c.handlePlaceholder}
                  aria-label={c.handle}
                  onChange={(e) => set({ handle: e.target.value })}
                />
                <button className="small-btn" onClick={() => onChange({ more: cta.more.filter((_, j) => j !== i) })}>
                  {c.removePlatform}
                </button>
              </div>
            );
          })}
          {cta.more.length < MAX_MORE && (
            <button
              className="link-btn cta-add"
              onClick={() => {
                // Start from a platform not used yet.
                const used = new Set([cta.platform, ...cta.more.map((l) => l.platform)]);
                const next = PLATFORMS.find((p) => !used.has(p.id)) ?? PLATFORMS[0];
                onChange({ more: [...cta.more, { platform: next.id, handle: cta.handle }] });
              }}
            >
              {c.addPlatform}
            </button>
          )}
          <div className="field">
            <span>{c.when}</span>
            <div className="segmented">
              {MODES.map((m) => (
                <button key={m} className={cta.mode === m ? "active" : ""} onClick={() => onChange({ mode: m })}>
                  {c.modes[m]}
                </button>
              ))}
            </div>
          </div>
          <div className="field">
            <span>{c.layout}</span>
            <div className="segmented">
              {LAYOUTS.map((l) => (
                <button key={l} className={(cta.layout ?? "pill") === l ? "active" : ""} onClick={() => onChange({ layout: l })}>
                  {c.layouts[l]}
                </button>
              ))}
            </div>
          </div>
          <div className="field">
            <span>{c.style}</span>
            <div className="segmented">
              {STYLES.map((s) => (
                <button key={s} className={cta.style === s ? "active" : ""} onClick={() => onChange({ style: s })}>
                  {c.styles[s]}
                </button>
              ))}
            </div>
          </div>
          <div className="field">
            <span>{c.animation}</span>
            <div className="segmented">
              {ANIMATIONS.map((a) => (
                <button key={a} className={cta.animation === a ? "active" : ""} onClick={() => onChange({ animation: a })}>
                  {c.animations[a]}
                </button>
              ))}
            </div>
          </div>
          {cta.mode === "bar" && (
            <label className="check">
              <input type="checkbox" checked={cta.exit} onChange={(e) => onChange({ exit: e.target.checked })} />
              <span>
                {c.exit} <span className="hint">· {c.exitHint}</span>
              </span>
            </label>
          )}
          <div className="layout-toggles">
            {(cta.mode === "end" || (cta.mode === "page" && !isVideo(cta.pageImage ?? ""))) && (
              <label className="border-width">
                <span>{c.hold(cta.seconds)}</span>
                <input
                  type="range"
                  min={1}
                  max={10}
                  value={cta.seconds}
                  onChange={(e) => onChange({ seconds: Number(e.target.value) })}
                />
              </label>
            )}
            <div className="swatches" aria-label={c.color}>
              <button
                className={`swatch ${cta.color === "" ? "active" : ""}`}
                style={{ background: platform.color }}
                title={c.platformColor(platform.name)}
                aria-label={c.platformColor(platform.name)}
                onClick={() => onChange({ color: "" })}
              />
              <ColorPicker
                value={cta.color || platform.color}
                active={cta.color !== ""}
                onChange={(color) => onChange({ color })}
              />
            </div>
          </div>
          {cta.mode === "page" && (
            <div className="layout-toggles">
              <div className="swatches" aria-label={c.pageBg}>
                <span className="hint">{c.pageBg}</span>
                <ColorPicker
                  value={cta.pageBg || "#111216"}
                  active={!cta.pageImage}
                  onChange={(pageBg) => onChange({ pageBg, pageImage: "" })}
                />
              </div>
              <div className="row">
                <button
                  className="small-btn"
                  onClick={async () => {
                    const picked = await open({
                      multiple: false,
                      filters: [{ name: "Media", extensions: ["png", "jpg", "jpeg", "webp", "mp4", "mov", "mkv", "webm", "m4v"] }],
                    });
                    if (typeof picked === "string") onChange({ pageImage: picked });
                  }}
                >
                  {c.pageImagePick}
                </button>
                {cta.pageImage && (
                  <>
                    <span className="hint" title={cta.pageImage}>
                      {cta.pageImage.split(/[/\\]/).pop()}
                    </span>
                    <button className="small-btn" onClick={() => onChange({ pageImage: "" })}>
                      {c.pageImageClear}
                    </button>
                  </>
                )}
              </div>
            </div>
          )}
          <span className="hint">
            {cta.mode === "end" ? c.endHint : cta.mode === "page" ? c.pageHint : ""}
            {c.dragHint}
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
  const c = useT().cta;
  const [text, setText] = useState(value);
  useEffect(() => setText(value), [value]);
  const valid = /^#[0-9a-f]{6}$/i;
  return (
    <>
      <label className={`swatch picker ${active ? "active" : ""}`} title={c.pickAny}>
        <input type="color" value={value} onChange={(e) => onChange(e.target.value)} aria-label={c.pickAny} />
      </label>
      <input
        className={`hex ${valid.test(text) ? "" : "invalid"}`}
        value={text}
        maxLength={7}
        spellCheck={false}
        aria-label={c.hex}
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
function pillBox(cta: Cta, w: number, h: number) {
  const left = Math.min(Math.max(cta.x * 1080 - w / 2, 0), 1080 - w);
  const top = Math.min(Math.max(cta.y * 1920 - h / 2, 0), 1920 - h);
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
  leaving = false,
}: {
  cta: Cta;
  language: string | null;
  k: number;
  onMove?: (x: number, y: number) => void;
  /** Play the exit (cta.rs `exit`). */
  leaving?: boolean;
}) {
  // Pops in like the render (cta.rs): grows past full size, then settles.
  const pill = useRef<HTMLDivElement>(null);
  const drag = useRef<{ px: number; py: number; x: number; y: number } | null>(null);
  // Width in clip pixels, measured, so the pill stays inside like the render.
  const [w, setW] = useState(0);
  const [widths, setWidths] = useState<number[]>([]);
  const dragTitle = useT().cta.dragToMove;
  useLayoutEffect(() => {
    const el = pill.current;
    if (!el) return;
    setW(el.offsetWidth / k);
    const nextWidths = Array.from(el.children, (c) => (c as HTMLElement).offsetWidth / k);
    setWidths((prev) =>
      prev.length === nextWidths.length && prev.every((v, i) => v === nextWidths[i]) ? prev : nextWidths,
    );
  });
  if (!cta.enabled || !cta.handle.trim()) return null;
  const g = geoOf(cta);
  const ctaLayout = cta.layout ?? "pill";
  const itemH = ctaLayout === "card" || ctaLayout === "float" ? (g.labelFs > 0 ? 276 : 212) : g.h;
  // The pills, one under the other (cta.rs `events`).
  const pills = [
    { platform: platformOf(cta), handle: cta.handle, label: cta.text.trim() },
    ...cta.more
      .filter((l) => l.handle.trim())
      .map((l) => ({ platform: PLATFORMS.find((p) => p.id === l.platform) ?? PLATFORMS[0], handle: l.handle, label: "" })),
  ];
  const PILL_H = pills.length * itemH + (pills.length - 1) * STACK_GAP;
  const font = (fs: number) => fs * ASS_EM * k;
  const { left, top } = pillBox(cta, w, PILL_H);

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
  function onKey(e: React.KeyboardEvent<HTMLDivElement>) {
    if (!onMove) return;
    const step = e.shiftKey ? 0.005 : 0.02;
    let dx = 0;
    let dy = 0;
    if (e.key === "ArrowLeft") dx = -step;
    else if (e.key === "ArrowRight") dx = step;
    else if (e.key === "ArrowUp") dy = -step;
    else if (e.key === "ArrowDown") dy = step;
    else return;
    e.preventDefault();
    const half = w / 2 / 1080;
    const halfH = PILL_H / 2 / 1920;
    const cx = (left + w / 2) / 1080 + dx;
    const cy = (top + PILL_H / 2) / 1920 + dy;
    onMove(Math.min(Math.max(cx, half), 1 - half), Math.min(Math.max(cy, halfH), 1 - halfH));
  }

  return (
    <div
      className={`cta-pill-pos ${onMove ? "movable" : ""}`}
      // Pills are centered on the same x, like the render (cta.rs).
      style={{ left: left * k, top: top * k, gap: STACK_GAP * k }}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
      onKeyDown={onKey}
      tabIndex={onMove ? 0 : undefined}
      aria-label={onMove ? dragTitle : undefined}
      title={onMove ? dragTitle : undefined}
      ref={pill}
    >
      {pills.map((p, i) => {
        const colors = look(cta, p.platform, k);
        const accent = cta.color || p.platform.color;
        const label = (p.label || followLabel(p.platform.name, language)).toUpperCase();
        const pw = widths[i];
        const pillLeft = pw !== undefined ? Math.min(Math.max(cta.x * 1080 - pw / 2, 0), 1080 - pw) : left;
        const shift = pills.length > 1 && pw !== undefined ? pillLeft + pw / 2 - (left + w / 2) : 0;
        const itemStyle: React.CSSProperties =
          ctaLayout === "minimal" || ctaLayout === "float"
            ? {
                ...(ctaLayout === "float"
                  ? {
                      minWidth: CARD_MIN_W * k,
                      padding: `${CARD_PAD_Y * k}px ${CARD_PAD_X * k}px`,
                      gap: 14 * k,
                    }
                  : { gap: g.gap * k }),
                height: itemH * k,
                marginLeft: shift ? `${shift * 2 * k}px` : undefined,
                color: "#fff",
                animationDelay: leaving ? "0ms" : `${i * STAGGER_MS}ms`,
                ...({ "--cta-slide": `${SLIDE_FROM * k}px` } as React.CSSProperties),
              }
            : ctaLayout === "card"
              ? {
                  minWidth: CARD_MIN_W * k,
                  height: itemH * k,
                  borderRadius: CARD_RADIUS * k,
                  padding: `${CARD_PAD_Y * k}px ${CARD_PAD_X * k}px`,
                  gap: 14 * k,
                  marginLeft: shift ? `${shift * 2 * k}px` : undefined,
                  background: colors.background,
                  color: colors.fg,
                  boxShadow: colors.shadow,
                  "--cta-slide": `${SLIDE_FROM * k}px`,
                  animationDelay: leaving ? "0ms" : `${i * STAGGER_MS}ms`,
                } as React.CSSProperties
              : ctaLayout === "banner"
                ? {
                    width: BANNER_W * k,
                    height: itemH * k,
                    borderRadius: BANNER_RADIUS * k,
                    padding: `0 ${g.right * k}px 0 ${14 * k}px`,
                    gap: g.gap * k,
                    marginLeft: shift ? `${shift * 2 * k}px` : undefined,
                    background: colors.background,
                    color: colors.fg,
                    boxShadow: colors.shadow,
                    "--cta-slide": `${SLIDE_FROM * k}px`,
                    animationDelay: leaving ? "0ms" : `${i * STAGGER_MS}ms`,
                  } as React.CSSProperties
                : {
                    height: itemH * k,
                    borderRadius: (itemH / 2) * k,
                    padding: `0 ${g.right * k}px 0 ${g.pad * k}px`,
                    gap: g.gap * k,
                    marginLeft: shift ? `${shift * 2 * k}px` : undefined,
                    background: colors.background,
                    color: colors.fg,
                    boxShadow: colors.shadow,
                    "--cta-slide": `${SLIDE_FROM * k}px`,
                    animationDelay: leaving ? "0ms" : `${i * STAGGER_MS}ms`,
                  } as React.CSSProperties;
        return (
          <div
            key={i}
            className={`cta-pill cta-layout-${ctaLayout}${ctaLayout === "float" ? " cta-layout-card cta-layout-minimal" : ""} cta-${cta.animation}${leaving ? "-out" : ""}`}
            style={itemStyle}
          >
            {ctaLayout === "banner" && (
              <div
                className="cta-banner-stripe"
                style={{
                  width: BANNER_STRIPE * k,
                  height: (itemH - 28) * k,
                  borderRadius: (BANNER_STRIPE / 2) * k,
                  background: cta.style === "glass" || cta.style === "neon" ? accent : colors.fg,
                }}
              />
            )}
            {ctaLayout === "minimal" || ctaLayout === "float" ? (
              <div className="cta-minimal-icon" style={{ filter: `drop-shadow(0 ${2 * k}px ${3 * k}px rgba(0,0,0,0.85))` }}>
                <Logo platform={p.platform} size={g.icon * k} color={accent} />
              </div>
            ) : (
              <div className="cta-pill-icon" style={{ width: g.iconD * k, height: g.iconD * k, background: colors.circle }}>
                <Logo platform={p.platform} size={g.icon * k} color={colors.logo} />
              </div>
            )}
            <div className="cta-pill-text">
              {g.labelFs > 0 && (
                <span style={{ fontSize: font(g.labelFs), opacity: ctaLayout === "minimal" || ctaLayout === "float" ? 0.9 : 0.81 }}>{label}</span>
              )}
              <span style={{ fontSize: font(g.handleFs) }}>{p.handle}</span>
            </div>
          </div>
        );
      })}
    </div>
  );
}
