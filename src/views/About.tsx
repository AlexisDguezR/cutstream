import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { api } from "../lib/api";
import { BUILT_IN, DOWNLOADED, Notice, SHIPPED } from "../lib/licenses";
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

/** The note, with `noteLink`'s words as a link. */
function noteText(n: Notice) {
  const at = n.noteLink ? n.note!.indexOf(n.noteLink.text) : -1;
  if (!n.noteLink || at < 0) return n.note;
  const end = at + n.noteLink.text.length;
  return (
    <>
      {n.note!.slice(0, at)}
      <Link url={n.noteLink.url}>{n.noteLink.text}</Link>
      {n.note!.slice(end)}
    </>
  );
}

function List({ title, items }: { title: string; items: Notice[] }) {
  const text = useT();
  return (
    <>
      <h3>{title}</h3>
      <ul className="notices">
        {items.map((n) => (
          <li key={n.name}>
            <div>
              <Link url={n.url}>{n.name}</Link> <span className="pill">{n.license}</span>
            </div>
            {n.note && <div className="muted small">{noteText(n)}</div>}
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
