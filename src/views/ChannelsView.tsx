import { useEffect, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { api, ChannelFeed, ChannelVideo, Job, JobStatus } from "../lib/api";
import { formatDuration } from "../lib/format";
import { toast } from "../lib/toast";
import { Platform, PLATFORMS } from "../lib/platforms";
import { useT } from "../i18n";

interface Props {
  channels: string[];
  onChannels: (channels: string[]) => void;
  /** Jobs already made, to mark streams that have clips. */
  jobs: Job[];
  statusLabels: Record<JobStatus, string>;
  onMakeClips: (url: string) => void;
  onOpenJob: (job: Job) => void;
}

export type Tab = "streams" | "videos";

interface Cached {
  feed?: ChannelFeed;
  error?: string;
  at: number;
}

/** Lists stay fresh this long; going back and forth doesn't reload them. */
const FRESH_MS = 5 * 60 * 1000;
/** Shared across visits to the page (cleared when the app restarts). */
const cache = new Map<string, Cached>();
const cacheKey = (channel: string, tab: Tab) => `${channel}|${tab}`;

/** "https://www.twitch.tv/name" → platform and display name. */
export function describe(channel: string): { platform?: Platform; name: string } {
  const host = channel.replace(/^https?:\/\/(www\.)?/, "").split("/")[0];
  const platform = PLATFORMS.find((p) => host.startsWith(p.id === "youtube" ? "youtube.com" : `${p.id}.`));
  const name = decodeURIComponent(channel.split("/").filter(Boolean).pop() ?? channel);
  return { platform, name };
}

/** Same video, whatever the link's form. */
export const sameUrl = (a: string, b: string) => {
  const n = (u: string) => u.replace(/^https?:\/\/(www\.|m\.)?/, "").replace(/\/$/, "").toLowerCase();
  return n(a) === n(b);
};

export function Logo({ platform, size }: { platform?: Platform; size: number }) {
  if (!platform) return null;
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} aria-hidden="true">
      <path d={platform.path} fill="currentColor" />
    </svg>
  );
}

/** Load (or reuse) a channel's list; `force` skips the cache. */
export function useFeed(channel: string | null, tab: Tab, version: number, force: boolean) {
  const [state, setState] = useState<Cached | undefined>(() => (channel ? cache.get(cacheKey(channel, tab)) : undefined));
  const [loading, setLoading] = useState(false);
  useEffect(() => {
    if (!channel) return;
    const key = cacheKey(channel, tab);
    const hit = cache.get(key);
    setState(hit);
    if (hit && !force && Date.now() - hit.at < FRESH_MS) return;
    let alive = true;
    setLoading(true);
    api
      .channelVideos(channel, tab)
      .then((feed) => ({ feed, at: Date.now() }))
      .catch((e) => ({ error: String(e), at: Date.now(), feed: hit?.feed }))
      .then((next: Cached) => {
        cache.set(key, next);
        // YouTube may answer with the other tab; remember it under that one too.
        if (next.feed?.tab && next.feed.tab !== tab) cache.set(cacheKey(channel, next.feed.tab as Tab), next);
        if (alive) setState(next);
      })
      .finally(() => alive && setLoading(false));
    return () => {
      alive = false;
    };
  }, [channel, tab, version]);
  return { state, loading };
}

export default function ChannelsView(props: Props) {
  const [open, setOpen] = useState<string | null>(null);
  // A removed channel can't stay open.
  const current = open && props.channels.includes(open) ? open : null;
  return current ? (
    <ChannelPage {...props} channel={current} onBack={() => setOpen(null)} />
  ) : (
    <Hub {...props} onOpen={setOpen} />
  );
}

