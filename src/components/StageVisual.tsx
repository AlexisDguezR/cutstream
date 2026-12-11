import { Stage } from "../lib/api";

interface Props {
  stage: Stage;
  hasLiveTranscript: boolean;
}

const WAVE_BARS = [
  0.35, 0.55, 0.4, 0.78, 0.92, 0.62, 0.48, 0.85, 0.66, 0.38, 0.72, 0.95, 0.58, 0.44, 0.82, 0.68,
  0.34, 0.74, 0.9, 0.52, 0.42, 0.8, 0.6, 0.36, 0.7, 0.88, 0.54, 0.46,
];

const AI_MOMENTS = [
  { left: "12%", width: "13%" },
  { left: "34%", width: "16%" },
  { left: "58%", width: "11%" },
  { left: "77%", width: "14%" },
];

/**
 * Calm, Night-Edit-Bay stage visualization shown below the progress card
 * during downloading, audio prep/analysis, and AI clip selection.
 * Hidden when the live transcript is already filling the screen (that card gets
 * a subtle edge accent instead).
 */
export default function StageVisual({ stage, hasLiveTranscript }: Props) {
  if (stage === "render" || (stage === "transcribe" && hasLiveTranscript)) {
    return null;
  }

  return (
    <div className="stage-visual" aria-hidden="true">
      {(stage === "download" || stage === "model") && (
        <div className="sv-download">
          <div className="sv-node">
            <span className="sv-dot" />
            <span className="sv-node-bars">
              <i />
              <i />
              <i />
            </span>
          </div>
          <div className="sv-pipe">
            <div className="sv-packets" />
          </div>
          <div className="sv-node sv-node-dest">
            <span className="sv-reel" />
          </div>
        </div>
      )}

      {(stage === "prepare" || stage === "speech" || stage === "analyze" || stage === "transcribe") && (
        <div className="sv-wave">
          <div className="sv-scan" />
          {WAVE_BARS.map((h, i) => (
            <span
              key={i}
              className="sv-bar"
              style={{
                height: `${Math.round(h * 100)}%`,
                animationDelay: `${(i % 7) * 90}ms`,
              }}
            />
          ))}
        </div>
      )}

      {stage === "ai" && (
        <div className="sv-ai">
          <div className="sv-track">
            <div className="sv-beam" />
            {AI_MOMENTS.map((m, i) => (
              <span
                key={i}
                className="sv-clip-hit"
                style={{
                  left: m.left,
                  width: m.width,
                  animationDelay: `${i * 0.55}s`,
                }}
              />
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
