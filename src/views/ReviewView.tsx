import { wordFixes } from "../lib/textEdit";
import { KeyboardEvent, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { convertFileSrc } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, CamRect, CaptionStyle, events, Clip, Layout, cloudName, Job, LANGUAGES, Transcript, TranslatedTitle, TranslationLine, Translations, Word } from "../lib/api";
import { toast } from "../lib/toast";
import { cropShare, trackX } from "../lib/track";
import { confirmIfBusy } from "../lib/busy";
import { revealLabel } from "../lib/platform";
import { useDialog } from "../lib/useDialog";
import { Dict, t, useT } from "../i18n";
import CaptionPreview from "./CaptionPreview";
import { CtaOverlay } from "./CtaEditor";
import { HookOverlay } from "./HookEditor";
import LayoutEditor, { ProgressBarOverlay, WatermarkOverlay } from "./LayoutEditor";
import KeyWords from "../components/KeyWords";
import PostText from "./PostText";
import ClipShelf from "./ClipShelf";
import Timeline from "./Timeline";
import { lastSelected } from "../lib/reviewSelection";

interface Props {
  job: Job;
  transcript: Transcript | null;
  onTranscript: (t: Transcript) => void;
  onError: (msg: string) => void;
  /** A render just finished (the shelf of finished clips comes into view). */
  justRendered?: boolean;
  /** Every kept clip is rendered and up to date (the job's last step is done). */
  onAllRendered?: (done: boolean) => void;
}

type Tab = "clips" | "look";

/** The preview shape last picked, and the detail sections left open, kept across clips. */
let prefer916 = true;
const openSections = new Set<string>();

function sectionProps(id: string) {
  return {
    open: openSections.has(id),
    onToggle: (e: React.SyntheticEvent<HTMLDetailsElement>) => {
      if (e.currentTarget.open) openSections.add(id);
      else openSections.delete(id);
    },
  };
}