/** All channels as cards; click one to see its videos. */
function Hub({ channels, onChannels, onOpen }: Props & { onOpen: (c: string) => void }) {
  const text = useT();
  const [input, setInput] = useState("");
  const [adding, setAdding] = useState(false);
  // The Add channel card, turned into a link field.
  const [open, setOpen] = useState(false);
  const close = () => {
    setOpen(false);
    setInput("");
  };

  async function add() {
    setAdding(true);
    try {
      const next = await api.addChannel(input);
      onChannels(next);
      setInput("");
      setOpen(false);
    } catch (e) {
      toast.error(e);
    } finally {
      setAdding(false);
    }
  }

  return (
    <div className="page">
      <header>
        <h1>{text.nav.channels}</h1>
        <p className="muted">{text.channels.intro}</p>
      </header>

      {channels.length > 0 ? (
        <div className="channel-grid">
          {channels.map((c) => (
            <ChannelCard key={c} channel={c} onOpen={() => onOpen(c)} />
          ))}
          {open ? (
            <div className="channel-card channel-add open">
              <input
                autoFocus
                placeholder={text.channels.linkPlaceholder}
                aria-label={text.channels.addAnother}
                value={input}
                onChange={(e) => setInput(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && input.trim() && !adding) add();
                  if (e.key === "Escape") close();
                }}
              />
              <span className="hint">{text.channels.platforms}</span>
              <span className="channel-add-actions">
                <button className="link-btn" onClick={close}>
                  {text.common.cancel}
                </button>
                <button className="primary small-btn" disabled={!input.trim() || adding} onClick={add}>
                  {adding ? text.common.adding : text.common.add}
                </button>
              </span>
            </div>
          ) : (
            <button className="channel-card channel-add" onClick={() => setOpen(true)}>
              <svg className="channel-add-plus" width="24" height="24" viewBox="0 0 24 24" aria-hidden="true">
                <circle cx="12" cy="12" r="11" fill="none" stroke="currentColor" strokeWidth="1.5" />
                <path d="M12 7.5v9M7.5 12h9" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
              </svg>
              {text.channels.addAnother}
            </button>
          )}
        </div>
      ) : (
        <section className="card">
          <h2>{text.channels.addYours}</h2>
          <div className="row">
            <input
              placeholder={text.common.channelPlaceholder}
              value={input}
              onChange={(e) => setInput(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && input.trim() && !adding && add()}
            />
            <button className="primary" disabled={!input.trim() || adding} onClick={add}>
              {adding ? text.common.adding : text.common.add}
            </button>
          </div>
        </section>
      )}
    </div>
  );
}

/** One channel in the hub: fixed size, so loading never shifts the grid. */
function ChannelCard({ channel, onOpen }: { channel: string; onOpen: () => void }) {
  const c = useT().channels;
  const { platform, name } = describe(channel);
  const { state, loading } = useFeed(channel, "streams", 0, false);
  const latest = state?.feed?.videos[0];
  return (
    <button className="channel-card" onClick={onOpen}>
      <span className="channel-card-head">
        <span className="channel-logo" style={{ background: platform?.color ?? "var(--panel-2)" }}>
          <Logo platform={platform} size={18} />
        </span>
        <span className="channel-card-name">{name}</span>
      </span>
      <span className="hint">
        {platform?.name ?? c.channel}
        {latest ? ` · ${c.latest}` : ""}
      </span>
      {latest ? (
        <span className="channel-card-title" title={latest.title}>
          {latest.title}
        </span>
      ) : state?.error ? (
        <span className="hint">{c.loadFailed}</span>
      ) : loading || !state ? (
        <span className="skeleton" style={{ width: "85%" }} />
      ) : (
        <span className="hint">{c.noVideos}</span>
      )}
    </button>
  );
}

