import { useEffect, useState } from "react";
import { api, FontInfo } from "../lib/api";
import { loadCaptionFont } from "../lib/fonts";
import { toast } from "../lib/toast";

interface Props {
  value: string;
  bold: boolean;
  onChange: (family: string) => void;
}

/**
 * The caption font: fonts every computer has, Google fonts (downloaded the
 * first time they're picked), and any other Google font added by name.
 */
export default function FontPicker({ value, bold, onChange }: Props) {
  const [fonts, setFonts] = useState<FontInfo[]>([]);
  const [name, setName] = useState("");
  const [busy, setBusy] = useState<string | null>(null);

  const refresh = () => api.captionFonts().then(setFonts).catch(() => {});
  useEffect(() => {
    refresh();
  }, []);

  const pick = (family: string) => {
    onChange(family);
    const f = fonts.find((x) => x.family === family);
    if (!f?.google || f.ready) return;
    setBusy(family);
    loadCaptionFont(family, bold)
      .then(refresh)
      .catch((e) => toast.error(`Couldn't download ${family}: ${e}`))
      .finally(() => setBusy(null));
  };

  const add = () => {
    const typed = name.trim();
    if (!typed) return;
    setBusy(typed);
    api
      .captionFont(typed, bold)
      .then((f) => {
        onChange(f.family);
        setName("");
        toast.ok(`${f.family} added`);
        return refresh();
      })
      .catch(toast.error)
      .finally(() => setBusy(null));
  };

  const system = fonts.filter((f) => !f.google);
  const google = fonts.filter((f) => f.google);
  const known = fonts.some((f) => f.family === value);

  return (
    <div className="field font-picker">
      <span>Font{busy ? ` · downloading ${busy}…` : ""}</span>
      <select value={value} onChange={(e) => pick(e.target.value)} disabled={!!busy}>
        {!known && <option value={value}>{value}</option>}
        <optgroup label="On every computer">
          {system.map((f) => (
            <option key={f.family} value={f.family}>
              {f.family}
            </option>
          ))}
        </optgroup>
        <optgroup label="Google Fonts">
          {google.map((f) => (
            <option key={f.family} value={f.family}>
              {f.family}
              {f.ready ? "" : " (downloads once)"}
            </option>
          ))}
        </optgroup>
      </select>
      <div className="row">
        <input
          value={name}
          placeholder="Another Google font, e.g. Poppins"
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && add()}
          disabled={!!busy}
        />
        <button onClick={add} disabled={!name.trim() || !!busy}>
          Add
        </button>
      </div>
      <span className="hint">Any font from fonts.google.com, free to use. Downloaded once, then works offline.</span>
    </div>
  );
}
