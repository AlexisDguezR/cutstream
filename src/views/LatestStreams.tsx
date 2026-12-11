import { useEffect, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Job, JobStatus } from "../lib/api";
import { toast } from "../lib/toast";
import { formatDuration } from "../lib/format";
import { describe, Logo, sameUrl, useFeed } from "./ChannelsView";
import { useT } from "../i18n";

interface Props {
  channels: string[];
  jobs: Job[];
  statusLabels: Record<JobStatus, string>;
  /** The stream being started, if any. */
  starting: string | null;
  disabled: boolean;
  /** Start finding clips in this stream. */
  onPick: (url: string) => void;
  onOpenJob: (job: Job) => void;
}

/** The newest stream of each saved channel: one click starts it. */
export default function LatestStreams({ channels, ...rest }: Props) {
  const text = useT();
  // Bumped by Refresh: every channel asks for its list again.
  const [version, setVersion] = useState(0);
  // Channels whose list is loading right now.
  const [loading, setLoading] = useState<ReadonlySet<string>>(new Set());
  const onLoading = (channel: string, on: boolean) =>
    setLoading((prev) => {
      if (prev.has(channel) === on) return prev;
      const next = new Set(prev);
      if (on) next.add(channel);
      else next.delete(channel);
      return next;
    });
  if (channels.length === 0) return null;
  const busy = channels.some((c) => loading.has(c));
  // Saved Twitch channels' names: their creator dashboard links use them.
  const twitch = [...new Set(channels.map(describe).filter((d) => d.platform?.id === "twitch").map((d) => d.name.toLowerCase()))];
  const open = (url: string) => openUrl(url).catch(toast.error);
  return (
    <section className="card latest-streams">
      <div className="latest-head">
        <h2>{text.latest.title}</h2>
        <button className="small-btn" onClick={() => setVersion((v) => v + 1)} disabled={busy}>
          {busy ? text.common.loading : text.common.refresh}
        </button>
      </div>
      <ul className="latest-list">
        {channels.map((c) => (
          <ChannelLatest key={c} channel={c} version={version} onLoading={onLoading} {...rest} />
        ))}
      </ul>
      <p className="hint latest-note">{text.latest.publishedNote}</p>
      {twitch.length > 0 && (
        <div className="hint latest-note">
          {text.latest.twitchNote}
          {twitch.map((user) => (
            <span key={user} className="latest-links">
              {twitch.length > 1 && <span>{user}:</span>}
              <button className="link-btn" onClick={() => open(`https://dashboard.twitch.tv/u/${user}/settings/stream/stream-settings#vod-settings`)}>
                {text.latest.twitchVodSettings}
              </button>
              <button className="link-btn" onClick={() => open(`https://dashboard.twitch.tv/u/${user}/content/video-producer`)}>
                {text.latest.twitchVideos}
              </button>
            </span>
          ))}
        </div>
      )}
    </section>
  );
}

function ChannelLatest({
  channel,
  version,
  onLoading,
  jobs,
  statusLabels,
  starting,
  disabled,
  onPick,
  onOpenJob,
}: Omit<Props, "channels"> & { channel: string; version: number; onLoading: (channel: string, on: boolean) => void }) {
  const text = useT();
  const { platform, name } = describe(channel);
  // Same cache as My channels: instant after visiting it. Refresh skips it.
  const { state, loading } = useFeed(channel, "streams", version, version > 0);
  useEffect(() => {
    onLoading(channel, loading);
    return () => onLoading(channel, false);
  }, [channel, loading]);
  // Just the newest one from each channel.
  const videos = state?.feed?.videos.slice(0, 1);

  if (!videos) {
    return (
      <>
        {[0].map((i) => (
          <li key={i} className="latest-row" aria-hidden="true">
            <span className="latest-logo" style={{ background: platform?.color }} />
            <span className="latest-info">
              <span className="skeleton" style={{ width: i ? "55%" : "75%" }} />
              <span className="skeleton" style={{ width: "25%" }} />
            </span>
          </li>
        ))}
      </>
    );
  }
  if (state?.error && videos.length === 0) {
    return (
      <li className="latest-row muted small">
        <span className="latest-logo" style={{ background: platform?.color }}>
          <Logo platform={platform} size={14} />
        </span>
        {text.latest.loadFailed(name)}
      </li>
    );
  }
  return (
    <>
      {videos.map((v) => {
        const job = jobs.find((j) => j.source.kind === "url" && sameUrl(j.source.url, v.url));
        const isStarting = starting === v.url;
        const go = () => !job && !disabled && onPick(v.url);
        return (
          <li key={v.url}>
            <div
              className={`latest-row ${isStarting ? "picked" : ""} ${job || disabled ? "" : "pickable"}`}
              role={job ? undefined : "button"}
              tabIndex={job ? undefined : 0}
              aria-disabled={disabled || undefined}
              title={job ? undefined : text.latest.pickTitle}
              onClick={go}
              onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), go())}
            >
              <span className="latest-logo" style={{ background: platform?.color }}>
                <Logo platform={platform} size={14} />
              </span>
              <span className="latest-info">
                <span className="latest-title" title={v.title}>
                  {v.title}
                </span>
                <span className="hint">
                  {name}
                  {v.durationMs ? ` · ${formatDuration(v.durationMs)}` : ""}
                </span>
              </span>
              {job ? (
                <span className="latest-action">
                  <span className={`recent-status ${job.status}`}>{statusLabels[job.status]}</span>
                  <button className="small-btn" onClick={() => onOpenJob(job)}>
                    {text.common.open}
                  </button>
                </span>
              ) : (
                <span className="latest-action latest-go">{isStarting ? text.common.starting : text.latest.go}</span>
              )}
            </div>
          </li>
        );
      })}
    </>
  );
}