/** One channel's videos. */
function ChannelPage({
  channel,
  onBack,
  onChannels,
  jobs,
  statusLabels,
  onMakeClips,
  onOpenJob,
}: Props & { channel: string; onBack: () => void }) {
  const text = useT();
  const c = text.channels;
  const { platform, name } = describe(channel);
  const isYouTube = platform?.id === "youtube";
  const [tab, setTab] = useState<Tab>("streams");
  const [version, setVersion] = useState(0);
  const [onlyNew, setOnlyNew] = useState(false);
  const { state, loading } = useFeed(channel, tab, version, version > 0);

  // YouTube channels without a streams tab come back as videos.
  useEffect(() => {
    if (state?.feed?.tab && state.feed.tab !== tab) setTab(state.feed.tab as Tab);
  }, [state?.feed?.tab]);

  async function remove() {
    const ok = await ask(c.removeAsk(name), {
      title: c.removeTitle,
      kind: "warning",
      okLabel: text.common.remove,
      cancelLabel: text.common.notNow,
    });
    if (!ok) return;
    try {
      onChannels(await api.removeChannel(channel));
      onBack();
    } catch (e) {
      toast.error(e);
    }
  }

  const jobFor = (v: ChannelVideo) => jobs.find((j) => j.source.kind === "url" && sameUrl(j.source.url, v.url));
  const videos = (state?.feed?.videos ?? []).filter((v) => !onlyNew || !jobFor(v));
  const showSkeleton = !state?.feed && !state?.error;

  return (
    <div className="page">
      <button className="back-link" onClick={onBack}>
        {c.back}
      </button>

      <header className="channel-header">
        <span className="channel-logo large" style={{ background: platform?.color ?? "var(--panel-2)" }}>
          <Logo platform={platform} size={28} />
        </span>
        <div className="channel-title">
          <h1>{name}</h1>
          <span className="muted">{platform?.name ?? c.channel}</span>
        </div>
        <div className="row">
          <button onClick={() => setVersion((v) => v + 1)} disabled={loading}>
            {loading ? text.common.loading : text.common.refresh}
          </button>
          <button className="link-btn" onClick={remove}>
            {text.common.remove}
          </button>
        </div>
      </header>

      <div className="row spread">
        {isYouTube ? (
          <div className="segmented" aria-label={c.show}>
            {(["streams", "videos"] as const).map((t) => (
              <button key={t} className={tab === t ? "active" : ""} onClick={() => setTab(t)}>
                {t === "streams" ? c.streams : c.videos}
              </button>
            ))}
          </div>
        ) : (
          <span className="muted small">{platform?.id === "twitch" ? c.latestBroadcasts : c.latestVideos}</span>
        )}
        <label className="check">
          <input type="checkbox" checked={onlyNew} onChange={(e) => setOnlyNew(e.target.checked)} />
          {c.notClipped}
        </label>
      </div>

      {state?.error && <div className="banner error">{state.error}</div>}

      <section className="card video-card">
        <ul className="video-list">
          {showSkeleton &&
            Array.from({ length: 6 }, (_, i) => (
              <li key={i} className="video-row" aria-hidden="true">
                <div className="video-thumb skeleton-block" />
                <div className="video-info">
                  <span className="skeleton" style={{ width: `${70 - i * 6}%` }} />
                  <span className="skeleton" style={{ width: "30%" }} />
                </div>
                <div className="video-action" />
              </li>
            ))}
          {videos.map((v) => {
            const job = jobFor(v);
            return (
              <li key={v.url} className="video-row">
                {v.thumbnail ? (
                  <img className="video-thumb" src={v.thumbnail} alt="" loading="lazy" />
                ) : (
                  <div className="video-thumb empty" aria-hidden="true">
                    <Logo platform={platform} size={18} />
                  </div>
                )}
                <div className="video-info">
                  <span className="video-title clamp2" title={v.title}>
                    {v.title}
                  </span>
                  <span className="hint">
                    {[
                      v.durationMs ? formatDuration(v.durationMs) : null,
                      v.views != null ? c.views(v.views) : null,
                      v.timestamp ? new Date(v.timestamp * 1000).toLocaleDateString(text.locale) : null,
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  </span>
                </div>
                <div className="video-action">
                  {job ? (
                    <>
                      <span className={`recent-status ${job.status}`}>{statusLabels[job.status]}</span>
                      <button onClick={() => onOpenJob(job)}>{text.common.open}</button>
                    </>
                  ) : (
                    <button className="primary" onClick={() => onMakeClips(v.url)}>
                      {c.makeClips}
                    </button>
                  )}
                </div>
              </li>
            );
          })}
          {state?.feed && videos.length === 0 && (
            <li className="video-empty muted">
              {onlyNew ? c.allClipped : c.noVideosYet}
            </li>
          )}
        </ul>
      </section>
    </div>
  );
}
