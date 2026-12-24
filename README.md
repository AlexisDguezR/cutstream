# CutStream

Turn long streams into short, vertical clips with burned-in captions, ready for TikTok, Reels and Shorts.

Paste a VOD link (Twitch, YouTube, Kick, …) or pick a video file. CutStream transcribes it, finds the funniest and most interesting moments, and renders each one as a 9:16 MP4 with captions in TikTok style.

**Free by default.** Everything runs on your own computer, with no account or API key. If you want sharper picks, you can plug in a cloud AI (Claude, or any OpenAI-compatible service) with your own key.

> **Status:** early. The whole flow works: download, transcription, free moment scoring, review and rendering vertical clips with captions.

## How it works

1. **Get the audio.** `yt-dlp` downloads only the VOD's audio (a 6-hour Twitch stream is ~450 MB instead of ~20 GB of video), or you pick a local file.
2. **Transcribe.** `whisper.cpp` turns speech into text with a timestamp for every word, skipping music and game audio. It detects the language automatically (Spanish, English and ~100 more). A 6-hour stream takes about 7 minutes on an Apple silicon Mac.
3. **Pick moments**, in one of three ways:
   - **Free (default):** scores the stream by loud reactions, bursts of speech and reaction words you choose.
   - **Local AI (optional, free):** an open model running on your computer reads the transcript and picks and titles clips.
   - **Cloud AI (optional):** Claude or any OpenAI-compatible service, with your own API key.
4. **Review.** You trim, drop or keep the suggested clips.
5. **Render.** Downloads just the video of each kept clip, then `ffmpeg` converts it to 1080×1920 and burns in the captions, optionally translated into another language.

## Install

