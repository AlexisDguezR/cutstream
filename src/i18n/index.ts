// The UI language: English or Spanish, from the uiLanguage setting ("auto"
// follows the system: any es-* locale gets Spanish). Components read the
// text with useT(); code outside React (dialogs, toasts) with t().

import { useSyncExternalStore } from "react";
import { en, type Dict } from "./en";
import { es } from "./es";
import { api } from "../lib/api";

export type { Dict } from "./en";
export type Lang = "en" | "es";
export type UiLanguage = "auto" | Lang;

const DICTS: Record<Lang, Dict> = { en, es };

/** The system's language, as far as the UI goes. */
export function systemLanguage(): Lang {
  const first = navigator.languages?.[0] ?? navigator.language ?? "en";
  return first.toLowerCase().startsWith("es") ? "es" : "en";
}

let lang: Lang = systemLanguage();
let synced = false;
document.documentElement.lang = lang;
/** Messages from Rust (errors, progress) follow the UI's language. */
const tellBackend = (l: Lang) => api.setUiLanguage(l).catch(() => {});
const listeners = new Set<() => void>();

/** Switch the UI to this setting's language; every useT() re-renders. */
export function setUiLanguage(setting: UiLanguage | string | undefined) {
  const next: Lang = setting === "en" || setting === "es" ? setting : systemLanguage();
  if (next === lang) {
    if (!synced) {
      synced = true;
      tellBackend(next);
    }
    return;
  }
  synced = true;
  lang = next;
  document.documentElement.lang = next;
  tellBackend(next);
  for (const l of listeners) l();
}

function subscribe(l: () => void) {
  listeners.add(l);
  return () => {
    listeners.delete(l);
  };
}

/** The current language's text, for code outside components. */
export function t(): Dict {
  return DICTS[lang];
}

/** The current language's text; re-renders when the language changes. */
export function useT(): Dict {
  return useSyncExternalStore(subscribe, () => DICTS[lang]);
}

/** Each language's own name, for the language picker. */
export const LANGUAGE_NAMES: Record<Lang, string> = { en: "English", es: "Español" };
