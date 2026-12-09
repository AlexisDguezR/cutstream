import { useEffect, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, Clip, Job, Transcript, Word } from "../lib/api";
import { formatTime } from "../lib/format";
import LayoutEditor from "./LayoutEditor";

interface Props {
  job: Job;
  transcript: Transcript | null;
  onTranscript: (t: Transcript) => void;
  onError: (msg: string) => void;
}

const NUDGES = [-5, -1, 1, 5];

export default function ReviewView({ job, transcript, onTranscript, onError }: Props) {
  // The word being fixed: its start (which identifies it) and the draft.
  const [fixing, setFixing] = useState<{ start: number; original: string; text: string } | null>(null);
  const [clips, setClips] = useState<Clip[] | null>(null);
  const [playing, setPlaying] = useState<string | null>(null);
  const [loading, setLoading] = useState<string | null>(null);
  const [finding, setFinding] = useState(false);
  const [noMore, setNoMore] = useState(false);
  const [position, setPosition] = useState(0);
  const audio = useRef<HTMLAudioElement>(null);
  const saveTimer = useRef<number | undefined>(undefined);
  const flushLayout = useRef<(() => Promise<void>) | null>(null);
  // Kept clips that a render would make or remake.
  const [outdated, setOutdated] = useState<string[] | null>(null);
  const [lookVersion, setLookVersion] = useState(0);

  useEffect(() => {
    if (!clips) return;
    const t = window.setTimeout(() => {
      api.outdatedClips(job.id, clips).then(setOutdated).catch(() => setOutdated(null));
    }, 500);
    return () => window.clearTimeout(t);
  }, [clips, lookVersion, job.id]);

  useEffect(() => {
    api.getClips(job.id).then(setClips).catch((e) => onError(String(e)));
  }, [job.id]);

  // Save edits shortly after the user stops changing things.
  function update(next: Clip[]) {
    setClips(next);
    window.clearTimeout(saveTimer.current);
    saveTimer.current = window.setTimeout(() => {
      api.saveClips(job.id, next).catch((e) => onError(String(e)));
    }, 400);
  }

  function edit(id: string, patch: Partial<Clip>) {
    if (!clips) return;
    update(clips.map((c) => (c.id === id ? { ...c, ...patch } : c)));
  }

  function nudge(clip: Clip, edge: "start" | "end", seconds: number) {
    const duration = job.durationMs ?? Number.MAX_SAFE_INTEGER;
    let { start, end } = clip;
    if (edge === "start") start = Math.min(Math.max(0, start + seconds * 1000), end - 1000);
    else end = Math.max(Math.min(duration, end + seconds * 1000), start + 1000);
    // Changed edges mean the rendered file is out of date.
    edit(clip.id, { start, end, renderedKey: null });
  }

  // The backend cuts a small audio file of exactly this clip (cached), which
  // plays reliably; seeking inside the full multi-hour file does not.
  async function togglePlay(clip: Clip) {
    const el = audio.current;
    if (!el) return;
    if (playing === clip.id) {
      el.pause();
      setPlaying(null);
      return;
    }
    el.pause();
    setPlaying(null);
    setLoading(clip.id);
    try {
      const path = await api.clipPreview(job.id, clip.start, clip.end);
      el.src = convertFileSrc(path);
      setPosition(0);
      await el.play();
      setPlaying(clip.id);
    } catch (e) {
      onError(`Could not play the audio: ${e}`);
    } finally {
      setLoading(null);
    }
  }

  async function render(only?: string[]) {
    if (!clips) return;
    window.clearTimeout(saveTimer.current);
    try {
      await api.saveClips(job.id, clips);
      await flushLayout.current?.();
      await api.renderClips(job.id, only);
    } catch (e) {
      onError(String(e));
    }
  }

  // The button uses the AI chosen in Settings (cloud mode, or local).
  const [aiLabel, setAiLabel] = useState({
    text: "Pick with local AI",
    hint: "Free and private: a model on this computer picks and titles the best moments. Downloads 2.5 GB the first time.",
  });
  useEffect(() => {
    api
      .getSettings()
      .then((s) => {
        if (s.pickMode === "cloud") {
          const name = s.cloudProvider === "anthropic" ? "Claude" : s.openaiModel || "cloud AI";
          setAiLabel({ text: `Pick with ${name}`, hint: `Sends the moments' text to ${name} with your key.` });
        }
      })
      .catch(() => {});
  }, []);

  async function pickWithAi() {
    if (!clips) return;
    window.clearTimeout(saveTimer.current);
    try {
      await api.saveClips(job.id, clips);
      await api.aiPick(job.id);
    } catch (e) {
      onError(String(e));
    }
  }

  async function findMore() {
    if (!clips) return;
    // Save pending edits first so the backend merges with the latest list.
    window.clearTimeout(saveTimer.current);
    setFinding(true);
    try {
      await api.saveClips(job.id, clips);
      const next = await api.moreClips(job.id, 12);
      if (next.length === clips.length) setNoMore(true);
      setClips(next);
    } catch (e) {
      onError(String(e));
    } finally {
      setFinding(false);
    }
  }

  const wordsOf = (clip: Clip): Word[] =>
    transcript?.words.filter((w) => w.start >= clip.start && w.start < clip.end) ?? [];

  async function saveWord(text: string) {
    if (!fixing) return;
    try {
      onTranscript(await api.editWord(job.id, fixing.start, text));
      setLookVersion((v) => v + 1);
    } catch (e) {
      onError(String(e));
    }
    setFixing(null);
  }

  /** Also fix this word in every stream from now on (Settings → word fixes). */
  async function fixEverywhere() {
    if (!fixing || !fixing.text.trim()) return;
    const from = fixing.original.replace(/[.,!?¡¿…]/g, "").trim();
    const to = fixing.text.replace(/[.,!?¡¿…]/g, "").trim();
    try {
      const s = await api.getSettings();
      if (from && to && !s.wordFixes.some((f) => f.from.toLowerCase() === from.toLowerCase())) {
        await api.saveSettings({ ...s, wordFixes: [...s.wordFixes, { from, to }] });
      }
      await saveWord(fixing.text);
    } catch (e) {
      onError(String(e));
    }
  }

  if (!clips) return <p className="muted">Loading moments…</p>;

  const kept = clips.filter((c) => c.keep).length;
  // Until the check answers, assume every kept clip needs rendering.
  const todo = outdated ? outdated.length : kept;
  const rerender = outdated ? clips.filter((c) => c.output && outdated.includes(c.id)).length : 0;
  // Frames for the layout editor come from the best moments.
  const best = [...clips].sort((a, b) => b.score - a.score);
  const frameTimes = best.slice(0, 8).map((c) => Math.min(c.start + 3000, c.end));

  return (
    <>
      <audio
        ref={audio}
        onTimeUpdate={(e) => setPosition(e.currentTarget.currentTime * 1000)}
        onEnded={() => setPlaying(null)}
      />

      <section className="card">
        <div className="row spread">
          <h2>
            {clips.length} moments found · {kept} selected
          </h2>
          <div className="row">
            <span className="hint">
              {clips.some((c) => c.aiNote) ? "AI picks first, then by score." : "Ranked by score."} Play, trim
              and pick the ones to render.
            </span>
            <button onClick={pickWithAi} title={aiLabel.hint}>
              {aiLabel.text}
            </button>
          </div>
        </div>
        {clips.length === 0 && (
          <p className="muted">
            No moments stood out. This happens with very quiet streams; try lowering the minimum clip length or
            adding reaction words in Settings.
          </p>
        )}
      </section>

      {clips.length > 0 && (
        <LayoutEditor
          job={job}
          frameTimes={frameTimes}
          caption={best[0]?.title ?? ""}
          flushRef={flushLayout}
          onSaved={() => setLookVersion((v) => v + 1)}
          onError={onError}
        />
      )}

      {clips.map((clip, i) => {
        const isPlaying = playing === clip.id;
        const length = Math.round((clip.end - clip.start) / 1000);
        const played = isPlaying ? Math.min(100, (position / (clip.end - clip.start)) * 100) : 0;
        return (
          <section key={clip.id} className={`card clip ${clip.keep ? "" : "dropped"}`}>
            <div className="row spread">
              <label className="check">
                <input type="checkbox" checked={clip.keep} onChange={(e) => edit(clip.id, { keep: e.target.checked })} />
                <span>
                  <strong>#{i + 1}</strong>{" "}
                  <span className="muted">
                    {formatTime(clip.start)} – {formatTime(clip.end)} · {length}s
                  </span>
                </span>
              </label>
              <div className="row">
                <span
                  className="score"
                  title="How strongly this moment stands out compared with the best one in the stream (100)."
                >
                  <span className="score-label">Score {clip.score}</span>
                  <span className="score-bar">
                    <span style={{ width: `${clip.score}%` }} />
                  </span>
                </span>
                <button onClick={() => togglePlay(clip)} disabled={loading === clip.id}>
                  {loading === clip.id ? "Loading…" : isPlaying ? "■ Stop" : "▶ Play"}
                </button>
              </div>
            </div>

            {isPlaying && (
              <div className="progress thin">
                <div style={{ width: `${played}%` }} />
              </div>
            )}

            <input
              className="title"
              value={clip.title}
              onChange={(e) => edit(clip.id, { title: e.target.value })}
              aria-label="Clip title"
            />

            <div className="chips">
              {clip.reasons.map((r) => (
                <span key={r} className={`chip ${r === "AI pick" ? "ai" : ""}`}>
                  {r}
                </span>
              ))}
            </div>
            {clip.aiNote && <p className="ai-note">{clip.aiNote}</p>}

            <p className="clip-text">
              {wordsOf(clip).length === 0 && "…"}
              {wordsOf(clip).map((w) =>
                fixing?.start === w.start ? (
                  <input
                    key={w.start}
                    className="word-input"
                    autoFocus
                    value={fixing.text}
                    style={{ width: `${Math.max(4, fixing.text.length + 1)}ch` }}
                    onChange={(e) => setFixing({ ...fixing, text: e.target.value })}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") saveWord(fixing.text);
                      if (e.key === "Escape") setFixing(null);
                    }}
                    aria-label={`Fix "${w.text}"`}
                  />
                ) : (
                  <button
                    key={w.start}
                    className="word"
                    title="Click to fix this word"
                    onClick={() => setFixing({ start: w.start, original: w.text, text: w.text })}
                  >
                    {w.text}
                  </button>
                ),
              )}
            </p>
            {fixing && wordsOf(clip).some((w) => w.start === fixing.start) && (
              <div className="word-fix-bar">
                <span className="hint">Enter to fix · Esc to cancel</span>
                <button className="small-btn" onClick={() => saveWord(fixing.text)}>
                  Fix
                </button>
                <button
                  className="small-btn"
                  onClick={fixEverywhere}
                  title={`Also fix "${fixing.original}" in every stream (Settings → word fixes)`}
                >
                  Fix in every stream
                </button>
                <button className="small-btn danger-text" onClick={() => saveWord("")}>
                  Remove word
                </button>
              </div>
            )}

            {clip.output && (
              <div className="rendered">
                {clip.renderedKey && (
                  // The version in the URL makes the player load a re-rendered file.
                  <video
                    key={clip.renderedKey}
                    className="rendered-video"
                    src={`${convertFileSrc(clip.output)}?v=${clip.renderedKey}`}
                    controls
                    preload="metadata"
                  />
                )}
                <div className="rendered-info">
                  {outdated?.includes(clip.id) ? (
                    <span className="pill warn-pill">Out of date · re-render to apply your changes</span>
                  ) : (
                    clip.renderedKey && <span className="pill ok">Rendered</span>
                  )}
                  <span className="muted small path" title={clip.output}>
                    {clip.output.split(/[\\/]/).pop()}
                  </span>
                  <button onClick={() => revealItemInDir(clip.output!).catch((e) => onError(String(e)))}>
                    Show in Finder
                  </button>
                </div>
              </div>
            )}

            <div className="trim">
              {(["start", "end"] as const).map((edge) => (
                <div key={edge} className="row">
                  <span className="hint trim-label">{edge === "start" ? "Start" : "End"}</span>
                  {NUDGES.slice(0, 2).map((n) => (
                    <button key={n} className="small-btn" onClick={() => nudge(clip, edge, n)}>
                      {n}s
                    </button>
                  ))}
                  <span className="trim-time">{formatTime(clip[edge])}</span>
                  {NUDGES.slice(2).map((n) => (
                    <button key={n} className="small-btn" onClick={() => nudge(clip, edge, n)}>
                      +{n}s
                    </button>
                  ))}
                </div>
              ))}
            </div>

            {clip.keep && outdated?.includes(clip.id) && (
              <div className="clip-actions">
                <button onClick={() => render([clip.id])}>
                  {clip.output ? "Re-render this clip" : "Render this clip"}
                </button>
              </div>
            )}
          </section>
        );
      })}

      {clips.length > 0 && (
        <div className="actions">
          {noMore ? (
            <span className="muted">No more moments stand out in this stream.</span>
          ) : (
            <button onClick={findMore} disabled={finding}>
              {finding ? "Finding…" : "Find 12 more moments"}
            </button>
          )}
        </div>
      )}

      {clips.length > 0 && (
        <div className="render-bar">
          <button className="primary" disabled={kept === 0 || todo === 0} onClick={() => render()}>
            {todo === 0
              ? "All clips are up to date"
              : rerender > 0
                ? `Re-render ${todo} clip${todo === 1 ? "" : "s"} with your changes`
                : `Render ${todo} clip${todo === 1 ? "" : "s"}`}
          </button>
          <span className="muted">
            {kept === 0
              ? "Tick the clips you want."
              : todo === 0
                ? `${kept} clip${kept === 1 ? "" : "s"} rendered with the current layout and captions.`
                : rerender > 0
                  ? `${rerender} already rendered clip${rerender === 1 ? "" : "s"} changed. Up-to-date clips are skipped.`
                  : "Vertical 1080×1920 with captions."}
          </span>
        </div>
      )}
    </>
  );
}
