// Typed wrappers around the Rust commands in src-tauri/src/lib.rs.
// Keep these in sync with the Rust structs (fields are camelCase on both sides).
import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";

export type CropMode = "center" | "blur" | "split";

export interface Settings {
  claudeModel: string;
  whisperModel: string;
  subtitleLanguage: string;
  cropMode: CropMode;
  clipCount: number;
  minClipSeconds: number;
  maxClipSeconds: number;
  outputDir: string;
  defaultPrompt: string;
}

export interface ToolStatus {
  id: "ffmpeg" | "ytdlp" | "whisper";
  name: string;
  purpose: string;
  path: string | null;
  version: string | null;
  installHint: string;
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

export type JobStatus = "downloading" | "ready" | "failed" | "cancelled";

export interface Job {
  id: string;
  createdAt: number;
  source: Source;
  options: JobOptions;
  status: JobStatus;
  title: string | null;
  /** Set for local files. */
  videoPath: string | null;
  /** Set for VOD links; their video is downloaded per clip at render time. */
  audioPath: string | null;
  error: string | null;
}

export interface DownloadProgress {
  jobId: string;
  percent: number | null;
  downloadedBytes: number | null;
  totalBytes: number | null;
  /** Bytes per second. */
  speed: number | null;
  /** Seconds left. */
  eta: number | null;
}

export const events = {
  onJobUpdated: (cb: (job: Job) => void): Promise<UnlistenFn> =>
    listen<Job>("job-updated", (e) => cb(e.payload)),
  onDownloadProgress: (cb: (p: DownloadProgress) => void): Promise<UnlistenFn> =>
    listen<DownloadProgress>("download-progress", (e) => cb(e.payload)),
};

export const api = {
  checkTools: () => invoke<ToolStatus[]>("check_tools"),
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  setApiKey: (key: string) => invoke<void>("set_api_key", { key }),
  clearApiKey: () => invoke<void>("clear_api_key"),
  hasApiKey: () => invoke<boolean>("has_api_key"),
  createJob: (source: Source, options: JobOptions) => invoke<Job>("create_job", { source, options }),
  getJob: (id: string) => invoke<Job>("get_job", { id }),
  cancelJob: (id: string) => invoke<void>("cancel_job", { id }),
};

export const CLAUDE_MODELS = [
  { id: "claude-opus-5-5", label: "Claude Opus 5.5 (best picks)" },
  { id: "claude-sonnet-5-5", label: "Claude Sonnet 5.5 (faster, cheaper)" },
  { id: "claude-haiku-5-5", label: "Claude Haiku 5.5 (cheapest)" },
];

export const WHISPER_MODELS = [
  { id: "small", label: "Small (~500 MB, fast)" },
  { id: "medium", label: "Medium (~1.5 GB)" },
  { id: "large-v3-turbo", label: "Large v3 Turbo (~1.6 GB, best balance)" },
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
  { id: "center", label: "Center crop", hint: "Fills the screen, sides are cut" },
  { id: "split", label: "Facecam + gameplay", hint: "Facecam on top, gameplay below" },
];
