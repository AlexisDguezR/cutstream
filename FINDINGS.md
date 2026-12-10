# CutStream Findings & Next-Session To-Dos

Notes from testing on Windows (`v0.1.0` → `v1.0.2`), queued for follow-up on `development`.

---

## 1. Open issues
- **Live transcript on Windows is hidden, not fixed:** it now stays hidden on Windows because whisper-cli's piped stdout arrives in bursts. Showing it again would need a pseudo-console (ConPTY) for whisper-cli, or a whisper.cpp build that flushes stdout after each segment.

## 2. Feature ideas
- **"My Clips" tab:** A dedicated **"My Clips"** tab in the sidebar showing all already-rendered clips (across jobs), with the ability to preview/open them, edit (trim, captions, layout), and re-render without hunting through individual jobs.
- **Call-to-Action (CTA) gallery, animations & true platform logo colors:**
  - Keep platform logos (Twitch purple, YouTube red, Kick green, etc.) in their **real brand colors** instead of tinting them to the user's chosen pill color (`src-tauri/src/cta.rs`, `src/views/CtaEditor.tsx`).
  - Build a gallery of multiple CTA templates (e.g., dark glass pill, neon-bordered card, minimal lower-third bar, compact badge) and entrance/exit animations (slide-in, pop/bounce, fade).
  - Support **multiple CTAs / CTA profiles** (e.g. save reusable CTA presets or show multiple platforms like Twitch + YouTube/TikTok instead of being limited to just 1).
  - Optional: subtle `"Saved ✓"` indicator in `LayoutEditor.tsx` so auto-save feels reassuring.
- **Platform safe-area overlays in Look preview (TikTok / Instagram Reels / YouTube Shorts):** Toggleable translucent overlay in the 9:16 preview showing where each platform's right-side action buttons and bottom caption/UI live, so subtitles and CTAs never overlap buttons or get clipped.
- **Developer / Debug mode (in Settings):** the log file now records every helper's command, exit status and last output lines (Settings → About → Show log file). Still open: a toggle that shows those details in the error banners, and a "Copy debug info" action.

---

## 3. Roadmap: Multilingual Support (English + Español)

**Phase 1 is done** (`src/i18n/`, see CLAUDE.md): the `uiLanguage` setting (Auto / English / Español, in the Settings header and on the Welcome screen); the sidebar, Welcome, Home, New clips, My channels, the Look page header, all of Settings (About included), the update banner, and the busy and clear-jobs dialogs.

### Still to do
1. **Phase 2 (job screens):** `JobView` (stages, status, `~5m left` in `src/lib/format.ts`), `ReviewView`, `RenderGrid`, and the Look editor (`LayoutEditor`, `CaptionControls`, `CtaEditor`, `FontPicker`, `Timeline`). Dates and numbers there still use `"en"` explicitly; switch them to `t().locale`.
2. **Phase 3 (messages from Rust):** errors, progress details and tool descriptions from `download.rs`, `transcribe.rs`, `models.rs`, `render.rs`, `tools.rs`, `ytdlp.rs` and `lib.rs` are English. Either send structured keys the frontend translates, or pass the UI language to the backend.
3. **Third-party notes** in `src/lib/licenses.ts` (Settings → About) are English.
4. **Installer (Windows NSIS):** add `languages: ["English", "SpanishInternational"]` in `src-tauri/tauri.windows.conf.json` (NSIS picks the Windows UI language) and a `src-tauri/windows/SpanishInternational.nsh` like `English.nsh`: Tauri's own Spanish strings plus our wording, listed under `customLanguageFiles`.
