import { CaptionStyle } from "../lib/api";
import FontPicker from "./FontPicker";
import { ColorPicker } from "./CtaEditor";

/** How captions look: font, size, colors, highlight and placement. */
export default function CaptionControls({
  style,
  onChange,
}: {
  style: CaptionStyle;
  onChange: (patch: Partial<CaptionStyle>) => void;
}) {
  return (
    <div className="caption-controls">
      <FontPicker value={style.font} bold={style.bold} onChange={(font) => onChange({ font })} />
      <label>
        Size · {style.size}
        <input type="range" min={40} max={160} value={style.size} onChange={(e) => onChange({ size: Number(e.target.value) })} />
      </label>
      <div className="layout-toggles">
        {style.font !== "Arial Black" && style.font !== "Impact" && (
          <label className="check">
            <input type="checkbox" checked={style.bold} onChange={(e) => onChange({ bold: e.target.checked })} />
            Bold
          </label>
        )}
        <label className="check">
          <input type="checkbox" checked={style.uppercase} onChange={(e) => onChange({ uppercase: e.target.checked })} />
          UPPERCASE
        </label>
        <label className="check">
          <input type="checkbox" checked={style.shadow} onChange={(e) => onChange({ shadow: e.target.checked })} />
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
              <ColorPicker value={style[key]} active onChange={(v) => onChange({ [key]: v })} />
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
            <button key={id} className={style.highlightMode === id ? "active" : ""} onClick={() => onChange({ highlightMode: id })}>
              {label}
            </button>
          ))}
        </div>
      </div>
      <div className="field">
        <span>Words at a time</span>
        <div className="segmented">
          {[1, 2, 3, 4, 5].map((n) => (
            <button key={n} className={style.maxWords === n ? "active" : ""} onClick={() => onChange({ maxWords: n })}>
              {n}
            </button>
          ))}
        </div>
      </div>
      <div className="grid2">
        <label>
          Outline · {style.outline}px
          <input type="range" min={0} max={16} value={style.outline} onChange={(e) => onChange({ outline: Number(e.target.value) })} />
        </label>
        <label>
          Height · {Math.round(style.position * 100)}% from the bottom
          <input
            type="range"
            min={5}
            max={85}
            value={Math.round(style.position * 100)}
            onChange={(e) => onChange({ position: Number(e.target.value) / 100 })}
          />
        </label>
      </div>
    </div>
  );
}
