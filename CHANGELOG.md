# Changelog

What changed in each CutStream release. The release workflow copies a version's section into its GitHub release; name the section after the version being released with its release date (`## v1.2.3 · 2027-01-10`), or keep changes under `## Unreleased` until then.

## Unreleased

- **Command line:** `cutstream clip <link or file>` runs the whole flow with no window — download, transcribe, pick and render — and prints the clips as JSON, for scripts and agents. It builds and runs on Linux too (`cargo build --release --no-default-features`); the tools it drives come from your PATH there. Free picking is the default; `--picker local` and `--picker cloud` (key in an environment variable) work as in the app.
- **Command line facecam + tracking:** `--cam auto` detects the facecam, `--pin-cam` saves its box under a profile (`--cam-profile`, e.g. one per webcam placement) so later runs reuse it with no `--cam`, and `--tracker template|ai|face` pans the crop to follow a target box or a face. Detection and AI/face tracking build with `--features ai-tracker`; the template tracker works in any build.

## v1.0.7 · 2026-12-13

- **What's new:** a new Settings tab lists what changed in each version, with its release date, in English or Spanish.
- Release notes on GitHub are in English and Spanish.

## v1.0.6 · 2026-12-13

- **Sharper clips:** each clip's video now downloads at up to 1440p (was 1080p), so layouts that crop part of the stream and scale it up keep more detail.
- **Clip quality:** Settings → Performance → Engines → Clip quality chooses Standard (as before, fastest), High or Maximum. Higher keeps more detail in fast motion and dark scenes, with bigger files. On NVIDIA cards, High and Maximum also use NVENC's better quality options.
- **Smooth outros:** a clip with an outro video at the end was always made 30 fps. It now keeps the higher frame rate of the two, so 60 fps gameplay stays 60.
- Friendlier message when checking for updates fails.

## v1.0.5 · 2026-12-11

- **Follow a character or a face:** Review → Track pans the crop to follow a character you draw a box around, or the person on a full-screen camera (Follow face). Pans ease smoothly, and keyframes you set by hand are kept. An optional AI tracker (NanoTrack) joins the fast one.
- **Find facecam:** the layout editor finds the facecam by itself and fits the layout around it. It handles several cameras, and Undo puts the box back.
- **Per-clip layout:** each clip can have its own layout and gameplay crop box.
- **Key words:** the words that carry the moment stay in their own color and size in the captions. They're picked from shouts and reaction words, by the AI when one is set, or by you in Review.
- **Emoji** in captions, hooks and calls to action now render instead of showing as boxes.
- **Hook:** custom hook text per clip, and the hook is translated along with the captions.
- **Export extras:** cover image (JPEG), a progress bar along the bottom, a corner watermark, -14 LUFS audio normalization, and per-clip options to hide captions or tighten pauses.
- **Review:** a live 9:16 preview, a clearer clip detail, a "Your clips" shelf of finished clips, Undo after All / Top 5 / None, per-clip re-transcribe, and better keyboard and screen reader support.
- **Channels and new clips:** a Refresh button for latest streams, Twitch VOD thumbnails, compact channel cards, and local file thumbnails.
- Animated visuals while a job works. On Windows, the live transcript shows in debug mode.
- **Fixed:** on macOS, clip videos from a link couldn't play or render ("certificate verify failed").
- **Fixed:** transcripts from older jobs are cleaned of repeated lines when they open.
- Development builds no longer offer CutStream updates.

## v1.0.4 · 2026-12-10

- Review fixes.
- Safe-area overlays that look more like the apps.
- New call-to-action layouts, including a full-page outro.

## v1.0.3 · 2026-12-10

- **Post text:** Review writes a title, caption and hashtags for each clip, ready to copy when posting.
- **Hook:** the clip's title over its first seconds, with box or outline styles and entrances.
- **Call to action:** new styles (glass, neon, badge) and entrances (pop, slide, fade), up to three platforms stacked, an optional exit, and saved presets.
- **Captions:** words can pop in one by one as they're spoken.
- **My clips:** every rendered clip in one place, with search, filters, out-of-date marks and Re-render (one clip or all of them).
- **Safe areas:** the Look preview shades where TikTok, Reels and Shorts put their buttons and text.
- **Spanish:** the whole app, its messages and the Windows installer are in Spanish.
- **In-app updates:** CutStream offers new versions itself.
- **Notifications** when long steps finish, and a log file with Copy debug info for bug reports.
- **Windows:** helpers close with CutStream, the installer can install for everyone or just you, and refused clip downloads are explained and retried.

## v1.0.2 · 2026-12-10

- Windows and macOS builds come with every release.
- The time left counts down every second.

## v1.0.1 · 2026-12-09

- Windows installer with CutStream's branding and icon.
- Accented stream titles show correctly on Windows. Dark scrollbars, and Windows uses the graphics card for AI.

## v0.1.0 · 2026-12-09

First release. Paste a stream link or pick a local video, and CutStream:

- downloads only the audio and transcribes it on your computer (any language),
- finds the best moments for free, or with a local or cloud AI,
- lets you review, trim and add clips,
- renders vertical 1080×1920 clips with burned-in, word-by-word captions in any Google font, translated if you want, plus a call to action.

FFmpeg, yt-dlp, whisper.cpp and llama.cpp come built in.
