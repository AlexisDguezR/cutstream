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
- **Default call-to-action position vs. app UI:** the safe-area overlay shows the default pill (top at 1512, `cta.rs` `DEFAULT_Y`) just inside TikTok's, Reels' and Shorts' bottom text (from ~1500). Consider moving the default up for new channels; saved layouts keep their own position.
- **Developer / Debug mode (in Settings):** the log file now records every helper's command, exit status and last output lines (Settings → About → Show log file). Still open: a toggle that shows those details in the error banners, and a "Copy debug info" action.

---

## 3. Roadmap: Multilingual Support (English + Español)

**Done** (`src/i18n/`, see CLAUDE.md): the `uiLanguage` setting (Auto / English / Español, in the Settings header and on the Welcome screen) and every screen: sidebar, Welcome, Home, New clips, My channels, Settings (About included), the update banner, dialogs, the job screen, review, rendered clips and the Look editor, and the messages from Rust (`tr!`, `i18n.rs`). The Windows installer and the third-party notes in Settings → About are in both languages too.

