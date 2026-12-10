# CutStream Findings & Next-Session To-Dos

Notes from testing on Windows (`v0.1.0` → `v1.0.2`), queued for follow-up on `development`.

---

## 0. FFmpeg error when editing/rendering a clip (`ffmpeg exited with code 3436169992`)
- **What happened:** Editing/rendering a clip on Windows failed with `ffmpeg exited with code 3436169992` (`0xCCCF_CB08` = `AVERROR_HTTP_FORBIDDEN` / **HTTP 403 Forbidden** — server rejected FFmpeg's HTTP fetch, e.g. expired stream URL, rate-limit, or missing headers).
- **What to check:**
  - Inspect `src-tauri/src/render.rs`, `src-tauri/src/jobs.rs` (`clip_preview`), and `src-tauri/src/layout.rs` (where FFmpeg fetches video/frames over HTTP).
  - Surface FFmpeg's actual `stderr` error line in user-friendly form instead of only the raw Windows exit code.

## 1. "Render this clip" UX issues
- **Shows all selected clips on the render screen:** Clicking **"Render this clip"** (e.g., on clip 6) shows `Clip 1 of 1` on the progress bar, but the grid below says `Clips · 1 of 6 ready` and marks clips 2–5 as `Waiting` even though they aren't queued to render.
- **Resets selection to clip 1 after returning to Review:** After rendering a single clip (e.g., clip 6) finishes and returns to Review, it selects clip 1 instead of keeping the clip you just rendered selected.
- **Where to look:**
  - `src/views/ReviewView.tsx` (`renderClips(job.id, only)` around line 125 / button around line 738 / initial active clip selection)
  - `src/views/JobView.tsx` (rendering clip grid while `job.status === "rendering"`, preserving selected clip across `rendering → review`)
  - `src-tauri/src/lib.rs` (`render_clips`) and `src-tauri/src/jobs.rs` / `src-tauri/src/render.rs`.

## 2. Live transcript preview stops updating mid-transcription
- **What happened:** On Windows (both CPU and CUDA `whisper-cli`), the Live transcript box stops updating early (`7:07` on 7h VOD, `0:35` on 5h VOD) while the progress bar climbs to 100%, and then **briefly flashes/updates right between transcription ending and "finding clips with AI"**.
- **Root cause confirmed:** `whisper-cli` writes words to `stdout` without flushing after each segment; on Windows, piped `stdout` is block-buffered by the C runtime and flushes all remaining output only when `whisper-cli` exits (while `stderr` progress is unbuffered).
- **What to do:** Decide whether to fix (e.g. pseudo-terminal/ConPTY or periodic flushing if feasible) or simplify/remove the live transcript box on Windows so it never looks frozen to users.
- **Where to look:** `src-tauri/src/transcribe.rs` (`parse_live_word` / `send_live`), `src/views/JobView.tsx`.

## 3. Feature ideas
- **"My Clips" tab:** A dedicated **"My Clips"** tab in the sidebar showing all already-rendered clips (across jobs), with the ability to preview/open them, edit (trim, captions, layout), and re-render without hunting through individual jobs.
- **Call-to-Action (CTA) gallery, animations & true platform logo colors:**
  - Keep platform logos (Twitch purple, YouTube red, Kick green, etc.) in their **real brand colors** instead of tinting them to the user's chosen pill color (`src-tauri/src/cta.rs`, `src/views/CtaEditor.tsx`).
  - Build a gallery of multiple CTA templates (e.g., dark glass pill, neon-bordered card, minimal lower-third bar, compact badge) and entrance/exit animations (slide-in, pop/bounce, fade).
  - Support **multiple CTAs / CTA profiles** (e.g. save reusable CTA presets or show multiple platforms like Twitch + YouTube/TikTok instead of being limited to just 1).
  - Optional: subtle `"Saved ✓"` indicator in `LayoutEditor.tsx` so auto-save feels reassuring.
- **Platform safe-area overlays in Look preview (TikTok / Instagram Reels / YouTube Shorts):** Toggleable translucent overlay in the 9:16 preview showing where each platform's right-side action buttons and bottom caption/UI live, so subtitles and CTAs never overlap buttons or get clipped.
- **Developer / Debug mode (in Settings):** Toggle in Settings to show raw subprocess commands, exit codes, and full `stderr`/`stdout` logs in error banners (plus a quick "Copy debug info" / "Open logs" action) for easy debugging on production builds.

## 4. Windows polish & nice-to-haves
- **Install directory (`Program Files` vs `AppData\Local`):** Tauri NSIS defaults to `"installMode": "currentUser"` (`AppData\Local\CutStream`, no UAC prompt). Switch `bundle.windows.nsis.installMode` in `src-tauri/tauri.windows.conf.json` to `"perMachine"` (`C:\Program Files\CutStream`, asks for Admin) or `"both"` (lets the user choose).
- **Friendlier NSIS "kill it" prompt:** Override Tauri's default `appRunning` NSIS language string (`"CutStream is running! Click OK to kill it"`) via `bundle.windows.nsis.customLanguageFiles` to something friendlier like `"CutStream is currently open. Click OK to close it and continue."`.
- **"Show in Finder" hardcoded in RenderGrid:** [`src/views/RenderGrid.tsx:70`](src/views/RenderGrid.tsx#L70) still hardcodes `Show in Finder` — swap to `revealLabel` from `src/lib/platform.ts` (already used everywhere else).
- **Windows child process cleanup:** Put spawned helpers (`whisper-cli.exe`, `ffmpeg.exe`, `llama-server.exe`) in a Win32 Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` so force-closing CutStream in Task Manager never leaves background workers orphaned.
- **CI Node 20 deprecation annotation:** Bump `actions/checkout`, `actions/setup-node`, and `actions/cache` in `.github/workflows/release.yml` when ready to clear the yellow Node 20 warning.

---

## 5. Roadmap: Multilingual Support (English + Español)

### Goal
Support **English (`en`)** and **Spanish (`es`)** across the app (and installer), defaulting to the OS language on both macOS and Windows:
- **Spanish (`es`)** when the OS locale starts with `es` (all Spanish-speaking LATAM locales like `es-MX`, `es-AR`, `es-CO`, `es-CL`, `es-PE`, `es-419`, plus `es-ES`).
- **English (`en`)** for English locales, Brazil (`pt-BR`), and any other locale.
- Manual override in **Settings** (`Auto` / `English` / `Español`) that updates the UI immediately without restarting.

### Implementation Steps
1. **Setting & OS detection:**
   - Add `uiLanguage` (`"auto" | "en" | "es"`, default `"auto"`) to `Settings` in `src-tauri/src/settings.rs` and `src/lib/api.ts`.
   - Resolve `"auto"` via `navigator.languages` / `navigator.language` (works natively in both Windows WebView2 and macOS WKWebView): `lang.toLowerCase().startsWith("es") ? "es" : "en"`.
   - Add a **Language** selector in Settings → General (`Auto (System)`, `English`, `Español`).
2. **Typed i18n dictionary (lightweight, zero bloat):**
   - Add `src/i18n/en.ts`, `src/i18n/es.ts`, and `src/i18n/index.tsx` (`I18nProvider` + `useI18n()` with `t(key, vars?)`).
   - Type `es.ts` against `typeof en` so TypeScript catches any missing or mismatched translation keys at build time.
3. **Migrate UI strings (phased):**
   - **Phase 1:** Sidebar, Home, New Job, Settings, Look page, buttons, toasts, and confirmation dialogs.
   - **Phase 2:** `JobView` stages/status text, `ReviewView`, `RenderGrid`, and `src/lib/format.ts` (`~5m left` / `~5m restantes`, dates, `Show in Explorer` / `Mostrar en el Explorador`).
   - **Phase 3 (Backend messages):** Convert user-facing status/detail strings from Rust (`download.rs`, `transcribe.rs`, `models.rs`, `render.rs`, `tools.rs`) to structured keys (or pass the active locale) so progress details and error banners translate cleanly too.
4. **Installer localization (Windows NSIS):**
   - Enable `languages: ["English", "SpanishInternational"]` in `src-tauri/tauri.windows.conf.json` (NSIS auto-picks the user's Windows UI language) and include friendly `appRunning` overrides for both EN and ES.
