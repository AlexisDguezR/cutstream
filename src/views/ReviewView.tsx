import { KeyboardEvent, useEffect, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, Clip, cloudName, Job, LANGUAGES, Transcript, TranslationLine, Word } from "../lib/api";
import { toast } from "../lib/toast";
import { confirmIfBusy } from "../lib/busy";
import LayoutEditor from "./LayoutEditor";
import Timeline from "./Timeline";

interface Props {
  job: Job;
  transcript: Transcript | null;
  onTranscript: (t: Transcript) => void;
  onError: (msg: string) => void;
}

type Tab = "clips" | "look";

export default function ReviewView({ job, transcript, onTranscript, onError }: Props) {
  const [tab, setTab] = useState<Tab>("clips");
  const [clips, setClips] = useState<Clip[] | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [finding, setFinding] = useState(false);
  const [noMore, setNoMore] = useState(false);
  const [loudness, setLoudness] = useState<number[] | null>(null);
  // Playback of the selected clip's audio.
  const [playing, setPlaying] = useState<string | null>(null);
  const [loadingAudio, setLoadingAudio] = useState(false);
  const [position, setPosition] = useState(0);
  const audio = useRef<HTMLAudioElement>(null);
  const saveTimer = useRef<number | undefined>(undefined);
  const flushLayout = useRef<(() => Promise<void>) | null>(null);
  // Kept clips that a render would make or remake.
  const [outdated, setOutdated] = useState<string[] | null>(null);
  const [lookVersion, setLookVersion] = useState(0);
  // Translated caption lines by clip id, when captions are in another language.
  const [translations, setTranslations] = useState<Record<string, TranslationLine[]>>({});
  const [captionLang, setCaptionLang] = useState(job.options.subtitleLanguage);
  useEffect(() => setCaptionLang(job.options.subtitleLanguage), [job.options.subtitleLanguage]);
  // Reloaded when a render (which translates) finishes or the language changes.
  useEffect(() => {
    if (job.status !== "review") return;
    api.getTranslations(job.id).then(setTranslations).catch(() => setTranslations({}));
  }, [job.id, job.status, captionLang, transcript]);

  useEffect(() => {
    api
      .getClips(job.id)
      .then((c) => {
        setClips(c);
        setSelected((s) => s ?? c[0]?.id ?? null);
      })
      .catch((e) => onError(String(e)));
    api.getLoudness(job.id).then(setLoudness).catch(() => setLoudness([]));
  }, [job.id]);

  useEffect(() => {
    if (!clips) return;
    const t = window.setTimeout(() => {
      api.outdatedClips(job.id, clips).then(setOutdated).catch(() => setOutdated(null));
    }, 500);
    return () => window.clearTimeout(t);
  }, [clips, lookVersion, job.id]);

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

  function stop() {
    audio.current?.pause();
    setPlaying(null);
  }

  // Selecting another clip stops the one playing.
  useEffect(() => {
    if (playing && playing !== selected) stop();
  }, [selected]);

  function trim(clip: Clip, start: number, end: number) {
    if (playing === clip.id) stop();
    // Changed edges mean the rendered file is out of date.
    edit(clip.id, { start, end, renderedKey: null });
  }

  // The backend cuts a small audio file of exactly this clip (cached), which
  // plays reliably; seeking inside the full multi-hour file does not.
  async function togglePlay(clip: Clip) {
    const el = audio.current;
    if (!el) return;
    if (playing === clip.id) return stop();
    stop();
    setLoadingAudio(true);
    try {
      const path = await api.clipPreview(job.id, clip.start, clip.end);
      el.src = convertFileSrc(path);
      setPosition(0);
      await el.play();
      setPlaying(clip.id);
    } catch (e) {
      onError(`Could not play the audio: ${e}`);
    } finally {
      setLoadingAudio(false);
    }
  }

  async function render(only?: string[]) {
    if (!clips) return;
    if (!(await confirmIfBusy("rendering", job.id))) return;
    window.clearTimeout(saveTimer.current);
    try {
      await api.saveClips(job.id, clips);
      await flushLayout.current?.();
      await api.renderClips(job.id, only);
    } catch (e) {
      onError(String(e));
    }
  }

  // The AI button uses the AI chosen in Settings (cloud mode, or local).
  const [aiIsCloud, setAiIsCloud] = useState(false);
  // The cloud service's name; null for the local model.
  const [aiName, setAiName] = useState<string | null>(null);

  async function changeCaptionLanguage(language: string) {
    const before = captionLang;
    setCaptionLang(language);
    try {
      await api.setCaptionLanguage(job.id, language);
      setLookVersion((v) => v + 1);
    } catch (e) {
      setCaptionLang(before);
      onError(String(e));
    }
  }
  const [aiLabel, setAiLabel] = useState({
    text: "Pick with local AI",
    hint: "Free and private: a model on this computer picks and titles the best moments. Downloads 2.5 GB the first time.",
  });
  useEffect(() => {
    api
      .getSettings()
      .then((s) => {
        setAiIsCloud(s.pickMode === "cloud");
        if (s.pickMode === "cloud") {
          const name = cloudName(s);
          setAiName(name);
          setAiLabel({ text: `Pick with ${name}`, hint: `Sends the moments' text to ${name} with your key.` });
        }
      })
      .catch(() => {});
  }, []);

  async function pickWithAi() {
    if (!clips) return;
    // The local model is heavy; cloud AI barely uses this computer.
    if (!aiIsCloud && !(await confirmIfBusy("the local AI", job.id))) return;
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
      else toast.ok(`Found ${next.length - clips.length} more moments.`);
      setClips(next);
    } catch (e) {
      onError(String(e));
    } finally {
      setFinding(false);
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
  const index = clips.findIndex((c) => c.id === selected);
  const clip = index >= 0 ? clips[index] : null;

  function onListKey(e: KeyboardEvent) {
    if (!clips || (e.key !== "ArrowDown" && e.key !== "ArrowUp")) return;
    e.preventDefault();
    const next = Math.min(clips.length - 1, Math.max(0, index + (e.key === "ArrowDown" ? 1 : -1)));
    setSelected(clips[next].id);
    document.getElementById(`clip-row-${clips[next].id}`)?.scrollIntoView({ block: "nearest" });
  }

  return (
    <>
      <audio
        ref={audio}
        onTimeUpdate={(e) => setPosition(e.currentTarget.currentTime * 1000)}
        onEnded={() => setPlaying(null)}
      />

      <div className="review-head">
        <div className="segmented review-tabs" role="tablist">
          <button role="tab" aria-selected={tab === "clips"} className={tab === "clips" ? "active" : ""} onClick={() => setTab("clips")}>
            Clips · {kept} of {clips.length}
          </button>
          <button role="tab" aria-selected={tab === "look"} className={tab === "look" ? "active" : ""} onClick={() => setTab("look")}>
            Look
          </button>
        </div>
        <span className="hint review-hint">
          {tab === "clips"
            ? clips.some((c) => c.aiNote)
              ? "AI picks first, then by score."
              : "Ranked by score."
            : "Layout, facecam and call to action, for every clip."}
        </span>
        {tab === "clips" && clips.length > 0 && (
          <button onClick={pickWithAi} title={aiLabel.hint}>
            {aiLabel.text}
          </button>
        )}
      </div>

      {/* Kept mounted when hidden, so a pending layout save is never lost. */}
      <div hidden={tab !== "look"}>
        <section className="card caption-language">
          <label>
            Caption language
            <select value={captionLang} onChange={(e) => changeCaptionLanguage(e.target.value)}>
              {LANGUAGES.map((l) => (
                <option key={l.id} value={l.id}>
                  {l.id === "auto" && job.language ? `As spoken (${languageLabel(job.language)})` : l.label}
                </option>
              ))}
            </select>
          </label>
          <span className="hint">
            {translating(job, captionLang)
              ? `Captions are translated when you render, by ${aiName ?? "the free local AI on this computer (downloads 2.5 GB once)"}. Fix any line in the clip's details.`
              : "Captions show what was said."}
          </span>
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
      </div>

      {tab === "clips" && clips.length === 0 && (
        <section className="card">
          <p className="muted">
            No moments stood out. This happens with very quiet streams; try lowering the minimum clip length or
            adding reaction words in Settings.
          </p>
        </section>
      )}

      {tab === "clips" && clips.length > 0 && (
        <div className="review-split">
          <div className="clip-list-col">
            <ul className="clip-list" role="listbox" aria-label="Moments" tabIndex={0} onKeyDown={onListKey}>
              {clips.map((c, i) => {
                const stale = outdated?.includes(c.id) && !!c.output;
                const done = !!c.output && !!c.renderedKey && !stale;
                return (
                  <li
                    key={c.id}
                    id={`clip-row-${c.id}`}
                    role="option"
                    aria-selected={c.id === selected}
                    className={`clip-row ${c.id === selected ? "selected" : ""} ${c.keep ? "" : "dropped"}`}
                    onClick={() => setSelected(c.id)}
                  >
                    <input
                      type="checkbox"
                      checked={c.keep}
                      aria-label={`Keep ${c.title}`}
                      onClick={(e) => e.stopPropagation()}
                      onChange={(e) => edit(c.id, { keep: e.target.checked })}
                    />
                    <div className="clip-row-main">
                      <span className="clip-row-title">
                        <span className="muted">{i + 1}.</span> {c.title}
                      </span>
                      <span className="clip-row-meta">
                        {c.aiNote && <span className="badge ai">AI</span>}
                        <span>{Math.round((c.end - c.start) / 1000)} s</span>
                        <span className="mini-score" title={`Score ${c.score}`}>
                          <span style={{ width: `${c.score}%` }} />
                        </span>
                        {done && <span className="dot-label ok">Rendered</span>}
                        {stale && <span className="dot-label warn">Out of date</span>}
                      </span>
                    </div>
                  </li>
                );
              })}
            </ul>
            <div className="clip-list-foot">
              {noMore ? (
                <span className="hint">No more moments stand out in this stream.</span>
              ) : (
                <button className="small-btn" onClick={findMore} disabled={finding}>
                  {finding ? "Finding…" : "Find 12 more moments"}
                </button>
              )}
            </div>
          </div>

          {clip && (
            <ClipDetail
              key={clip.id}
              job={job}
              clip={clip}
              number={index + 1}
              words={transcript?.words.filter((w) => w.start >= clip.start && w.start < clip.end) ?? []}
              loudness={loudness}
              playing={playing === clip.id}
              loadingAudio={loadingAudio}
              position={position}
              stale={!!outdated?.includes(clip.id)}
              translateTo={translating(job, captionLang) ? captionLang : null}
              translation={translations[clip.id] ?? null}
              onTranslation={(lines) => {
                setTranslations((t) => ({ ...t, [clip.id]: lines }));
                setLookVersion((v) => v + 1);
              }}
              onPlay={() => togglePlay(clip)}
              onEdit={(patch) => edit(clip.id, patch)}
              onTrim={(s, e) => trim(clip, s, e)}
              onRender={() => render([clip.id])}
              onTranscript={(t) => {
                onTranscript(t);
                setLookVersion((v) => v + 1);
              }}
              onError={onError}
            />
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

function languageLabel(code: string): string {
  return LANGUAGES.find((l) => l.id === code)?.label ?? code;
}

/** Captions are translated: a language other than the spoken one is set. */
function translating(job: Job, lang: string): boolean {
  return lang !== "auto" && lang !== "" && lang !== job.language;
}

interface DetailProps {
  job: Job;
  clip: Clip;
  number: number;
  words: Word[];
  loudness: number[] | null;
  playing: boolean;
  loadingAudio: boolean;
  position: number;
  stale: boolean;
  /** The language captions are translated into, or null. */
  translateTo: string | null;
  /** The clip's translated lines, once made. */
  translation: TranslationLine[] | null;
  onTranslation: (lines: TranslationLine[]) => void;
  onPlay: () => void;
  onEdit: (patch: Partial<Clip>) => void;
  onTrim: (start: number, end: number) => void;
  onRender: () => void;
  onTranscript: (t: Transcript) => void;
  onError: (msg: string) => void;
}

/** Everything about the selected clip. */
function ClipDetail(p: DetailProps) {
  const { job, clip } = p;
  const [frame, setFrame] = useState<string | null>(null);
  const [frameFailed, setFrameFailed] = useState(false);
  // The word being fixed: its start (which identifies it) and the draft.
  const [fixing, setFixing] = useState<{ start: number; original: string; text: string } | null>(null);
  // The translated line being fixed: its index and the draft.
  const [fixingLine, setFixingLine] = useState<{ index: number; text: string } | null>(null);

  async function saveLine() {
    if (!fixingLine) return;
    try {
      p.onTranslation(await api.editTranslation(job.id, clip.id, fixingLine.index, fixingLine.text));
    } catch (e) {
      p.onError(String(e));
    }
    setFixingLine(null);
  }

  // A frame of the moment (cached; the same times the layout editor uses).
  useEffect(() => {
    let alive = true;
    api
      .layoutFrame(job.id, Math.min(clip.start + 3000, clip.end))
      .then((path) => alive && setFrame(convertFileSrc(path)))
      .catch(() => alive && setFrameFailed(true));
    return () => {
      alive = false;
    };
  }, [job.id, clip.id]);

  async function saveWord(text: string) {
    if (!fixing) return;
    try {
      p.onTranscript(await api.editWord(job.id, fixing.start, text));
    } catch (e) {
      p.onError(String(e));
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
        toast.ok(`"${from}" will be fixed to "${to}" in every stream.`);
      }
      await saveWord(fixing.text);
    } catch (e) {
      p.onError(String(e));
    }
  }

  const rendered = clip.output && clip.renderedKey;

  return (
    <section className="card clip-detail">
      <div className="clip-media">
        {frame ? (
          <img src={frame} alt="" className="clip-frame" />
        ) : (
          <div className={`clip-frame ${frameFailed ? "empty" : "skeleton-block"}`}>
            {frameFailed && <span className="hint">No preview frame</span>}
          </div>
        )}
        <button className="play-btn" onClick={p.onPlay} disabled={p.loadingAudio} aria-label={p.playing ? "Stop" : "Play"}>
          {p.loadingAudio ? "…" : p.playing ? "■" : "▶"}
        </button>
      </div>

      <Timeline
        start={clip.start}
        end={clip.end}
        durationMs={job.durationMs ?? clip.end + 60_000}
        loudness={p.loudness}
        playhead={p.playing ? p.position : null}
        onChange={p.onTrim}
      />

      <div className="row spread">
        <label className="check">
          <input type="checkbox" checked={clip.keep} onChange={(e) => p.onEdit({ keep: e.target.checked })} />
          Keep clip {p.number}
        </label>
        <span className="score" title="How strongly this moment stands out compared with the best one in the stream (100).">
          <span className="score-label">Score {clip.score}</span>
          <span className="score-bar">
            <span style={{ width: `${clip.score}%` }} />
          </span>
        </span>
      </div>

      <input
        className="title"
        value={clip.title}
        onChange={(e) => p.onEdit({ title: e.target.value })}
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
        {p.words.length === 0 && "…"}
        {p.words.map((w) =>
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
      {fixing && (
        <div className="word-fix-bar">
          <span className="hint">Enter to fix · Esc to cancel</span>
          <button className="small-btn" onClick={() => saveWord(fixing.text)}>
            Fix
          </button>
          <button className="small-btn" onClick={fixEverywhere} title={`Also fix "${fixing.original}" in every stream`}>
            Fix in every stream
          </button>
          <button className="small-btn danger-text" onClick={() => saveWord("")}>
            Remove word
          </button>
        </div>
      )}
      {!fixing && p.words.length > 0 && <span className="hint">Click a word to fix it.</span>}

      {p.translateTo && (
        <div className="translation">
          <span className="field-label">{languageLabel(p.translateTo)} captions</span>
          {p.translation ? (
            <ol className="translation-lines">
              {p.translation.map((l, i) => (
                <li key={`${l.start}-${i}`} title={l.source}>
                  {fixingLine?.index === i ? (
                    <input
                      autoFocus
                      value={fixingLine.text}
                      onChange={(e) => setFixingLine({ index: i, text: e.target.value })}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") saveLine();
                        if (e.key === "Escape") setFixingLine(null);
                      }}
                      aria-label={`Fix the translation of "${l.source}"`}
                    />
                  ) : (
                    <button className={`line ${l.text ? "" : "removed"}`} onClick={() => setFixingLine({ index: i, text: l.text })}>
                      {l.text || "(no caption)"}
                    </button>
                  )}
                </li>
              ))}
            </ol>
          ) : (
            <span className="hint">Translated when you render this clip.</span>
          )}
          {p.translation && !fixingLine && (
            <span className="hint">Click a line to fix it; hover to see what was said. Empty removes it.</span>
          )}
        </div>
      )}

      {(rendered || (clip.keep && p.stale)) && (
        <div className="rendered">
          {rendered && (
            // The version in the URL makes the player load a re-rendered file.
            <video
              key={clip.renderedKey}
              className="rendered-video"
              src={`${convertFileSrc(clip.output!)}?v=${clip.renderedKey}#t=0.5`}
              controls
              preload="metadata"
            />
          )}
          <div className="rendered-info">
            {p.stale && clip.output ? (
              <span className="pill warn-pill">Out of date · re-render to apply your changes</span>
            ) : (
              rendered && <span className="pill ok">Rendered</span>
            )}
            {clip.output && (
              <span className="muted small path" title={clip.output}>
                {clip.output.split(/[\\/]/).pop()}
              </span>
            )}
            <div className="row">
              {clip.keep && p.stale && (
                <button className="primary" onClick={p.onRender}>
                  {clip.output ? "Re-render this clip" : "Render this clip"}
                </button>
              )}
              {clip.output && (
                <button onClick={() => revealItemInDir(clip.output!).catch((e) => p.onError(String(e)))}>
                  Show in Finder
                </button>
              )}
            </div>
          </div>
        </div>
      )}
    </section>
  );
}
