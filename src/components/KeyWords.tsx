import { KeyboardEvent, ReactNode, useEffect, useState } from "react";
import { api, events, KeyWords as KeyWordsData, Word } from "../lib/api";
import { useT } from "../i18n";

interface Props {
  jobId: string;
  clipId: string;
  /** The clip's words. */
  words: Word[];
  /** Captions are translated: they show no key words. */
  translated: boolean;
  /** A word was marked or unmarked (clips may need rendering again). */
  onChange: () => void;
  onError: (msg: string) => void;
  /** The clip's text as plain words, shown when key words are off. */
  plain: ReactNode;
  /** Buttons for the text (Edit text), in the row under it. */
  actions?: ReactNode;
}

/**
 * The clip's text. With key words on, each word is a button, key words in
 * their color: a click makes a word key or normal (keywords.rs). Picked words
 * the user leaves alone stay automatic. One tab stop; arrow keys move.
 */
export default function KeyWords({ jobId, clipId, words, translated, onChange, onError, plain, actions }: Props) {
  const all = useT();
  const text = all.keyWords;
  const [focus, setFocus] = useState(0);
  const [data, setData] = useState<KeyWordsData | null>(null);
  const [busy, setBusy] = useState(false);
  // The AI is picking: its progress, or "" before the first report.
  const [picking, setPicking] = useState<string | null>(null);
  // Shown only while the caption style has key words on.
  const [color, setColor] = useState<string | null>(null);

  useEffect(() => {
    api
      .getSettings()
      .then((s) => setColor(s.captionStyle.keyWords ? s.captionStyle.keyColor : null))
      .catch(() => setColor(null));
  }, [jobId]);

  useEffect(() => {
    let alive = true;
    api
      .getKeyWords(jobId)
      .then((d) => alive && setData(d))
      .catch(() => alive && setData(null));
    return () => {
      alive = false;
    };
    // Again when the clip is trimmed: its words change.
  }, [jobId, clipId, words[0]?.start, words.length]);

  useEffect(() => {
    if (picking === null) return;
    const off = events.onKeyWordsProgress((e) => {
      if (e.jobId === jobId) setPicking(e.detail);
    });
    return () => {
      off.then((f) => f());
    };
  }, [picking === null, jobId]);

  const simple = (note?: string) => (
    <div className="key-words">
      <span className="field-label">{all.review.clipText}</span>
      {plain}
      {note && <span className="hint">{note}</span>}
      {actions && <div className="row">{actions}</div>}
    </div>
  );
  if (!color) return simple();
  if (translated) return simple(text.translated);
  if (!data || words.length === 0) return simple();
  const keys = new Set(data.clips[clipId] ?? []);
  const marked = new Set([...data.marks.on, ...data.marks.off]);

  const byAi = data.ai.includes(clipId);

  async function pickWithAi() {
    setPicking("");
    try {
      setData(await api.pickKeyWords(jobId, [clipId]));
      onChange();
    } catch (e) {
      // Cancel ends it with "cancelled": nothing to report.
      if (String(e) !== "cancelled") onError(String(e));
    } finally {
      setPicking(null);
    }
  }

  async function toggle(w: Word) {
    const isKey = keys.has(w.start);
    // What the automatic choice says for this word: a mark flips it.
    const auto = marked.has(w.start) ? !isKey : isKey;
    const want = !isKey;
    setBusy(true);
    try {
      setData(await api.markKeyWord(jobId, w.start, want === auto ? null : want));
      onChange();
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  }

  const current = Math.min(focus, words.length - 1);
  function onWordsKey(e: KeyboardEvent<HTMLParagraphElement>) {
    const step: Record<string, number> = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1, Home: -Infinity, End: Infinity };
    if (!(e.key in step)) return;
    e.preventDefault();
    const next = Math.min(words.length - 1, Math.max(0, current + step[e.key]));
    setFocus(next);
    e.currentTarget.querySelectorAll<HTMLButtonElement>(".key-word")[next]?.focus();
  }

  return (
    <div className="key-words">
      <span className="field-label">{all.review.clipText}</span>
      <p className="key-words-text" role="group" aria-label={text.title} onKeyDown={onWordsKey}>
        {words.map((w, i) => {
          const key = keys.has(w.start);
          return (
            <button
              key={`${w.start}-${i}`}
              className={`key-word ${key ? "on" : ""}`}
              style={key ? { color } : undefined}
              tabIndex={i === current ? 0 : -1}
              onFocus={() => setFocus(i)}
              disabled={busy || picking !== null}
              aria-pressed={key}
              aria-label={key ? text.unmark(w.text) : text.mark(w.text)}
              onClick={() => toggle(w)}
            >
              {w.text}
            </button>
          );
        })}
      </p>
      <span className="hint">
        {byAi ? text.byAi : text.free} {text.hint}
      </span>
      <div className="row">
        {actions}
        <button className="small-btn" title={text.pickAiHint} disabled={busy || picking !== null} onClick={pickWithAi}>
          {picking !== null ? picking || text.picking : byAi ? text.pickAiAgain : text.pickAi}
        </button>
        {picking !== null && (
          <button className="small-btn" onClick={() => api.cancelJob(jobId)}>
            {text.cancel}
          </button>
        )}
      </div>
    </div>
  );
}
