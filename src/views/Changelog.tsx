import { Fragment, useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import en from "../../CHANGELOG.md?raw";
import es from "../../CHANGELOG.es.md?raw";
import { useT } from "../i18n";

interface Release {
  /** "v1.0.6", or "Unreleased". */
  version: string;
  /** Release day, "2026-12-13", when the heading has one. */
  date?: string;
  /** Lines in order: list items and paragraphs. */
  lines: { item: boolean; text: string }[];
}

/** The `## ` sections of a changelog, newest first, skipping the intro. */
function parse(md: string): Release[] {
  const releases: Release[] = [];
  for (const raw of md.split(/\r?\n/)) {
    const line = raw.trim();
    if (line.startsWith("## ")) {
      // "## v1.0.6 · 2026-12-13"
      const [version, date] = line.slice(3).split("·").map((s) => s.trim());
      releases.push({ version, date: /^\d{4}-\d{2}-\d{2}$/.test(date ?? "") ? date : undefined, lines: [] });
    } else if (line && releases.length) {
      const item = line.startsWith("- ");
      releases[releases.length - 1].lines.push({ item, text: item ? line.slice(2) : line });
    }
  }
  return releases.filter((r) => r.lines.length);
}

/** `**bold**` as <strong>, the rest as text. */
function rich(text: string) {
  return text.split("**").map((part, i) => (i % 2 ? <strong key={i}>{part}</strong> : <Fragment key={i}>{part}</Fragment>));
}

/** Settings → What's new: CHANGELOG.md, or CHANGELOG.es.md in Spanish. */
export default function Changelog() {
  const text = useT();
  const c = text.changelog;
  const [version, setVersion] = useState("");
  useEffect(() => {
    getVersion().then(setVersion).catch(() => {});
  }, []);
  const releases = parse(text.locale.startsWith("es") ? es : en);
  // A calendar day, not a moment: read at noon so no time zone moves it.
  const day = (d: string) => new Date(`${d}T12:00:00`).toLocaleDateString(text.locale, { year: "numeric", month: "long", day: "numeric" });

  return (
    <section className="card changelog">
      <h2>{c.title}</h2>
      <p className="muted">{c.intro}</p>
      {releases.map((r) => {
        const current = r.version.replace(/^v/, "") === version;
        // Each run of list items becomes one list; other lines, paragraphs.
        const blocks: { item: boolean; texts: string[] }[] = [];
        for (const l of r.lines) {
          const last = blocks[blocks.length - 1];
          if (l.item && last?.item) last.texts.push(l.text);
          else blocks.push({ item: l.item, texts: [l.text] });
        }
        return (
          <div key={r.version} className="changelog-release">
            <h3>
              {r.version === "Unreleased" ? c.unreleased : r.version}
              {r.date && <span className="muted changelog-date">{day(r.date)}</span>}
              {current && <span className="pill">{c.installed}</span>}
            </h3>
            {blocks.map((b, i) =>
              b.item ? (
                <ul key={i}>
                  {b.texts.map((t, j) => (
                    <li key={j}>{rich(t)}</li>
                  ))}
                </ul>
              ) : (
                <p key={i}>{rich(b.texts[0])}</p>
              ),
            )}
          </div>
        );
      })}
    </section>
  );
}
