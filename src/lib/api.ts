// Typed wrappers around the Rust commands in src-tauri/src/lib.rs.
// Keep these in sync with the Rust structs (fields are camelCase on both sides).
import { invoke } from "@tauri-apps/api/core";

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

export const api = {
  checkTools: () => invoke<ToolStatus[]>("check_tools"),
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  setApiKey: (key: string) => invoke<void>("set_api_key", { key }),
  clearApiKey: () => invoke<void>("clear_api_key"),
  hasApiKey: () => invoke<boolean>("has_api_key"),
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