Download the latest installer from [Releases](https://github.com/AlexisDguezR/cutstream/releases):

- **macOS (`.dmg`)**: Open the `.dmg` and drag **CutStream** into **Applications**.
  > Because the app is not yet notarized with an Apple Developer ID, macOS may show *"CutStream is damaged and can't be opened"* when downloaded from a browser. After moving it to Applications, run once in Terminal:
  > ```bash
  > xattr -cr /Applications/CutStream.app
  > ```
- **Windows (`-setup.exe`)**: Run the installer. If Windows SmartScreen appears, click **More info → Run anyway**.

## Requirements (macOS)

- [Homebrew](https://brew.sh)
- Node.js 20+ and [pnpm](https://pnpm.io)
- Rust (via `rustup`)
- The three tools CutStream drives:

```bash
brew install rustup ffmpeg ffmpeg-full yt-dlp whisper-cpp
rustup default stable
```

`ffmpeg-full` is needed for the captions: Homebrew's standard `ffmpeg` is built without libass, so it can't burn in subtitles. Both install side by side.

Homebrew's `rustup` is keg-only, so add it to your PATH (for example in `~/.zshrc`):

```bash
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
```

The speech model (~1.6 GB) downloads automatically the first time you transcribe.

Optional: for cloud picking, an API key from [console.anthropic.com](https://console.anthropic.com) or an OpenAI-compatible provider. You enter it in Settings, which saves it to the macOS Keychain.

## Run it

```bash
pnpm install
pnpm tauri dev
```

The first run compiles the Rust side, which takes a minute or two. After that it starts in seconds and reloads the UI when you save a file.

## Build an installer

```bash
pnpm tauri build
```

The `.app` and `.dmg` are written to `src-tauri/target/release/bundle/`.

## Project layout

```
src/                 React + TypeScript UI
  lib/api.ts         Typed wrappers for the Rust commands
  views/             Screens (New clips, Job, Settings)
src-tauri/           Rust backend (Tauri 2)
  src/lib.rs         Module list; the GUI commands are in gui.rs
  src/cli.rs         Headless mode (`cutstream clip …`, no window)
  src/ctx.rs         What the pipeline needs from the app (folders, progress)
  src/settings.rs    Settings file + keychain API key
  src/jobs.rs        Jobs (one folder per video) and the pipeline
  src/tasks.rs       Running/cancelling external programs
  src/download.rs    Audio download with yt-dlp
  src/models.rs      Speech model download (first use)
  src/transcribe.rs  whisper.cpp transcription with word timings
  src/tools.rs       Finds ffmpeg / yt-dlp / whisper.cpp
```

## Command line (headless)

The same pipeline runs without a window, for scripts, agents and
servers:

```bash
cutstream clip https://www.twitch.tv/videos/123456789 --count 3
cutstream clip stream.mp4 --layout stacked --captions es --out ./clips
ANTHROPIC_API_KEY=sk-ant-... cutstream clip <url> --picker cloud
cutstream --help   # every option
```

Progress goes to stderr; stdout is one JSON object with the job and its
clips (title, start/end in the source, score, reasons, the rendered
file's path and post text), so another program can pick the clips up and
post them. `--picker` is `free` by default (loudness + speech scoring,
no AI, no key), `local` (the local AI model picks, needs
`llama-server`) or `cloud` (your own key in `ANTHROPIC_API_KEY` or
`OPENAI_API_KEY`). Layouts (`blur`, `center`, `stacked`, `circle`,
`rounded`), caption language,
font and size, clip count and lengths, and `--performance
light|balanced|max` (how hard the machine works) are options too. There is no
review step: the top `--count` moments render as picked, so keep the
app for clips you want to trim by hand.

The facecam box is `--cam X,Y,W,H` (fractions of the frame; a top-right
webcam is around `0.726,0.044,0.242,0.295`), `--cam auto` to detect it,
or `--cam pinned`. A webcam that never moves is pinned once and reused
for every stream after — `--pin-cam` saves the box under a profile
(`--cam-profile NAME`, default `default`) in the data folder, and later
runs with no `--cam` reuse it. A game where the webcam sits elsewhere
(bigger, offset) gets its own profile and a per-run override:
`--cam-profile guitar --cam auto --pin-cam`. Giving `--cam` without
`--layout` implies `stacked`. `--tracker template|ai|face` pans the
gameplay crop to follow the action: the built-in matcher or the
NanoTrack AI model follow `--track-target X,Y,W,H` (default screen
center), and `face` follows the biggest face. Detection and the AI/face
trackers need the `ai-tracker` build feature (below); the template
tracker works in any build.

On Linux there is no installer yet; build the CLI from source (Rust via
[rustup](https://rustup.rs)):

```bash
cd src-tauri
cargo build --release --no-default-features   # no webview needed
# add facecam detection + AI/face tracking (tract-onnx):
cargo build --release --no-default-features --features ai-tracker
# the binary is target/release/cutstream
```

The tools CutStream drives must be installed: FFmpeg with libass
(`sudo apt install ffmpeg` on Debian/Ubuntu), [yt-dlp](https://github.com/yt-dlp/yt-dlp)
and whisper.cpp's `whisper-cli` (release builds are on its
[GitHub](https://github.com/ggml-org/whisper.cpp/releases); the shared
libraries next to it must stay next to it). If a tool lives outside
your PATH, point at it: `CUTSTREAM_FFMPEG`, `CUTSTREAM_YT_DLP`,
`CUTSTREAM_WHISPER_CLI`, `CUTSTREAM_LLAMA_SERVER`. Speech and AI models
download on first use into the data folder (`--data-dir`, or
`$CUTSTREAM_DATA_DIR`, else `~/.local/share/com.cutstream.app` on
Linux), where jobs and settings live too. The desktop binary accepts
`clip` as its first argument as well.


## Roadmap

- [x] App shell, settings, API key in keychain, tool detection
- [x] Download VODs with yt-dlp (with progress)
- [x] Transcription with whisper.cpp (model download on first use)
- [x] Free moment scoring (audio peaks, speech bursts, reaction words)
- [x] My channels: your recent Twitch, YouTube (streams or videos) and Kick uploads, no login
- [x] Local AI picking (llama.cpp + Qwen3 4B, 2.5 GB, free and private): picks and titles the best moments
- [x] Cloud AI picking with your own key: Claude, or any OpenAI-compatible API (OpenAI, Gemini, Groq, OpenRouter, Ollama), with a connection test
- [x] Clip review screen (play, trim, rename, keep or drop)
- [x] Render: 9:16 (blurred background or center crop) + word-by-word burned-in captions
- [x] Layouts: blur, center, stacked facecam, floating cam (circle or rounded square, border, shadow), saved per channel
- [x] Call to action ("Sígueme en Twitch · @handle"): end card, first seconds or whole clip
- [x] Caption styles (font, size, colors, highlight, outline, position, words at a time), with a Box highlight behind the spoken word
- [x] Any Google font for captions, downloaded on first use
- [x] Caption editing (fix a clip's text in a text box; words keep their timing)
- [x] Caption translation (local AI or your cloud AI; every line can be fixed)
- [x] Bundle the tools inside the app (no Homebrew needed)
- [x] Windows build (installer cross-compiled from a Mac)
- [x] yt-dlp updates itself (daily, and when a download fails)
- [x] Licenses screen (Settings → About), license texts shipped with the app
- [x] Headless CLI (`cutstream clip …`): the whole pipeline with no window, JSON out, runs on Linux
- [ ] Test the Windows installer on a real PC
- [ ] Sign and notarize the app (no security warnings for testers)
- [ ] GPU builds of whisper.cpp and llama.cpp for Windows (CUDA/Vulkan)

## A note on content

Only clip streams you own or have permission to use.
