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
   - Enable `languages: ["English", "SpanishInternational"]` in `src-tauri/tauri.windows.conf.json` (NSIS auto-picks the user's Windows UI language). English already has friendlier messages in `src-tauri/windows/English.nsh`; add a `SpanishInternational.nsh` the same way (Tauri's own file plus our wording, under `customLanguageFiles`).
