import { useEffect, useState } from "react";
import { api, FontInfo } from "../lib/api";
import { loadCaptionFont } from "../lib/fonts";
import { toast } from "../lib/toast";
import { t, useT } from "../i18n";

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
  const text = useT();
  const ft = text.fonts;
  const [fonts, setFonts] = useState<FontInfo[]>([]);
  const [name, setName] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  // Why the chosen Google font couldn't be downloaded (offline), if so.
  const [failed, setFailed] = useState<{ family: string; reason: string } | null>(null);

  const refresh = () => api.captionFonts().then(setFonts).catch(() => {});
  useEffect(() => {
    refresh();
  }, []);

  /** Download a Google font that isn't here yet; say so if it can't. */
  const fetchFont = (family: string) => {
    setBusy(family);
    setFailed(null);
    loadCaptionFont(family, bold)
      .then(refresh)
      .catch((e) => setFailed({ family, reason: String(e) }))
      .finally(() => setBusy(null));
  };

  // The chosen font, checked each time Settings opens: it may have been
  // picked offline, or its files deleted.
  const chosen = fonts.find((f) => f.family === value);
  useEffect(() => {
    if (chosen?.google && !chosen.ready && busy !== value) fetchFont(value);
  }, [chosen?.family, chosen?.ready]);

  const pick = (family: string) => {
    onChange(family);
    setFailed(null);
    const f = fonts.find((x) => x.family === family);
    if (!f?.google || f.ready) return;
    fetchFont(family);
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
        toast.ok(t().fonts.added(f.family));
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
      <span>{ft.font}{busy ? ft.downloading(busy) : ""}</span>
      <select value={value} onChange={(e) => pick(e.target.value)} disabled={!!busy}>
        {!known && <option value={value}>{value}</option>}
        <optgroup label={ft.everyComputer}>
          {system.map((f) => (
            <option key={f.family} value={f.family}>
              {f.family}
            </option>
          ))}
        </optgroup>
        <optgroup label={ft.google}>
          {google.map((f) => (
            <option key={f.family} value={f.family}>
              {f.family}
              {f.ready ? "" : ft.downloadsOnce}
            </option>
          ))}
        </optgroup>
      </select>
      <div className="row">
        <input
          value={name}
          placeholder={ft.anotherPlaceholder}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && add()}
          disabled={!!busy}
        />
        <button onClick={add} disabled={!name.trim() || !!busy}>
          {text.common.add}
        </button>
      </div>
      {failed?.family === value && (
        <div className="font-warning" role="alert">
          <span>{ft.notDownloaded(value, failed.reason)}</span>
          <button className="small-btn" onClick={() => fetchFont(value)} disabled={!!busy}>
            {text.review.tryAgain}
          </button>
        </div>
      )}
      <span className="hint">{ft.hint}</span>
    </div>
  );
}
