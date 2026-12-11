import type { SafeArea } from "../lib/safeAreas";

/** Miniature app UI over the safe-area zones so the user sees what actually covers the clip. */
export default function SafeAreaOverlay({ safeArea, k }: { safeArea: SafeArea; k: number }) {
  return (
    <div className={`pv-safe pv-safe-${safeArea.id}`} aria-hidden="true">
      {safeArea.zones.map((z) => (
        <div key={z.kind} className="pv-safe-zone" style={{ left: z.x * k, top: z.y * k, width: z.w * k, height: z.h * k }} />
      ))}
      {safeArea.id === "tiktok" && <TikTokChrome />}
      {safeArea.id === "reels" && <ReelsChrome />}
      {safeArea.id === "shorts" && <ShortsChrome />}
    </div>
  );
}

function StatusBar() {
  return (
    <div className="sa-status">
      <span>6:12</span>
      <span className="sa-status-icons">
        <Signal />
        <Wifi />
        <span className="sa-batt">50</span>
      </span>
    </div>
  );
}

function TikTokChrome() {
  return (
    <>
      <div className="sa-top sa-tiktok-top">
        <StatusBar />
        <div className="sa-tiktok-tabs">
          <span className="sa-live-badge">LIVE</span>
          <span className="sa-dim">Following</span>
          <span className="sa-dim">Shop</span>
          <span className="sa-active">For You</span>
          <Search />
        </div>
      </div>

      <div className="sa-side sa-tiktok-side">
        <div className="sa-tt-avatar">
          <div className="sa-circle" />
          <span className="sa-tt-plus">+</span>
        </div>
        <Action icon={<Heart filled />} label="59" />
        <Action icon={<Comment filled />} label="Add 1st" />
        <Action icon={<Bookmark filled />} label="5" />
        <Action icon={<Share filled />} label="5" />
        <div className="sa-disc" />
      </div>

      <div className="sa-bottom sa-tiktok-bottom">
        <div className="sa-tt-comment-pill">si los jueves son totalmente</div>
        <div className="sa-tt-creator">@creator</div>
        <div className="sa-cap-line">Clip caption &amp; description text…</div>
        <div className="sa-cap-dim">See translation</div>
      </div>
    </>
  );
}

function ReelsChrome() {
  return (
    <>
      <div className="sa-top sa-reels-top">
        <StatusBar />
        <div className="sa-reels-nav">
          <ChevronLeft />
          <div className="sa-reels-title">
            <span className="sa-active-plain">Reels</span>
            <span className="sa-dim">Friends</span>
            <span className="sa-mini-avatars">
              <i />
              <i />
              <i />
            </span>
          </div>
          <Sliders />
        </div>
      </div>

      <div className="sa-side sa-reels-side">
        <Action icon={<Heart />} label="102" />
        <Action icon={<Comment />} />
        <Action icon={<Repost />} label="2" />
        <Action icon={<Plane />} label="4" />
        <Action icon={<Bookmark />} label="22" />
        <span className="sa-eq">=</span>
      </div>

      <div className="sa-bottom sa-reels-bottom">
        <div className="sa-user-row">
          <span className="sa-avatar-sm sa-ig-ring" />
          <span className="sa-user-name">creator</span>
        </div>
        <div className="sa-cap-line">
          Clip caption goes here… <span className="sa-dim">more</span>
        </div>
      </div>
    </>
  );
}

function ShortsChrome() {
  return (
    <>
      <div className="sa-top sa-shorts-top">
        <ChevronLeft />
        <span className="sa-shorts-actions">
          <Search />
          <Dots />
        </span>
      </div>

      <div className="sa-side sa-shorts-side">
        <Action icon={<Heart />} label="42K" />
        <Action icon={<Comment />} label="2,078" />
        <Action icon={<Bookmark />} label="Save" />
        <Action icon={<Share />} label="Share" />
        <Action icon={<Remix />} label="Remix" />
        <div className="sa-yt-thumb" />
      </div>

      <div className="sa-bottom sa-shorts-bottom">
        <div className="sa-user-row">
          <span className="sa-avatar-sm" />
          <span className="sa-user-name">@creator</span>
          <span className="sa-sub-btn">Subscribe</span>
        </div>
        <div className="sa-cap-line">Clip title &amp; #hashtags…</div>
        <div className="sa-yt-sound">▶ Original sound</div>
      </div>
    </>
  );
}

