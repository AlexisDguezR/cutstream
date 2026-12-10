# CutStream

Desktop app (Tauri 2: Rust backend + React/TypeScript frontend) that turns long livestream VODs into short vertical clips with burned-in captions for TikTok/Reels/Shorts. Mac first, Windows later.

## Commands

- `scripts/fetch-tools.sh [mac|windows]`: put FFmpeg, yt-dlp, whisper.cpp and llama.cpp in `src-tauri/binaries/` (gitignored). Needed once before any build: the Tauri build fails until they exist. Versions are pinned at the top of the script.
- `pnpm tauri dev`: run the app with hot reload
- `pnpm build`: type-check and build the frontend (`tsc && vite build`)
- `cd src-tauri && cargo build`: compile the backend only (faster feedback for Rust changes)
- `pnpm tauri build`: production `.app`/`.dmg`

Rust from Homebrew is keg-only: if `cargo` isn't found, prefix commands with `export PATH=/opt/homebrew/opt/rustup/bin:$PATH`.

## Architecture

Pipeline (one "job" per video), every step in the Rust backend:

1. **Source** (`download.rs`): for a VOD link, `yt-dlp` downloads **only the audio** (`-f ba`, 8 parallel fragments); a local file is used in place, never copied. The video of each kept clip is downloaded at render time with `--download-sections` plus a few seconds of margin (segments start on keyframes). Audio and video share the VOD's timeline.
2. **Transcribe** (`transcribe.rs`): ffmpeg → 16 kHz mono WAV → `whisper-cli` with `-l auto`, Silero VAD (`--vad -vt 0.3`) and one word per segment (`-ml 1 -sow`) → `transcript.json` (words with ms start/end). Models download on first use (`models.rs`). Never drop VAD: without it whisper invents text over game audio.
3. **Pick**, in three levels; the app must work fully at level 1 with no account, key or payment:
   1. **Free scoring** (always on, no AI): rank moments by audio peaks (screams, laughter), bursts of speech, reaction words (`reactionWords` setting) and, where available, viewer clips. Gives clip candidates with a title taken from what was said.
   2. **Local AI** (optional, free, `ai.rs`): `llama-server` with Qwen3-4B-Instruct-2507 Q4_K_M (2.5 GB, `models.rs`), started only for this step on a private port and held by the task so Cancel kills it. It gets the level-1 candidates (time, score, reasons, what was said), not the whole transcript, and returns picks and titles through a JSON schema (`llm.rs`, OpenAI-compatible, reused for cloud). 8k context so it fits 8 GB Macs. If it fails, the free-scoring clips stay and the review screen says why. Nothing leaves the computer.
   3. **Cloud AI** (optional, user's own key; `ai.rs` `Engine::Cloud`): `cloudProvider` = `anthropic` (`anthropic.rs`) or `openai` (`llm.rs`: any OpenAI-compatible API, stepping down from strict JSON schema to JSON mode to plain text when a provider rejects a format; no `max_tokens`/`temperature` sent to cloud). Same candidates and prompt as local; picks and titles. Settings has Test connection. Mock-server tests in `llm::mock` check the exact HTTP.
4. **Review**: the UI shows suggestions; the user edits, drops or adds clips by hand.
5. **Render**: `ffmpeg` cuts each clip, lays it out at 1080×1920 (`layout.rs`: `blur`, `center`, `stacked`, `circle`, `rounded`; facecam box drawn by the user, saved per job and per channel) and burns in ASS captions (word-by-word highlight: color, pop, or `box`, a rounded box behind the spoken word, placed by measuring words with the font in `fonts.rs`; `CaptionPreview.tsx` mirrors its geometry). Masks, borders and shadows are drawn once as images in Rust, never per frame in ffmpeg. The editor's CSS preview mirrors `layout.rs` geometry: change both together. The call to action (`cta.rs`) is ASS events appended to the captions: logos are Simple Icons SVG paths (`platforms.rs`, mirrored in `src/lib/platforms.ts`) converted to ASS drawings, and text is measured with the caption font so the pill fits; `CtaEditor.tsx` mirrors its geometry.

- Caption fonts (`fonts.rs`): 8 system fonts every Mac/Windows has, plus Google Fonts (open licenses) downloaded on first use to `<app data>/fonts/<Family>/{regular,bold}.ttf` via the css2 endpoint with a non-browser user agent (gets TTF, not WOFF2). Each file is one static weight whose internal family name differs ("Montserrat Black"): the ASS style must use `fonts::ass_name`, or libass silently falls back to another font. The render copies the file to the clip's `fonts/` (filter `ass=captions.ass:fontsdir=fonts`); offline, captions fall back to Arial Black. The preview loads the same file (`src/lib/fonts.ts`).
- External tools are separate programs, run with `std::process::Command`. Never link them as libraries. They ship inside the app: on macOS as Tauri sidecars (`tauri.macos.conf.json`, single self-contained arm64 files; the script builds whisper.cpp/llama.cpp statically with Metal embedded and fails on any non-system library); on Windows as resources, one folder per tool under `tools/` (`tauri.windows.conf.json`), because whisper.cpp and llama.cpp ship different `ggml.dll`/`llama.dll`. The NSIS hook (`src-tauri/windows/hooks.nsh`) installs the Visual C++ runtime they need when it's missing. `tools::find_binary` checks the bundled copy first, then PATH, then `/opt/homebrew/bin`, `/usr/local/bin`; always go through it, and report a missing tool with `tools::missing`.
- Long steps must run off the main thread and report progress to the UI with Tauri events.
- Heavy steps (whisper, the local AI model, video encoding) start through `tasks::heavy(task, need_gb, ..)`: they run side by side only while free memory allows (the computer restarted from whisper + the AI model at once on 8 GB), and their programs start with `tools::heavy_command` (lower priority: `nice` on Unix, below-normal on Windows) so the computer stays responsive. Downloads don't count as heavy.
- Hardware (`system.rs`): detected once (memory, cores, CPU, GPU, hardware encoders that pass a test encode); settings left on `auto` (performance, encoder, local AI quality, speech model) resolve through `system::effective`. Performance modes: `light` (2 threads, one heavy step at a time, nice 19), `balanced`, `max` (all cores, normal priority). Hardware encoding falls back to libx264 per clip. GPU builds of whisper/llama.cpp for Windows (CUDA/Vulkan) plug in at packaging.
- Frontend ↔ backend goes only through `#[tauri::command]` functions registered in `src-tauri/src/lib.rs`, wrapped and typed in `src/lib/api.ts`. Rust structs use `#[serde(rename_all = "camelCase")]`; keep the TS interfaces in sync when changing them.

## Rules

- **Free first**: never require an API key, account or payment for the core flow (download → transcribe → pick → review → render). Cloud AI is an add-on; the UI must not block or nag when no key is set and `pickMode` is `free`.
- **Identity**: the app is CutStream (`com.cutstream.app`); it was Clipper (`com.clipper.app`). `migrate_from_clipper` (lib.rs) moves the old data folder and keychain keys on first start. Brand palette: cyan #00E5FF → indigo #4D62FF → violet #6C26FF → magenta #FF2A85 on #111216 (CSS vars in App.css); logo in `src/assets/`, icon source in `src-tauri/icons/source.png` (`pnpm tauri icon` regenerates the sizes).
- **API keys**: one per cloud provider, stored only in the OS keychain (`keyring` crate, service `com.cutstream.app`, account `<provider>_api_key`). Never sent to the frontend, logged or written to disk. The UI only learns whether a key exists (`has_api_key`).
- **Jobs**: one folder per job (`jobs/<id>/`). Every step must be cancellable (`tasks.rs`), resumable with Retry, and clean up its temporary files on cancel, failure or an interrupted run.
- **Settings**: JSON in the app config dir (`settings.rs`). Add new fields with a default in `impl Default` so older files still load (`#[serde(default)]`).
- **Claude calls** (cloud level, `anthropic`): made from Rust over raw HTTPS to `POST /v1/messages`, since there's no official Rust SDK. Default model `claude-opus-5-5` (user-selectable in Settings). Use adaptive thinking (`thinking: {type: "adaptive"}`, or omit it), structured outputs (`output_config.format`) for the clip list, and streaming for long transcripts. Don't send `budget_tokens`, `temperature` or assistant prefill: current models reject them. Check `stop_reason` (handle `refusal` and `max_tokens`) before reading content.
- **Captions**: burned into the video (ASS subtitles via ffmpeg's `ass` filter, `captions.rs`). Don't produce `.srt` as the deliverable. Homebrew's standard `ffmpeg` lacks libass; use `tools::find_ffmpeg_with_captions` (finds `ffmpeg-full`) for anything that draws text, and bundle an ffmpeg with libass.
- **Languages**: the user and their audience are mostly Spanish speakers. Never assume English; keep whisper language detection on and the caption language selectable.
- **Cross-platform**: no macOS-only APIs without a Windows path. Build paths with `PathBuf`, not string concatenation.
- UI text is in English for now; keep strings simple so they can be translated later.
