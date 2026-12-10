import { useEffect, useState } from "react";
import { api, Settings, SystemInfo } from "../lib/api";
import { toast } from "../lib/toast";
import CaptionPreview from "./CaptionPreview";
import HardwarePicks from "./HardwarePicks";

interface Props {
  /** Finished or skipped: where to go next. */
  onDone: (settings: Settings, next: "channels" | "new") => void;
}

type Pick = "free" | "local" | "cloud";

const PICKS: { id: Pick; title: string; text: string; note: string }[] = [
  {
    id: "free",
    title: "Free",
    text: "Finds moments from loud reactions, fast talk and reaction words.",
    note: "No account, nothing to download.",
  },
  {
    id: "local",
    title: "Local AI",
    text: "An AI on this computer picks the best moments and writes titles.",
    note: "Free and private. Downloads 2.5 GB once.",
  },
  {
    id: "cloud",
    title: "Cloud AI",
    text: "Claude, OpenAI, Gemini, Grok and others pick and title, with your own key.",
    note: "Best picks. A few cents per stream.",
  },
];

const HIGHLIGHTS = ["#ffd700", "#ff4d6d", "#3ccf8e", "#4dd2ff", "#9146ff", "#ffffff"];

/** First run: three short steps, all skippable. */
export default function Welcome({ onDone }: Props) {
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
      if (!skipped && pick === "cloud") toast.info("Add your API key in Settings → Clip picking.");
    } catch (e) {
      toast.error(e);
    }
  }

  const style = settings.captionStyle;
  const steps = ["Your channel", "Picking", "Your computer", "Look"];

  return (
    <div className="page welcome">
      <header>
        <h1>Welcome to CutStream</h1>
        <p className="muted">Three quick choices, and you're ready to turn your streams into clips. You can change everything later.</p>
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
          <h2>Add your channel</h2>
          <p className="muted">Your latest streams show up in My channels, ready to clip. No login: CutStream reads the public video list.</p>
          <div className="row">
            <input
              autoFocus
              className="big-input"
              placeholder="twitch.tv/yourname  ·  youtube.com/@yourname  ·  kick.com/yourname"
              value={channel}
              onChange={(e) => setChannel(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && channel.trim() && !adding && addChannel()}
            />
            <button className="primary big-btn" disabled={!channel.trim() || adding} onClick={addChannel}>
              {adding ? "Adding…" : "Add"}
            </button>
          </div>
          <div className="welcome-nav">
            <button className="link-btn" onClick={() => setStep(1)}>
              I'll do it later
            </button>
          </div>
        </section>
      )}

      {step === 1 && (
        <section className="card">
          <h2>How should clips be picked?</h2>
          <div className="choice-grid" role="radiogroup" aria-label="Clip picking">
            {PICKS.map((p) => (
              <button
                key={p.id}
                role="radio"
                aria-checked={pick === p.id}
                className={`choice ${pick === p.id ? "active" : ""}`}
                onClick={() => setPick(p.id)}
              >
                <strong>{p.title}</strong>
                <span>{p.text}</span>
                <span className="hint">{p.note}</span>
              </button>
            ))}
          </div>
          <div className="welcome-nav">
            <button className="link-btn" onClick={() => setStep(0)}>
              Back
            </button>
            <button className="primary" onClick={() => setStep(2)}>
              Next
            </button>
          </div>
        </section>
      )}

      {step === 2 && (
        <section className="card">
          <h2>Tuned for your computer</h2>
          {system ? (
            <>
              <p className="muted">
                {system.cpu} · {Math.round(system.memoryGb)} GB of memory · {system.cores} cores
                {system.gpu ? ` · ${system.gpu.name}` : ""}
              </p>
              <HardwarePicks system={system} />
              <span className="hint">You can change any of these later in Settings → Performance.</span>
            </>
          ) : (
            <p className="muted">Checking this computer…</p>
          )}
          <div className="welcome-nav">
            <button className="link-btn" onClick={() => setStep(1)}>
              Back
            </button>
            <button className="primary" onClick={() => setStep(3)} disabled={!system}>
              Next
            </button>
          </div>
        </section>
      )}

      {step === 3 && (
        <section className="card">
          <h2>Your clips' look</h2>
          <div className="welcome-look">
            <div className="welcome-look-controls">
              <div className="field">
                <span>Color of the word being spoken</span>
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
                <span>Layout</span>
                <div className="segmented">
                  {(
                    [
                      ["blur", "Whole frame, blurred around"],
                      ["center", "Fill the screen"],
                    ] as const
                  ).map(([id, label]) => (
                    <button key={id} className={settings.cropMode === id ? "active" : ""} onClick={() => setSettings({ ...settings, cropMode: id })}>
                      {label}
                    </button>
                  ))}
                </div>
                <span className="hint">
                  Captions, facecam layouts (cam on top, floating cam) and a "follow me" card are all on the Look
                  page, per channel.
                </span>
              </div>
            </div>
            <div className="caption-sample" style={{ width: 150, height: 267 }} aria-label="Caption preview">
              <CaptionPreview style={style} words={["esto", "está", "brutal"]} active={beat % 3} k={150 / 1080} />
            </div>
          </div>
          <div className="welcome-nav">
            <button className="link-btn" onClick={() => setStep(2)}>
              Back
            </button>
            <button className="primary" onClick={() => finish(false)}>
              {added ? "See my streams" : "Start clipping"}
            </button>
          </div>
        </section>
      )}

      <button className="link-btn welcome-skip" onClick={() => finish(true)}>
        Skip setup
      </button>
    </div>
  );
}