function Action({ icon, label }: { icon: React.ReactNode; label?: string }) {
  return (
    <div className="sa-action">
      {icon}
      {label && <span>{label}</span>}
    </div>
  );
}

/* Minimal crisp 24×24 icons */
const Svg = ({ children }: { children: React.ReactNode }) => (
  <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
    {children}
  </svg>
);

const Heart = ({ filled }: { filled?: boolean }) => (
  <svg viewBox="0 0 24 24" width="14" height="14" fill={filled ? "currentColor" : "none"} stroke="currentColor" strokeWidth="2">
    <path d="M12 21s-7-4.5-9.3-8.7C1 8.8 3 5 6.8 5c2.1 0 3.7 1.1 5.2 2.8C13.5 6.1 15.1 5 17.2 5 21 5 23 8.8 21.3 12.3 19 16.5 12 21 12 21z" />
  </svg>
);

const Comment = ({ filled }: { filled?: boolean }) => (
  <svg viewBox="0 0 24 24" width="14" height="14" fill={filled ? "currentColor" : "none"} stroke="currentColor" strokeWidth="2">
    <path d="M21 11.5a8.5 8.5 0 0 1-8.5 8.5 8.7 8.7 0 0 1-3.8-.9L3 21l1.9-5.7A8.5 8.5 0 1 1 21 11.5z" />
  </svg>
);

const Bookmark = ({ filled }: { filled?: boolean }) => (
  <svg viewBox="0 0 24 24" width="13" height="13" fill={filled ? "currentColor" : "none"} stroke="currentColor" strokeWidth="2">
    <path d="M6 3h12v18l-6-4-6 4V3z" />
  </svg>
);

const Share = ({ filled }: { filled?: boolean }) => (
  <svg viewBox="0 0 24 24" width="14" height="14" fill={filled ? "currentColor" : "none"} stroke="currentColor" strokeWidth="2" strokeLinejoin="round">
    <path d="M14 5l7 7-7 7v-4c-5 0-8.5 1.6-11 5 1-5 4-10 11-11V5z" />
  </svg>
);

const Plane = () => (
  <Svg>
    <path d="M22 2L11 13" />
    <path d="M22 2l-7 20-4-9-9-4 20-7z" />
  </Svg>
);

const Repost = () => (
  <Svg>
    <path d="M17 2l4 4-4 4" />
    <path d="M3 11V9a4 4 0 0 1 4-4h14" />
    <path d="M7 22l-4-4 4-4" />
    <path d="M21 13v2a4 4 0 0 1-4 4H3" />
  </Svg>
);

const Remix = () => (
  <Svg>
    <path d="M21 12a9 9 0 0 0-15.5-6.3L3 8" />
    <path d="M3 3v5h5" />
    <path d="M3 12a9 9 0 0 0 15.5 6.3L21 16" />
    <path d="M21 21v-5h-5" />
  </Svg>
);

const Search = () => (
  <Svg>
    <circle cx="11" cy="11" r="7" />
    <path d="M21 21l-4.3-4.3" />
  </Svg>
);

const ChevronLeft = () => (
  <Svg>
    <path d="M15 18l-6-6 6-6" />
  </Svg>
);

const Dots = () => (
  <Svg>
    <circle cx="5" cy="12" r="1.5" fill="currentColor" />
    <circle cx="12" cy="12" r="1.5" fill="currentColor" />
    <circle cx="19" cy="12" r="1.5" fill="currentColor" />
  </Svg>
);

const Sliders = () => (
  <Svg>
    <path d="M4 8h16M4 16h16" />
    <circle cx="9" cy="8" r="2" fill="currentColor" />
    <circle cx="15" cy="16" r="2" fill="currentColor" />
  </Svg>
);

const Signal = () => (
  <svg viewBox="0 0 16 10" width="10" height="7" fill="currentColor">
    <rect x="0" y="7" width="2.5" height="3" rx="0.5" />
    <rect x="4" y="5" width="2.5" height="5" rx="0.5" />
    <rect x="8" y="2.5" width="2.5" height="7.5" rx="0.5" />
    <rect x="12" y="0" width="2.5" height="10" rx="0.5" opacity="0.35" />
  </svg>
);

const Wifi = () => (
  <svg viewBox="0 0 16 12" width="10" height="8" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round">
    <path d="M1.5 4.5a9.5 9.5 0 0 1 13 0" />
    <path d="M4.2 7.2a5.8 5.8 0 0 1 7.6 0" />
    <circle cx="8" cy="10" r="1" fill="currentColor" stroke="none" />
  </svg>
);
