# CutStream Findings & Next-Session To-Dos

Notes from testing on Windows (`v0.1.0` → `v1.0.2`), queued for follow-up on `development`.

---

## 1. Open issues
- **Live transcript on Windows is hidden, not fixed:** it now stays hidden on Windows because whisper-cli's piped stdout arrives in bursts. Showing it again would need a pseudo-console (ConPTY) for whisper-cli, or a whisper.cpp build that flushes stdout after each segment.

## 2. Feature ideas
- **"My Clips" tab:** A dedicated **"My Clips"** tab in the sidebar showing all already-rendered clips (across jobs), with the ability to preview/open them, edit (trim, captions, layout), and re-render without hunting through individual jobs.
- **More call-to-action options:** reusable presets (save a call to action and apply it to another channel), and an exit animation for "whole clip". Done: styles (solid, glass, neon, badge), entrances (pop, slide, fade), brand-colored logos, up to three platforms stacked, and the "Saved ✓" indicator.
- **Developer / Debug mode (in Settings):** the log file now records every helper's command, exit status and last output lines (Settings → About → Show log file). Still open: a toggle that shows those details in the error banners, and a "Copy debug info" action.

---

## 3. Roadmap: Multilingual Support (English + Español)

**Done** (`src/i18n/`, see CLAUDE.md): the `uiLanguage` setting (Auto / English / Español, in the Settings header and on the Welcome screen) and every screen: sidebar, Welcome, Home, New clips, My channels, Settings (About included), the update banner, dialogs, the job screen, review, rendered clips and the Look editor, and the messages from Rust (`tr!`, `i18n.rs`). The Windows installer and the third-party notes in Settings → About are in both languages too.

