// Typed wrappers around the Rust commands in src-tauri/src/lib.rs.
// Keep these in sync with the Rust structs (fields are camelCase on both sides).
import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import type { PlatformId } from "./platforms";

export type CropMode = "center" | "blur" | "split";

export type LayoutKind = "blur" | "center" | "stacked" | "circle" | "rounded";

/** A rectangle in fractions (0–1) of the stream's frame. */
export interface CamRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** A camera found in a stream's frames (facecam.rs Camera). */
export interface FoundCamera {
  /** The camera's box, in fractions of the frame. */
  rect: CamRect;
  /** The faces in it, in fractions of the frame. */
  faces: CamRect;
  people: number;
  /** Frames it was seen in. */
  frames: number;
}

/** What the facecam search saw, most likely camera first (facecam.rs Found). */
export interface FoundFacecam {
  cameras: FoundCamera[];
  /** Frames looked at. */
  frames: number;
}

/** How captions look; a general setting (see captions.rs). */
export interface CaptionStyle {
  font: string;
  bold: boolean;
  /** ASS font size on the 1080×1920 clip. */
  size: number;
  color: string;
  highlight: string;
  /** "reveal": words pop in one by one as they're spoken (captions.rs). */
  highlightMode: "color" | "pop" | "box" | "reveal" | "none";
  outlineColor: string;
  outline: number;
  shadow: boolean;
  /** Bottom of the text, as a share of the height from the bottom. */
  position: number;
  uppercase: boolean;
  maxWords: number;
  /** Key words in their own color and size (keywords.rs picks them). */
  keyWords: boolean;
  keyColor: string;
  /** Key words' size, in percent of the others'. */
  keyScale: number;
}

/** Each clip's key words and the user's marks (keywords.rs ForReview). */
export interface KeyWords {
  /** Start (ms) of each key word, by clip id. */
  clips: Record<string, number[]>;
  /** Words the user made key (on) or not (off), by start. */
  marks: { on: number[]; off: number[] };
  /** Clips whose key words the AI picked (keywords.rs AiPick). */
  ai: string[];
}

/** A translated caption line (translate.rs Line). */
export interface TranslationLine {
  /** ms on the source's clock. */
  start: number;
  end: number;
  /** What was said. */
  source: string;
  /** The translation; empty removes the line's captions. */
  text: string;
  /** Fixed by the user. */
  edited: boolean;
}

/** A clip's title in the captions' language, for the hook (translate.rs Title). */
export interface TranslatedTitle {
  /** The title it translates. */
  source: string;
  text: string;
  /** Fixed by the user. */
  edited: boolean;
}

/** Translated lines and hook titles by clip id (translate.rs ForReview). */
export interface Translations {
  lines: Record<string, TranslationLine[]>;
  titles: Record<string, TranslatedTitle>;
}

/** A caption font (fonts.rs FontInfo). */
export interface FontInfo {
  /** The family as Google Fonts writes it, or the system font's name. */
  family: string;
  google: boolean;
  /** Downloaded (always true for system fonts). */
  ready: boolean;
  /** The downloaded file, for the preview to load. */
  file: string | null;
  /** em ÷ the height libass sizes the font by. */
  em: number | null;
}

export interface ChannelVideo {
  url: string;
  title: string;
  durationMs: number | null;
  views: number | null;
  thumbnail: string | null;
  /** Unix seconds, when the platform gives it. */
  timestamp: number | null;
}

export interface ChannelFeed {
  videos: ChannelVideo[];
  /** YouTube: the tab listed ("streams" or "videos"). */
  tab: string | null;
}

export interface SystemInfo {
  memoryGb: number;
  cores: number;
  cpu: string;
  appleSilicon: boolean;
  gpu: { name: string; vendor: string; memoryGb: number | null } | null;
  /** Hardware encoders that passed a test encode, best first. */
  encoders: string[];
  /** "ok", "tight" (keep big apps closed during heavy steps) or "low". */
  level: "ok" | "tight" | "low";
  /** What "auto" settings become on this computer. */
  recommended: { performance: Performance; encoder: string; localAi: "standard" | "high"; whisperModel: string };
}

