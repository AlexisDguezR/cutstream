import { Layout, TrackKey } from "./api";

/**
 * Where a tracked crop's middle is at `ms` (share of the source's width),
 * as the render moves it: a monotone cubic through the keyframes
 * (Fritsch–Carlson), the same as `tracker::segments` in Rust. Change both
 * together.
 */
export function trackX(keys: TrackKey[], ms: number): number | null {
  const k = [...keys].sort((a, b) => a.at - b.at);
  if (k.length === 0) return null;
  if (ms <= k[0].at) return k[0].x;
  if (ms >= k[k.length - 1].at) return k[k.length - 1].x;
  const n = k.length;
  const h = k.slice(1).map((b, i) => Math.max(b.at - k[i].at, 1));
  const d = k.slice(1).map((b, i) => (b.x - k[i].x) / h[i]);
  const m = new Array<number>(n).fill(0);
  for (let i = 1; i < n - 1; i++) {
    if (d[i - 1] * d[i] > 0) {
      const w1 = 2 * h[i] + h[i - 1];
      const w2 = h[i] + 2 * h[i - 1];
      m[i] = (w1 + w2) / (w1 / d[i - 1] + w2 / d[i]);
    }
  }
  const i = k.findIndex((key) => key.at > ms) - 1;
  const a = k[i].x;
  const b = k[i + 1].x;
  const m0 = m[i] * h[i];
  const m1 = m[i + 1] * h[i];
  const s = (ms - k[i].at) / h[i];
  return a + s * (m0 + s * (3 * (b - a) - 2 * m0 - m1 + s * (2 * (a - b) + m0 + m1)));
}

/**
 * The tracked crop's width as a share of the source's, for a source
 * `frameAspect` wide (w/h): the game part of the 1080×1920 clip filled
 * from it (`layout::filter_tracked`: the whole clip, or Stacked's part
 * under the facecam).
 */
export function cropShare(layout: Layout | null, frameAspect: number): number {
  const OUT_W = 1080;
  const OUT_H = 1920;
  let gameH = OUT_H;
  if (layout?.kind === "stacked") {
    // `even` in layout.rs.
    const camH = Math.max(Math.round((OUT_H * layout.camHeight) / 2) * 2, 2);
    gameH = OUT_H - camH;
  }
  return Math.min(1, OUT_W / gameH / frameAspect);
}
