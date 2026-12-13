import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, ENCODER_NAMES, Settings, SystemInfo, ToolStatus, CLAUDE_MODELS, LANGUAGES, OPENAI_PRESETS, PROVIDERS, WHISPER_MODELS } from "../lib/api";
import { toast } from "../lib/toast";
import { checkForUpdate, useUpdate } from "../lib/updates";
import About from "./About";
import Changelog from "./Changelog";
import HardwarePicks from "./HardwarePicks";
import { LANGUAGE_NAMES, setUiLanguage, systemLanguage, useT } from "../i18n";

type TabId = "picking" | "transcription" | "performance" | "defaults" | "tools" | "changelog" | "about";
const TABS: TabId[] = ["picking", "transcription", "performance", "defaults", "tools", "changelog", "about"];

interface Props {
  settings: Settings;
  onSaved: (s: Settings) => void;
  /** A key was added or removed; the app rechecks its own state. */
  onKeyChange: () => void;
}

export default function SettingsView({ settings, onSaved, onKeyChange }: Props) {
  const text = useT();
  const st = text.settings;
  const PERF_NAMES = st.perf;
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
  const appUpdate = useUpdate();
  async function checkApp() {
    try {
      const found = await checkForUpdate();
      if (found) toast.info(st.updateFound(found.version));
      else toast.ok(st.upToDate);
    } catch (e) {
      console.warn("update check failed:", e);
      toast.error(st.updateCheckFailed);
    }
  }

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

  /** The language applies and is saved at once, leaving other unsaved changes as they are. */
  async function changeLanguage(uiLanguage: Settings["uiLanguage"]) {
    setUiLanguage(uiLanguage);
    setDraft((d) => ({ ...d, uiLanguage }));
    try {
      const current = await api.getSettings();
      const next = { ...current, uiLanguage };
      await api.saveSettings(next);
      setSaved((prev) => {
        const parsed = JSON.parse(prev);
        parsed[0].uiLanguage = uiLanguage;
        return JSON.stringify(parsed);
      });
      onSaved(next);
    } catch (e) {
      toast.error(e);
    }
  }

  async function saveKey() {
    try {
      await api.setApiKey(draft.cloudProvider, keyInput);
      setKeyInput("");
      setHasKey(true);
      onKeyChange();
      toast.ok(st.keySavedToast);
    } catch (e) {
      toast.error(String(e));
    }
  }

  async function removeKey() {
    try {
      await api.clearApiKey(draft.cloudProvider);
      setHasKey(false);
      onKeyChange();
      toast.ok(st.keyRemovedToast);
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
    try {
      // Captions are edited on the Look page: keep what's saved there.
      const { captionStyle } = await api.getSettings();
      const next = { ...draft, reactionWords, vocabulary, wordFixes, captionStyle };
      await api.saveSettings(next);
      setDraft(next);
      setSaved(JSON.stringify([next, wordsText, vocabText, fixesText]));
      onSaved(next);
      toast.ok(st.saved);
      return true;
    } catch (e) {
      toast.error(String(e));
      return false;
    }
  }

  return (
    <div className="page">
      <header className="row spread">
        <h1>{text.nav.settings}</h1>
        <label className="language-pick">
          {st.language}
          <select value={draft.uiLanguage ?? "auto"} onChange={(e) => changeLanguage(e.target.value as Settings["uiLanguage"])}>
            <option value="auto">{st.languageAuto(LANGUAGE_NAMES[systemLanguage()])}</option>
            <option value="en">{LANGUAGE_NAMES.en}</option>
            <option value="es">{LANGUAGE_NAMES.es}</option>
          </select>
        </label>
      </header>


      <div className="segmented settings-tabs" role="tablist">
        {TABS.map((id) => (
          <button key={id} role="tab" aria-selected={tab === id} className={tab === id ? "active" : ""} onClick={() => setTab(id)}>
            {st.tabs[id]}
            {id === "tools" && tools?.some((x) => !x.path || x.warning) && <span className="dot" title={st.attention} />}
          </button>
        ))}
      </div>

      {tab === "picking" && (
      <section className="card">
        <h2>{st.tabs.picking}</h2>
        <div className="segmented">
          <button className={draft.pickMode === "free" ? "active" : ""} onClick={() => update("pickMode", "free")}>
            {st.free}
          </button>
          <button className={draft.pickMode === "cloud" ? "active" : ""} onClick={() => update("pickMode", "cloud")}>
            {st.cloud}
          </button>
        </div>
        {draft.pickMode === "free" ? (
          <>
            <p className="muted">{st.freeText}</p>
            <label className="check">
              <input type="checkbox" checked={draft.localAi} onChange={(e) => update("localAi", e.target.checked)} />
              <span>
                {st.localAi}
                <span className="hint">{st.localAiHint}</span>
              </span>
            </label>
          </>
        ) : (
          <>
            <p className="muted">{st.cloudText}</p>
            <label>
              {st.provider}
              <select value={draft.cloudProvider} onChange={(e) => update("cloudProvider", e.target.value as Settings["cloudProvider"])}>
                {PROVIDERS.map((p) => <option key={p.id} value={p.id}>{st.providers[p.id]}</option>)}
              </select>
            </label>
            {draft.cloudProvider === "anthropic" ? (
              <label>
                {st.model}
                <select value={draft.claudeModel} onChange={(e) => update("claudeModel", e.target.value)}>
                  {CLAUDE_MODELS.map((m) => <option key={m.id} value={m.id}>{st.claudeModels[m.id] ?? m.label}</option>)}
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
                  {st.apiAddress}
                  <input value={draft.openaiBaseUrl} onChange={(e) => update("openaiBaseUrl", e.target.value)} />
                </label>
                <label>
                  {st.model}
                  <input placeholder={st.modelPlaceholder} value={draft.openaiModel} onChange={(e) => update("openaiModel", e.target.value)} />
                </label>
              </div>
              </>
            )}
            <label>
              {st.apiKey}
              {hasKey ? (
                <div className="row">
                  <span className="pill ok">{st.keySaved}</span>
                  <span className="muted small">{st.keyStored}</span>
                  <button onClick={removeKey}>{text.common.remove}</button>
                </div>
              ) : (
                <div className="row">
                  <input
                    type="password"
                    placeholder={provider.id === "anthropic" ? provider.keyHint : st.keyPlaceholder}
                    value={keyInput}
                    onChange={(e) => setKeyInput(e.target.value)}
                  />
                  <button disabled={!keyInput.trim()} onClick={saveKey}>{st.saveKey}</button>
                </div>
              )}
              <span className="hint">
                {draft.cloudProvider === "anthropic" ? st.keyHintAnthropic : st.keyHintOther}
                {st.keyHintStored}
              </span>
            </label>
            <div className="row">
              <button onClick={testConnection} disabled={testing}>
                {testing ? st.testing : st.test}
              </button>
              <span className="hint">{st.testHint}</span>
            </div>
          </>
        )}
        <label>
          {st.reactionWords}
          <textarea rows={2} value={wordsText} onChange={(e) => setWordsText(e.target.value)} />
          <span className="hint">{st.reactionHint}</span>
        </label>
      </section>
      )}

      {tab === "transcription" && (
      <section className="card">
        <h2>{st.tabs.transcription}</h2>
        <label>
          {st.speechModel}
          <select value={draft.whisperModel} onChange={(e) => update("whisperModel", e.target.value)}>
            <option value="auto">
              {st.auto}{system ? ` (${st.whisperModels[system.recommended.whisperModel] ?? system.recommended.whisperModel})` : ""}
            </option>
            {WHISPER_MODELS.map((m) => <option key={m.id} value={m.id}>{st.whisperModels[m.id] ?? m.label}</option>)}
          </select>
          <span className="hint">{st.downloadedOnce}</span>
        </label>
        <label>
          {st.vocab}
          <textarea
            rows={2}
            placeholder="followsito, Silksong, Hornet, Team Cherry"
            value={vocabText}
            onChange={(e) => setVocabText(e.target.value)}
          />
          <span className="hint">{st.vocabHint}</span>
        </label>
        <label>
          {st.fixes}
          <textarea
            rows={3}
            placeholder={"poloncito = followsito\nStillson = Silksong"}
            value={fixesText}
            onChange={(e) => setFixesText(e.target.value)}
          />
          <span className="hint">{st.fixesHint}</span>
        </label>
      </section>
      )}

      {tab === "performance" && (
      <>
      <section className="card">
        <div className="row spread">
          <h2>{st.computer}</h2>
          <button
            className="small-btn"
            disabled={detecting}
            onClick={async () => {
              setDetecting(true);
              try {
                setSystem(await api.redetectSystem());
                toast.ok(st.redetected);
              } catch (e) {
                toast.error(e);
              } finally {
                setDetecting(false);
              }
            }}
          >
            {detecting ? st.detecting : st.redetect}
          </button>
        </div>
        {system ? (
          <ul className="hw-list">
            <li><span>{st.processor}</span>{system.cpu} · {st.cores(system.cores)}</li>
            <li><span>{st.memory}</span>{Math.round(system.memoryGb)} GB</li>
            <li>
              <span>{st.graphics}</span>
              {system.gpu
                ? `${system.gpu.name}${system.gpu.memoryGb ? ` · ${Math.round(system.gpu.memoryGb)} GB` : system.gpu.vendor === "apple" ? ` · ${st.sharesMemory}` : ""}`
                : st.noGpu}
            </li>
            <li>
              <span>{st.videoEncoding}</span>
              {system.encoders.length ? system.encoders.map((e) => ENCODER_NAMES[e] ?? e).join(", ") : st.softwareOnly}
            </li>
          </ul>
        ) : (
          <p className="muted">{st.detecting}</p>
        )}
      </section>

      {system && (
        <section className="card">
          <div className="row spread">
            <h2>{st.picked}</h2>
            {(draft.performance !== "auto" || draft.encoder !== "auto" || draft.localAiQuality !== "auto" || draft.whisperModel !== "auto") && (
              <button
                className="small-btn"
                onClick={() =>
                  setDraft({ ...draft, performance: "auto", encoder: "auto", localAiQuality: "auto", whisperModel: "auto" })
                }
              >
                {st.useAuto}
              </button>
            )}
          </div>
          <HardwarePicks system={system} settings={draft} />
          <span className="hint">{st.pickedHint}</span>
        </section>
      )}

      <section className="card">
        <h2>{st.whileWorks}</h2>
        <div className="choice-grid four" role="radiogroup" aria-label={st.perfAria}>
          {(
            [
              ["auto", st.auto, system ? st.perfAutoOn(PERF_NAMES[system.recommended.performance]) : st.perfAutoPicks, ""],
              ["light", PERF_NAMES.light, st.perfText.light, st.perfNote.light],
              ["balanced", PERF_NAMES.balanced, st.perfText.balanced, st.perfNote.balanced],
              ["max", PERF_NAMES.max, st.perfText.max, st.perfNote.max],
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
        <h2>{st.engines}</h2>
        <div className="grid2">
          <label>
            {st.videoEncoding}
            <select value={draft.encoder ?? "auto"} onChange={(e) => update("encoder", e.target.value as Settings["encoder"])}>
              <option value="auto">{st.auto}{system ? ` (${ENCODER_NAMES[system.recommended.encoder] ?? system.recommended.encoder})` : ""}</option>
              <option value="hardware" disabled={!!system && system.encoders.length === 0}>{st.encoderHardware}</option>
              <option value="software">{st.encoderSoftware}</option>
            </select>
            <span className="hint">{st.encoderHint}</span>
          </label>
          <label>
            {st.renderQuality}
            <select
              value={draft.renderQuality ?? "standard"}
              onChange={(e) => update("renderQuality", e.target.value as Settings["renderQuality"])}
            >
              <option value="standard">{st.qualityStandard}</option>
              <option value="high">{st.qualityHigh}</option>
              <option value="max">{st.qualityMax}</option>
            </select>
            <span className="hint">{st.renderQualityHint}</span>
          </label>
          <label>
            {st.localAiQuality}
            <select
              value={draft.localAiQuality ?? "auto"}
              onChange={(e) => update("localAiQuality", e.target.value as Settings["localAiQuality"])}
            >
              <option value="auto">{st.auto}{system ? ` (${system.recommended.localAi === "high" ? st.high : st.standard})` : ""}</option>
              <option value="standard">{st.standardOption}</option>
              <option value="high">{st.highOption}</option>
            </select>
            <span className="hint">
              {draft.localAiQuality === "high" && system?.recommended.localAi !== "high"
                ? st.highSlow
                : st.highNeeds}
            </span>
          </label>
        </div>
        {system && system.level !== "ok" && (draft.whisperModel === "large-v3-turbo" || draft.whisperModel === "large-v3") && (
          <p className="hint">{st.smallTip}</p>
        )}
      </section>
      </>
      )}

      {tab === "defaults" && (
      <section className="card">
        <h2>{st.defaultsTitle}</h2>
        <div className="grid3">
          <label>
            {st.clipsPerStream}
            <input type="number" min={1} max={30} value={draft.clipCount} onChange={(e) => update("clipCount", +e.target.value)} />
          </label>
          <label>
            {st.shortestClip}
            <input type="number" min={5} max={180} value={draft.minClipSeconds} onChange={(e) => update("minClipSeconds", +e.target.value)} />
          </label>
          <label>
            {st.longestClip}
            <input type="number" min={5} max={180} value={draft.maxClipSeconds} onChange={(e) => update("maxClipSeconds", +e.target.value)} />
          </label>
        </div>
        <label>
          {text.newJob.captionLanguage}
          <select value={draft.subtitleLanguage} onChange={(e) => update("subtitleLanguage", e.target.value)}>
            {LANGUAGES.map((l) => (
              <option key={l.id} value={l.id}>
                {text.captionLanguages[l.id] ?? l.label}
              </option>
            ))}
          </select>
        </label>
        <label>
          {st.lookFor}
          <textarea rows={3} value={draft.defaultPrompt} onChange={(e) => update("defaultPrompt", e.target.value)} />
        </label>
        <label>
          {st.outputFolder}
          <div className="row">
            <button onClick={pickOutputDir}>{text.common.choose}</button>
            <span className="muted path">{draft.outputDir || st.defaultFolder}</span>
          </div>
        </label>
      </section>
      )}

      {tab === "changelog" && <Changelog />}
      {tab === "about" && <About />}

      {tab === "tools" && (
      <section className="card">
        <div className="row spread">
          <h2>{st.tabs.tools}</h2>
          <button onClick={() => refreshTools()}>{st.checkAgain}</button>
        </div>
        {!tools ? (
          <p className="muted">{text.common.checking}</p>
        ) : (
          <ul className="tools">
            {tools.map((t) => (
              <li key={t.id}>
                <span className={`pill ${t.path ? "ok" : "bad"}`}>{t.path ? st.found : st.missing}</span>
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
              {st.ytdlpKeep}
              <span className="hint">{st.ytdlpHint}</span>
            </span>
          </label>
          <button onClick={updateYtdlp} disabled={updatingYtdlp}>
            {updatingYtdlp ? st.ytdlpUpdating : st.ytdlpUpdate}
          </button>
        </div>
        <div className="ytdlp-update">
          <label className="check">
            <input
              type="checkbox"
              checked={draft.appAutoUpdate}
              onChange={(e) => update("appAutoUpdate", e.target.checked)}
            />
            <span>
              {st.appKeep}
              <span className="hint">{st.appHint}</span>
            </span>
          </label>
          <button onClick={checkApp} disabled={appUpdate.checking || appUpdate.installing}>
            {appUpdate.checking ? text.common.checking : st.checkUpdates}
          </button>
        </div>
        <label className="check">
          <input type="checkbox" checked={draft.notifications} onChange={(e) => update("notifications", e.target.checked)} />
          <span>
            {st.notifications}
            <span className="hint">{st.notificationsHint}</span>
          </span>
        </label>
        <label className="check">
          <input type="checkbox" checked={draft.normalizeAudio} onChange={(e) => update("normalizeAudio", e.target.checked)} />
          <span>
            {st.normalizeAudio}
            <span className="hint">{st.normalizeAudioHint}</span>
          </span>
        </label>
        <label className="check">
          <input type="checkbox" checked={draft.debugMode} onChange={(e) => update("debugMode", e.target.checked)} />
          <span>
            {st.debugMode}
            <span className="hint">{st.debugHint}</span>
          </span>
        </label>
      </section>
      )}

      <div className={`render-bar save-bar ${dirty ? "dirty" : ""}`}>
        <button className="primary" disabled={!dirty} onClick={save}>
          {st.save}
        </button>
        <span className="muted">{dirty ? st.unsaved : st.allSaved}</span>
      </div>
    </div>
  );
}
