import { ENCODER_NAMES, Settings, SystemInfo, WHISPER_MODELS } from "../lib/api";

const PERF = {
  light: "Keep my computer fast",
  balanced: "Balanced",
  max: "Max speed",
} as const;

/** Why "auto" chose what it did, in plain words. */
function reasons(s: SystemInfo) {
  const gb = Math.round(s.memoryGb);
  const vram = s.gpu?.memoryGb ? Math.round(s.gpu.memoryGb) : null;
  const r = s.recommended;
  return [
    {
      what: "Performance",
      pick: PERF[r.performance],
      why:
        r.performance === "light"
          ? `${gb} GB of memory and ${s.cores} cores: heavy steps go one at a time so the computer stays usable.`
          : r.performance === "max"
            ? `${gb} GB of memory and ${s.cores} cores${vram ? ` plus a ${vram} GB graphics card` : ""}: room to use everything.`
            : `${gb} GB of memory and ${s.cores} cores: fast, while leaving room for your other apps.`,
    },
    {
      what: "Video encoding",
      pick: ENCODER_NAMES[r.encoder] ?? r.encoder,
      why:
        r.encoder === "libx264"
          ? "No working hardware encoder found, so clips are encoded by the processor."
          : "The graphics hardware encodes clips: same quality, and the processor stays free.",
    },
    {
      what: "Local AI",
      pick: r.localAi === "high" ? "High (30B model)" : "Standard (4B model)",
      why:
        r.localAi === "high"
          ? "Enough graphics and system memory for the bigger model: better picks and titles."
          : "The 2.5 GB model fits this computer. High needs a 10 GB+ graphics card and 24 GB of memory.",
    },
    {
      what: "Speech model",
      pick: WHISPER_MODELS.find((m) => m.id === r.whisperModel)?.label.split(" (")[0] ?? r.whisperModel,
      why:
        r.whisperModel === "large-v3"
          ? "A strong graphics card makes the most accurate model fast."
          : r.whisperModel === "small"
            ? "Low memory: the small model keeps transcription possible."
            : "The best balance of accuracy and speed here.",
    },
  ];
}

/** "Picked for this computer": each auto decision and why. When
 * `settings` is given, a setting changed by hand shows as overridden. */
export default function HardwarePicks({ system, settings }: { system: SystemInfo; settings?: Settings }) {
  const overridden: Record<string, boolean> = settings
    ? {
        Performance: settings.performance !== "auto",
        "Video encoding": settings.encoder !== "auto",
        "Local AI": settings.localAiQuality !== "auto",
        "Speech model": settings.whisperModel !== "auto",
      }
    : {};
  return (
    <ul className="picks">
      {reasons(system).map((p) => (
        <li key={p.what}>
          <span className="pick-what">{p.what}</span>
          <span className="pick-choice">
            {p.pick}
            {overridden[p.what] && <span className="pick-override">You changed this</span>}
          </span>
          <span className="hint">{p.why}</span>
        </li>
      ))}
    </ul>
  );
}
