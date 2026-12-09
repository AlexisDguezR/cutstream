import { useEffect, useState } from "react";
import { api, ChannelFeed, Job, JobStatus } from "../lib/api";
import { formatDuration } from "../lib/format";
import { PLATFORMS } from "../lib/platforms";

interface Props {
  channels: string[];
  onChannels: (channels: string[]) => void;
  /** Jobs already made, to mark streams that have clips. */
  jobs: Job[];
  statusLabels: Record<JobStatus, string>;
  onMakeClips: (url: string) => void;
  onOpenJob: (job: Job) => void;
}

type Tab = "streams" | "videos";
interface FeedState {
  loading: boolean;
  error?: string;
  feed?: ChannelFeed;
}

/** "https://www.twitch.tv/name" → platform and display name. */
function describe(channel: string) {
  const platform = PLATFORMS.find((p) =>
    channel.includes(p.id === "youtube" ? "youtube.com" : p.id === "x" ? "x.com" : `${p.id}.`),
  );
  const name = decodeURIComponent(channel.split("/").filter(Boolean).pop() ?? channel);
  return { platform, name };
}

/** Same video, whatever the link's form. */
const sameUrl = (a: string, b: string) => {
  const n = (u: string) => u.replace(/^https?:\/\/(www\.|m\.)?/, "").replace(/\/$/, "").toLowerCase();
  return n(a) === n(b);
};

export default function ChannelsView({ channels, onChannels, jobs, statusLabels, onMakeClips, onOpenJob }: Props) {
  const [input, setInput] = useState("");
  const [adding, setAdding] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [feeds, setFeeds] = useState<Record<string, FeedState>>({});
  const [tabs, setTabs] = useState<Record<string, Tab>>({});

  function load(channel: string, tab: Tab = tabs[channel] ?? "streams") {
    setFeeds((f) => ({ ...f, [channel]: { ...f[channel], loading: true, error: undefined } }));
    api
      .channelVideos(channel, tab)
      .then((feed) => {
        setFeeds((f) => ({ ...f, [channel]: { loading: false, feed } }));
        // YouTube falls back to Videos when a channel has no streams.
        if (feed.tab) setTabs((t) => ({ ...t, [channel]: feed.tab as Tab }));
      })
      .catch((e) => setFeeds((f) => ({ ...f, [channel]: { loading: false, error: String(e) } })));
  }

  useEffect(() => {
    channels.filter((c) => !feeds[c]).forEach((c) => load(c));
  }, [channels]);

  async function add() {
    setAdding(true);
    setError(null);
    try {
      onChannels(await api.addChannel(input));
      setInput("");
    } catch (e) {
      setError(String(e));
    } finally {
      setAdding(false);
    }
  }

  async function remove(channel: string) {
    try {
      onChannels(await api.removeChannel(channel));
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <div className="page">
      <header>
        <h1>My channels</h1>
        <p className="muted">Your recent streams, ready to clip. No login: Clipper reads the public video list.</p>
      </header>

      {error && <div className="banner error">{error}</div>}

      <section className="card">
        <h2>Add a channel</h2>
        <div className="row">
          <input
            placeholder="twitch.tv/yourname  ·  youtube.com/@yourname  ·  kick.com/yourname"
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && input.trim() && add()}
          />
          <button className="primary" disabled={!input.trim() || adding} onClick={add}>
            {adding ? "Adding…" : "Add"}
          </button>
        </div>
      </section>

      {channels.length === 0 && (
        <p className="muted">Add your channel to see your latest streams here.</p>
      )}

      {channels.map((channel) => {
        const { platform, name } = describe(channel);
        const state = feeds[channel];
        const tab = tabs[channel] ?? "streams";
        const isYouTube = channel.includes("youtube.com");
        return (
          <section key={channel} className="card">
            <div className="row spread">
              <div className="channel-name">
                {platform && (
                  <svg viewBox="0 0 24 24" width={18} height={18} aria-hidden="true">
                    <path d={platform.path} fill={platform.color === "#000000" ? "currentColor" : platform.color} />
                  </svg>
                )}
                <h2>{name}</h2>
              </div>
              <div className="row">
                {isYouTube && (
                  <div className="segmented" aria-label="Show">
                    {(["streams", "videos"] as const).map((t) => (
                      <button
                        key={t}
                        className={tab === t ? "active" : ""}
                        onClick={() => {
                          setTabs((x) => ({ ...x, [channel]: t }));
                          load(channel, t);
                        }}
                      >
                        {t === "streams" ? "Streams" : "Videos"}
                      </button>
                    ))}
                  </div>
                )}
                <button disabled={state?.loading} onClick={() => load(channel)}>
                  {state?.loading ? "Loading…" : "Refresh"}
                </button>
                <button className="link-btn" onClick={() => remove(channel)}>
                  Remove
                </button>
              </div>
            </div>

            {state?.error && <p className="warn-text small">{state.error}</p>}
            {state?.loading && !state.feed && <p className="muted">Loading the latest videos…</p>}
            {state?.feed && state.feed.videos.length === 0 && <p className="muted">No videos yet.</p>}

            {state?.feed && state.feed.videos.length > 0 && (
              <ul className="video-list">
                {state.feed.videos.map((v) => {
                  const job = jobs.find((j) => j.source.kind === "url" && sameUrl(j.source.url, v.url));
                  return (
                    <li key={v.url} className="video-row">
                      {v.thumbnail ? (
                        <img className="video-thumb" src={v.thumbnail} alt="" loading="lazy" />
                      ) : (
                        <div className="video-thumb empty" aria-hidden="true">
                          {v.durationMs ? formatDuration(v.durationMs) : ""}
                        </div>
                      )}
                      <div className="video-info">
                        <span className="video-title clamp2" title={v.title}>
                          {v.title}
                        </span>
                        <span className="hint">
                          {[
                            v.durationMs ? formatDuration(v.durationMs) : null,
                            v.views != null ? `${v.views.toLocaleString()} views` : null,
                            v.timestamp ? new Date(v.timestamp * 1000).toLocaleDateString() : null,
                          ]
                            .filter(Boolean)
                            .join(" · ")}
                        </span>
                      </div>
                      {job ? (
                        <div className="video-action">
                          <span className={`recent-status ${job.status}`}>{statusLabels[job.status]}</span>
                          <button onClick={() => onOpenJob(job)}>Open</button>
                        </div>
                      ) : (
                        <div className="video-action">
                          <button className="primary" onClick={() => onMakeClips(v.url)}>
                            Make clips
                          </button>
                        </div>
                      )}
                    </li>
                  );
                })}
              </ul>
            )}
          </section>
        );
      })}
    </div>
  );
}
