import { Fragment } from "react";
import { CaptionStyle } from "../lib/api";
import { hasEmoji, useCaptionFont, useEmojiFont } from "../lib/fonts";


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
  /** Which words are key words; by default the last, to show the style. */
  keys?: boolean[];
}

/** One caption chunk drawn with CSS the way captions.rs renders it. */
export default function CaptionPreview({ style, words, active, k, keys }: Props) {
  const font = useCaptionFont(style.font, style.bold);
  const emoji = useEmojiFont(words.some(hasEmoji));
  if (words.length === 0) return null;
  const family = font.css;
  const heavy = family === "Arial Black" || family === "Impact";
  // A Google font file is one weight already; CSS bold would thicken it.
  const weight = font.google ? 400 : heavy ? 900 : style.bold ? 700 : 400;
  const fontSize = style.size * font.em * k;
  const box = style.highlightMode === "box";
  // Words pop in as they're spoken (captions.rs `revealed`): later ones are
  // there but hidden, so the line doesn't move.
  const reveal = style.highlightMode === "reveal";
  // libass's size: the font's full height, one line tall.
  const fs = style.size * k;
  const isKey = (i: number) => style.keyWords && (keys ? !!keys[i] : i === words.length - 1);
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
        fontFamily: emoji ? `"${family}", "${emoji}", sans-serif` : `"${family}", sans-serif`,
        fontWeight: weight,
        fontSize,
        wordSpacing: box ? boxWordSpacing(spaceWidth(`${weight} ${fontSize}px "${family}"`), fs, style.outline * k) : undefined,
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
            className={i === active && reveal ? "pv-word-appear" : i === active && style.highlightMode === "pop" ? "pv-word-pop" : ""}
            style={{
              // A key word (captions.rs `key_word`): its own color and size;
              // being spoken, the highlight's color at that size.
              ...(isKey(i) ? { color: style.keyColor, fontSize: `${style.keyScale}%` } : undefined),
              ...(i !== active || style.highlightMode === "none" ? undefined : box ? boxStyle : { color: style.highlight }),
              ...(reveal && active >= 0 && i > active ? { visibility: "hidden" } : undefined),
            }}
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
