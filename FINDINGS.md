# CutStream Findings & Next-Session To-Dos

Notes from testing on Windows (`v0.1.0` → `v1.0.2`), queued for follow-up on `development`.

---

## 1. "Render this clip" displays all selected clips on the render screen
- **What happened:** On the Review page, clicking **"Render this clip"** for a single clip transitions to the rendering screen, which lists *all* selected clips instead of only the 1 clip being rendered.
- **Where to look:**
  - `src/views/ReviewView.tsx` (`renderClips(job.id, only)` around line 125 / button around line 738)
  - `src/views/JobView.tsx` (rendering clip list while `job.status === "rendering"`)
  - `src-tauri/src/lib.rs` (`render_clips`) and `src-tauri/src/jobs.rs` / `src-tauri/src/render.rs` (check if the active `only` filter is exposed to the UI or if `JobView` renders all `selected` clips unconditionally).

## 2. Live transcript preview stops updating mid-transcription
- **What happened:** On a 7h 28m Twitch VOD, the Live transcript box repeated `5:06`–`6:57` three times and then stopped at `7:07 solo` while the progress bar continued all the way to 100%.
- **What to check & decide:**
  - Confirm whether the final saved `transcript.json` on the Review screen contained the full 7h 28m transcript or also stopped early.
  - Decide whether to simplify the live transcript box (e.g., last ~50 lines + active status indicator), make it collapsible, or remove it so it never looks frozen to users.
- **Where to look:** `src-tauri/src/transcribe.rs` (`parse_live_word` / `send_live`), `src/views/JobView.tsx`.

## 3. Feature idea: "My Clips" tab
- **What we want:** A dedicated **"My Clips"** tab in the sidebar showing all already-rendered clips (across jobs), with the ability to preview/open them, edit (trim, captions, layout), and re-render without hunting through individual jobs.

## 4. Nice-to-haves (lower priority)
- **Windows child process cleanup:** Put spawned helpers (`whisper-cli.exe`, `ffmpeg.exe`, `llama-server.exe`) in a Win32 Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` so force-closing CutStream in Task Manager never leaves background workers orphaned.
- **CI Node 20 deprecation annotation:** Bump `actions/checkout`, `actions/setup-node`, and `actions/cache` in `.github/workflows/release.yml` when ready to clear the yellow Node 20 warning.
