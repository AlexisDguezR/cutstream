import { Job, JobStatus } from "../lib/api";
import { formatDuration } from "../lib/format";
import { describe, Logo, sameUrl, useFeed } from "./ChannelsView";

interface Props {
  channels: string[];
  jobs: Job[];
  statusLabels: Record<JobStatus, string>;
  /** The link currently in the field, to show which one is picked. */
  selected: string;
  onPick: (url: string) => void;
  onOpenJob: (job: Job) => void;
}

/** The newest stream of each saved channel, one click to use. */
export default function LatestStreams({ channels, ...rest }: Props) {
  if (channels.length === 0) return null;
  return (
    <section className="card latest-streams">
      <h2>Your latest streams</h2>
      <ul className="latest-list">
        {channels.map((c) => (
          <ChannelLatest key={c} channel={c} {...rest} />
        ))}
      </ul>
    </section>
  );
}

function ChannelLatest({ channel, jobs, statusLabels, selected, onPick, onOpenJob }: Omit<Props, "channels"> & { channel: string }) {
  const { platform, name } = describe(channel);
  // Same cache as My channels: instant after visiting it.
  const { state } = useFeed(channel, "streams", 0, false);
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
        Couldn't load {name}'s streams.
      </li>
    );
  }
  return (
    <>
      {videos.map((v) => {
        const job = jobs.find((j) => j.source.kind === "url" && sameUrl(j.source.url, v.url));
        const picked = sameUrl(selected, v.url);
        return (
          <li key={v.url}>
            <div
              className={`latest-row ${picked ? "picked" : ""} ${job ? "" : "pickable"}`}
              role={job ? undefined : "button"}
              tabIndex={job ? undefined : 0}
              onClick={() => !job && onPick(v.url)}
              onKeyDown={(e) => !job && (e.key === "Enter" || e.key === " ") && (e.preventDefault(), onPick(v.url))}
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
                    Open
                  </button>
                </span>
              ) : (
                <span className="latest-action hint">{picked ? "Selected" : "Use this"}</span>
              )}
            </div>
          </li>
        );
      })}
    </>
  );
}