export type Performance = "light" | "balanced" | "max";

/** Home: projects with clip counts, and the latest rendered clips. */
export interface Home {
  projects: { job: Job; moments: number; kept: number; rendered: number }[];
  clips: RenderedClip[];
  totalRendered: number;
}

/** A rendered clip on disk (home.rs). */
export interface RenderedClip {
  jobId: string;
  jobTitle: string | null;
  clipId: string;
  title: string;
  output: string;
  durationMs: number;
  /** ms since 1970. */
  renderedAt: number;
  channel: string | null;
  bytes: number;
  /** Changed since it was rendered (only from myClips). */
  outdated: boolean;
  /** Its post text as one text to paste, if written (only from myClips). */
  postText: string | null;
}

/** What to paste when posting a clip (posts.rs). */
export interface Post {
  title: string;
  caption: string;
  /** Each with its "#". */
  hashtags: string[];
}

export interface Posts {
  language: string;
  clips: Record<string, Post>;
}

/** Friendly names for ffmpeg's H.264 encoders. */
export const ENCODER_NAMES: Record<string, string> = {
  h264_videotoolbox: "Apple VideoToolbox",
  h264_nvenc: "NVIDIA NVENC",
  h264_qsv: "Intel Quick Sync",
  h264_amf: "AMD AMF",
  libx264: "Software (x264)",
};

export type CtaMode = "bar" | "end" | "page";

/** "Follow me on…" drawn on the clip (see cta.rs). */
export interface Cta {
  enabled: boolean;
  platform: PlatformId;
  handle: string;
  /** Line above the handle; empty = "Sígueme en Twitch" in the stream's language. */
  text: string;
  /** "bar": the whole clip; "end": the last frame, held `seconds` after the clip. */
  mode: CtaMode;
  seconds: number;
  /** Center of the pill, in fractions of the clip's width and height. */
  x: number;
  y: number;
  /** "#rrggbb"; empty = the platform's color. */
  color: string;
  style: CtaStyle;
  layout: CtaLayout;
  animation: CtaAnimation;
  /** "bar" only: leave at the clip's end, the entrance in reverse (cta.rs `exit`). */
  exit: boolean;
  /** "page" mode: solid background color ("#rrggbb"). */
  pageBg: string;
  /** "page" mode: optional background image file path. */
  pageImage: string;
  /** Other platforms, as pills under the first (at most 2, cta.rs `MAX_MORE`). */
  more: CtaLink[];
}

/** A call to action saved under a name (presets.rs). */
export interface CtaPreset {
  name: string;
  cta: Cta;
}

/** Another platform for the call to action. */
export interface CtaLink {
  platform: PlatformId;
  handle: string;
}

/** How the call to action looks (cta.rs `Look`). */
export type CtaStyle = "solid" | "glass" | "neon" | "badge";
/** Shape/arrangement (cta.rs `LAYOUTS`). */
export type CtaLayout = "pill" | "card" | "banner" | "minimal" | "float";
/** How it comes in. */
export type CtaAnimation = "pop" | "slide" | "fade";

export type WatermarkPosition = "top-left" | "top-right" | "bottom-left" | "bottom-right";

export interface Watermark {
  enabled: boolean;
  text: string;
  position: WatermarkPosition;
  opacity: number;
}

