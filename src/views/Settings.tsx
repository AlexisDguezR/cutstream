import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, Settings, ToolStatus, CLAUDE_MODELS, WHISPER_MODELS } from "../lib/api";

interface Props {
  settings: Settings;
  hasKey: boolean;
  onSaved: (s: Settings) => void;
  onKeyChange: (has: boolean) => void;
}

export default function SettingsView({ settings, hasKey, onSaved, onKeyChange }: Props) {
  const [draft, setDraft] = useState(settings);
  const [keyInput, setKeyInput] = useState("");
  const [tools, setTools] = useState<ToolStatus[] | null>(null);
  const [status, setStatus] = useState<{ kind: "ok" | "error"; text: string } | null>(null);

  const refreshTools = () => {
    setTools(null);
    api.checkTools().then(setTools).catch((e) => setStatus({ kind: "error", text: String(e) }));
  };
  useEffect(refreshTools, []);

  const update = <K extends keyof Settings>(k: K, v: Settings[K]) => setDraft({ ...draft, [k]: v });

  async function saveKey() {
    try {
      await api.setApiKey(keyInput);
      setKeyInput("");
      onKeyChange(true);
      setStatus({ kind: "ok", text: "API key saved to the system keychain." });
    } catch (e) {
      setStatus({ kind: "error", text: String(e) });
    }
  }

  async function removeKey() {
    try {
      await api.clearApiKey();
      onKeyChange(false);
      setStatus({ kind: "ok", text: "API key removed." });
    } catch (e) {
      setStatus({ kind: "error", text: String(e) });
    }
  }

  async function pickOutputDir() {
    const dir = await open({ directory: true, multiple: false });
    if (typeof dir === "string") update("outputDir", dir);
  }

  async function save() {
    try {
      await api.saveSettings(draft);
      onSaved(draft);
      setStatus({ kind: "ok", text: "Settings saved." });
    } catch (e) {
      setStatus({ kind: "error", text: String(e) });
    }
  }

  return (
    <div className="page">
      <header>
        <h1>Settings</h1>
      </header>

      {status && <div className={`banner ${status.kind}`}>{status.text}</div>}

      <section className="card">
        <h2>Anthropic API key</h2>
        <p className="muted">
          Stored in your system keychain. It never leaves this computer except to call the Claude API.
        </p>
        {hasKey ? (
          <div className="row">
            <span className="pill ok">Key saved</span>
            <button onClick={removeKey}>Remove</button>
          </div>
        ) : (
          <div className="row">
            <input
              type="password"
              placeholder="sk-ant-…"
              value={keyInput}
              onChange={(e) => setKeyInput(e.target.value)}
            />
            <button className="primary" disabled={!keyInput.trim()} onClick={saveKey}>Save key</button>
          </div>
        )}
      </section>

      <section className="card">
        <h2>Models</h2>
        <div className="grid2">
          <label>
            Claude model (picks the moments)
            <select value={draft.claudeModel} onChange={(e) => update("claudeModel", e.target.value)}>
              {CLAUDE_MODELS.map((m) => <option key={m.id} value={m.id}>{m.label}</option>)}
            </select>
          </label>
          <label>
            Whisper model (transcription)
            <select value={draft.whisperModel} onChange={(e) => update("whisperModel", e.target.value)}>
              {WHISPER_MODELS.map((m) => <option key={m.id} value={m.id}>{m.label}</option>)}
            </select>
          </label>
        </div>
      </section>

      <section className="card">
        <h2>Defaults</h2>
        <label>
          Default prompt
          <textarea rows={3} value={draft.defaultPrompt} onChange={(e) => update("defaultPrompt", e.target.value)} />
        </label>
        <label>
          Output folder
          <div className="row">
            <button onClick={pickOutputDir}>Choose…</button>
            <span className="muted path">{draft.outputDir || "~/Movies/Clipper (default)"}</span>
          </div>
        </label>
        <div className="actions">
          <button className="primary" onClick={save}>Save settings</button>
        </div>
      </section>

      <section className="card">
        <div className="row spread">
          <h2>Tools</h2>
          <button onClick={refreshTools}>Check again</button>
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
                    {t.path ? `${t.path}${t.version ? ` · ${t.version}` : ""}` : <>Install with <code>{t.installHint}</code></>}
                  </div>
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
