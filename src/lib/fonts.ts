// Caption fonts in the webview: system fonts by name, Google fonts from the
// file the app downloaded (fonts.rs), so the preview draws what the render
// draws.
import { convertFileSrc } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { api } from "./api";

/**
 * libass sizes a font by its full ascent + descent, not its em; these are
 * em / (winAscent + winDescent) for the system fonts, so the preview matches
 * the render. Google fonts get theirs from fonts.rs.
 */
const SYSTEM_EM: Record<string, number> = {
  "Arial Black": 0.709,
  Impact: 0.82,
  Arial: 0.895,
  Verdana: 0.823,
  "Trebuchet MS": 0.861,
  Georgia: 0.88,
  "Comic Sans MS": 0.718,
  Tahoma: 0.828,
};

/** Used while a Google font loads, and if it can't (offline): as in fonts.rs. */
const FALLBACK = "Arial Black";

export interface CssFont {
  /** CSS font-family to use. */
  css: string;
  /** em ÷ libass height. */
  em: number;
  /** A Google font: one fixed weight, so CSS must not make it bolder. */
  google: boolean;
}

export function isSystemFont(family: string): boolean {
  return family in SYSTEM_EM;
}

const system = (family: string): CssFont => ({ css: family, em: SYSTEM_EM[family] ?? 0.8, google: false });

const loading = new Map<string, Promise<CssFont>>();

/** The font ready to draw with, downloading a Google font the first time. */
export function loadCaptionFont(family: string, bold: boolean): Promise<CssFont> {
  if (isSystemFont(family)) return Promise.resolve(system(family));
  const key = `${family}|${bold}`;
  let p = loading.get(key);
  if (!p) {
    p = (async () => {
      const info = await api.captionFont(family, bold);
      if (!info.google || !info.file) return system(info.family);
      const css = `cs ${info.family} ${bold ? "bold" : "regular"}`;
      const face = new FontFace(css, `url("${convertFileSrc(info.file)}")`);
      await face.load();
      document.fonts.add(face);
      return { css, em: info.em ?? 0.8, google: true };
    })();
    // A failure (offline) is retried next time.
    p.catch(() => loading.delete(key));
    loading.set(key, p);
  }
  return p;
}

/** Typed emoji are drawn with an outline emoji font (emoji.rs). */
export const EMOJI_FAMILY = "Noto Emoji";
const EMOJI = /\p{Extended_Pictographic}/u;

export function hasEmoji(text: string): boolean {
  return EMOJI.test(text);
}

/**
 * The emoji font's CSS name once loaded, when `need`: the preview then draws
 * emoji as the render does (one color, outlined), not in the system's colors.
 */
export function useEmojiFont(need: boolean): string | null {
  const [css, setCss] = useState<string | null>(null);
  useEffect(() => {
    if (!need) return;
    let live = true;
    loadCaptionFont(EMOJI_FAMILY, false)
      .then((f) => live && f.google && setCss(f.css))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [need]);
  return need ? css : null;
}

/** The CSS font for a caption font; the fallback until a Google font is ready. */
export function useCaptionFont(family: string, bold: boolean): CssFont {
  const [font, setFont] = useState<CssFont>(() => (isSystemFont(family) ? system(family) : system(FALLBACK)));
  useEffect(() => {
    let live = true;
    if (isSystemFont(family)) {
      setFont(system(family));
      return;
    }
    loadCaptionFont(family, bold)
      .then((f) => live && setFont(f))
      .catch(() => live && setFont(system(FALLBACK)));
    return () => {
      live = false;
    };
  }, [family, bold]);
  return font;
}