/** How a 16:9 frame becomes a 1080×1920 clip (see layout.rs). */
export interface Layout {
  kind: LayoutKind;
  /** The facecam inside the stream's frame. */
  cam: CamRect;
  /** Stacked: share of the height for the facecam. */
  camHeight: number;
  /** Horizontal crop center for gameplay (0 = left, 0.5 = center, 1 = right). */
  gameX?: number;
  /** Optional custom gameplay crop rectangle (takes precedence over gameX). */
  game?: CamRect | null;
  /** Floating: facecam width as a share of the clip's width. */
  camSize: number;
  /** Floating: center of the facecam, in fractions of the clip. */
  camX: number;
  camY: number;
  /** Floating: gameplay behind the facecam. */
  background: "blur" | "center";
  border: boolean;
  /** Border thickness in clip pixels (of 1080 wide). */
  borderWidth: number;
  borderColor: string;
  shadow: boolean;
  cta: Cta;
  /** The clip's title over its first seconds (hook.rs). */
  hook: Hook;
  /** Thin animated progress bar along the bottom of the 9:16 clip. */
  progressBar: boolean;
  progressBarColor: string;
  /** Subtle @handle watermark (static corner or DVD bounce). */
  watermark: Watermark;
}

export type HookStyle = "box" | "outline";

/** The clip's title over its first seconds (hook.rs). */
export interface Hook {
  enabled: boolean;
  seconds: number;
  style: HookStyle;
  /** "#rrggbb": the box's color, or the text's with "outline". */
  color: string;
  size: number;
  uppercase: boolean;
  /** Vertical center, as a share of the height. */
  y: number;
  animation: CtaAnimation;
}

export type PickMode = "free" | "cloud";
export type Provider = "anthropic" | "openai";

export interface Settings {
  pickMode: PickMode;
  localAi: boolean;
  /** Download new yt-dlp releases (checked daily) as sites change. */
  ytdlpAutoUpdate: boolean;
  /** Look for a new version of CutStream at startup. */
  appAutoUpdate: boolean;
  /** Show what failed helpers said in error banners. */
  debugMode: boolean;
  /** System notifications for long steps while CutStream isn't in front. */
  notifications: boolean;
  /** "auto" follows the system language (src/i18n). */
  uiLanguage: "auto" | "en" | "es";
  cloudProvider: Provider;
  claudeModel: string;
  openaiBaseUrl: string;
  openaiModel: string;
  reactionWords: string[];
  whisperModel: string;
  /** Names, slang and game titles whisper should recognize. */
  vocabulary: string[];
  /** Find-and-replace fixes applied to every transcript. */
  wordFixes: { from: string; to: string }[];
  subtitleLanguage: string;
  cropMode: CropMode;
  captionStyle: CaptionStyle;
  /** "auto" (from the hardware), "light" (keep the computer fast), "balanced" or "max". */
  performance: "auto" | Performance;
  /** Video encoding: "auto", "hardware" or "software". */
  encoder: "auto" | "hardware" | "software";
  /** Rendered clips' quality: "standard" (fast), "high" or "max" (bigger files). */
  renderQuality: "standard" | "high" | "max";
  /** Local AI model: "auto", "standard" (4B) or "high" (30B). */
  localAiQuality: "auto" | "standard" | "high";
  /** The first-run welcome was finished or skipped. */
  welcomed: boolean;
  /** My channels: canonical channel links. */
  channels: string[];
  /** Saved layout per channel (lowercase name; "" = local files). */
  layouts: Record<string, Layout>;
  clipCount: number;
  minClipSeconds: number;
  maxClipSeconds: number;
  outputDir: string;
  defaultPrompt: string;
  normalizeAudio: boolean;
}

export interface ToolStatus {
  id: "ffmpeg" | "ytdlp" | "whisper";
  name: string;
  purpose: string;
  path: string | null;
  version: string | null;
  installHint: string;
  /** A problem with the installed tool. */
  warning: string | null;
}

export type Source = { kind: "url"; url: string } | { kind: "file"; path: string };

export interface JobOptions {
  prompt: string;
  clipCount: number;
  minClipSeconds: number;
  maxClipSeconds: number;
  subtitleLanguage: string;
  cropMode: CropMode;
}

export type JobStatus =
  | "downloading"
  | "transcribing"
  /** Older jobs, saved before picking existed; resume them to pick moments. */
  | "transcribed"
  | "picking"
  | "review"
  | "rendering"
  | "failed"
  | "cancelled";

