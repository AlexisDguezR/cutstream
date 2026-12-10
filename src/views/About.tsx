import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { api } from "../lib/api";
import { BUILT_IN, DOWNLOADED, Notice, SHIPPED } from "../lib/licenses";
import { toast } from "../lib/toast";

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
                <Link url={n.source}>Source code</Link>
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
          <button onClick={openLog} title="What CutStream did and what went wrong: attach it to a bug report">
            Show log file
          </button>
          <button onClick={openTexts}>Show license texts</button>
        </span>
      </div>
      <p className="muted">
        CutStream runs these as separate programs or uses them as content. Each keeps its own license; the full texts
        ship with the app.
      </p>
      <List title="Shipped with the app" items={SHIPPED} />
      <List title="Downloaded when first used" items={DOWNLOADED} />
      <List title="Built in" items={BUILT_IN} />
    </section>
  );
}
