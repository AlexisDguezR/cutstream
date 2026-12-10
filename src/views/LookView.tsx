import { useEffect, useMemo, useState } from "react";
import { api, Job, Settings } from "../lib/api";
import { toast } from "../lib/toast";
import LayoutEditor from "./LayoutEditor";

interface Props {
  settings: Settings;
  /** Every job, newest first. */
  jobs: Job[];
}

/** Jobs whose stream can give a frame: their moments are found. */
const READY: Job["status"][] = ["review", "rendering"];

/** Shown in the preview when there are no moments to take a caption from. */
const SAMPLE_CAPTION = "esto está brutal";

/**
 * How clips look: captions for every clip, and the layout and call to
 * action new clips from each channel start with.
 */
export default function LookView({ settings, jobs }: Props) {
  // Channels with jobs (newest first), then ones with only a saved layout.
  const channels = useMemo(() => {
    const seen = new Map<string, string>();
    for (const j of jobs) {
      const name = j.channel?.trim() ?? "";
      if (!seen.has(name.toLowerCase())) seen.set(name.toLowerCase(), name);
    }
    for (const key of Object.keys(settings.layouts)) {
      if (!seen.has(key)) seen.set(key, key);
    }
    if (!seen.has("")) seen.set("", "");
    return [...seen.values()];
  }, [jobs, settings.layouts]);

  const [channel, setChannel] = useState(() => channels[0] ?? "");
  const key = channel.toLowerCase();
  const channelJobs = jobs.filter((j) => (j.channel?.trim() ?? "").toLowerCase() === key);
  const frameJob = channelJobs.find((j) => READY.includes(j.status)) ?? null;

  // Frames from the job's best moments, and its best title as the sample caption.
  const [frameTimes, setFrameTimes] = useState<number[]>([]);
  const [caption, setCaption] = useState(SAMPLE_CAPTION);
  useEffect(() => {
    setFrameTimes([]);
    setCaption(SAMPLE_CAPTION);
    if (!frameJob) return;
    let alive = true;
    api
      .getClips(frameJob.id)
      .then((clips) => {
        if (!alive) return;
        const best = [...clips].sort((a, b) => b.score - a.score);
        setFrameTimes(best.slice(0, 8).map((c) => Math.min(c.start + 3000, c.end)));
        if (best[0]?.title) setCaption(best[0].title);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [frameJob?.id]);

  return (
    <div className="page wide">
      <header className="look-page-head">
        <div>
          <h1>Look</h1>
          <p className="muted">How your clips look. Captions are the same for every clip; layout and call to action are saved per channel.</p>
        </div>
        <label className="look-channel">
          Channel
          <select value={channel} onChange={(e) => setChannel(e.target.value)}>
            {channels.map((c) => (
              <option key={c.toLowerCase()} value={c}>
                {c || "Local video files"}
              </option>
            ))}
          </select>
        </label>
      </header>

      <LayoutEditor
        key={key}
        target={{ kind: "channel", channel, frameJob }}
        frameTimes={frameTimes}
        caption={caption}
        onError={(msg) => toast.error(msg)}
      />
    </div>
  );
}