export interface Job {
  id: string;
  createdAt: number;
  source: Source;
  options: JobOptions;
  status: JobStatus;
  title: string | null;
  /** From yt-dlp, for VOD links. */
  channel: string | null;
  /** "YYYYMMDD" */
  uploadDate: string | null;
  /** Thumbnail image URL. */
  thumbnail: string | null;
  /** Set for local files. */
  videoPath: string | null;
  /** Set for VOD links; their video is downloaded per clip at render time. */
  audioPath: string | null;
  /** Spoken language detected by whisper (ISO code, e.g. "es"). */
  language: string | null;
  durationMs: number | null;
  wordCount: number | null;
  layout: Layout | null;
  error: string | null;
  /** What the failed helper program said (debug mode). */
  errorDetail?: string;
  /** While rendering: the clips asked for, or null for every kept clip. */
  renderOnly: string[] | null;
}

/** download: yt-dlp · model: one-time speech model download · prepare: audio conversion · analyze: loudness */
export type Stage = "download" | "model" | "prepare" | "speech" | "transcribe" | "analyze" | "render" | "ai";

export interface Clip {
  id: string;
  /** Milliseconds from the start of the source. */
  start: number;
  end: number;
  title: string;
  /** Why it was suggested. */
  reasons: string[];
  /** Relative to the best moment of this stream (100). */
  score: number;
  keep: boolean;
  /** The rendered MP4, once rendered. */
  output: string | null;
  /** Fingerprint of what was rendered; null means render again. */
  renderedKey: string | null;
  /** Why the AI picked it, if it did. */
  aiNote?: string | null;
  /** Optional per-clip layout override (null/undefined = stream's base layout). */
  layout?: Layout | null;
  /** Tracked horizontal path for panning the gameplay crop along a subject. */
  track?: TrackKey[] | null;
  showCaptions?: boolean | null;
  tightenPauses?: boolean;
  coverMs?: number | null;
  hookText?: string | null;
}

export interface TrackKey {
  at: number;
  x: number;
  manual?: boolean;
}

export interface Followed {
  keys: TrackKey[];
  /** The face is facecam-overlay small: Stacked shows it better. */
  overlay: boolean;
}

export interface ClipVideo {
  path: string;
  offsetMs: number;
  durationMs: number;
}

export interface Word {
  /** Milliseconds from the start of the source. */
  start: number;
  end: number;
  text: string;
}

export interface Transcript {
  language: string | null;
  durationMs: number;
  words: Word[];
}

export interface JobProgress {
  jobId: string;
  stage: Stage;
  percent: number | null;
  downloadedBytes: number | null;
  totalBytes: number | null;
  /** Bytes per second. */
  speed: number | null;
  /** Seconds left. */
  eta: number | null;
  /** e.g. "Clip 2 of 6 · rendering" */
  detail: string | null;
  /** Rendering: the clip being worked on. */
  clipId?: string;
  /** When this stage started (Unix ms). */
  startedAt: number;
}

/** What a running job has reported so far. */
export interface Live {
  progress: JobProgress | null;
  words: Word[];
}

export const events = {
  onJobUpdated: (cb: (job: Job) => void): Promise<UnlistenFn> =>
    listen<Job>("job-updated", (e) => cb(e.payload)),
  onJobProgress: (cb: (p: JobProgress) => void): Promise<UnlistenFn> =>
    listen<JobProgress>("job-progress", (e) => cb(e.payload)),
  onFollowProgress: (cb: (p: { jobId: string; percent: number }) => void): Promise<UnlistenFn> =>
    listen<{ jobId: string; percent: number }>("follow-progress", (e) => cb(e.payload)),
  onTrackProgress: (cb: (p: { jobId: string; percent: number; atMs: number; x: number }) => void): Promise<UnlistenFn> =>
    listen<{ jobId: string; percent: number; atMs: number; x: number }>("track-progress", (e) => cb(e.payload)),
  onKeyWordsProgress: (cb: (p: { jobId: string; detail: string }) => void): Promise<UnlistenFn> =>
    listen<{ jobId: string; detail: string }>("keywords-progress", (e) => cb(e.payload)),
  onPostsProgress: (cb: (p: { jobId: string; detail: string }) => void): Promise<UnlistenFn> =>
    listen<{ jobId: string; detail: string }>("posts-progress", (e) => cb(e.payload)),
  /** Words as whisper recognizes them, in batches. */
  onLiveWords: (cb: (p: { jobId: string; words: Word[] }) => void): Promise<UnlistenFn> =>
    listen<{ jobId: string; words: Word[] }>("live-words", (e) => cb(e.payload)),
};

