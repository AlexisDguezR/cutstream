import { CaptionStyle } from "../lib/api";
import FontPicker from "./FontPicker";
import { ColorPicker } from "./CtaEditor";
import { useT } from "../i18n";

/** How captions look: font, size, colors, highlight and placement. */
export default function CaptionControls({
  style,
  onChange,
}: {
  style: CaptionStyle;
  onChange: (patch: Partial<CaptionStyle>) => void;
}) {
  const c = useT().captions;
  return (
    <div className="caption-controls">
      <FontPicker value={style.font} bold={style.bold} onChange={(font) => onChange({ font })} />
      <label>
        {c.size(style.size)}
        <input type="range" min={40} max={160} value={style.size} onChange={(e) => onChange({ size: Number(e.target.value) })} />
      </label>
      <div className="layout-toggles">
        {style.font !== "Arial Black" && style.font !== "Impact" && (
          <label className="check">
            <input type="checkbox" checked={style.bold} onChange={(e) => onChange({ bold: e.target.checked })} />
            {c.bold}
          </label>
        )}
        <label className="check">
          <input type="checkbox" checked={style.uppercase} onChange={(e) => onChange({ uppercase: e.target.checked })} />
          {c.uppercase}
        </label>
        <label className="check">
          <input type="checkbox" checked={style.shadow} onChange={(e) => onChange({ shadow: e.target.checked })} />
          {c.shadow}
        </label>
      </div>
      <div className="color-rows">
        {(
          [
            ["color", c.text],
            ["highlight", c.spokenWord],
            ["outlineColor", c.outline],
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
        <span>{c.spokenWord}</span>
        <div className="segmented">
          {(
            [
              ["color", c.modes.color],
              ["pop", c.modes.pop],
              ["box", c.modes.box],
              ["none", c.modes.none],
            ] as const
          ).map(([id, label]) => (
            <button key={id} className={style.highlightMode === id ? "active" : ""} onClick={() => onChange({ highlightMode: id })}>
              {label}
            </button>
          ))}
        </div>
      </div>
      <label className="check" title={style.highlightMode === "box" ? c.revealNoBox : undefined}>
        <input
          type="checkbox"
          checked={style.reveal && style.highlightMode !== "box"}
          disabled={style.highlightMode === "box"}
          onChange={(e) => onChange({ reveal: e.target.checked })}
        />
        <span>
          {c.reveal} <span className="hint">· {style.highlightMode === "box" ? c.revealNoBox : c.revealHint}</span>
        </span>
      </label>
      <div className="field">
        <span>{c.wordsAtATime}</span>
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
          {c.outlinePx(style.outline)}
          <input type="range" min={0} max={16} value={style.outline} onChange={(e) => onChange({ outline: Number(e.target.value) })} />
        </label>
        <label>
          {c.height(Math.round(style.position * 100))}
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
