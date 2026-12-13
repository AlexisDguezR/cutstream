# CutStream Findings & Next-Session To-Dos

Notes from testing on Windows (`v0.1.0` → `v1.0.2`), queued for follow-up on `development`.

---

## 1. Open issues
- **Live transcript on Windows is hidden, not fixed:** in testing, the live words stopped early (at `7:07` on a 7 h VOD, with lines repeated) while progress climbed to 100%, then appeared all at once at the end. It's hidden on Windows until the cause is known.
  - It is **not** stdout buffering, as first thought: whisper-cli (`examples/cli/cli.cpp` at b5907, our pinned tag, both CPU and CUDA builds) calls `fflush(stdout)` after every segment, and `tasks::read_lines` reads line by line.
  - Fixed meanwhile (all platforms): live words carried whisper's speech-only times, so on streams with long silences or game audio the live transcript looked far behind and the words-based progress lagged; they're now mapped to the stream's time like the final transcript.
  - **Next step:** on Windows, turn on debug mode (Settings → Tools; it shows the live transcript there too), transcribe a long stream, and read the log (Settings → About → Show log file). Each `whisper.cpp progress N% at T s: W words so far, newest at X s` line shows whether words keep coming (then the stall is in the app or the UI) or stop (then it's whisper, and ConPTY might help).
- **Clip quality presets need a test on Windows with an NVIDIA card:** High and Maximum (Settings → Engines → Clip quality, `system::encoder_args`) add NVENC options never tried on real hardware (`-preset p6/p7`, `-spatial-aq 1`, `-aq-strength 8`, `-rc-lookahead 20`, `-bf 3`, `-profile:v high`). If the card rejects one, each clip silently falls back to libx264, which is much slower.
  - **Next step:** render one clip on High, then on Maximum, and read the log (Settings → About → Show log file). The `ffmpeg` line should show `h264_nvenc` with `-spatial-aq 1` and no `libx264` line after it. If there is one, the lines before it name the option to drop.
  - Also check how long Maximum takes with software encoding (libx264 `medium`, expected about 2–3× Standard's time). With hardware encoding it should be close to Standard. If it's too slow, use `fast` there too and keep only the lower CRF.

## 2. Feature ideas
- **Color emoji:** typed emoji render in one color (Noto Emoji, `emoji.rs`) because libass can't draw color fonts. Color would need each emoji drawn as an image (e.g. Noto Color Emoji or Twemoji PNGs, both open licenses) and overlaid at its measured place and time in the render's filter graph.

---

## 3. Future updates (bigger work)

Each needs more than a session: new dependencies, accounts or outside approval. Kept here so they aren't lost.

- **Post straight to YouTube Shorts / TikTok / Instagram:** a "Post" button next to each rendered clip, using its post text (`posts.rs`).
  - YouTube first: Data API v3 resumable upload, OAuth desktop flow with the token kept in the keychain like the API keys. The default quota allows only about 6 uploads a day per project.
  - TikTok: Content Posting API; the app needs TikTok's review, and until it's audited, posts are private only.
  - Instagram Reels: Graph API, needs a Business or Creator account linked to a Facebook page, and the video at a public URL, so it needs hosting. The hardest of the three.
  - Must stay optional (free first): nothing in the core flow may depend on an account.
- **Signed releases:** the macOS app isn't signed or notarized (new Macs block it on first open until it's allowed in System Settings → Privacy & Security), and the Windows installer isn't code-signed (SmartScreen shows "Unknown publisher"). Needs an Apple Developer account ($99/year) and a Windows signing option (Azure Trusted Signing is the cheapest), then signing and notarization steps in `release.yml` with their secrets.