export const api = {
  checkTools: () => invoke<ToolStatus[]>("check_tools"),
  /** Look for a newer yt-dlp now and install it; says what happened. */
  updateYtdlp: () => invoke<string>("update_ytdlp"),
  /** Path of THIRD-PARTY-NOTICES.txt (next to the GPL text) inside the app. */
  noticesFile: () => invoke<string>("notices_file"),
  /** The log file, for bug reports. */
  logFile: () => invoke<string>("log_file"),
  /** Version, system, tools, settings and the end of the log, for a bug report. */
  debugInfo: () => invoke<string>("debug_info"),
  /** The UI's language, for messages from the backend. */
  setUiLanguage: (lang: "en" | "es") => invoke<void>("set_ui_language", { lang }),
  captionFonts: () => invoke<FontInfo[]>("caption_fonts"),
  /** Downloads a Google font the first time. */
  captionFont: (family: string, bold: boolean) => invoke<FontInfo>("caption_font", { family, bold }),
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  setApiKey: (provider: Provider, key: string) => invoke<void>("set_api_key", { provider, key }),
  clearApiKey: (provider: Provider) => invoke<void>("clear_api_key", { provider }),
  hasApiKey: (provider: Provider) => invoke<boolean>("has_api_key", { provider }),
  createJob: (source: Source, options: JobOptions) => invoke<Job>("create_job", { source, options }),
  getJob: (id: string) => invoke<Job>("get_job", { id }),
  listJobs: () => invoke<Job[]>("list_jobs"),
  getLive: (id: string) => invoke<Live>("get_live", { id }),
  /** Deletes the job's folder; returns bytes freed. */
  deleteJob: (id: string) => invoke<number>("delete_job", { id }),
  jobsDiskUsage: (ids: string[]) => invoke<number>("jobs_disk_usage", { ids }),
  /** Path of a short audio file of start..end (ms), cut on demand. */
  clipPreview: (id: string, start: number, end: number) => invoke<string>("clip_preview", { id, start, end }),
  /** Cached video segment for playing start..end (ms) in Review. */
  clipVideo: (id: string, start: number, end: number) => invoke<ClipVideo>("clip_video", { id, start, end }),
  /** Frame JPEG from the exact clip segment used by tracking. */
  trackFrame: (id: string, start: number, end: number, atMs: number) =>
    invoke<string>("track_frame", { id, start, end, atMs }),
  /** Track an object/character box across start..end (ms) of a job. */
  trackClip: (id: string, start: number, end: number, refMs: number, target: CamRect, existing?: TrackKey[] | null, ai?: boolean) =>
    invoke<TrackKey[]>("track_clip", { id, start, end, refMs, target, existing: existing ?? null, ai: ai ?? false }),
  followFace: (id: string, start: number, end: number, existing?: TrackKey[] | null) =>
    invoke<Followed>("follow_face", { id, start, end, existing: existing ?? null }),
  cancelJob: (id: string) => invoke<void>("cancel_job", { id }),
  retryJob: (id: string) => invoke<Job>("retry_job", { id }),
  getTranscript: (id: string) => invoke<Transcript>("get_transcript", { id }),
  getClips: (id: string) => invoke<Clip[]>("get_clips", { id }),
  saveClips: (id: string, clips: Clip[]) => invoke<void>("save_clips", { id, clips }),
  /** Add up to `extra` new moments; returns the full list. */
  moreClips: (id: string, extra: number) => invoke<Clip[]>("more_clips", { id, extra }),
  /** Render the kept clips in the background. */
  /** Render the kept clips that changed, or only the clips in `only`. */
  renderClips: (id: string, only?: string[]) => invoke<Job>("render_clips", { id, only: only ?? null }),
  /** Ids of kept clips a render would (re)make: new, edited, or the look changed. */
  outdatedClips: (id: string, clips: Clip[]) => invoke<string[]>("outdated_clips", { id, clips }),
  /** Fix one word (by start ms); empty text removes it. */
  /** Fix words, each by its start (ms); empty text removes the word. */
  editWords: (id: string, edits: { start: number; text: string }[]) => invoke<Transcript>("edit_words", { id, edits }),
  /** Translated caption lines by clip id (none when captions are as spoken). */
  getTranslations: (id: string) => invoke<Translations>("get_translations", { id }),
  getKeyWords: (id: string) => invoke<KeyWords>("get_key_words", { id }),
  /** Key words by the AI: `again` picked anew, other kept clips if not yet. */
  pickKeyWords: (id: string, again: string[]) => invoke<KeyWords>("pick_key_words", { id, again }),
  /** key: true makes the word key, false not key, null automatic. */
  markKeyWord: (id: string, start: number, key: boolean | null) =>
    invoke<KeyWords>("mark_key_word", { id, start, key }),
  editTranslation: (id: string, clipId: string, index: number, text: string) =>
    invoke<TranslationLine[]>("edit_translation", { id, clipId, index, text }),
  editTitleTranslation: (id: string, clipId: string, text: string) =>
    invoke<TranslatedTitle>("edit_title_translation", { id, clipId, text }),
  /** "auto" (as spoken) or a language to translate captions into. */
  setCaptionLanguage: (id: string, language: string) => invoke<Job>("set_caption_language", { id, language }),
  addChannel: (url: string) => invoke<string[]>("add_channel", { url }),
  removeChannel: (url: string) => invoke<string[]>("remove_channel", { url }),
  /** On YouTube `tab` is "streams" or "videos". */
  channelVideos: (channel: string, tab: string) => invoke<ChannelFeed>("channel_videos", { channel, tab }),
  /** Let the local AI pick and title the clips (runs in the background). */
  aiPick: (id: string) => invoke<Job>("ai_pick", { id }),
  /** Tiny request with the saved cloud settings; resolves to a success message. */
  testCloud: () => invoke<string>("test_cloud"),
  /** Loudness in dB for every 0.5 s of the stream. */
  systemInfo: () => invoke<SystemInfo>("system_info"),
  getHome: (limit: number) => invoke<Home>("get_home", { limit }),
  myClips: () => invoke<RenderedClip[]>("my_clips"),
  /** Write post text for the kept clips, or `only` these; the job's task, so Cancel stops it. */
  writePosts: (id: string, only?: string[]) => invoke<Posts>("write_posts", { id, only: only ?? null }),
  getPosts: (id: string) => invoke<Posts>("get_posts", { id }),
  savePost: (id: string, clipId: string, post: Post) => invoke<Posts>("save_post", { id, clipId, post }),
  /** Detect the hardware again (new graphics card or driver). */
  redetectSystem: () => invoke<SystemInfo>("redetect_system"),
  getLoudness: (id: string) => invoke<number[]>("get_loudness", { id }),
  getLayout: (id: string) => invoke<Layout>("get_layout", { id }),
  /** `remember` also makes it the default for the job's channel. */
  saveLayout: (id: string, layout: Layout, remember: boolean) =>
    invoke<Job>("save_layout", { id, layout, remember }),
  /** The layout new jobs from `channel` start with ("" = local files). */
  getChannelLayout: (channel: string) => invoke<Layout>("get_channel_layout", { channel }),
  saveChannelLayout: (channel: string, layout: Layout) => invoke<void>("save_channel_layout", { channel, layout }),
  ctaPresets: () => invoke<CtaPreset[]>("cta_presets"),
  saveCtaPreset: (name: string, cta: Cta) => invoke<CtaPreset[]>("save_cta_preset", { name, cta }),
  deleteCtaPreset: (name: string) => invoke<CtaPreset[]>("delete_cta_preset", { name }),
  /** How captions look, for every clip. */
  saveCaptionStyle: (style: CaptionStyle) => invoke<void>("save_caption_style", { style }),
  /** Path to a JPEG of the stream at `at` ms (downloads a few seconds for VOD links). */
  layoutFrame: (id: string, at: number) => invoke<string>("layout_frame", { id, at }),
  exportCover: (id: string, clipId: string, includeHook: boolean) =>
    invoke<string>("export_cover", { id, clipId, includeHook }),
  retranscribeClip: (id: string, startMs: number, endMs: number) =>
    invoke<Transcript>("retranscribe_clip", { id, startMs, endMs }),
  findFacecam: (id: string, times: number[]) => invoke<FoundFacecam>("find_facecam", { id, times }),
};

