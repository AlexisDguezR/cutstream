import { Fragment } from "react";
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

/** The "box" style's geometry, as shares of the font size (captions.rs). */
const BOX_PAD_X = 0.16;
const BOX_INSET_Y = 0.04;
const BOX_RADIUS = 0.2;
/** Spaces are at least this much wider in the "box" style. */
const BOX_SPACE = 1.6;

/** Extra CSS word spacing for the "box" style: captions.rs `box_space`. */
function boxWordSpacing(space: number, fs: number, outline: number): number {
  const need = 2 * BOX_PAD_X * fs + outline + 0.04 * fs;
  const scale = space <= 0 ? BOX_SPACE : Math.max(BOX_SPACE, need / space);
  return (scale - 1) * space;
}

let canvas: HTMLCanvasElement | undefined;
/** Width of a space in CSS pixels for a CSS font shorthand. */
function spaceWidth(font: string): number {
  canvas ??= document.createElement("canvas");
  const ctx = canvas.getContext("2d");
  if (!ctx) return 0;
  ctx.font = font;
  return ctx.measureText(" ").width;
}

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
  const weight = heavy ? 900 : style.bold ? 700 : 400;
  const fontSize = style.size * (FONT_EM[style.font] ?? 0.8) * k;
  const box = style.highlightMode === "box";
  // libass's size: the font's full height, one line tall.
  const fs = style.size * k;
  const boxStyle: React.CSSProperties = {
    display: "inline-block",
    background: style.highlight,
    color: style.outlineColor,
    WebkitTextStroke: 0,
    textShadow: "none",
    lineHeight: `${fs * (1 - 2 * BOX_INSET_Y)}px`,
    padding: `0 ${BOX_PAD_X * fs}px`,
    margin: `0 ${-BOX_PAD_X * fs}px`,
    borderRadius: BOX_RADIUS * fs,
  };
  return (
    <div
      className="pv-caption"
      style={{
        bottom: style.position * 1920 * k,
        fontFamily: `"${style.font}", sans-serif`,
        fontWeight: weight,
        fontSize,
        wordSpacing: box ? boxWordSpacing(spaceWidth(`${weight} ${fontSize}px "${style.font}"`), fs, style.outline * k) : undefined,
        color: style.color,
        // libass draws the outline around the glyph; CSS strokes centered on
        // the edge, so twice as wide with the fill painted on top.
        WebkitTextStroke: style.outline > 0 ? `${style.outline * 2 * k}px ${style.outlineColor}` : undefined,
        textShadow: style.shadow ? `${3 * k}px ${3 * k}px 0 rgba(0,0,0,0.5)` : undefined,
      }}
    >
      {words.map((w, i) => (
        <Fragment key={`${i}-${active === i}`}>
          <span
            className={i === active && style.highlightMode === "pop" ? "pv-word-pop" : ""}
            style={i !== active || style.highlightMode === "none" ? undefined : box ? boxStyle : { color: style.highlight }}
          >
            {style.uppercase ? w.toUpperCase() : w}
          </span>
          {i < words.length - 1 ? " " : ""}
        </Fragment>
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
