import { CaptionStyle } from "../lib/api";

/**
 * libass sizes a font by its full ascent + descent, not its em; these are
 * em / (winAscent + winDescent) for each font in captions.rs FONTS, so the
 * preview matches the render.
 */
const FONT_EM: Record<string, number> = {
  "Arial Black": 0.709,
  Impact: 0.82,
  Arial: 0.895,
  Verdana: 0.823,
  "Trebuchet MS": 0.861,
  Georgia: 0.88,
  "Comic Sans MS": 0.718,
  Tahoma: 0.828,
};

export const CAPTION_FONTS = Object.keys(FONT_EM);

interface Props {
  style: CaptionStyle;
  /** The words of one chunk. */
  words: string[];
  /** Index of the highlighted word, or -1. */
  active: number;
  /** Preview pixels per clip pixel. */
  k: number;
}

/** One caption chunk drawn with CSS the way captions.rs renders it. */
export default function CaptionPreview({ style, words, active, k }: Props) {
  if (words.length === 0) return null;
  const heavy = style.font === "Arial Black" || style.font === "Impact";
  return (
    <div
      className="pv-caption"
      style={{
        bottom: style.position * 1920 * k,
        fontFamily: `"${style.font}", sans-serif`,
        fontWeight: heavy ? 900 : style.bold ? 700 : 400,
        fontSize: style.size * (FONT_EM[style.font] ?? 0.8) * k,
        color: style.color,
        // libass draws the outline around the glyph; CSS strokes centered on
        // the edge, so twice as wide with the fill painted on top.
        WebkitTextStroke: style.outline > 0 ? `${style.outline * 2 * k}px ${style.outlineColor}` : undefined,
        textShadow: style.shadow ? `${3 * k}px ${3 * k}px 0 rgba(0,0,0,0.5)` : undefined,
      }}
    >
      {words.map((w, i) => (
        <span
          key={`${i}-${active === i}`}
          className={i === active && style.highlightMode === "pop" ? "pv-word-pop" : ""}
          style={i === active && style.highlightMode !== "none" ? { color: style.highlight } : undefined}
        >
          {style.uppercase ? w.toUpperCase() : w}
          {i < words.length - 1 ? " " : ""}
        </span>
      ))}
    </div>
  );
}

/** Words of `text` in chunks the way captions.rs groups them. */
export function chunkWords(text: string, style: CaptionStyle): string[] {
  const maxChars = Math.min(40, Math.max(6, Math.round((18 * 86) / style.size)));
  const out: string[] = [];
  for (const w of text.split(/\s+/).filter(Boolean)) {
    const len = out.join(" ").length + w.length + (out.length ? 1 : 0);
    if (out.length >= style.maxWords || (out.length > 0 && len > maxChars)) break;
    out.push(w);
  }
  return out;
}
