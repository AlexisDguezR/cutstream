import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, CaptionStyle, ENCODER_NAMES, Settings, SystemInfo, ToolStatus, CLAUDE_MODELS, LANGUAGES, OPENAI_PRESETS, PROVIDERS, WHISPER_MODELS } from "../lib/api";
import { toast } from "../lib/toast";
import CaptionPreview from "./CaptionPreview";
import FontPicker from "./FontPicker";
import About from "./About";
import { ColorPicker } from "./CtaEditor";
import HardwarePicks from "./HardwarePicks";

const SAMPLE = ["esto", "está", "brutal"];

const PERF_NAMES = { light: "Keep my computer fast", balanced: "Balanced", max: "Max speed" } as const;

type TabId = "picking" | "captions" | "transcription" | "performance" | "defaults" | "tools" | "about";
const TABS: { id: TabId; label: string }[] = [
  { id: "picking", label: "Clip picking" },
  { id: "captions", label: "Captions" },
  { id: "transcription", label: "Transcription" },
  { id: "performance", label: "Performance" },
  { id: "defaults", label: "Defaults" },
  { id: "tools", label: "Tools" },
  { id: "about", label: "About" },
];
const PREVIEW_K = 180 / 1080;

interface Props {
  settings: Settings;
  onSaved: (s: Settings) => void;
  /** A key was added or removed; the app rechecks its own state. */
  onKeyChange: () => void;
}

