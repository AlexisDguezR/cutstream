# CutStream Findings & Next-Session To-Dos

Notes from testing on Windows (`v0.1.0` → `v1.0.2`), queued for follow-up on `development`.

---

## 1. Open issues
- **Live transcript on Windows is hidden, not fixed:** in testing, the live words stopped early (at `7:07` on a 7 h VOD, with lines repeated) while progress climbed to 100%, then appeared all at once at the end. It's hidden on Windows until the cause is known.
  - It is **not** stdout buffering, as first thought: whisper-cli (`examples/cli/cli.cpp` at b5907, our pinned tag, both CPU and CUDA builds) calls `fflush(stdout)` after every segment, and `tasks::read_lines` reads line by line.
  - **Next step:** transcribe a long stream on Windows and read the log (Settings → About → Show log file). Each `whisper.cpp progress N% at T s: W words so far, newest at X s` line shows whether words keep coming (then the stall is in the app or the UI) or stop (then it's whisper, and ConPTY might help).

---

## 2. Roadmap: Multilingual Support (English + Español)

**Done** (`src/i18n/`, see CLAUDE.md): the `uiLanguage` setting (Auto / English / Español, in the Settings header and on the Welcome screen) and every screen: sidebar, Welcome, Home, New clips, My channels, Settings (About included), the update banner, dialogs, the job screen, review, rendered clips and the Look editor, and the messages from Rust (`tr!`, `i18n.rs`). The Windows installer and the third-party notes in Settings → About are in both languages too.


---

## 3. Future updates (bigger work)

Each needs more than a session: new dependencies, accounts or outside approval. Kept here so they aren't lost.

- **Find the facecam automatically:** today the user draws the facecam box on a frame. A face-detection model run on a few frames of the stream could propose the box (and the layout: stacked when a face is found, blur when not), for the user to confirm. Needs a small detection model shipped or downloaded on first use (license entries in `licenses.ts` and THIRD-PARTY-NOTICES.txt), a way to run it on macOS and Windows (a bundled helper, like the other tools), and handling for streams without a camera, several faces, or a camera that moves during the stream.
- **Post straight to YouTube Shorts / TikTok / Instagram:** a "Post" button next to each rendered clip, using its post text (`posts.rs`).
  - YouTube first: Data API v3 resumable upload, OAuth desktop flow with the token kept in the keychain like the API keys. The default quota allows only about 6 uploads a day per project.
  - TikTok: Content Posting API; the app needs TikTok's review, and until it's audited, posts are private only.
  - Instagram Reels: Graph API, needs a Business or Creator account linked to a Facebook page, and the video at a public URL, so it needs hosting. The hardest of the three.
  - Must stay optional (free first): nothing in the core flow may depend on an account.
- **Signed releases:** the macOS app isn't signed or notarized (new Macs block it on first open until it's allowed in System Settings → Privacy & Security), and the Windows installer isn't code-signed (SmartScreen shows "Unknown publisher"). Needs an Apple Developer account ($99/year) and a Windows signing option (Azure Trusted Signing is the cheapest), then signing and notarization steps in `release.yml` with their secrets.
- **Per-clip crop & subject tracking (fit-to-screen follow):**
  - **Per-clip crop / split-region overrides:** today the layout's crop/facecam box is shared across a whole stream (or channel). Add a per-clip crop editor (like Twitch's clip editor) where you can scrub the clip and drag/resize the main crop box and/or facecam split box specifically for that clip.
  - **Subject / face tracking:** when using fit-to-screen (`center` crop) or a moving camera, track the active face or a user-selected subject across the clip's frames (smoothed pan via `ffmpeg` `crop` expressions or `sendcmd`) so the camera automatically follows the action and keeps them centered.
