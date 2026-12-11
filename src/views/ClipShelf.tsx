import { useEffect, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, Clip, Post } from "../lib/api";
import { copyText } from "../lib/clipboard";
import { fileManagerName } from "../lib/platform";
import { toast } from "../lib/toast";
import { useT } from "../i18n";

interface Props {
  jobId: string;
  /** Kept clips whose rendered file is up to date. */
  clips: Clip[];
  /** A render just finished: bring the shelf into view and light it up once. */
  justRendered: boolean;
  onSelect: (id: string) => void;
  onError: (msg: string) => void;
}

/** The finished clips, ready to post: play, copy the post text, show the file. */
export default function ClipShelf({ jobId, clips, justRendered, onSelect, onError }: Props) {
  const rv = useT().review;
  const [posts, setPosts] = useState<Record<string, Post>>({});
  const root = useRef<HTMLElement>(null);

  // Again when the set of finished clips changes (post text may be written meanwhile).
  const ids = clips.map((c) => c.id).join(",");
  useEffect(() => {
    api
      .getPosts(jobId)
      .then((p) => setPosts(p.clips))
      .catch(() => {});
  }, [jobId, ids]);

  useEffect(() => {
    if (justRendered) root.current?.scrollIntoView({ block: "nearest", behavior: "smooth" });
  }, [justRendered]);

  const copy = (post: Post) =>
    copyText([post.title, post.caption, post.hashtags.join(" ")].filter(Boolean).join("\n\n"))
      .then(() => toast.ok(rv.postCopied))
      .catch(toast.error);
  const reveal = (path: string) => revealItemInDir(path).catch((e) => onError(String(e)));

  return (
    <section ref={root} className={`card ready-shelf ${justRendered ? "fresh" : ""}`} aria-label={rv.shelfTitle(clips.length)}>
      <div className="row spread">
        <h2>{rv.shelfTitle(clips.length)}</h2>
        <button className="small-btn" onClick={() => reveal(clips[0].output!)}>
          {rv.openFolder}
        </button>
      </div>
      <ul className="ready-strip">
        {clips.map((c) => {
          const post = posts[c.id];
          return (
            <li key={c.id} className="ready-tile">
              <video
                key={c.renderedKey}
                src={`${convertFileSrc(c.output!)}?v=${c.renderedKey}#t=0.5`}
                controls
                preload="metadata"
              />
              <button className="link-btn ready-title" onClick={() => onSelect(c.id)} title={rv.shelfEdit}>
                {c.title}
              </button>
              <div className="ready-actions">
                <button className="small-btn" disabled={!post} onClick={() => post && copy(post)} title={post ? undefined : rv.shelfNoPost}>
                  {rv.shelfCopy}
                </button>
                <button className="small-btn" onClick={() => reveal(c.output!)}>
                  {fileManagerName()}
                </button>
              </div>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
