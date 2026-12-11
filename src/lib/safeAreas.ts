// Where each app's own buttons and text cover a vertical clip, in clip pixels
// (1080×1920), for the Look preview's safe-area overlay. Measured from
// iPhone 13 Pro Max captures of TikTok, Reels and Shorts; apps move things
// between versions and phones with other aspect ratios show a little more or less.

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
  // Status bar + LIVE / Following / For You / search; right-side avatar,
  // heart, comment, save, share and sound disc; bottom creator + caption.
  { id: "tiktok", name: "TikTok", zones: [top(210), side(150, 880, 1420), bottom(1420)] },
  // Status bar + Reels / Friends header; right-side heart, comment, repost,
  // share, save and menu; bottom avatar, username and caption.
  { id: "reels", name: "Reels", zones: [top(200), side(140, 940, 1580), bottom(1580)] },
  // Back, search and menu; right-side heart, comment, save, share, remix and
  // channel thumb; bottom @channel + Subscribe, title and sound pill.
  { id: "shorts", name: "Shorts", zones: [top(120), side(150, 960, 1520), bottom(1520)] },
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
