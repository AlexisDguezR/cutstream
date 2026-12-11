# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

(A Tauri 2 desktop app: the UI is a React/TypeScript webview on macOS first, Windows second. Its design language is the app's own, not native macOS or Windows controls.)

## Users

Streamers clipping their own VODs. Mostly small-to-mid creators who stream long sessions (often several hours, frequently gaming with a facecam) and want to grow on TikTok, Reels and Shorts. They are not video editors: they want the good moments found for them, then a quick pass to fix and approve before posting. Most speak Spanish and stream to Spanish-speaking audiences, though some stream in English or switch languages.

The typical session: after a stream, paste the VOD link (Twitch, YouTube, Kick) or pick a local file, let the app work (minutes for a multi-hour VOD, on the user's own laptop, often an 8 GB Mac or a mid-range Windows PC), review the suggested clips, adjust the look, render, then copy each clip's post text when uploading.

## Product Purpose

Turn a long stream into short vertical clips with burned-in captions, ready to post. The pipeline is: get the audio, transcribe it, pick the moments, let the user review, render 1080×1920 MP4s with captions, layout, call to action and hook. Success is a streamer posting clips from every stream without learning an editor or paying per minute of video.

## Positioning

- **Runs on the user's computer.** Download, transcription, moment picking and rendering all happen locally. No upload, no account, no per-minute fees, so a 6-hour VOD costs nothing. Cloud AI is an optional add-on with the user's own key.
- **Full control.** Every suggestion is editable: clip bounds, captions and their wording, key words, translations, layout and facecam box, call to action, hook, post text. The app proposes; the streamer decides.
- **Made for streams.** Built around long VODs, facecams over gameplay, game audio and music under speech, reactions and chat culture, not generic podcast or talking-head footage.

## Operating Context

- Used right after (or the day after) a stream, alone, on the same computer the streamer streams from.
- Long-running steps (transcription, local AI, rendering) take minutes and run in the background; the user leaves and comes back, so notifications and resumable jobs matter.
- Hardware ranges from 8 GB Macs to Windows PCs with NVIDIA GPUs; the app adapts (performance modes, hardware encoders) and must keep the computer usable while it works.
- Output goes to TikTok, Instagram Reels and YouTube Shorts, whose buttons and text cover parts of the frame (the safe-area overlay in the editor).
- Main areas: Home, New job, the job's progress and Review, Look (caption style, layout, call to action, hook), My clips, Channels, Settings, Welcome.

## Capabilities and Constraints

- **Free first:** the core flow (download → transcribe → pick → review → render) never needs an API key, account or payment. Cloud AI must never block or nag when unused.
- **Three picking levels:** free scoring (no AI), local AI (open model on the computer), cloud AI (Claude or any OpenAI-compatible API, user's key in the OS keychain).
- **Bilingual UI:** English and Spanish (neutral Latin American, "tú"); every UI string exists in both. "Stream" and "clip" stay as creators say them. Never assume English for speech or captions.
- **The editor's previews mirror the renderer:** caption, layout, call-to-action and hook previews must match what ffmpeg burns in (checked by `pnpm test`). Preview fonts and geometry follow the render, not UI taste.
- Every job step is cancellable and resumable.
- Cross-platform: macOS and Windows, no platform-only paths.
- **Undecided:** a paid tier may come later. The core stays free; no upgrade prompts, paywalls or pricing in the UI until it's decided.

## Brand Commitments

- Name: **CutStream** (formerly Clipper). Identifier `com.cutstream.app`.
- Logo in `src/assets/`; app icon source `src-tauri/icons/source.png`.
- Brand palette supplied by the user: cyan #00E5FF → indigo #4D62FF → violet #6C26FF → magenta #FF2A85 on #111216 (CSS variables in `src/App.css`). The cyan-to-magenta gradient belongs to the wordmark.
- Voice: plain and direct, written for creators rather than editors; no jargon about codecs or models unless the user opens debug or settings.

## Evidence on Hand

- README.md: honest feature description and performance figures (a 6-hour Twitch stream's audio is ~450 MB; transcribing it takes about 7 minutes on an Apple silicon Mac).
- Public releases on GitHub (`AlexisDguezR/cutstream`), with an in-app updater.
- No testimonials, user counts, reviews, press or benchmarks against other tools exist. Don't invent any.

## Product Principles

1. **Free and local by default.** Anything paid or online is an opt-in layer on top of a complete free flow.
2. **Suggest, never decide.** Automation does the tedious part; every result stays visible and editable before it becomes a clip.
3. **What you see is what renders.** Previews are the clip, pixel for pixel; never show something the render won't produce.
4. **Respect the long wait.** Multi-minute work runs in the background, reports honest progress, can be cancelled, and picks up where it left off.
5. **Spanish is a first language, not a translation.** Both languages are complete and natural.

## Accessibility & Inclusion

No product-specific standard has been set. The UI must work fully in both English and Spanish, whose strings differ in length.
