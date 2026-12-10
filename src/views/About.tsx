import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { api } from "../lib/api";
import { BUILT_IN, DOWNLOADED, local, Notice, SHIPPED } from "../lib/licenses";
import { toast } from "../lib/toast";
import { useT } from "../i18n";

function Link({ url, children }: { url: string; children: React.ReactNode }) {
  return (
    <a
      href={url}
      onClick={(e) => {
        e.preventDefault();
        openUrl(url).catch(toast.error);
      }}
    >
      {children}
    </a>
  );
}

/** The note in `lang`, with `noteLink`'s words as a link. */
function noteText(n: Notice, lang: "en" | "es") {
  const note = local(n.note ?? "", lang);
  const link = n.noteLink && local(n.noteLink.text, lang);
  const at = link ? note.indexOf(link) : -1;
  if (!n.noteLink || !link || at < 0) return note;
  return (
    <>
      {note.slice(0, at)}
      <Link url={n.noteLink.url}>{link}</Link>
      {note.slice(at + link.length)}
    </>
  );
}

function List({ title, items }: { title: string; items: Notice[] }) {
  const text = useT();
  const lang = text.locale.startsWith("es") ? "es" : "en";
  return (
    <>
      <h3>{title}</h3>
      <ul className="notices">
        {items.map((n) => (
          <li key={n.url}>
            <div>
              <Link url={n.url}>{local(n.name, lang)}</Link> <span className="pill">{local(n.license, lang)}</span>
            </div>
            {n.note && <div className="muted small">{noteText(n, lang)}</div>}
            {n.source && (
              <div className="small">
                <Link url={n.source}>{text.about.sourceCode}</Link>
              </div>
            )}
          </li>
        ))}
      </ul>
    </>
  );
}

/** Put `text` on the clipboard (the textarea way if the clipboard API refuses). */
async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const area = document.createElement("textarea");
    area.value = text;
    area.style.position = "fixed";
    area.style.opacity = "0";
    document.body.appendChild(area);
    area.select();
    const ok = document.execCommand("copy");
    area.remove();
    if (!ok) throw new Error("copy failed");
  }
}

/** Settings → About: the app's version and third-party licenses. */
export default function About() {
  const a = useT().about;
  const [version, setVersion] = useState("");
  useEffect(() => {
    getVersion().then(setVersion).catch(() => {});
  }, []);

  const openLog = () =>
    api
      .logFile()
      .then((f) => revealItemInDir(f))
      .catch(toast.error);

  const copyDebug = () =>
    api
      .debugInfo()
      .then((info) => copyText(info))
      .then(() => toast.ok(a.debugCopied))
      .catch(toast.error);

  const openTexts = () =>
    api
      .noticesFile()
      .then((f) => revealItemInDir(f))
      .catch(toast.error);

  return (
    <section className="card about">
      <div className="row spread">
        <h2>CutStream {version}</h2>
        <span className="row">
          <button onClick={copyDebug} title={a.copyDebugTitle}>
            {a.copyDebug}
          </button>
          <button onClick={openLog} title={a.showLogTitle}>
            {a.showLog}
          </button>
          <button onClick={openTexts}>{a.showLicenses}</button>
        </span>
      </div>
      <p className="muted">{a.intro}</p>
      <List title={a.shipped} items={SHIPPED} />
      <List title={a.downloaded} items={DOWNLOADED} />
      <List title={a.builtIn} items={BUILT_IN} />
    </section>
  );
}