export default function ReviewView({ job, transcript, onTranscript, onError, justRendered = false, onAllRendered }: Props) {
  const text = useT();
  const rv = text.review;
  const [tab, setTab] = useState<Tab>("clips");
  const [clips, setClips] = useState<Clip[] | null>(null);
  // The latest clips, for actions that run later (Undo in a toast).
  const clipsRef = useRef<Clip[] | null>(null);
  clipsRef.current = clips;
  const [selected, setSelected] = useState<string | null>(() => lastSelected.get(job.id) ?? null);
  const scrolledInitial = useRef(false);
  useEffect(() => {
    if (selected && clips?.some((c) => c.id === selected)) {
      lastSelected.set(job.id, selected);
      if (!scrolledInitial.current) {
        scrolledInitial.current = true;
        requestAnimationFrame(() => document.getElementById(`clip-row-${selected}`)?.scrollIntoView({ block: "nearest" }));
      }
    }
  }, [job.id, selected, clips]);
  const [finding, setFinding] = useState(false);
  const [noMore, setNoMore] = useState(false);
  const [loudness, setLoudness] = useState<number[] | null>(null);
  // Playback of the selected clip's cached video segment (reused by render.rs).
  const [playing, setPlaying] = useState<string | null>(null);
  const [loadingAudio, setLoadingAudio] = useState(false);
  const [position, setPosition] = useState(0);
  const [videoClip, setVideoClip] = useState<{ id: string; start: number; end: number; src: string; offsetMs: number; durationMs: number } | null>(null);
  const videoRef = useRef<HTMLVideoElement>(null);
  const saveTimer = useRef<number | undefined>(undefined);
  const flushLayout = useRef<(() => Promise<void>) | null>(null);
  // Kept clips that a render would make or remake.
  const [outdated, setOutdated] = useState<string[] | null>(null);
  const [lookVersion, setLookVersion] = useState(0);
  // Translated caption lines and hook titles by clip id, when captions are in another language.
  const noTranslations: Translations = { lines: {}, titles: {} };
  const [translations, setTranslations] = useState<Translations>(noTranslations);
  const [captionLang, setCaptionLang] = useState(job.options.subtitleLanguage);
  useEffect(() => setCaptionLang(job.options.subtitleLanguage), [job.options.subtitleLanguage]);
  // Reloaded when a render (which translates) finishes or the language changes.
  useEffect(() => {
    if (job.status !== "review") return;
    api.getTranslations(job.id).then(setTranslations).catch(() => setTranslations(noTranslations));
  }, [job.id, job.status, captionLang, transcript]);

  useEffect(() => {
    api
      .getClips(job.id)
      .then((c) => {
        setClips(c);
        // Back on the clip selected last in this job, if it still exists.
        const last = lastSelected.get(job.id);
        setSelected(last && c.some((x) => x.id === last) ? last : (c[0]?.id ?? null));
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
    videoRef.current?.pause();
    setPlaying(null);
  }

  // Selecting another clip stops the one playing.
  useEffect(() => {
    if (playing && playing !== selected) stop();
  }, [selected]);

  function trim(clip: Clip, start: number, end: number) {
    if (playing === clip.id) stop();
    if (videoClip?.id === clip.id) setVideoClip(null);
    // Changed edges mean the rendered file is out of date.
    edit(clip.id, { start, end, renderedKey: null });
  }

  // Downloads/caches the clip's video segment in sections/ (reused by render.rs),
  // then plays it right in the preview.
  async function togglePlay(clip: Clip) {
    if (playing === clip.id) return stop();
    stop();
    if (videoClip && videoClip.id === clip.id && videoClip.start === clip.start && videoClip.end === clip.end && videoRef.current) {
      const el = videoRef.current;
      el.currentTime = videoClip.offsetMs / 1000;
      setPosition(0);
      await el.play();
      setPlaying(clip.id);
      return;
    }
    setLoadingAudio(true);
    try {
      const v = await api.clipVideo(job.id, clip.start, clip.end);
      setVideoClip({
        id: clip.id,
        start: clip.start,
        end: clip.end,
        src: convertFileSrc(v.path),
        offsetMs: v.offsetMs,
        durationMs: v.durationMs,
      });
      setPosition(0);
      setPlaying(clip.id);
    } catch (e) {
      onError(rv.playFailed(String(e)));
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
  useEffect(() => {
    api
      .getSettings()
      .then((s) => {
        setAiIsCloud(s.pickMode === "cloud");
        if (s.pickMode === "cloud") setAiName(cloudName(s));
      })
      .catch(() => {});
  }, []);
  const aiLabel = aiName
    ? { text: rv.pickCloud(aiName), hint: rv.pickCloudHint(aiName) }
    : { text: rv.pickLocal, hint: rv.pickLocalHint };

  async function pickWithAi() {
    if (!clips) return;
    // The local model is heavy; cloud AI barely uses this computer.
    if (!aiIsCloud && !(await confirmIfBusy("localAi", job.id))) return;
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
      else toast.ok(rv.foundMore(next.length - clips.length));
      setClips(next);
    } catch (e) {
      onError(String(e));
    } finally {
      setFinding(false);
    }
  }

  // Kept clips with an up-to-date rendered file: the shelf, and the last step done.
  const ready = clips && outdated ? clips.filter((c) => c.keep && c.output && c.renderedKey && !outdated.includes(c.id)) : [];
  const allRendered = !!clips && !!outdated && ready.length > 0 && ready.length === clips.filter((c) => c.keep).length;
  useEffect(() => onAllRendered?.(allRendered), [allRendered]);

  const reviewKeyRef = useRef<(e: globalThis.KeyboardEvent) => void>(() => {});
  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => reviewKeyRef.current(e);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  if (!clips) return <p className="muted">{rv.loading}</p>;

  const kept = clips.filter((c) => c.keep).length;
  // Until the check answers, assume every kept clip needs rendering.
  const todo = outdated ? outdated.length : kept;
  const rerender = outdated ? clips.filter((c) => c.output && outdated.includes(c.id)).length : 0;
  // Frames for the layout editor come from the best moments.
  const best = [...clips].sort((a, b) => b.score - a.score);
  const frameTimes = best.slice(0, 8).map((c) => Math.min(c.start + 3000, c.end));
  const index = clips.findIndex((c) => c.id === selected);
  const clip = index >= 0 ? clips[index] : null;

  reviewKeyRef.current = (e) => {
    if (tab !== "clips" || !clips || e.metaKey || e.ctrlKey || e.altKey) return;
    const target = e.target as HTMLElement | null;
    if (target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.tagName === "SELECT" || target.isContentEditable)) return;
    // Not for the clip behind an open window or menu.
    if (document.querySelector('[role="dialog"]') || target?.closest('[role="menu"]')) return;
    if (e.key === " ") {
      // Let focused buttons/tabs activate on Space as expected.
      if (target && (target.tagName === "BUTTON" || target.getAttribute("role") === "listbox")) return;
      if (!clip) return;
      e.preventDefault();
      togglePlay(clip);
    } else if ((e.key === "k" || e.key === "K") && clip) {
      e.preventDefault();
      edit(clip.id, { keep: !clip.keep });
    } else if ((e.key === "x" || e.key === "X") && clip) {
      e.preventDefault();
      edit(clip.id, { keep: false });
    } else if (e.key === "j" || e.key === "J" || e.key === "l" || e.key === "L") {
      e.preventDefault();
      const delta = e.key === "l" || e.key === "L" ? 1 : -1;
      const next = Math.min(clips.length - 1, Math.max(0, index + delta));
      setSelected(clips[next].id);
      document.getElementById(`clip-row-${clips[next].id}`)?.scrollIntoView({ block: "nearest" });
    }
  };

  /** Keep or drop many clips at once. */
  function keepWhere(test: (c: Clip, rank: number) => boolean) {
    if (!clips) return;
    const rank = new Map(best.map((c, i) => [c.id, i]));
    const before = new Map(clips.map((c) => [c.id, c.keep]));
    const next = clips.map((c) => ({ ...c, keep: test(c, rank.get(c.id) ?? 0) }));
    update(next);
    // Every keep decision changed at once: offer the way back.
    toast.ok(rv.bulkKept(next.filter((c) => c.keep).length), {
      label: rv.undo,
      run: () => {
        const now = clipsRef.current;
        if (now) update(now.map((c) => (before.has(c.id) ? { ...c, keep: before.get(c.id)! } : c)));
      },
    });
  }

  function onListKey(e: KeyboardEvent) {
    if (!clips) return;
    // Keys typed into the row's checkbox are the checkbox's own.
    if (e.target !== e.currentTarget) return;
    if (clip && (e.key === " " || e.key === "k" || e.key === "K" || e.key === "x" || e.key === "X")) {
      e.preventDefault();
      if (e.key === " ") togglePlay(clip);
      else edit(clip.id, { keep: e.key === "k" || e.key === "K" ? !clip.keep : false });
      return;
    }
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const next = Math.min(clips.length - 1, Math.max(0, index + (e.key === "ArrowDown" ? 1 : -1)));
    setSelected(clips[next].id);
    document.getElementById(`clip-row-${clips[next].id}`)?.scrollIntoView({ block: "nearest" });
  }

  return (
    <>
      <div className="review-head">
        <div className="segmented review-tabs" role="tablist">
          <button role="tab" aria-selected={tab === "clips"} className={tab === "clips" ? "active" : ""} onClick={() => setTab("clips")}>
            {rv.clipsTab(kept, clips.length)}
          </button>
          <button role="tab" aria-selected={tab === "look"} className={tab === "look" ? "active" : ""} onClick={() => setTab("look")}>
            {text.nav.look}
          </button>
        </div>
        <span className="hint review-hint">
          {tab === "clips"
            ? clips.some((c) => c.aiNote)
              ? rv.aiFirst
              : rv.ranked
            : rv.lookHint}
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
            {text.newJob.captionLanguage}
            <select value={captionLang} onChange={(e) => changeCaptionLanguage(e.target.value)}>
              {LANGUAGES.map((l) => (
                <option key={l.id} value={l.id}>
                  {l.id === "auto" && job.language ? rv.asSpoken(languageLabel(job.language)) : languageLabel(l.id)}
                </option>
              ))}
            </select>
          </label>
          <span className="hint">
            {translating(job, captionLang)
              ? rv.translatedBy(aiName ?? rv.localAiWho)
              : rv.showsSaid}
          </span>
        </section>
        {clips.length > 0 && (
          <LayoutEditor
            target={{ kind: "job", job }}
            frameTimes={frameTimes}
            caption={best[0]?.title ?? ""}
            flushRef={flushLayout}
            onSaved={() => setLookVersion((v) => v + 1)}
            onError={onError}
          />
        )}
      </div>

      {tab === "clips" && ready.length > 0 && (
        <ClipShelf
          jobId={job.id}
          clips={ready}
          justRendered={justRendered}
          onSelect={(id) => {
            setSelected(id);
            document.getElementById(`clip-row-${id}`)?.scrollIntoView({ block: "nearest" });
          }}
          onError={onError}
        />
      )}

      {tab === "clips" && clips.length === 0 && (
        <section className="card">
          <p className="muted">{rv.noMoments}</p>
        </section>
      )}

      {tab === "clips" && clips.length > 0 && (
        <div className="review-split">
          <div className="clip-list-col">
            <div className="bulk-bar">
              <span className="hint">{rv.keep}</span>
              <button className="small-btn" onClick={() => keepWhere(() => true)} disabled={kept === clips.length}>
                {rv.all}
              </button>
              <button
                className="small-btn"
                onClick={() => keepWhere((_, rank) => rank < 5)}
                title={rv.top5Title}
              >
                {rv.top5}
              </button>
              <button className="small-btn" onClick={() => keepWhere(() => false)} disabled={kept === 0}>
                {rv.none}
              </button>
            </div>
            <ul
              className="clip-list"
              role="listbox"
              aria-label={rv.momentsAria}
              aria-activedescendant={clip ? `clip-row-${clip.id}` : undefined}
              tabIndex={0}
              onKeyDown={onListKey}
            >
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
                      aria-label={rv.keepAria(c.title)}
                      onClick={(e) => e.stopPropagation()}
                      onChange={(e) => edit(c.id, { keep: e.target.checked })}
                    />
                    <div className="clip-row-main">
                      <span className="clip-row-title">
                        <span className="muted">{i + 1}.</span> {c.title}
                      </span>
                      <span className="clip-row-meta">
                        {c.aiNote && <span className="badge ai">{rv.aiBadge}</span>}
                        <span>{Math.round((c.end - c.start) / 1000)} s</span>
                        <span className="mini-score" title={rv.score(c.score)}>
                          <span style={{ width: `${c.score}%` }} />
                        </span>
                        {done && <span className="dot-label ok">{rv.rendered}</span>}
                        {stale && <span className="dot-label warn">{rv.outOfDate}</span>}
                      </span>
                    </div>
                  </li>
                );
              })}
            </ul>
            <span className="hint shortcut-hint">
              <kbd>↑</kbd>
              <kbd>↓</kbd> {rv.keyMove} · <kbd>J</kbd>
              <kbd>L</kbd> {rv.keyPrevNext} · <kbd>{rv.keySpace}</kbd> {rv.keyPlay} · <kbd>K</kbd> {rv.keyKeep} · <kbd>X</kbd> {rv.keyDrop}
            </span>
            <div className="clip-list-foot">
              {noMore ? (
                <span className="hint">{rv.noMore}</span>
              ) : (
                <button className="small-btn" onClick={findMore} disabled={finding}>
                  {finding ? rv.finding : rv.findMore}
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
              transcript={transcript?.words ?? []}
              loudness={loudness}
              playing={playing === clip.id}
              loadingAudio={loadingAudio}
              position={position}
              videoClip={videoClip?.id === clip.id ? videoClip : null}
              videoRef={videoRef}
              onStop={stop}
              onPosition={setPosition}
              stale={!!outdated?.includes(clip.id)}
              keptIds={clips.filter((c) => c.keep).map((c) => c.id)}
              aiName={aiName}
              translateTo={translating(job, captionLang) ? captionLang : null}
              translation={translations.lines[clip.id] ?? null}
              onTranslation={(lines) => {
                setTranslations((t) => ({ ...t, lines: { ...t.lines, [clip.id]: lines } }));
                setLookVersion((v) => v + 1);
              }}
              onKeyWords={() => setLookVersion((v) => v + 1)}
              hookTitle={translations.titles[clip.id] ?? null}
              onHookTitle={(title) => {
                setTranslations((t) => ({ ...t, titles: { ...t.titles, [clip.id]: title } }));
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
              ? rv.upToDate
              : rerender > 0
                ? rv.rerender(todo)
                : rv.render(todo)}
          </button>
          <span className="muted">
            {kept === 0
              ? rv.tick
              : todo === 0
                ? rv.renderedAll(kept)
                : rerender > 0
                  ? rv.changed(rerender)
                  : rv.vertical}
          </span>
          {tab === "clips" && (
            <button className="link-btn" onClick={() => setTab("look")}>
              {rv.checkFirst}
            </button>
          )}
        </div>
      )}
    </>
  );
}

function languageLabel(code: string): string {
  return t().captionLanguages[code] ?? LANGUAGES.find((l) => l.id === code)?.label ?? code;
}

/** A clip's reason (saved in English by scoring.rs and ai.rs) in the UI's language. */
function reasonText(reason: string, text: Dict): string {
  const r = text.reasons;
  if (reason === "AI pick") return r.aiPick;
  if (reason === "Exclamations") return r.exclamations;
  if (reason === "Steady talking") return r.steady;
  let m = reason.match(/^Loud reaction \(\+(\d+) dB over normal voice\)$/);
  if (m) return r.loud(m[1]);
  m = reason.match(/^Talking fast \((\d+) words\/min\)$/);
  if (m) return r.fast(m[1]);
  m = reason.match(/^Says (.+)$/);
  if (m) return r.says(m[1]);
  return reason;
}

/** Captions are translated: a language other than the spoken one is set. */
function translating(job: Job, lang: string): boolean {
  return lang !== "auto" && lang !== "" && lang !== job.language;
}

interface DetailProps {
  job: Job;
  clip: Clip;
  number: number;
  /** The whole transcript; the clip shows its own stretch. */
  transcript: Word[];
  loudness: number[] | null;
  playing: boolean;
  loadingAudio: boolean;
  position: number;
  videoClip: { src: string; offsetMs: number; durationMs: number } | null;
  videoRef: React.RefObject<HTMLVideoElement | null>;
  onStop: () => void;
  onPosition: (ms: number) => void;
  stale: boolean;
  keptIds: string[];
  /** The cloud AI's name, or null for the local model (post text). */
  aiName: string | null;
  /** The language captions are translated into, or null. */
  translateTo: string | null;
  /** The clip's translated lines, once made. */
  translation: TranslationLine[] | null;
  onTranslation: (lines: TranslationLine[]) => void;
  /** The clip's title in the captions' language, for the hook, once made. */
  hookTitle: TranslatedTitle | null;
  onHookTitle: (title: TranslatedTitle) => void;
  /** A key word was marked or unmarked. */
  onKeyWords: () => void;
  onPlay: () => void;
  onEdit: (patch: Partial<Clip>) => void;
  onTrim: (start: number, end: number) => void;
  onRender: () => void;
  onTranscript: (t: Transcript) => void;
  onError: (msg: string) => void;
}

/** Why a frame couldn't be made, in a few words. */
function frameReason(error: string): string {
  if (!navigator.onLine) return t().review.noInternet;
  const msg = error.replace(/^(Could not get a frame( of the video)?|No se pudo obtener un cuadro( del video)?): /, "").trim();
  if (/unable to download|getaddrinfo|nodename nor servname|timed out|connection/i.test(msg)) {
    return t().review.cantReach;
  }
  const short = msg.length > 140 ? `${msg.slice(0, 140)}…` : msg;
  return short.endsWith(".") || short.endsWith("…") ? short : `${short}.`;
}

const PV_W = 252;
const PV_H = 448;
const PV_K = PV_W / 1080;

/** Live 9:16 composited preview of the clip with layout, tracking, captions, hook, and bar CTA. */
function ClipPreview916({
  layout,
  captionStyle,
  clip,
  words,
  position,
  frame,
  frameAspect,
  videoClip,
  videoRef,
  playing,
  hookTitle,
  language,
  onStop,
  onPosition,
}: {
  layout: Layout | null;
  captionStyle: CaptionStyle | null;
  clip: Clip;
  words: Word[];
  position: number;
  frame: string | null;
  frameAspect: number;
  videoClip: { src: string; offsetMs: number; durationMs: number } | null;
  videoRef: React.RefObject<HTMLVideoElement | null>;
  playing: boolean;
  hookTitle: string;
  language: string | null;
  onStop: () => void;
  onPosition: (ms: number) => void;
}) {
  const camVideoRef = useRef<HTMLVideoElement | null>(null);
  const [smoothPos, setSmoothPos] = useState(position);
  useEffect(() => {
    if (!playing || !videoClip) {
      setSmoothPos(position);
      return;
    }
    let raf = 0;
    const tick = () => {
      const v = videoRef.current;
      if (v) setSmoothPos(Math.max(0, v.currentTime * 1000 - videoClip.offsetMs));
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [playing, videoClip, position]);
  const livePos = playing && videoClip ? smoothPos : position;
  const cx = trackX(clip.track ?? [], livePos) ?? layout?.gameX ?? 0.5;
  const gameRect = !clip.track?.length ? layout?.game ?? null : null;
  const mainStyle = (boxW: number, boxH: number) =>
    gameRect ? camCropStyle(gameRect) : coverStyle(boxW, boxH, cx);
  const kind = layout?.kind ?? "blur";

  function coverStyle(boxW: number, boxH: number, centerX: number): React.CSSProperties {
    const scaledW = Math.max(boxW, boxH * frameAspect);
    const scaledH = scaledW / frameAspect;
    const maxLeft = Math.max(0, scaledW - boxW);
    const left = -Math.min(Math.max(centerX * scaledW - boxW / 2, 0), maxLeft);
    const top = -(scaledH - boxH) / 2;
    return { position: "absolute", width: scaledW, height: scaledH, left, top, maxWidth: "none", maxHeight: "none" };
  }

  function camCropStyle(cam: CamRect): React.CSSProperties {
    return {
      position: "absolute",
      width: `${(1 / cam.w) * 100}%`,
      height: `${(1 / cam.h) * 100}%`,
      left: `${-(cam.x / cam.w) * 100}%`,
      top: `${-(cam.y / cam.h) * 100}%`,
      maxWidth: "none",
      maxHeight: "none",
    };
  }

  function syncCam(main: HTMLVideoElement) {
    const cam = camVideoRef.current;
    if (!cam) return;
    if (Math.abs(cam.currentTime - main.currentTime) > 0.08) cam.currentTime = main.currentTime;
    if (main.paused && !cam.paused) cam.pause();
    else if (!main.paused && cam.paused) cam.play().catch(() => {});
  }

  const renderMain = (style: React.CSSProperties) =>
    videoClip ? (
      <video
        ref={videoRef}
        key={videoClip.src}
        src={videoClip.src}
        style={style}
        playsInline
        onLoadedMetadata={(e) => {
          e.currentTarget.currentTime = videoClip.offsetMs / 1000;
          if (playing) e.currentTarget.play().catch(() => {});
        }}
        onTimeUpdate={(e) => {
          syncCam(e.currentTarget);
          const rel = e.currentTarget.currentTime * 1000 - videoClip.offsetMs;
          if (rel >= videoClip.durationMs) onStop();
          else onPosition(Math.max(0, rel));
        }}
        onPlay={(e) => syncCam(e.currentTarget)}
        onPause={(e) => syncCam(e.currentTarget)}
        onEnded={onStop}
      />
    ) : frame ? (
      <img src={frame} alt="" style={style} />
    ) : null;

  const renderCam = (cam: CamRect) => {
    const style = camCropStyle(cam);
    return videoClip ? (
      <video
        ref={camVideoRef}
        key={`cam:${videoClip.src}`}
        src={videoClip.src}
        style={style}
        muted
        playsInline
        onLoadedMetadata={(e) => {
          e.currentTarget.currentTime = videoRef.current?.currentTime ?? videoClip.offsetMs / 1000;
          if (playing) e.currentTarget.play().catch(() => {});
        }}
      />
    ) : frame ? (
      <img src={frame} alt="" style={style} />
    ) : null;
  };

  // Active caption chunk at `clip.start + position`.
  let capWords: string[] = [];
  let capActive = -1;
  let capChunk = 0;
  if (clip.showCaptions !== false && captionStyle && words.length > 0) {
    const absMs = clip.start + position;
    const maxW = Math.max(1, captionStyle.maxWords);
    let idx = words.findIndex((w) => absMs >= w.start && absMs <= w.end);
    if (idx < 0) {
      for (let i = words.length - 1; i >= 0; i--) {
        if (words[i].start <= absMs) {
          idx = i;
          break;
        }
      }
    }
    if (idx < 0) idx = 0;
    const chunkStart = Math.floor(idx / maxW) * maxW;
    capChunk = chunkStart;
    const chunk = words.slice(chunkStart, chunkStart + maxW);
    capWords = chunk.map((w) => w.text);
    capActive = playing ? idx - chunkStart : 0;
  }

  let content: React.ReactNode;
  if (kind === "center") {
    content = <div className="pv-layer" style={{ inset: 0, overflow: "hidden" }}>{renderMain(mainStyle(PV_W, PV_H))}</div>;
  } else if (kind === "stacked" && layout) {
    const camH = Math.round(PV_H * layout.camHeight);
    content = (
      <>
        <div className="pv-layer" style={{ top: 0, left: 0, width: PV_W, height: camH, overflow: "hidden" }}>
          {renderCam(layout.cam)}
        </div>
        <div className="pv-layer" style={{ top: camH, left: 0, width: PV_W, height: PV_H - camH, overflow: "hidden" }}>
          {renderMain(mainStyle(PV_W, PV_H - camH))}
        </div>
      </>
    );
  } else if ((kind === "circle" || kind === "rounded") && layout) {
    const size = layout.camSize * 1080;
    const border = layout.border ? layout.borderWidth : 0;
    const outer = size + 2 * border;
    const x = layout.camX * (1080 - outer);
    const y = layout.camY * (1920 - outer);
    const radius = kind === "circle" ? "50%" : `${outer * 0.14 * PV_K}px`;
    const innerRadius = kind === "circle" ? "50%" : `${Math.max(outer * 0.14 - border, 0) * PV_K}px`;
    const fitH = PV_W / frameAspect;
    content = (
      <>
        {layout.background === "center" ? (
          <div className="pv-layer" style={{ inset: 0, overflow: "hidden" }}>{renderMain(mainStyle(PV_W, PV_H))}</div>
        ) : (
          <>
            {frame && <img src={frame} alt="" className="pv-layer pv-blur" style={{ ...coverStyle(PV_W, PV_H, 0.5), objectFit: "cover" }} />}
            <div className="pv-layer" style={{ left: 0, top: (PV_H - fitH) / 2, width: PV_W, height: fitH, overflow: "hidden" }}>
              {renderMain(coverStyle(PV_W, fitH, 0.5))}
            </div>
          </>
        )}
        <div
          className="pv-cam"
          style={{
            left: x * PV_K,
            top: y * PV_K,
            width: outer * PV_K,
            height: outer * PV_K,
            padding: border * PV_K,
            borderRadius: radius,
            background: layout.border ? layout.borderColor : "transparent",
            boxShadow: layout.shadow ? `0 ${14 * PV_K}px ${30 * PV_K}px rgba(0,0,0,0.55)` : "none",
          }}
        >
          <div style={{ position: "relative", width: "100%", height: "100%", overflow: "hidden", borderRadius: innerRadius }}>
            {renderCam(layout.cam)}
          </div>
        </div>
      </>
    );
  } else {
    const fitH = PV_W / frameAspect;
    content = (
      <>
        {frame && <img src={frame} alt="" className="pv-layer pv-blur" style={{ ...coverStyle(PV_W, PV_H, 0.5), objectFit: "cover" }} />}
        <div className="pv-layer" style={{ left: 0, top: (PV_H - fitH) / 2, width: PV_W, height: fitH, overflow: "hidden" }}>
          {renderMain(coverStyle(PV_W, fitH, 0.5))}
        </div>
      </>
    );
  }

  return (
    <div className="clip-preview-916">
      <div className="layout-preview" style={{ width: PV_W, height: PV_H }}>
        {content}
        {captionStyle && capWords.length > 0 && (
          <CaptionPreview key={`c:${capChunk}`} style={captionStyle} words={capWords} active={capActive} k={PV_K} />
        )}
        {layout?.cta.enabled && layout.cta.mode === "bar" && (
          <CtaOverlay cta={layout.cta} language={language} k={PV_K} />
        )}
        {layout?.hook.enabled && captionStyle && position <= layout.hook.seconds * 1000 && (
          <HookOverlay hook={layout.hook} title={hookTitle} captionStyle={captionStyle} k={PV_K} />
        )}
        {layout?.progressBar && (
          <ProgressBarOverlay
            color={layout.progressBarColor}
            fraction={position / Math.max(1, clip.end - clip.start)}
            k={PV_K}
          />
        )}
        {layout?.watermark && (
          <WatermarkOverlay watermark={layout.watermark} k={PV_K} />
        )}
      </div>
    </div>
  );
}

/** Everything about the selected clip. */
function ClipDetail(p: DetailProps) {
  const { job, clip } = p;
  const text = useT();
  const rv = text.review;
  // The edges while one is being dragged, so the text follows them.
  const [dragged, setDragged] = useState<{ start: number; end: number } | null>(null);
  const range = dragged ?? clip;
  const words = useMemo(
    () => p.transcript.filter((w) => w.start >= range.start && w.start < range.end),
    [p.transcript, range.start, range.end],
  );
  const [frame, setFrame] = useState<string | null>(null);
  // Why the frame couldn't be made, if it couldn't; `frameTry` retries.
  const [frameError, setFrameError] = useState<string | null>(null);
  const [frameTry, setFrameTry] = useState(0);
  // The clip's text being fixed by hand (the draft), or null.
  const [draft, setDraft] = useState<string | null>(null);
  const [savingText, setSavingText] = useState(false);
  const clipText = words.map((w) => w.text).join(" ");
  // The translated line being fixed: its index (-1: the hook title) and the draft.
  const [fixingLine, setFixingLine] = useState<{ index: number; text: string } | null>(null);
  const [editingLayout, setEditingLayout] = useState(false);
  const [trackingOpen, setTrackingOpen] = useState(false);
  const [trackBox, setTrackBox] = useState<CamRect>({ x: 0.43, y: 0.4, w: 0.14, h: 0.2 });
  const [trackTime, setTrackTime] = useState(0);
  const [trackFrame, setTrackFrame] = useState<string | null>(null);
  const [trackingBusy, setTrackingBusy] = useState(false);
  const [trackAi, setTrackAi] = useState(false);
  useEffect(() => {
    if (!trackingOpen) return;
    let alive = true;
    const t = window.setTimeout(() => {
      const atMs = Math.min(Math.max(0, Math.round(trackTime)), Math.max(0, clip.end - clip.start));
      api
        .trackFrame(job.id, clip.start, clip.end, atMs)
        .then((path) => alive && setTrackFrame(convertFileSrc(path)))
        .catch(() => {});
    }, 200);
    return () => {
      alive = false;
      window.clearTimeout(t);
    };
  }, [trackingOpen, trackTime, job.id, clip.id, clip.start, clip.end]);
  const [frameAspect, setFrameAspect] = useState(16 / 9);
  const [preview916, setPreview916Raw] = useState(prefer916);
  const setPreview916 = (on: boolean) => {
    prefer916 = on;
    setPreview916Raw(on);
  };
  const [captionStyle, setCaptionStyle] = useState<CaptionStyle | null>(null);
  const [exportingCover, setExportingCover] = useState(false);
  const [retranscribing, setRetranscribing] = useState(false);
  // The job's layout, for the crop strip of clips without their own.
  const [jobLayout, setJobLayout] = useState<Layout | null>(null);
  useEffect(() => {
    if ((!trackingOpen && !preview916) || clip.layout) return;
    let alive = true;
    api
      .getLayout(job.id)
      .then((l) => alive && setJobLayout(l))
      .catch(() => alive && setJobLayout(null));
    return () => {
      alive = false;
    };
  }, [trackingOpen, preview916, job.id, clip.layout]);
  useEffect(() => {
    if (!preview916 || captionStyle) return;
    let alive = true;
    api
      .getSettings()
      .then((s) => alive && setCaptionStyle(s.captionStyle))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [preview916, captionStyle]);
  // Which button is working: drawing-box tracking or following the face.
  const [followingFace, setFollowingFace] = useState(false);
  const [followPercent, setFollowPercent] = useState(0);
  const [trackProgress, setTrackProgress] = useState<{ percent: number; x: number } | null>(null);
  useEffect(() => {
    if (!followingFace) return;
    const off = events.onFollowProgress((e) => {
      if (e.jobId === job.id) setFollowPercent(e.percent);
    });
    return () => {
      off.then((f) => f());
    };
  }, [followingFace, job.id]);
  useEffect(() => {
    if (!trackingBusy || followingFace) {
      setTrackProgress(null);
      return;
    }
    const off = events.onTrackProgress((e) => {
      if (e.jobId === job.id) {
        setTrackProgress({ percent: e.percent, x: e.x });
      }
    });
    return () => {
      off.then((f) => f());
    };
  }, [trackingBusy, followingFace, job.id]);
  const trackDrag = useRef<{ x0: number; y0: number } | null>(null);
  const layoutDialog = useDialog(editingLayout, () => setEditingLayout(false));
  const trackDialog = useDialog(trackingOpen && !!frame, () => !trackingBusy && setTrackingOpen(false));
  // Set by Escape, so the blur that follows doesn't save the draft.
  const cancelLine = useRef(false);

  async function saveLine() {
    if (cancelLine.current) {
      cancelLine.current = false;
      return;
    }
    if (!fixingLine) return;
    try {
      if (fixingLine.index === -1) {
        p.onHookTitle(await api.editTitleTranslation(job.id, clip.id, fixingLine.text));
      } else {
        p.onTranslation(await api.editTranslation(job.id, clip.id, fixingLine.index, fixingLine.text));
      }
    } catch (e) {
      p.onError(String(e));
    }
    setFixingLine(null);
  }

  /** A translated line (index -1: the hook title): click to fix it. */
  function fixable(index: number, source: string, value: string, empty: string) {
    return fixingLine?.index === index ? (
      <input
        autoFocus
        value={fixingLine.text}
        onChange={(e) => setFixingLine({ index, text: e.target.value })}
        // Clicking away saves too, so an edit is never left hanging.
        onBlur={saveLine}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing) return;
          if (e.key === "Enter") e.currentTarget.blur();
          if (e.key === "Escape") {
            cancelLine.current = true;
            setFixingLine(null);
          }
        }}
        aria-label={rv.fixTranslation(source)}
      />
    ) : (
      <button className={`line ${value ? "" : "removed"}`} onClick={() => {
          cancelLine.current = false;
          setFixingLine({ index, text: value });
        }}>
        {value || empty}
      </button>
    );
  }

  // A frame of the moment (cached; the same times the layout editor uses).
  // A link job downloads a few seconds of video for it, so it can fail
  // offline: say why, and try again on click or when the connection is back.
  useEffect(() => {
    let alive = true;
    setFrameError(null);
    api
      .layoutFrame(job.id, Math.min(clip.start + 3000, clip.end))
      .then((path) => {
        if (!alive) return;
        const src = convertFileSrc(path);
        setFrame(src);
        // The source's shape, for the 9:16 preview's crop.
        const img = new Image();
        img.onload = () => alive && img.naturalWidth > 0 && setFrameAspect(img.naturalWidth / img.naturalHeight);
        img.src = src;
      })
      .catch((e) => alive && setFrameError(frameReason(String(e))));
    return () => {
      alive = false;
    };
  }, [job.id, clip.id, frameTry]);
  useEffect(() => {
    if (!frameError) return;
    const retry = () => setFrameTry((n) => n + 1);
    window.addEventListener("online", retry);
    return () => window.removeEventListener("online", retry);
  }, [frameError]);

  // Another clip, another text.
  useEffect(() => setDraft(null), [clip.id]);

  /** Save the fixed text as fixes to the words it changed. */
  async function saveText() {
    if (draft === null) return;
    const edits = wordFixes(words, draft);
    if (edits.length === 0) {
      setDraft(null);
      return;
    }
    setSavingText(true);
    try {
      p.onTranscript(await api.editWords(job.id, edits));
      setDraft(null);
    } catch (e) {
      p.onError(String(e));
    } finally {
      setSavingText(false);
    }
  }

  const rendered = clip.output && clip.renderedKey;

  async function exportCover() {
    setExportingCover(true);
    try {
      const l = clip.layout ?? jobLayout;
      const path = await api.exportCover(job.id, clip.id, !!l?.hook.enabled);
      toast.ok(rv.coverSaved);
      revealItemInDir(path).catch(() => {});
    } catch (e) {
      p.onError(String(e));
    } finally {
      setExportingCover(false);
    }
  }

  return (
    <section className="card clip-detail">
      <div className={`clip-top ${preview916 ? "is-916" : ""}`}>
        <div className="clip-media">
          {(p.videoClip || frame) && (
            <div className="clip-view-toggle segmented" role="group" aria-label={rv.previewShape}>
              <button className={!preview916 ? "active" : ""} onClick={() => setPreview916(false)}>
                16:9
              </button>
              <button className={preview916 ? "active" : ""} onClick={() => setPreview916(true)}>
                9:16
              </button>
            </div>
          )}
          {preview916 && (p.videoClip || frame) ? (
            <ClipPreview916
              layout={clip.layout ?? jobLayout}
              captionStyle={captionStyle}
              clip={clip}
              words={words}
              position={p.position}
              frame={frame}
              frameAspect={frameAspect}
              videoClip={p.videoClip}
              videoRef={p.videoRef}
              playing={p.playing}
              hookTitle={clip.hookText?.trim() || p.hookTitle?.text || clip.title}
              language={p.translateTo ?? job.language}
              onStop={p.onStop}
              onPosition={p.onPosition}
            />
          ) : p.videoClip ? (
            <video
              ref={p.videoRef}
              key={p.videoClip.src}
              src={p.videoClip.src}
              className="clip-frame"
              playsInline
              onLoadedMetadata={(e) => {
                e.currentTarget.currentTime = p.videoClip!.offsetMs / 1000;
                if (p.playing) e.currentTarget.play().catch(() => {});
              }}
              onTimeUpdate={(e) => {
                const rel = e.currentTarget.currentTime * 1000 - p.videoClip!.offsetMs;
                if (rel >= p.videoClip!.durationMs) {
                  p.onStop();
                } else {
                  p.onPosition(Math.max(0, rel));
                }
              }}
              onEnded={p.onStop}
            />
          ) : frame ? (
            <img
              src={frame}
              alt=""
              className="clip-frame"
              onLoad={(e) => {
                const img = e.currentTarget;
                if (img.naturalWidth && img.naturalHeight) setFrameAspect(img.naturalWidth / img.naturalHeight);
              }}
            />
          ) : (
            frameError ? (
              <button className="clip-frame empty" onClick={() => setFrameTry((n) => n + 1)} title={rv.tryAgain}>
                <span className="hint">
                  {rv.noFrame(frameError)}
                  <br />
                  {rv.clickRetry}
                </span>
              </button>
            ) : (
              <div className="clip-frame skeleton-block" />
            )
          )}
          <button className="play-btn" onClick={p.onPlay} disabled={p.loadingAudio} aria-label={p.playing ? rv.stop : rv.play}>
            {p.loadingAudio ? <span className="spinner" aria-hidden="true" /> : p.playing ? "■" : "▶"}
          </button>
        </div>

        <div className="clip-summary">
          <label className="title-field" title={rv.renameTitle}>
            <input
              className="title"
              value={clip.title}
              onChange={(e) => p.onEdit({ title: e.target.value })}
              aria-label={rv.clipTitle}
            />
            <span className="title-pencil" aria-hidden="true">✎</span>
          </label>

          <div className="chips">
            {clip.reasons.map((r) => (
              <span key={r} className={`chip ${r === "AI pick" ? "ai" : ""}`}>
                {reasonText(r, text)}
              </span>
            ))}
          </div>
          {clip.aiNote && <p className="ai-note">{clip.aiNote}</p>}

          <div className="clip-controls">
            <label className="check">
              <input type="checkbox" checked={clip.keep} onChange={(e) => p.onEdit({ keep: e.target.checked })} />
              {rv.keepClip(p.number)}
            </label>
            <button className="small-btn" onClick={() => setEditingLayout(true)}>
              {clip.layout ? `${rv.clipLayoutSet} ✓` : rv.clipLayout}
            </button>
            {clip.layout && (
              <button className="link-btn" onClick={() => p.onEdit({ layout: null, renderedKey: null })}>
                {rv.resetLayout}
              </button>
            )}
            <button className="small-btn" onClick={() => setTrackingOpen(true)} disabled={!frame}>
              {clip.track ? `${rv.tracked(clip.track.length)} ✓` : rv.track}
            </button>
            {clip.track && (
              <button className="link-btn" onClick={() => p.onEdit({ track: null, renderedKey: null })}>
                {rv.clearTrack}
              </button>
            )}
            <label className="check" title={rv.captionsTitle}>
              <input
                type="checkbox"
                checked={clip.showCaptions !== false}
                onChange={(e) => p.onEdit({ showCaptions: e.target.checked, renderedKey: null })}
              />
              {rv.captions}
            </label>
            <label className="check" title={rv.tightenTitle}>
              <input
                type="checkbox"
                checked={!!clip.tightenPauses}
                onChange={(e) => p.onEdit({ tightenPauses: e.target.checked, renderedKey: null })}
              />
              {rv.tighten}
            </label>
            <button className="small-btn" onClick={() => p.onEdit({ coverMs: Math.round(p.position) })} title={rv.coverTitle}>
              {clip.coverMs != null ? `${rv.coverAt((clip.coverMs / 1000).toFixed(1))} ✓` : rv.setCoverHere((p.position / 1000).toFixed(1))}
            </button>
            <button className="small-btn" onClick={exportCover} disabled={exportingCover}>
              {exportingCover ? rv.exporting : rv.exportCover}
            </button>
            <span className="score" title={rv.scoreTitle}>
              <span className="score-label">{rv.score(clip.score)}</span>
              <span className="score-bar">
                <span style={{ width: `${clip.score}%` }} />
              </span>
            </span>
          </div>
        </div>
      </div>

      <Timeline
        start={clip.start}
        end={clip.end}
        durationMs={job.durationMs ?? clip.end + 60_000}
        loudness={p.loudness}
        playhead={p.playing ? p.position : null}
        onChange={p.onTrim}
        onDraft={setDragged}
      />

      {draft === null ? (
        <KeyWords
          jobId={job.id}
          clipId={clip.id}
          words={words}
          translated={!!p.translateTo}
          onChange={p.onKeyWords}
          onError={p.onError}
          plain={<p className="clip-text">{words.length === 0 ? "…" : clipText}</p>}
          actions={
            <>
              {words.length > 0 && (
                <button className="small-btn" onClick={() => setDraft(clipText)} title={rv.editTextTitle}>
                  {rv.editText}
                </button>
              )}
              <button
                className="small-btn"
                disabled={retranscribing}
                title={
                  text.locale.startsWith("es")
                    ? "Vuelve a transcribir solo el audio de este clip para mejorar tiempos o palabras"
                    : "Re-transcribe just this clip's audio slice for tighter word timing"
                }
                onClick={async () => {
                  setRetranscribing(true);
                  try {
                    const next = await api.retranscribeClip(job.id, clip.start, clip.end);
                    p.onTranscript(next);
                    p.onEdit({ renderedKey: null });
                    toast.ok(text.locale.startsWith("es") ? "Clip re-transcrito" : "Clip re-transcribed");
                  } catch (e) {
                    p.onError(String(e));
                  } finally {
                    setRetranscribing(false);
                  }
                }}
              >
                {retranscribing
                  ? text.locale.startsWith("es")
                    ? "Transcribiendo…"
                    : "Transcribing…"
                  : text.locale.startsWith("es")
                    ? "Re-transcribir"
                    : "Re-transcribe"}
              </button>
            </>
          }
        />
      ) : (
        <div className="text-fix">
          <textarea
            autoFocus
            value={draft}
            rows={Math.min(8, Math.max(3, Math.ceil(draft.length / 60)))}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              // Not while typing an accent or other composed character.
              if (e.nativeEvent.isComposing) return;
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                saveText();
              } else if (e.key === "Escape") {
                e.preventDefault();
                setDraft(null);
              }
            }}
            aria-label={rv.clipText}
          />
          <div className="row">
            <button className="primary small-btn" onClick={saveText} disabled={savingText}>
              {savingText ? rv.saving : rv.save}
            </button>
            <button className="small-btn" onClick={() => setDraft(null)} disabled={savingText}>
              {text.job.cancel}
            </button>
            <span className="hint">{rv.enterHint}</span>
          </div>
        </div>
      )}

      {p.translateTo && (
        <details className="clip-section translation" {...sectionProps("translation")}>
          <summary>
            <span>{rv.captionsIn(languageLabel(p.translateTo))}</span>
            <span className="hint">{p.translation ? rv.lines(p.translation.length) : rv.translatedOnRender}</span>
          </summary>
          {p.hookTitle && (
            <div className="translation-hook" title={p.hookTitle.source}>
              <span className="hint">{rv.hookLabel}</span>
              {fixable(-1, p.hookTitle.source, p.hookTitle.text, rv.noHook)}
            </div>
          )}
          {p.translation ? (
            <ol className="translation-lines">
              {p.translation.map((l, i) => (
                <li key={`${l.start}-${i}`} title={l.source}>
                  {fixable(i, l.source, l.text, rv.noCaption)}
                </li>
              ))}
            </ol>
          ) : (
            <span className="hint">{rv.translatedOnRender}</span>
          )}
          {(p.translation || p.hookTitle) && !fixingLine && (
            <span className="hint">{rv.lineHint}</span>
          )}
        </details>
      )}

      <PostText jobId={job.id} clipId={clip.id} keptIds={p.keptIds} aiName={p.aiName} sectionProps={sectionProps("post")} />

      {editingLayout &&
        createPortal(
          <div className="modal-backdrop" onClick={() => setEditingLayout(false)}>
            <div
              ref={layoutDialog}
              className="modal modal-wide card"
              role="dialog"
              aria-modal="true"
              aria-labelledby="clip-layout-title"
              tabIndex={-1}
              onClick={(e) => e.stopPropagation()}
            >
              <div className="row spread">
                <h2 id="clip-layout-title">{rv.layoutTitle(clip.title)}</h2>
                <button className="small-btn" onClick={() => setEditingLayout(false)} aria-label={rv.close}>
                  ×
                </button>
              </div>
              <LayoutEditor
                target={{
                  kind: "clip",
                  job,
                  clip,
                  onSave: (layout) => p.onEdit({ layout, renderedKey: null }),
                  onHookText: (hookText) => p.onEdit({ hookText, renderedKey: null }),
                  onTrack: frame ? () => { setEditingLayout(false); setTrackingOpen(true); } : undefined,
                }}
                frameTimes={[Math.min(clip.start + 3000, clip.end)]}
                caption={clip.title}
                onError={p.onError}
              />
            </div>
          </div>,
          document.body,
        )}

      {trackingOpen &&
        frame &&
        createPortal(
          <div className="modal-backdrop" onClick={() => !trackingBusy && setTrackingOpen(false)}>
          <div
            ref={trackDialog}
            className="modal modal-wide card"
            role="dialog"
            aria-modal="true"
            aria-labelledby="clip-track-title"
            tabIndex={-1}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="row spread">
              <h2 id="clip-track-title">{rv.trackTitle}</h2>
              <button className="small-btn" onClick={() => !trackingBusy && setTrackingOpen(false)} aria-label={rv.close}>
                ×
              </button>
            </div>
            <p className="hint">
              {rv.trackHelp}
            </p>
            <div
              className="track-stage"
              onPointerDown={(e) => {
                const r = e.currentTarget.getBoundingClientRect();
                const x0 = Math.min(Math.max((e.clientX - r.left) / r.width, 0), 1);
                const y0 = Math.min(Math.max((e.clientY - r.top) / r.height, 0), 1);
                e.currentTarget.setPointerCapture(e.pointerId);
                const next = { x: Math.min(Math.max(x0 - 0.07, 0), 0.86), y: Math.min(Math.max(y0 - 0.1, 0), 0.8), w: 0.14, h: 0.2 };
                trackDrag.current = { x0, y0 };
                setTrackBox(next);
              }}
              onPointerMove={(e) => {
                const d = trackDrag.current;
                if (!d) return;
                const r = e.currentTarget.getBoundingClientRect();
                const x1 = Math.min(Math.max((e.clientX - r.left) / r.width, 0), 1);
                const y1 = Math.min(Math.max((e.clientY - r.top) / r.height, 0), 1);
                const w = Math.abs(x1 - d.x0);
                const h = Math.abs(y1 - d.y0);
                if (w > 0.03 && h > 0.03) {
                  setTrackBox({ x: Math.min(d.x0, x1), y: Math.min(d.y0, y1), w, h });
                }
              }}
              onPointerUp={() => {
                if (!trackDrag.current) return;
                trackDrag.current = null;
                if ((clip.track?.length ?? 0) > 0) {
                  const x = Math.min(Math.max(trackBox.x + trackBox.w / 2, 0), 1);
                  const next = (clip.track ?? []).filter((k) => Math.abs(k.at - trackTime) > 400);
                  next.push({ at: Math.round(trackTime), x, manual: true });
                  next.sort((a, b) => a.at - b.at);
                  p.onEdit({ track: next, renderedKey: null });
                }
              }}
            >
              <img
                src={trackFrame ?? frame}
                alt=""
                draggable={false}
                onLoad={(e) => {
                  const { naturalWidth, naturalHeight } = e.currentTarget;
                  if (naturalWidth > 0 && naturalHeight > 0) setFrameAspect(naturalWidth / naturalHeight);
                }}
              />
              {(() => {
                // Show where the crop strip sits at `trackTime`, as wide
                // and moving as the render's.
                const stripW = cropShare(clip.layout ?? jobLayout, frameAspect);
                const cx = trackDrag.current
                  ? trackBox.x + trackBox.w / 2
                  : (trackX(clip.track ?? [], trackTime) ?? trackBox.x + trackBox.w / 2);
                const left = Math.min(Math.max(cx - stripW / 2, 0), 1 - stripW);
                return (
                  <div
                    className="track-crop-strip"
                    style={{ left: `${left * 100}%`, width: `${stripW * 100}%` }}
                  />
                );
              })()}
              <div
                className="track-box"
                style={{
                  left: `${trackBox.x * 100}%`,
                  top: `${trackBox.y * 100}%`,
                  width: `${trackBox.w * 100}%`,
                  height: `${trackBox.h * 100}%`,
                }}
              />
              {trackingBusy && (
                <div className="track-scanning" aria-live="polite">
                  <div className="track-scan-beam" />
                  <span className="track-scan-pill">
                    <span className="spinner" aria-hidden="true" />
                    {followingFace
                      ? text.review.followingFace(followPercent)
                      : text.locale.startsWith("es")
                        ? `Siguiendo personaje… ${trackProgress ? `${trackProgress.percent}%` : ""}`
                        : `Tracking subject… ${trackProgress ? `${trackProgress.percent}%` : ""}`}
                  </span>
                </div>
              )}
            </div>
            {(() => {
              const dur = Math.max(1000, clip.end - clip.start);
              const keys = clip.track ?? [];
              const nearIdx = keys.findIndex((k) => Math.abs(k.at - trackTime) <= 400);
              const pinManual = () => {
                const x = Math.min(Math.max(trackBox.x + trackBox.w / 2, 0), 1);
                const next = keys.filter((k) => Math.abs(k.at - trackTime) > 400);
                next.push({ at: trackTime, x, manual: true });
                next.sort((a, b) => a.at - b.at);
                p.onEdit({ track: next, renderedKey: null });
              };
              const removeNear = () => {
                if (nearIdx < 0) return;
                const next = keys.filter((_, i) => i !== nearIdx);
                p.onEdit({ track: next.length > 0 ? next : null, renderedKey: null });
              };
              return (
                <div className="track-timeline">
                  <div className="track-keys">
                    <input
                      type="range"
                      min={0}
                      max={dur}
                      step={100}
                      value={Math.min(trackTime, dur)}
                      onChange={(e) => {
                        const t = Number(e.target.value);
                        setTrackTime(t);
                        const x = trackX(keys, t);
                        if (x !== null) {
                          setTrackBox((b) => ({ ...b, x: Math.min(Math.max(x - b.w / 2, 0), 1 - b.w) }));
                        }
                      }}
                      aria-label={rv.clipTime}
                    />
                    <div className="track-dots" aria-hidden="true">
                      {keys.map((k, i) => (
                        <button
                          key={`${k.at}-${i}`}
                          type="button"
                          className={`track-dot ${k.manual ? "manual" : ""} ${Math.abs(k.at - trackTime) <= 400 ? "active" : ""}`}
                          style={{ left: `${(k.at / dur) * 100}%` }}
                          onClick={() => {
                            setTrackTime(k.at);
                            setTrackBox((b) => ({ ...b, x: Math.min(Math.max(k.x - b.w / 2, 0), 1 - b.w) }));
                          }}
                          title={`${(k.at / 1000).toFixed(1)}s`}
                        />
                      ))}
                    </div>
                  </div>
                  <div className="row spread">
                    <div className="row">
                      <span className="hint">{(trackTime / 1000).toFixed(1)}s</span>
                      <button type="button" className="small-btn" onClick={pinManual}>
                        {rv.pinPoint}
                      </button>
                      {nearIdx >= 0 && (
                        <button type="button" className="small-btn" onClick={removeNear}>
                          {rv.removePoint}
                        </button>
                      )}
                      {keys.length > 0 && (
                        <button
                          type="button"
                          className="link-btn"
                          onClick={() => p.onEdit({ track: null, renderedKey: null })}
                        >
                          {text.locale.startsWith("es") ? "Borrar todos" : "Clear all"}
                        </button>
                      )}
                    </div>
                    <span className="hint">
                      {keys.length > 0 ? rv.points(keys.length, keys.filter((k) => k.manual).length) : ""}
                    </span>
                  </div>
                </div>
              );
            })()}
            <div className="row spread">
              <span className="hint">
                {rv.trackWorksWith}
              </span>
              <div className="row">
                <button
                  title={text.review.followFaceHint}
                  disabled={trackingBusy}
                  onClick={async () => {
                    setTrackingBusy(true);
                    setFollowingFace(true);
                    setFollowPercent(0);
                    try {
                      const found = await api.followFace(job.id, clip.start, clip.end, clip.track);
                      const tracked = found.keys.filter((k) => !k.manual).length;
                      p.onEdit({ track: found.keys.length > 0 ? found.keys : null, renderedKey: null });
                      if (tracked === 0) toast.info(text.review.noFace);
                      else if (found.overlay) toast.info(text.review.faceIsOverlay);
                      else toast.ok(text.review.followedFace(found.keys.length));
                    } catch (e) {
                      // Cancel ends it with "cancelled": nothing to report.
                      if (String(e) !== "cancelled") p.onError(String(e));
                    } finally {
                      setTrackingBusy(false);
                      setFollowingFace(false);
                    }
                  }}
                >
                  {followingFace ? text.review.followingFace(followPercent) : text.review.followFace}
                </button>
                {followingFace && <button onClick={() => api.cancelJob(job.id)}>{text.job.cancel}</button>}
                <div className="segmented" role="group" aria-label={rv.trackMode} style={{ alignSelf: "center" }}>
                  <button
                    type="button"
                    className={!trackAi ? "active" : ""}
                    disabled={trackingBusy}
                    onClick={() => setTrackAi(false)}
                    title={rv.trackFastTitle}
                  >
                    {rv.trackFast}
                  </button>
                  <button
                    type="button"
                    className={trackAi ? "active" : ""}
                    disabled={trackingBusy}
                    onClick={() => setTrackAi(true)}
                    title={rv.trackAiTitle}
                  >
                    {rv.trackAi}
                  </button>
                </div>
                <button
                  className="primary"
                  disabled={trackingBusy}
                  onClick={async () => {
                    setTrackingBusy(true);
                    try {
                      const refMs = Math.min(Math.round(trackTime), Math.max(0, clip.end - clip.start));
                      const merged = await api.trackClip(job.id, clip.start, clip.end, refMs, trackBox, clip.track, trackAi);
                      p.onEdit({ track: merged, renderedKey: null });
                      toast.ok(rv.trackSaved(merged.length));
                    } catch (e) {
                      p.onError(String(e));
                    } finally {
                      setTrackingBusy(false);
                    }
                  }}
                >
                  {trackingBusy && !followingFace ? rv.trackingNow : rv.trackNow}
                </button>
              </div>
            </div>
          </div>
        </div>,
          document.body,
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
              <span className="pill warn-pill">{rv.outOfDatePill}</span>
            ) : (
              rendered && <span className="pill ok">{rv.rendered}</span>
            )}
            {clip.output && (
              <span className="muted small path" title={clip.output}>
                {clip.output.split(/[\\/]/).pop()}
              </span>
            )}
            <div className="row">
              {clip.keep && p.stale && (
                <button className="primary" onClick={p.onRender}>
                  {clip.output ? rv.rerenderThis : rv.renderThis}
                </button>
              )}
              {clip.output && (
                <button onClick={() => revealItemInDir(clip.output!).catch((e) => p.onError(String(e)))}>
                  {revealLabel()}
                </button>
              )}
            </div>
          </div>
        </div>
      )}
    </section>
  );
}
