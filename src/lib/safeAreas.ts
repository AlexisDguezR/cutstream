// Where each app's own buttons and text cover a vertical clip, in clip pixels
// (1080×1920), for the Look preview's safe-area overlay. Approximate: measured
// from current apps on a 9:16 phone; they move things between versions and
// phones with other shapes show a little more or less.

export type SafeAreaId = "tiktok" | "reels" | "shorts";

export interface Zone {
  kind: "top" | "side" | "bottom";
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface SafeArea {
  id: SafeAreaId;
  name: string;
  zones: Zone[];
}

const top = (h: number): Zone => ({ kind: "top", x: 0, y: 0, w: 1080, h });
const bottom = (from: number): Zone => ({ kind: "bottom", x: 0, y: from, w: 1080, h: 1920 - from });
/** The column of like/comment/share buttons on the right. */
const side = (w: number, from: number, to: number): Zone => ({ kind: "side", x: 1080 - w, y: from, w, h: to - from });

export const SAFE_AREAS: SafeArea[] = [
  // Following / For You tabs; like, comment, save, share and the sound disc;
  // username, description, sound name and the tab bar.
  { id: "tiktok", name: "TikTok", zones: [top(140), side(140, 760, 1500), bottom(1500)] },
  // Reels header and camera; like, comment, share, more and the audio
  // thumbnail; username, caption, audio and the tab bar.
  { id: "reels", name: "Reels", zones: [top(200), side(130, 1000, 1500), bottom(1500)] },
  // Search and menu; like, dislike, comment, share, remix; title, channel,
  // Subscribe and the tab bar.
  { id: "shorts", name: "Shorts", zones: [top(150), side(140, 860, 1520), bottom(1520)] },
];

/** Whether two boxes (clip pixels) overlap. */
export function overlaps(a: { x: number; y: number; w: number; h: number }, b: { x: number; y: number; w: number; h: number }) {
  return a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
}

const KEY = "cutstream.safeArea";

/** The overlay last picked (kept on this computer only). */
export function savedSafeArea(): SafeAreaId | null {
  const v = localStorage.getItem(KEY);
  return SAFE_AREAS.some((a) => a.id === v) ? (v as SafeAreaId) : null;
}

export function saveSafeArea(id: SafeAreaId | null) {
  if (id) localStorage.setItem(KEY, id);
  else localStorage.removeItem(KEY);
}
