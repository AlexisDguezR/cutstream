import { useEffect, useState } from "react";
import { api, Settings, SystemInfo } from "../lib/api";
import { toast } from "../lib/toast";
import CaptionPreview from "./CaptionPreview";
import HardwarePicks from "./HardwarePicks";
import { LANGUAGE_NAMES, Lang, setUiLanguage, useT } from "../i18n";

interface Props {
  /** Finished or skipped: where to go next. */
  onDone: (settings: Settings, next: "channels" | "new") => void;
}

type Pick = "free" | "local" | "cloud";

const PICKS: Pick[] = ["free", "local", "cloud"];

const HIGHLIGHTS = ["#ffd700", "#ff4d6d", "#3ccf8e", "#4dd2ff", "#9146ff", "#ffffff"];

/** First run: three short steps, all skippable. */
export default function Welcome({ onDone }: Props) {
  const text = useT();
  const w = text.welcome;
  const [step, setStep] = useState(0);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [channel, setChannel] = useState("");
  const [added, setAdded] = useState(false);
  const [adding, setAdding] = useState(false);
  const [pick, setPick] = useState<Pick>("free");
  const [beat, setBeat] = useState(0);
  const [system, setSystem] = useState<SystemInfo | null>(null);

  useEffect(() => {
    api.getSettings().then(setSettings).catch((e) => toast.error(e));
    // Detecting runs short test encodes; start it right away.
    api.systemInfo().then(setSystem).catch(() => {});
    const t = window.setInterval(() => setBeat((b) => b + 1), 450);
    return () => window.clearInterval(t);
  }, []);

  if (!settings) return null;

  async function addChannel() {
    setAdding(true);
    try {
      await api.addChannel(channel);
      setAdded(true);
      setStep(1);
    } catch (e) {
      toast.error(e);
    } finally {
      setAdding(false);
    }
  }

  async function finish(skipped: boolean) {
    if (!settings) return;
    // Channels were saved as they were added; save_settings keeps them.
    const next: Settings = skipped
      ? { ...settings, welcomed: true }
      : { ...settings, welcomed: true, pickMode: pick === "cloud" ? "cloud" : "free", localAi: pick === "local" };
    try {
      await api.saveSettings(next);
      const fresh = await api.getSettings();
      onDone(fresh, added ? "channels" : "new");
      if (!skipped && pick === "cloud") toast.info(w.cloudKeyTip);
    } catch (e) {
      toast.error(e);
    }
  }

  const style = settings.captionStyle;
  const steps = w.steps;
  // Picked here, it's saved with the rest when setup ends (or is skipped).
  const chooseLanguage = (l: Lang) => {
    setSettings({ ...settings, uiLanguage: l });
    setUiLanguage(l);
  };

  return (
    <div className="page welcome">
      <header className="row spread welcome-head">
        <div>
          <h1>{w.title}</h1>
          <p className="muted">{w.intro}</p>
        </div>
        <div className="segmented" role="radiogroup" aria-label={w.language}>
          {(Object.keys(LANGUAGE_NAMES) as Lang[]).map((l) => (
            <button key={l} role="radio" aria-checked={text.locale === l} className={text.locale === l ? "active" : ""} onClick={() => chooseLanguage(l)}>
              {LANGUAGE_NAMES[l]}
            </button>
          ))}
        </div>
      </header>

      <ol className="welcome-steps">
        {steps.map((label, i) => (
          <li key={label} className={i === step ? "current" : i < step ? "done" : ""}>
            <span>{i + 1}</span>
            {label}
          </li>
        ))}
      </ol>

      {step === 0 && (
        <section className="card">
          <h2>{w.channelTitle}</h2>
          <p className="muted">{w.channelText}</p>
          <div className="row">
            <input
              autoFocus
              className="big-input"
              placeholder={text.common.channelPlaceholder}
              value={channel}
              onChange={(e) => setChannel(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && channel.trim() && !adding && addChannel()}
            />
            <button className="primary big-btn" disabled={!channel.trim() || adding} onClick={addChannel}>
              {adding ? text.common.adding : text.common.add}
            </button>
          </div>
          <div className="welcome-nav">
            <button className="link-btn" onClick={() => setStep(1)}>
              {w.later}
            </button>
          </div>
        </section>
      )}

      {step === 1 && (
        <section className="card">
          <h2>{w.pickTitle}</h2>
          <div className="choice-grid" role="radiogroup" aria-label={w.pickAria}>
            {PICKS.map((id) => (
              <button
                key={id}
                role="radio"
                aria-checked={pick === id}
                className={`choice ${pick === id ? "active" : ""}`}
                onClick={() => setPick(id)}
              >
                <strong>{w.picks[id].title}</strong>
                <span>{w.picks[id].text}</span>
                <span className="hint">{w.picks[id].note}</span>
              </button>
            ))}
          </div>
          <div className="welcome-nav">
            <button className="link-btn" onClick={() => setStep(0)}>
              {text.common.back}
            </button>
            <button className="primary" onClick={() => setStep(2)}>
              {text.common.next}
            </button>
          </div>
        </section>
      )}

      {step === 2 && (
        <section className="card">
          <h2>{w.computerTitle}</h2>
          {system ? (
            <>
              <p className="muted">
                {w.computerSummary(system.cpu, Math.round(system.memoryGb), system.cores)}
                {system.gpu ? ` · ${system.gpu.name}` : ""}
              </p>
              <HardwarePicks system={system} />
              <span className="hint">{w.computerLater}</span>
            </>
          ) : (
            <p className="muted">{w.computerChecking}</p>
          )}
          <div className="welcome-nav">
            <button className="link-btn" onClick={() => setStep(1)}>
              {text.common.back}
            </button>
            <button className="primary" onClick={() => setStep(3)} disabled={!system}>
              {text.common.next}
            </button>
          </div>
        </section>
      )}

      {step === 3 && (
        <section className="card">
          <h2>{w.lookTitle}</h2>
          <div className="welcome-look">
            <div className="welcome-look-controls">
              <div className="field">
                <span>{w.highlight}</span>
                <div className="swatches">
                  {HIGHLIGHTS.map((c) => (
                    <button
                      key={c}
                      className={`swatch ${style.highlight.toLowerCase() === c ? "active" : ""}`}
                      style={{ background: c }}
                      aria-label={c}
                      onClick={() => setSettings({ ...settings, captionStyle: { ...style, highlight: c } })}
                    />
                  ))}
                </div>
              </div>
              <div className="field">
                <span>{w.layout}</span>
                <div className="segmented">
                  {(
                    [
                      ["blur", w.layoutBlur],
                      ["center", w.layoutCenter],
                    ] as const
                  ).map(([id, label]) => (
                    <button key={id} className={settings.cropMode === id ? "active" : ""} onClick={() => setSettings({ ...settings, cropMode: id })}>
                      {label}
                    </button>
                  ))}
                </div>
                <span className="hint">{w.layoutHint}</span>
              </div>
            </div>
            <div className="caption-sample" style={{ width: 150, height: 267 }} aria-label={w.captionPreview}>
              <CaptionPreview style={style} words={["esto", "está", "brutal"]} active={beat % 3} k={150 / 1080} />
            </div>
          </div>
          <div className="welcome-nav">
            <button className="link-btn" onClick={() => setStep(2)}>
              {text.common.back}
            </button>
            <button className="primary" onClick={() => finish(false)}>
              {added ? w.seeStreams : w.startClipping}
            </button>
          </div>
        </section>
      )}

      <button className="link-btn welcome-skip" onClick={() => finish(true)}>
        {w.skip}
      </button>
    </div>
  );
}
