// Small display helpers shared by the views.

import { t } from "../i18n";

export function formatBytes(n: number | null): string {
  if (n == null) return "?";
  const units = ["B", "KB", "MB", "GB"];
  let i = 0;
  while (n >= 1024 && i < units.length - 1) {
    n /= 1024;
    i++;
  }
  return `${n.toFixed(i === 0 ? 0 : 1)} ${units[i]}`;
}

export function formatEta(s: number | null): string {
  if (s == null) return "";
  const m = Math.floor(s / 60);
  const h = Math.floor(m / 60);
  if (h > 0) return t().time.leftH(h, m % 60);
  if (m > 0) return t().time.leftM(m, s % 60);
  return t().time.leftS(s);
}

/** 3725000 → "1:02:05", 65000 → "1:05" */
export function formatTime(ms: number): string {
  const total = Math.floor(ms / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const mm = h > 0 ? String(m).padStart(2, "0") : String(m);
  return `${h > 0 ? `${h}:` : ""}${mm}:${String(s).padStart(2, "0")}`;
}

export function languageName(code: string | null): string {
  if (!code) return t().common.unknownLanguage;
  try {
    // In the UI's language; Spanish names are lowercase ("español").
    const name = new Intl.DisplayNames([t().locale], { type: "language" }).of(code) ?? code;
    return name.charAt(0).toUpperCase() + name.slice(1);
  } catch {
    return code;
  }
}

/** 72000 → "1m 12s", 3725000 → "1h 2m" */
export function formatDuration(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (h > 0) return `${h}h ${m}m`;
  if (m > 0) return `${m}m ${s % 60}s`;
  return `${s}s`;
}