export const CLAUDE_MODELS = [
  { id: "claude-opus-5-5", label: "Claude Opus 5.5 (best picks)" },
  { id: "claude-sonnet-5-5", label: "Claude Sonnet 5.5 (faster, cheaper)" },
  { id: "claude-haiku-5-5", label: "Claude Haiku 5.5 (cheapest)" },
];

/** Quick-fill addresses for OpenAI-compatible providers. */
export const OPENAI_PRESETS = [
  { label: "OpenAI", name: "OpenAI", url: "https://api.openai.com/v1" },
  { label: "Gemini", name: "Gemini", url: "https://generativelanguage.googleapis.com/v1beta/openai" },
  { label: "xAI (Grok)", name: "Grok", url: "https://api.x.ai/v1" },
  { label: "Groq", name: "Groq", url: "https://api.groq.com/openai/v1" },
  { label: "OpenRouter", name: "OpenRouter", url: "https://openrouter.ai/api/v1" },
  { label: "Ollama (local)", name: "Ollama", url: "http://localhost:11434/v1" },
];

/** What to call the cloud AI in buttons: the service, not the model. */
export function cloudName(s: Settings): string {
  if (s.cloudProvider === "anthropic") return "Claude";
  const host = (u: string) => u.replace(/^https?:\/\//, "").split("/")[0].toLowerCase();
  const preset = OPENAI_PRESETS.find((p) => host(p.url) === host(s.openaiBaseUrl));
  return preset?.name ?? (s.openaiModel.trim() || "cloud AI");
}

export const PROVIDERS: { id: Provider; label: string; keyHint: string }[] = [
  { id: "anthropic", label: "Claude (Anthropic)", keyHint: "sk-ant-…" },
  { id: "openai", label: "OpenAI-compatible (OpenAI, Gemini, Grok, Groq, OpenRouter, Ollama…)", keyHint: "API key" },
];

export const WHISPER_MODELS = [
  { id: "small", label: "Small (~500 MB, fast)" },
  { id: "medium", label: "Medium (~1.5 GB)" },
  { id: "large-v3-turbo", label: "Large v3 Turbo (~1.6 GB, best balance)" },
  { id: "large-v3", label: "Large v3 (~3.1 GB, most accurate; best with a strong GPU)" },
];

export const LANGUAGES = [
  { id: "auto", label: "Same as the video" },
  { id: "es", label: "Spanish" },
  { id: "en", label: "English" },
  { id: "pt", label: "Portuguese" },
  { id: "fr", label: "French" },
  { id: "de", label: "German" },
  { id: "it", label: "Italian" },
];

export const CROP_MODES: { id: CropMode; label: string; hint: string }[] = [
  { id: "blur", label: "Fit + blurred background", hint: "Whole frame visible, nothing cut off" },
  { id: "center", label: "Center crop", hint: "Fills the screen, sides are cut. Facecam layouts are set up on the Look page." },

];