export default function SettingsView({ settings, onSaved, onKeyChange }: Props) {
  const [draft, setDraft] = useState(settings);
  const [keyInput, setKeyInput] = useState("");
  const [hasKey, setHasKey] = useState(false);
  const [wordsText, setWordsText] = useState(settings.reactionWords.join(", "));
  const [vocabText, setVocabText] = useState(settings.vocabulary.join(", "));
  const [fixesText, setFixesText] = useState(settings.wordFixes.map((f) => `${f.from} = ${f.to}`).join("\n"));
  const provider = PROVIDERS.find((p) => p.id === draft.cloudProvider) ?? PROVIDERS[0];

  useEffect(() => {
    api.hasApiKey(draft.cloudProvider).then(setHasKey).catch(() => setHasKey(false));
  }, [draft.cloudProvider]);
  const [tools, setTools] = useState<ToolStatus[] | null>(null);

  /** `quiet` keeps the current list on screen while checking. */
  const refreshTools = (quiet = false) => {
    if (!quiet) setTools(null);
    api.checkTools().then(setTools).catch((e) => toast.error(String(e)));
  };
  const [updatingYtdlp, setUpdatingYtdlp] = useState(false);
  const updateYtdlp = () => {
    setUpdatingYtdlp(true);
    api
      .updateYtdlp()
      .then((msg) => {
        toast.ok(msg);
        refreshTools(true);
      })
      .catch(toast.error)
      .finally(() => setUpdatingYtdlp(false));
  };
  useEffect(() => refreshTools(), []);

  const [tab, setTab] = useState<TabId>("picking");
  const [system, setSystem] = useState<SystemInfo | null>(null);
  const [detecting, setDetecting] = useState(false);
  useEffect(() => {
    api.systemInfo().then(setSystem).catch(() => {});
  }, []);
  // What was last saved, to know when there are unsaved changes.
  const snapshot = () => JSON.stringify([draft, wordsText, vocabText, fixesText]);
  const [saved, setSaved] = useState(snapshot);
  const dirty = snapshot() !== saved;

  const update = <K extends keyof Settings>(k: K, v: Settings[K]) => setDraft({ ...draft, [k]: v });
  const cs = draft.captionStyle;
  const updateStyle = (patch: Partial<CaptionStyle>) => setDraft({ ...draft, captionStyle: { ...cs, ...patch } });

  // The preview steps through the sample words like a real caption.
  const [beat, setBeat] = useState(0);
  useEffect(() => {
    const t = window.setInterval(() => setBeat((b) => b + 1), 450);
    return () => window.clearInterval(t);
  }, []);

  async function saveKey() {
    try {
      await api.setApiKey(draft.cloudProvider, keyInput);
      setKeyInput("");
      setHasKey(true);
      onKeyChange();
      toast.ok("API key saved to the system keychain.");
    } catch (e) {
      toast.error(String(e));
    }
  }

  async function removeKey() {
    try {
      await api.clearApiKey(draft.cloudProvider);
      setHasKey(false);
      onKeyChange();
      toast.ok("API key removed.");
    } catch (e) {
      toast.error(String(e));
    }
  }

  async function pickOutputDir() {
    const dir = await open({ directory: true, multiple: false });
    if (typeof dir === "string") update("outputDir", dir);
  }

  const [testing, setTesting] = useState(false);

  /** Save, then send a tiny request with the saved settings and key. */
  async function testConnection() {
    if (!(await save())) return;
    setTesting(true);
    try {
      toast.ok(await api.testCloud());
    } catch (e) {
      toast.error(String(e));
    } finally {
      setTesting(false);
    }
  }

  async function save(): Promise<boolean> {
    const reactionWords = wordsText
      .split(",")
      .map((w) => w.trim().toLowerCase())
      .filter(Boolean);
    const vocabulary = vocabText
      .split(",")
      .map((w) => w.trim())
      .filter(Boolean);
    // One fix per line: "wrong = right".
    const wordFixes = fixesText
      .split("\n")
      .map((line) => line.split("="))
      .filter((parts) => parts.length === 2 && parts[0].trim() && parts[1].trim())
      .map(([from, to]) => ({ from: from.trim(), to: to.trim() }));
    const next = { ...draft, reactionWords, vocabulary, wordFixes };
    try {
      await api.saveSettings(next);
      setDraft(next);
      setSaved(JSON.stringify([next, wordsText, vocabText, fixesText]));
      onSaved(next);
      toast.ok("Settings saved.");
      return true;
    } catch (e) {
      toast.error(String(e));
      return false;
    }
  }

  return (
    <div className="page">
      <header>
        <h1>Settings</h1>
      </header>


      <div className="segmented settings-tabs" role="tablist">
        {TABS.map((t) => (
          <button key={t.id} role="tab" aria-selected={tab === t.id} className={tab === t.id ? "active" : ""} onClick={() => setTab(t.id)}>
            {t.label}
            {t.id === "tools" && tools?.some((x) => !x.path || x.warning) && <span className="dot" title="Something needs attention" />}
          </button>
        ))}
      </div>

      {tab === "picking" && (
      <section className="card">
        <h2>Clip picking</h2>
        <div className="segmented">
          <button className={draft.pickMode === "free" ? "active" : ""} onClick={() => update("pickMode", "free")}>
            Free
          </button>
          <button className={draft.pickMode === "cloud" ? "active" : ""} onClick={() => update("pickMode", "cloud")}>
            Cloud AI
          </button>
        </div>
        {draft.pickMode === "free" ? (
          <>
            <p className="muted">
              Finds moments from loud reactions, bursts of speech and the reaction words below. Runs on this
              computer, no account or key needed.
            </p>
            <label className="check">
              <input type="checkbox" checked={draft.localAi} onChange={(e) => update("localAi", e.target.checked)} />
              <span>
                Also use a local AI model to pick and title clips
                <span className="hint">
                  {" "}
                  · free, nothing leaves your computer. Downloads a 2.5 GB model once; about a minute per stream
                  on a Mac with 8 GB.
                </span>
              </span>
            </label>
          </>
        ) : (
          <>
            <p className="muted">
              Free scoring finds the candidate moments, then an AI service picks and titles the best ones with
              your own key. Only the text of those moments is sent, about 3,000 words per stream; usually a
              few cents. If anything goes wrong, you keep the free picks.
            </p>
            <label>
              Provider
              <select value={draft.cloudProvider} onChange={(e) => update("cloudProvider", e.target.value as Settings["cloudProvider"])}>
                {PROVIDERS.map((p) => <option key={p.id} value={p.id}>{p.label}</option>)}
              </select>
            </label>
            {draft.cloudProvider === "anthropic" ? (
              <label>
                Model
                <select value={draft.claudeModel} onChange={(e) => update("claudeModel", e.target.value)}>
                  {CLAUDE_MODELS.map((m) => <option key={m.id} value={m.id}>{m.label}</option>)}
                </select>
              </label>
            ) : (
              <>
              <div className="row wrap-row">
                {OPENAI_PRESETS.map((p) => (
                  <button
                    key={p.url}
                    className={`small-btn ${draft.openaiBaseUrl === p.url ? "active-btn" : ""}`}
                    onClick={() => update("openaiBaseUrl", p.url)}
                  >
                    {p.label}
                  </button>
                ))}
              </div>
              <div className="grid2">
                <label>
                  API address
                  <input value={draft.openaiBaseUrl} onChange={(e) => update("openaiBaseUrl", e.target.value)} />
                </label>
                <label>
                  Model
                  <input placeholder="Model name from your provider" value={draft.openaiModel} onChange={(e) => update("openaiModel", e.target.value)} />
                </label>
              </div>
              </>
            )}
            <label>
              API key
              {hasKey ? (
                <div className="row">
                  <span className="pill ok">Key saved</span>
                  <span className="muted small">Stored in your system keychain.</span>
                  <button onClick={removeKey}>Remove</button>
                </div>
              ) : (
                <div className="row">
                  <input
                    type="password"
                    placeholder={provider.keyHint}
                    value={keyInput}
                    onChange={(e) => setKeyInput(e.target.value)}
                  />
                  <button disabled={!keyInput.trim()} onClick={saveKey}>Save key</button>
                </div>
              )}
              <span className="hint">
                {draft.cloudProvider === "anthropic"
                  ? "Create one at console.anthropic.com → API keys. API use is billed separately from a Claude.ai plan. "
                  : "From your provider's dashboard. Local servers like Ollama don't need one. "}
                Stored in your system keychain and only sent to the provider you picked.
              </span>
            </label>
            <div className="row">
              <button onClick={testConnection} disabled={testing}>
                {testing ? "Testing…" : "Test connection"}
              </button>
              <span className="hint">Saves your settings and sends a tiny request (a fraction of a cent).</span>
            </div>
          </>
        )}
        <label>
          Reaction words
          <textarea rows={2} value={wordsText} onChange={(e) => setWordsText(e.target.value)} />
          <span className="hint">Comma-separated. Moments where these are said score higher.</span>
        </label>
      </section>
      )}

      {tab === "transcription" && (
      <section className="card">
        <h2>Transcription</h2>
        <label>
          Speech model
          <select value={draft.whisperModel} onChange={(e) => update("whisperModel", e.target.value)}>
            <option value="auto">
              Auto{system ? ` (${WHISPER_MODELS.find((m) => m.id === system.recommended.whisperModel)?.label ?? system.recommended.whisperModel})` : ""}
            </option>
            {WHISPER_MODELS.map((m) => <option key={m.id} value={m.id}>{m.label}</option>)}
          </select>
          <span className="hint">Downloaded the first time it's used.</span>
        </label>
        <label>
          Words to recognize
          <textarea
            rows={2}
            placeholder="followsito, Silksong, Hornet, Team Cherry"
            value={vocabText}
            onChange={(e) => setVocabText(e.target.value)}
          />
          <span className="hint">
            Comma-separated names, slang and game titles you say often. Helps the next transcriptions get them right.
          </span>
        </label>
        <label>
          Word fixes
          <textarea
            rows={3}
            placeholder={"poloncito = followsito\nStillson = Silksong"}
            value={fixesText}
            onChange={(e) => setFixesText(e.target.value)}
          />
          <span className="hint">
            One per line: misheard = correct. Applied to every transcript and caption, including existing ones.
          </span>
        </label>
      </section>
      )}

      {tab === "captions" && (
      <section className="card">
        <div className="row spread">
          <h2>Captions</h2>
          <span className="hint">For every clip. Rendered clips update when you render again.</span>
        </div>
        <div className="caption-settings">
          <div className="caption-controls">
            <FontPicker value={cs.font} bold={cs.bold} onChange={(font) => updateStyle({ font })} />
            <label>
              Size · {cs.size}
              <input type="range" min={40} max={160} value={cs.size} onChange={(e) => updateStyle({ size: Number(e.target.value) })} />
            </label>
            <div className="layout-toggles">
              {cs.font !== "Arial Black" && cs.font !== "Impact" && (
                <label className="check">
                  <input type="checkbox" checked={cs.bold} onChange={(e) => updateStyle({ bold: e.target.checked })} />
                  Bold
                </label>
              )}
              <label className="check">
                <input type="checkbox" checked={cs.uppercase} onChange={(e) => updateStyle({ uppercase: e.target.checked })} />
                UPPERCASE
              </label>
              <label className="check">
                <input type="checkbox" checked={cs.shadow} onChange={(e) => updateStyle({ shadow: e.target.checked })} />
                Shadow
              </label>
            </div>
            <div className="color-rows">
              {(
                [
                  ["color", "Text"],
                  ["highlight", "Spoken word"],
                  ["outlineColor", "Outline"],
                ] as const
              ).map(([key, label]) => (
                <div key={key} className="color-row">
                  <span>{label}</span>
                  <div className="swatches">
                    <ColorPicker value={cs[key]} active onChange={(v) => updateStyle({ [key]: v })} />
                  </div>
                </div>
              ))}
            </div>
            <div className="field">
              <span>Spoken word</span>
              <div className="segmented">
                {(
                  [
                    ["color", "Color"],
                    ["pop", "Color + pop"],
                    ["box", "Box"],
                    ["none", "No highlight"],
                  ] as const
                ).map(([id, label]) => (
                  <button key={id} className={cs.highlightMode === id ? "active" : ""} onClick={() => updateStyle({ highlightMode: id })}>
                    {label}
                  </button>
                ))}
              </div>
            </div>
            <div className="field">
              <span>Words at a time</span>
              <div className="segmented">
                {[1, 2, 3, 4, 5].map((n) => (
                  <button key={n} className={cs.maxWords === n ? "active" : ""} onClick={() => updateStyle({ maxWords: n })}>
                    {n}
                  </button>
                ))}
              </div>
            </div>
            <div className="grid2">
              <label>
                Outline · {cs.outline}px
                <input type="range" min={0} max={16} value={cs.outline} onChange={(e) => updateStyle({ outline: Number(e.target.value) })} />
              </label>
              <label>
                Height · {Math.round(cs.position * 100)}% from the bottom
                <input
                  type="range"
                  min={5}
                  max={85}
                  value={Math.round(cs.position * 100)}
                  onChange={(e) => updateStyle({ position: Number(e.target.value) / 100 })}
                />
              </label>
            </div>
          </div>
          <div className="caption-sample" style={{ width: 180, height: 320 }} aria-label="Caption preview">
            <CaptionPreview
              style={cs}
              words={SAMPLE.slice(0, Math.min(cs.maxWords, SAMPLE.length))}
              active={beat % Math.min(cs.maxWords, SAMPLE.length)}
              k={PREVIEW_K}
            />
          </div>
        </div>
      </section>
      )}

      {tab === "performance" && (
      <>
      <section className="card">
        <div className="row spread">
          <h2>This computer</h2>
          <button
            className="small-btn"
            disabled={detecting}
            onClick={async () => {
              setDetecting(true);
              try {
                setSystem(await api.redetectSystem());
                toast.ok("Hardware detected again.");
              } catch (e) {
                toast.error(e);
              } finally {
                setDetecting(false);
              }
            }}
          >
            {detecting ? "Detecting…" : "Re-detect"}
          </button>
        </div>
        {system ? (
          <ul className="hw-list">
            <li><span>Processor</span>{system.cpu} · {system.cores} cores</li>
            <li><span>Memory</span>{Math.round(system.memoryGb)} GB</li>
            <li>
              <span>Graphics</span>
              {system.gpu
                ? `${system.gpu.name}${system.gpu.memoryGb ? ` · ${Math.round(system.gpu.memoryGb)} GB` : system.gpu.vendor === "apple" ? " · shares the system memory" : ""}`
                : "No supported graphics card found"}
            </li>
            <li>
              <span>Video encoding</span>
              {system.encoders.length ? system.encoders.map((e) => ENCODER_NAMES[e] ?? e).join(", ") : "Software only"}
            </li>
          </ul>
        ) : (
          <p className="muted">Detecting…</p>
        )}
      </section>

      {system && (
        <section className="card">
          <div className="row spread">
            <h2>Picked for this computer</h2>
            {(draft.performance !== "auto" || draft.encoder !== "auto" || draft.localAiQuality !== "auto" || draft.whisperModel !== "auto") && (
              <button
                className="small-btn"
                onClick={() =>
                  setDraft({ ...draft, performance: "auto", encoder: "auto", localAiQuality: "auto", whisperModel: "auto" })
                }
              >
                Use Auto for everything
              </button>
            )}
          </div>
          <HardwarePicks system={system} settings={draft} />
          <span className="hint">Settings left on Auto follow these picks. Change any of them below or in the Transcription tab.</span>
        </section>
      )}

      <section className="card">
        <h2>While CutStream works</h2>
        <div className="choice-grid four" role="radiogroup" aria-label="Performance">
          {(
            [
              ["auto", "Auto", system ? `${PERF_NAMES[system.recommended.performance]} on this computer.` : "Picks for this computer.", ""],
              ["light", PERF_NAMES.light, "2 cores, one heavy step at a time, lowest priority.", "About 1.5–2× slower. Good while gaming or streaming."],
              ["balanced", PERF_NAMES.balanced, "All cores but two, side by side when memory allows.", "Fast, and the computer stays usable."],
              ["max", PERF_NAMES.max, "Every core, the graphics card, normal priority.", "Fastest. Best when you're away from the computer."],
            ] as const
          ).map(([id, title, text, note]) => (
            <button
              key={id}
              role="radio"
              aria-checked={(draft.performance ?? "auto") === id}
              className={`choice ${(draft.performance ?? "auto") === id ? "active" : ""}`}
              onClick={() => update("performance", id)}
            >
              <strong>{title}</strong>
              <span>{text}</span>
              {note && <span className="hint">{note}</span>}
            </button>
          ))}
        </div>
      </section>

      <section className="card">
        <h2>Engines</h2>
        <div className="grid2">
          <label>
            Video encoding
            <select value={draft.encoder ?? "auto"} onChange={(e) => update("encoder", e.target.value as Settings["encoder"])}>
              <option value="auto">Auto{system ? ` (${ENCODER_NAMES[system.recommended.encoder] ?? system.recommended.encoder})` : ""}</option>
              <option value="hardware" disabled={!!system && system.encoders.length === 0}>Graphics card / chip</option>
              <option value="software">Software (x264)</option>
            </select>
            <span className="hint">Hardware encoding looks the same and frees the processor; a clip that fails is encoded in software.</span>
          </label>
          <label>
            Local AI quality
            <select
              value={draft.localAiQuality ?? "auto"}
              onChange={(e) => update("localAiQuality", e.target.value as Settings["localAiQuality"])}
            >
              <option value="auto">Auto{system ? ` (${system.recommended.localAi === "high" ? "High" : "Standard"})` : ""}</option>
              <option value="standard">Standard · 2.5 GB, any computer</option>
              <option value="high">High · 18.6 GB, much better picks</option>
            </select>
            <span className="hint">
              {draft.localAiQuality === "high" && system?.recommended.localAi !== "high"
                ? "High needs a 10 GB+ graphics card and 24 GB of memory (or a Mac with 36 GB+). Here it would be very slow."
                : "High needs a 10 GB+ graphics card and 24 GB of memory, or a Mac with 36 GB+."}
            </span>
          </label>
        </div>
        {system && system.level !== "ok" && (draft.whisperModel === "large-v3-turbo" || draft.whisperModel === "large-v3") && (
          <p className="hint">Tip: the Small speech model (Transcription tab) uses about 0.5 GB instead of 1.6 GB, at some cost in accuracy.</p>
        )}
      </section>
      </>
      )}

      {tab === "defaults" && (
      <section className="card">
        <h2>Defaults for new clips</h2>
        <div className="grid3">
          <label>
            Clips per stream
            <input type="number" min={1} max={30} value={draft.clipCount} onChange={(e) => update("clipCount", +e.target.value)} />
          </label>
          <label>
            Shortest clip (s)
            <input type="number" min={5} max={180} value={draft.minClipSeconds} onChange={(e) => update("minClipSeconds", +e.target.value)} />
          </label>
          <label>
            Longest clip (s)
            <input type="number" min={5} max={180} value={draft.maxClipSeconds} onChange={(e) => update("maxClipSeconds", +e.target.value)} />
          </label>
        </div>
        <label>
          Caption language
          <select value={draft.subtitleLanguage} onChange={(e) => update("subtitleLanguage", e.target.value)}>
            {LANGUAGES.map((l) => (
              <option key={l.id} value={l.id}>
                {l.label}
              </option>
            ))}
          </select>
        </label>
        <label>
          What to look for (sent to the AI)
          <textarea rows={3} value={draft.defaultPrompt} onChange={(e) => update("defaultPrompt", e.target.value)} />
        </label>
        <label>
          Output folder
          <div className="row">
            <button onClick={pickOutputDir}>Choose…</button>
            <span className="muted path">{draft.outputDir || "~/Movies/CutStream (default)"}</span>
          </div>
        </label>
      </section>
      )}

      {tab === "about" && <About />}

      {tab === "tools" && (
      <section className="card">
        <div className="row spread">
          <h2>Tools</h2>
          <button onClick={() => refreshTools()}>Check again</button>
        </div>
        {!tools ? (
          <p className="muted">Checking…</p>
        ) : (
          <ul className="tools">
            {tools.map((t) => (
              <li key={t.id}>
                <span className={`pill ${t.path ? "ok" : "bad"}`}>{t.path ? "Found" : "Missing"}</span>
                <div>
                  <strong>{t.name}</strong> <span className="muted">· {t.purpose}</span>
                  <div className="muted small">
                    {t.path ? `${t.path}${t.version ? ` · ${t.version}` : ""}` : t.installHint}
                  </div>
                  {t.warning && <div className="small warn-text">{t.warning}</div>}
                </div>
              </li>
            ))}
          </ul>
        )}
        <div className="ytdlp-update">
          <label className="check">
            <input
              type="checkbox"
              checked={draft.ytdlpAutoUpdate}
              onChange={(e) => update("ytdlpAutoUpdate", e.target.checked)}
            />
            <span>
              Keep yt-dlp up to date
              <span className="hint">
                {" "}
                · Twitch, YouTube and Kick change often and break older versions. Checks once a day, and when a
                download fails.
              </span>
            </span>
          </label>
          <button onClick={updateYtdlp} disabled={updatingYtdlp}>
            {updatingYtdlp ? "Looking for a new version…" : "Update yt-dlp now"}
          </button>
        </div>
      </section>
      )}

      <div className={`render-bar save-bar ${dirty ? "dirty" : ""}`}>
        <button className="primary" disabled={!dirty} onClick={save}>
          Save settings
        </button>
        <span className="muted">{dirty ? "You have unsaved changes." : "All changes saved."}</span>
      </div>
    </div>
  );
}
