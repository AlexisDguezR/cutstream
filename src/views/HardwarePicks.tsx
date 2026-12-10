import { ENCODER_NAMES, Settings, SystemInfo } from "../lib/api";
import { Dict, useT } from "../i18n";

type PickId = "performance" | "encoding" | "localAi" | "speech";

/** Why "auto" chose what it did, in plain words. */
function reasons(s: SystemInfo, text: Dict) {
  const h = text.hardware;
  const gb = Math.round(s.memoryGb);
  const vram = s.gpu?.memoryGb ? Math.round(s.gpu.memoryGb) : null;
  const r = s.recommended;
  const picks: { id: PickId; pick: string; why: string }[] = [
    {
      id: "performance",
      pick: text.settings.perf[r.performance],
      why:
        r.performance === "light"
          ? h.perfLight(gb, s.cores)
          : r.performance === "max"
            ? h.perfMax(gb, s.cores, vram)
            : h.perfBalanced(gb, s.cores),
    },
    {
      id: "encoding",
      pick: ENCODER_NAMES[r.encoder] ?? r.encoder,
      why: r.encoder === "libx264" ? h.encoderSoftware : h.encoderHardware,
    },
    {
      id: "localAi",
      pick: r.localAi === "high" ? h.localHigh : h.localStandard,
      why: r.localAi === "high" ? h.localHighWhy : h.localStandardWhy,
    },
    {
      id: "speech",
      pick: text.settings.whisperModels[r.whisperModel]?.split(" (")[0] ?? r.whisperModel,
      why: r.whisperModel === "large-v3" ? h.speechLarge : r.whisperModel === "small" ? h.speechSmall : h.speechBalanced,
    },
  ];
  return picks;
}

/** "Picked for this computer": each auto decision and why. When
 * `settings` is given, a setting changed by hand shows as overridden. */
export default function HardwarePicks({ system, settings }: { system: SystemInfo; settings?: Settings }) {
  const text = useT();
  const overridden: Partial<Record<PickId, boolean>> = settings
    ? {
        performance: settings.performance !== "auto",
        encoding: settings.encoder !== "auto",
        localAi: settings.localAiQuality !== "auto",
        speech: settings.whisperModel !== "auto",
      }
    : {};
  return (
    <ul className="picks">
      {reasons(system, text).map((p) => (
        <li key={p.id}>
          <span className="pick-what">{text.hardware[p.id]}</span>
          <span className="pick-choice">
            {p.pick}
            {overridden[p.id] && <span className="pick-override">{text.hardware.changed}</span>}
          </span>
          <span className="hint">{p.why}</span>
        </li>
      ))}
    </ul>
  );
}
