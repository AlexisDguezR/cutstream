# Clipper

Turn long streams into short, vertical clips with burned-in captions, ready for TikTok, Reels and Shorts.

Paste a VOD link (Twitch, YouTube, Kick, …) or pick a video file. Clipper transcribes it, asks Claude to find the funniest and most interesting moments, and renders each one as a 9:16 MP4 with captions in TikTok style. Everything except the Claude call runs on your own computer.

> **Status:** early. Settings, API key storage, tool checks and getting the source video (download or local file) work. Transcription is next.

## How it works

1. **Get the video.** `yt-dlp` downloads the VOD, or you pick a local file.
2. **Transcribe.** `whisper.cpp` turns speech into text with a timestamp for every word. It detects the language automatically (Spanish, English and ~100 more).
3. **Pick moments.** Claude reads the transcript plus your prompt and returns start/end times, a title and the reason for each clip.
4. **Review.** You trim, drop or keep the suggested clips.
5. **Render.** `ffmpeg` cuts each clip, converts it to 1080×1920 and burns in the captions, optionally translated into another language.

## Requirements (macOS)

- [Homebrew](https://brew.sh)
- Node.js 20+ and [pnpm](https://pnpm.io)
- Rust (via `rustup`)
- The three tools Clipper drives:

```bash
brew install rustup ffmpeg yt-dlp whisper-cpp
rustup default stable
```

Homebrew's `rustup` is keg-only, so add it to your PATH (for example in `~/.zshrc`):

```bash
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
```

You also need an Anthropic API key from [console.anthropic.com](https://console.anthropic.com). You enter it in the app's Settings, which save it to the macOS Keychain.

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
  src/lib.rs         Command registration
  src/settings.rs    Settings file + keychain API key
  src/jobs.rs        Jobs (one folder per video) + yt-dlp download
  src/tools.rs       Finds ffmpeg / yt-dlp / whisper.cpp
```

## Roadmap

- [x] App shell, settings, API key in keychain, tool detection
- [x] Download VODs with yt-dlp (with progress)
- [ ] Transcription with whisper.cpp (model download on first use)
- [ ] Moment picking with Claude
- [ ] Clip review screen
- [ ] Render: 9:16 crop modes + word-by-word burned-in captions
- [ ] Caption translation
- [ ] Bundle the tools inside the app (no Homebrew needed)
- [ ] Windows build

## A note on content

Only clip streams you own or have permission to use.
