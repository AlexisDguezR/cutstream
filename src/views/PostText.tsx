import { useEffect, useState } from "react";
import { api, events, Post } from "../lib/api";
import { confirmIfBusy } from "../lib/busy";
import { copyText } from "../lib/clipboard";
import { toast } from "../lib/toast";
import { useT } from "../i18n";

interface Props {
  jobId: string;
  clipId: string;
  /** The kept clips: "Write" does the ones without text yet, this one too. */
  keptIds: string[];
  /** The cloud AI's name, or null for the local model. */
  aiName: string | null;
}

/** A clip's post text (posts.rs): title, caption and hashtags to paste when posting it. */
export default function PostText({ jobId, clipId, keptIds, aiName }: Props) {
  const text = useT();
  const rv = text.review;
  const [posts, setPosts] = useState<Record<string, Post>>({});
  const [draft, setDraft] = useState<Post | null>(null);
  const [writing, setWriting] = useState(false);
  const [progress, setProgress] = useState("");

  useEffect(() => {
    api
      .getPosts(jobId)
      .then((p) => setPosts(p.clips))
      .catch(() => {});
  }, [jobId]);
  const post = posts[clipId] ?? null;
  useEffect(() => setDraft(post), [post]);

  useEffect(() => {
    if (!writing) return;
    const off = events.onPostsProgress((p) => p.jobId === jobId && setProgress(p.detail));
    return () => {
      off.then((f) => f());
    };
  }, [writing, jobId]);

  const write = async (only: string[]) => {
    // The local model is heavy; cloud AI barely uses this computer.
    if (!aiName && !(await confirmIfBusy("localAi", jobId))) return;
    setWriting(true);
    setProgress("");
    try {
      const p = await api.writePosts(jobId, only);
      setPosts(p.clips);
    } catch (e) {
      // Earlier 6-clip batches may have been saved before cancel/failure.
      api.getPosts(jobId).then((p) => setPosts(p.clips)).catch(() => {});
      toast.error(String(e));
    } finally {
      setWriting(false);
    }
  };

  const save = (next: Post) => {
    if (JSON.stringify(next) === JSON.stringify(post)) return;
    api
      .savePost(jobId, clipId, next)
      .then((p) => setPosts(p.clips))
      .catch(toast.error);
  };

  const copy = (text: string) =>
    copyText(text)
      .then(() => toast.ok(rv.postCopied))
      .catch(toast.error);
  const all = (p: Post) => [p.title, p.caption, p.hashtags.join(" ")].filter(Boolean).join("\n\n");

  // "Write" does this clip and every kept clip that has no text yet, sharing the model's start.
  const missing = [...new Set([clipId, ...keptIds])].filter((id) => !posts[id]);

  return (
    <div className="post-text">
      <div className="row spread">
        <span className="field-label">{rv.postText}</span>
        {writing ? (
          <span className="row">
            <span className="hint">{progress || rv.postWriting}</span>
            <button className="small-btn" onClick={() => api.cancelJob(jobId)}>
              {text.job.cancel}
            </button>
          </span>
        ) : post ? (
          <span className="row">
            <button className="small-btn" onClick={() => draft && copy(all(draft))}>
              {rv.postCopyAll}
            </button>
            <button className="link-btn" onClick={() => write([clipId])} title={rv.postRewriteTitle}>
              {rv.postRewrite}
            </button>
          </span>
        ) : (
          <button className="small-btn" onClick={() => write(missing)}>
            {missing.length > 1 ? rv.postWriteMany(missing.length) : rv.postWrite}
          </button>
        )}
      </div>
      {draft && !writing ? (
        <div className="post-fields">
          <label>
            <span className="hint">{rv.postTitle}</span>
            <input
              value={draft.title}
              maxLength={100}
              onChange={(e) => setDraft({ ...draft, title: e.target.value })}
              onBlur={() => save(draft)}
            />
          </label>
          <label>
            <span className="hint">{rv.postCaption}</span>
            <textarea
              value={draft.caption}
              rows={3}
              onChange={(e) => setDraft({ ...draft, caption: e.target.value })}
              onBlur={() => save(draft)}
            />
          </label>
          <label>
            <span className="hint">{rv.postHashtags}</span>
            <input
              value={draft.hashtags.join(" ")}
              onChange={(e) => setDraft({ ...draft, hashtags: e.target.value.split(/\s+/) })}
              onBlur={() => save({ ...draft, hashtags: draft.hashtags.filter(Boolean) })}
            />
          </label>
        </div>
      ) : (
        !writing && <span className="hint">{aiName ? rv.postHintCloud(aiName) : rv.postHintLocal}</span>
      )}
    </div>
  );
}
