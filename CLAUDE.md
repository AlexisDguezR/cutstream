# Clipper

Desktop app (Tauri 2: Rust backend + React/TypeScript frontend) that turns long livestream VODs into short vertical clips with burned-in captions for TikTok/Reels/Shorts. Mac first, Windows later.

## Commands

- `pnpm tauri dev`: run the app with hot reload
- `pnpm build`: type-check and build the frontend (`tsc && vite build`)
- `cd src-tauri && cargo build`: compile the backend only (faster feedback for Rust changes)
- `pnpm tauri build`: production `.app`/`.dmg`

Rust from Homebrew is keg-only: if `cargo` isn't found, prefix commands with `export PATH=/opt/homebrew/opt/rustup/bin:$PATH`.

## Architecture

Pipeline (one "job" per video), every step in the Rust backend:

1. **Source**: `yt-dlp` downloads the VOD URL, or the user picks a local file.
2. **Transcribe**: `whisper-cli` (whisper.cpp) with word-level timestamps; language auto-detected.
3. **Pick**: one Claude API call with the transcript and the user's prompt → structured list of clips (start, end, title, reason).
4. **Review**: the UI shows suggestions; the user edits them.
5. **Render**: `ffmpeg` cuts each clip, converts it to 1080×1920 (`cropMode`: `blur` | `center` | `split`) and burns in ASS captions (word-by-word highlight).

- External tools are separate programs, run with `std::process::Command`. Never link them as libraries. `src-tauri/src/tools.rs` finds them (PATH, then `/opt/homebrew/bin`, `/usr/local/bin`). They'll later ship inside the app as Tauri sidecars, so keep lookup going through `tools::find_binary`.
- Long steps must run off the main thread and report progress to the UI with Tauri events.
- Frontend ↔ backend goes only through `#[tauri::command]` functions registered in `src-tauri/src/lib.rs`, wrapped and typed in `src/lib/api.ts`. Rust structs use `#[serde(rename_all = "camelCase")]`; keep the TS interfaces in sync when changing them.

## Rules

- **API key**: stored only in the OS keychain (`keyring` crate, service `com.clipper.app`). It must never be sent to the frontend, logged or written to disk. The UI only learns whether a key exists (`has_api_key`).
- **Settings**: JSON in the app config dir (`settings.rs`). Add new fields with a default in `impl Default` so older files still load (`#[serde(default)]`).
- **Claude calls**: made from Rust over raw HTTPS to `POST /v1/messages`, since there's no official Rust SDK. Default model `claude-opus-5-5` (user-selectable in Settings). Use adaptive thinking (`thinking: {type: "adaptive"}`, or omit it), structured outputs (`output_config.format`) for the clip list, and streaming for long transcripts. Don't send `budget_tokens`, `temperature` or assistant prefill: current models reject them. Check `stop_reason` (handle `refusal` and `max_tokens`) before reading content.
- **Captions**: burned into the video (ASS subtitles via ffmpeg). Don't produce `.srt` as the deliverable.
- **Languages**: the user and their audience are mostly Spanish speakers. Never assume English; keep whisper language detection on and the caption language selectable.
- **Cross-platform**: no macOS-only APIs without a Windows path. Build paths with `PathBuf`, not string concatenation.
- UI text is in English for now; keep strings simple so they can be translated later.
