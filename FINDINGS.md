# CutStream Findings & Next-Session To-Dos

Notes from testing on Windows (`v0.1.0` → `v1.0.2`), queued for follow-up on `development`.

---

## 1. "Render this clip" UX issues
- **Shows all selected clips on the render screen:** Clicking **"Render this clip"** (e.g., on clip 6) shows `Clip 1 of 1` on the progress bar, but the grid below says `Clips · 1 of 6 ready` and marks clips 2–5 as `Waiting` even though they aren't queued to render.
- **Resets selection to clip 1 after returning to Review:** After rendering a single clip (e.g., clip 6) finishes and returns to Review, it selects clip 1 instead of keeping the clip you just rendered selected.
- **Where to look:**
  - `src/views/ReviewView.tsx` (`renderClips(job.id, only)` around line 125 / button around line 738 / initial active clip selection)
  - `src/views/JobView.tsx` (rendering clip grid while `job.status === "rendering"`, preserving selected clip across `rendering → review`)
  - `src-tauri/src/lib.rs` (`render_clips`) and `src-tauri/src/jobs.rs` / `src-tauri/src/render.rs`.

## 2. Live transcript preview stops updating mid-transcription
- **What happened:** On a 7h 28m Twitch VOD, the Live transcript box repeated `5:06`–`6:57` three times and then stopped at `7:07 solo` while the progress bar continued to 100%. **Confirmed:** the final saved `transcript.json` had the full 7h 28m transcript (clips found at `2:58:29`, `4:28:13`, `5:56:32`, etc.) — only the live preview box stopped updating.
- **What to do:** Simplify the live transcript box (e.g., last ~50 lines + active status indicator), make it collapsible, or remove it so it never looks frozen to users.
- **Where to look:** `src-tauri/src/transcribe.rs` (`parse_live_word` / `send_live`), `src/views/JobView.tsx`.

## 3. Feature idea: "My Clips" tab
- **What we want:** A dedicated **"My Clips"** tab in the sidebar showing all already-rendered clips (across jobs), with the ability to preview/open them, edit (trim, captions, layout), and re-render without hunting through individual jobs.

## 4. Windows polish & nice-to-haves
- **Install directory (`Program Files` vs `AppData\Local`):** Tauri NSIS defaults to `"installMode": "currentUser"` (`AppData\Local\CutStream`, no UAC prompt). Switch `bundle.windows.nsis.installMode` in `src-tauri/tauri.windows.conf.json` to `"perMachine"` (`C:\Program Files\CutStream`, asks for Admin) or `"both"` (lets the user choose).
- **Friendlier NSIS "kill it" prompt:** Override Tauri's default `appRunning` NSIS language string (`"CutStream is running! Click OK to kill it"`) via `bundle.windows.nsis.customLanguageFiles` to something friendlier like `"CutStream is currently open. Click OK to close it and continue."`.
- **"Show in Finder" hardcoded in RenderGrid:** [`src/views/RenderGrid.tsx:70`](src/views/RenderGrid.tsx#L70) still hardcodes `Show in Finder` — swap to `revealLabel` from `src/lib/platform.ts` (already used everywhere else).
- **Windows child process cleanup:** Put spawned helpers (`whisper-cli.exe`, `ffmpeg.exe`, `llama-server.exe`) in a Win32 Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` so force-closing CutStream in Task Manager never leaves background workers orphaned.
- **CI Node 20 deprecation annotation:** Bump `actions/checkout`, `actions/setup-node`, and `actions/cache` in `.github/workflows/release.yml` when ready to clear the yellow Node 20 warning.
