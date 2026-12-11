---
name: CutStream
description: Turn long streams into short vertical clips with burned-in captions, on your own computer.
colors:
  brand-cyan: "#00e5ff"
  brand-indigo: "#4d62ff"
  brand-violet: "#6c26ff"
  brand-magenta: "#ff2a85"
  accent: "#ff2a85"
  accent-soft: "#ff5aa2"
  accent-strong: "#d81468"
  accent-strong-hover: "#e0186e"
  bg: "#111216"
  panel: "#17181e"
  panel-raised: "#1e2028"
  border: "#2a2c36"
  border-hover: "#3a3f4a"
  text: "#ecedf2"
  muted: "#8d91a0"
  ok: "#3ccf8e"
  ok-surface: "#12241c"
  ok-border: "#2a5c45"
  warn: "#f5b84a"
  warn-surface: "#241d12"
  warn-border: "#5c4a2a"
  bad: "#ff5f5f"
  bad-surface: "#241212"
  bad-border: "#5c2a2a"
  info-surface: "#121a2b"
  info-border: "#2a3f6b"
  video-black: "#000000"
typography:
  headline:
    fontFamily: "-apple-system, BlinkMacSystemFont, Inter, Segoe UI, sans-serif"
    fontSize: "22px"
    fontWeight: 700
    lineHeight: 1.3
  title:
    fontFamily: "-apple-system, BlinkMacSystemFont, Inter, Segoe UI, sans-serif"
    fontSize: "14px"
    fontWeight: 600
  body:
    fontFamily: "-apple-system, BlinkMacSystemFont, Inter, Segoe UI, sans-serif"
    fontSize: "13px"
    fontWeight: 400
    lineHeight: 1.45
  label:
    fontFamily: "-apple-system, BlinkMacSystemFont, Inter, Segoe UI, sans-serif"
    fontSize: "12px"
    fontWeight: 400
  overline:
    fontFamily: "-apple-system, BlinkMacSystemFont, Inter, Segoe UI, sans-serif"
    fontSize: "11px"
    fontWeight: 400
    letterSpacing: "0.06em"
  mono:
    fontFamily: "ui-monospace, SFMono-Regular, Menlo, monospace"
    fontSize: "12px"
    fontWeight: 400
  stat:
    fontFamily: "-apple-system, BlinkMacSystemFont, Inter, Segoe UI, sans-serif"
    fontSize: "18px"
    fontWeight: 600
    fontFeature: "tnum"
rounded:
  xs: "4px"
  sm: "8px"
  md: "10px"
  lg: "12px"
  pill: "999px"
spacing:
  xxs: "2px"
  xs: "4px"
  sm: "6px"
  md: "8px"
  lg: "12px"
  xl: "16px"
  card: "18px"
  page: "32px"
components:
  button:
    backgroundColor: "{colors.panel-raised}"
    textColor: "{colors.text}"
    rounded: "{rounded.sm}"
    padding: "8px 10px"
  button-primary:
    backgroundColor: "{colors.accent-strong}"
    textColor: "#ffffff"
    rounded: "{rounded.sm}"
    padding: "8px 10px"
  button-primary-hover:
    backgroundColor: "{colors.accent-strong-hover}"
  button-danger:
    backgroundColor: "{colors.panel-raised}"
    textColor: "{colors.bad}"
    rounded: "{rounded.sm}"
  input:
    backgroundColor: "{colors.panel-raised}"
    textColor: "{colors.text}"
    rounded: "{rounded.sm}"
    padding: "8px 10px"
  card:
    backgroundColor: "{colors.panel}"
    rounded: "{rounded.lg}"
    padding: "{spacing.card}"
  chip:
    backgroundColor: "{colors.panel-raised}"
    textColor: "{colors.muted}"
    rounded: "{rounded.pill}"
    padding: "3px 8px"
  nav-item:
    backgroundColor: "transparent"
    textColor: "{colors.muted}"
    rounded: "{rounded.sm}"
    padding: "9px 10px"
  nav-item-active:
    backgroundColor: "{colors.panel-raised}"
    textColor: "{colors.text}"
  choice:
    backgroundColor: "{colors.panel-raised}"
    textColor: "{colors.text}"
    rounded: "{rounded.md}"
    padding: "14px"
  toast:
    backgroundColor: "{colors.panel-raised}"
    textColor: "{colors.text}"
    rounded: "{rounded.md}"
    padding: "10px 12px 10px 14px"
---

# Design System: CutStream

## Overview

**Creative North Star: "The Night Edit Bay"**

CutStream is a quiet dark room where the clips are the brightest thing on screen. The chrome is near-black graphite in three close tones, text is soft off-white, and the 9:16 previews, thumbnails and rendered videos sit on true black so they read as the work, not the interface. The app is used after a stream, often late, for minutes at a time while long jobs run: the room is calm so the streamer's own footage carries the energy.

Color is the accent, not the wall. Hot magenta marks what to do next (the primary action, the selected clip, the current step, the focus ring), and the cyan → indigo → violet → magenta brand gradient is the neon: it lights the hero moments (the wordmark, progress, the primary button, and the edge of whatever is selected) with a soft violet-cyan glow, like a game menu. Controls should feel inviting and alive, clearly pressable and responsive, with color arriving on interaction and selection rather than painted across idle surfaces.

The density is a creator's workspace, not an editor's: one sidebar, one centered page (up to 1240px, 1480px for Review), cards stacked with 16px between them. It is not a professional NLE wall of panels and not a bright, generic SaaS dashboard.

**Key Characteristics:**
- Near-black graphite layers (#111216 → #17181e → #1e2028) with 1px borders instead of shadows.
- Neon hero moments: the brand gradient and a violet-cyan glow on the wordmark, progress, the primary button and selected items; solid magenta for every small detail.
- Media on true black, always at its real aspect ratio (16:9 source, 9:16 output).
- Compact system type at a 14px base; numbers in tabular figures.
- Every animation has a reduced-motion fallback.

## Colors

A graphite-and-neon palette: three near-black neutrals, one magenta accent family, the four-stop brand gradient, and muted status colors on tinted dark surfaces.

### Primary
- **Stream Magenta** (accent): focus rings, selected-row outlines, the current step, timeline range edges, checkbox and radio accent, the active choice card's border. The brand's last stop doubles as the UI's one accent.
- **Deep Magenta** (accent-strong): the primary button's fill, a shade deeper than the accent so white label text passes AA. Hover lifts it to **Bright Magenta** (accent-strong-hover).
- **Soft Magenta** (accent-soft): accent text on dark (inline "go" links) and the in-range bars of the timeline's audio waveform.

### Secondary
- **Brand Gradient** (brand-cyan → brand-indigo at 38% → brand-violet at 62% → brand-magenta, left to right): the "Stream" half of the wordmark, progress bars, and the 1–2px edge and radio dot of selected items. Cyan also tints the tracking box (cyan at 16% alpha).
- **Neon Fill** (`--neon-fill`: indigo → violet at 45% → Deep Magenta, 100°): the primary button. It skips cyan and ends on Deep Magenta so white text keeps ≥4.66:1 at every point.
- **Neon Glow** (`--neon-glow`, `--neon-glow-hot` on hover): violet at 30–45% with a faint cyan halo, under the primary button and selected items only.

### Neutral
- **Night** (bg): the app background behind everything.
- **Graphite** (panel): sidebar, cards, the clip list, the sticky render bar.
- **Raised Graphite** (panel-raised): inputs, buttons, chips, hovered and active nav rows, skeletons, toasts.
- **Seam** (border): every 1px border and divider. **Seam Lit** (border-hover) on hovered buttons.
- **Off-White** (text): primary text. **Fog** (muted): labels, hints, metadata, inactive nav.
- **Video Black** (video-black): behind every video, frame and preview.

### Status
- **Done Green** (ok), **Caution Amber** (warn), **Alarm Red** (bad), each with its own dark tinted surface and border (ok-surface/ok-border, etc.) for banners, pills and toasts. Info banners use the blue info-surface and info-border with normal text.

### Named Rules
**The Neon Is for Hero Moments Rule.** The gradient and glow go only on the wordmark, progress, the primary button and the selected item's edge. Never on headings, idle cards, backgrounds or text; never as gradient text outside the wordmark. Everything small (focus rings, checkboxes, timeline handles, links, 1px outlines) stays solid magenta.

**The White Text Needs Its End Rule.** Anything gradient-filled with white text uses Neon Fill, never the cyan stop: white on cyan is about 1.4:1.

**The Accent Means Act Rule.** Color marks what is actionable or chosen right now: the primary button, the selection, the current step, focus. Selected surfaces are tinted with `color-mix(in srgb, accent 14–18%, panel-raised)` inside a brand-gradient edge, never a solid fill.

**The Footage Is Brightest Rule.** Previews and videos sit on Video Black; no chrome color should outshine the clip.

## Typography

**Body Font:** the system UI font (-apple-system / BlinkMacSystemFont on Mac, with Inter and Segoe UI as fallbacks).
**Mono Font:** the system monospace (ui-monospace, SF Mono, Menlo), only for literal values the user types, such as hex color fields.

**Character:** native and invisible: the app reads like a well-made Mac or Windows tool, and expression lives in color and the footage. Caption, call-to-action and hook previews use the render's own fonts (Arial Black, Google Fonts chosen by the user); those are clip content, not UI type.

### Hierarchy
- **Headline** (700, 22px, 1.3): page titles. A job's title is 20px and clamps to two lines.
- **Title** (600, 14px): card headings (h2), choice-card names. Editable clip titles in Review are 16px/600 on a transparent input.
- **Body** (400, 13–14px, 1.45–1.5): the 14px root size for controls; 13px for lists, toasts, clip rows, notes.
- **Label** (400, 12px, muted): form labels above fields, hints, timeline times, save state. 11–11.5px for metadata and chips.
- **Overline** (400, 11px, 0.05–0.06em, uppercase, muted): small section labels like "Recent" and hardware field names.
- **Stat** (600, 18px, tabular figures): job statistics.
- **Mono** (400, 12px, lowercase): hex color inputs.

### Named Rules
**The Tabular Time Rule.** Every timestamp, duration, count and stat uses `font-variant-numeric: tabular-nums` so values don't jitter while they update.

**The Preview Font Is Not UI Rule.** Fonts inside caption, CTA and hook previews follow the renderer (`captions.rs`, `fonts.rs`); never restyle them for UI taste.

## Layout

A fixed two-column shell: a 200px sidebar (Graphite, 20px/12px padding, 24px between groups) and a scrolling content area (32px top, `clamp(24px, 3vw, 56px)` sides). Pages are a centered flex column, max 1240px (1480px for Review), with 16px between cards.

Review is a split: a 280–380px clip list beside a sticky detail column. Grids use 2, 3 or 4 equal columns (choice cards drop from 4 to 2 below 1100px); rendered clips use an auto-fill grid of 150px-minimum 9:16 tiles. The render bar sticks to the bottom of Review with a translucent Graphite fill and 10px backdrop blur.

Spacing is a tight 2–18px scale: 6px and 8px inside groups, 10–12px between related controls, 14–16px between blocks, 18px inside cards. Loading skeletons keep the final size so nothing jumps.

## Elevation & Depth

Flat by default: depth comes from the three tonal layers and 1px Seam borders, not shadows. Shadows appear only on things that float over the page or the footage:

### Shadow Vocabulary
- **Toast** (`0 10px 30px rgba(0,0,0,0.45)`): toasts stacked in the bottom-right corner.
- **Sticky bar** (`0 -8px 24px rgba(0,0,0,0.35)`): the render bar, casting upward over scrolled content.
- **Preview lift** (`0 8px 28px rgba(0,0,0,0.55)`): the 9:16 live preview in Review.
- **Handle** (`0 2px 6px rgba(0,0,0,0.4)`): timeline trim handles.
- **Neon glow** (`--neon-glow`: `0 4px 18px` violet 30% + `0 0 14px` cyan 12%; `--neon-glow-hot`: `0 8px 26px` violet 45% + `0 0 22px` cyan 22%): the primary button on hover (it also rises 1px and settles on press, with a 1px white top highlight) and selected choice cards and clip rows.
- **Hairline ring** (`0 0 0 1px var(--border)`): previews and hovered editable lines, a border that doesn't take layout space.
- **Spotlight** (`0 0 0 9999px rgba(0,0,0,0.55)`): dims everything outside the facecam or tracking box being drawn.

### Named Rules
**The Flat Until It Floats Rule.** Cards, lists and inputs never carry a drop shadow. Only toasts, menus, sticky bars, the live preview, drag handles, modal backdrops (60% black) and the neon glow on the primary button, selected items and the fresh Your clips shelf do.

## Shapes

Softly rounded, small radii that grow with the element: 4px for code and drawn boxes, 8px for buttons, inputs, nav rows, clip rows and frames, 10px for banners, toasts, choice cards, thumbnails and video tiles, 12px for cards, the clip list, the render bar and previews. Pills (999px) for chips, status pills, step indicators, progress bars and scrollbar thumbs. Circles only for status dots and step numbers. Empty media slots use a 1px dashed Seam border.

## Components

The intended feel is inviting, exciting and dynamic, with color used like an accent: controls look clearly pressable and come alive on hover, focus and selection.

### Buttons
- **Shape:** gently rounded (8px), 8px/10px padding, system font at 14px, no wrapping.
- **Default:** Raised Graphite fill, Seam border, Off-White text; hover brightens the border to Seam Lit.
- **Primary:** Neon Fill (sized 160% so it can slide), white 600 text, a faint top highlight and a soft violet shadow. Hover slides the fill toward Deep Magenta over 220ms, lifts 1px and turns on the hot neon glow; press settles back down. One per view: the action that moves the job forward (Start, Render).
- **Motion:** every button eases background, border, color, shadow and transform over 120–160ms; lifts and presses are dropped under reduced motion.
- **Danger:** default surface with Alarm Red text; hover turns the border and fill red-tinted.
- **Link:** no chrome, underlined, inherits color (Fog → Off-White on hover for small link buttons).
- **Focus:** a 2px magenta ring offset 2px, for keyboard focus only (`:focus-visible`). Disabled is 45% opacity.

### Segmented control and choice cards
- **Segmented:** a Raised Graphite track (3px padding, 8px radius) with borderless options; the active one fills with Seam and Off-White text.
- **Choice card:** a tall radio button (14px padding, 10px radius) with a 14px title (kept clear of the circle; the text below runs full width), Off-White description, Fog note and a drawn 16px radio circle in the top-right corner. Hover tints the card 5% magenta and brightens the circle; press scales to 98.5%. Active gets a 2px brand-gradient edge (padding drops to 13px so nothing shifts), a 14% magenta tint, the neon glow (hot on hover), text tinted toward Soft Magenta (notes lifted to stay ≥4.5:1), and the circle filled with the brand gradient around a white center. Used for picking modes (free, local AI, cloud) and hardware options.

### Chips and pills
- **Chip:** 11px, 3px/8px, pill radius, Raised Graphite with Seam border and Fog text. The AI variant is magenta-tinted (18% fill, 50% border) with Off-White text.
- **Status pill:** 11px/600 on the status's tinted surface in its status color (ok, bad, warn).

### Cards / Containers
- **Corner Style:** 12px.
- **Background:** Graphite on Night, 1px Seam border, no shadow.
- **Internal Padding:** 18px, with 12px between children. Collapsible cards use a muted ▸ that rotates 90° when open.
- **Banners:** 10px radius, 10px/14px padding, the status's tinted surface and border with status-colored text.

### Inputs / Fields
- **Style:** Raised Graphite, 1px Seam, 8px radius, 8px/10px padding. Labels sit above in 12px Fog with 6px gap.
- **Focus:** a 2px magenta outline drawn inside the border (offset -1px).
- **Checks:** native checkboxes tinted with the accent.

### Navigation
- **Sidebar:** the wordmark (17px/700, "Stream" in the brand gradient), then nav rows: transparent, Fog text, 9px/10px, 8px radius. Hover and active fill with Raised Graphite and Off-White text. A keyboard shortcut fades in at the row's right (70%) on hover or active. An amber dot marks something needing attention. Recent jobs below, two-line clamped titles, status in green (ready to review) or red (failed).

### Progress and steps
- **Progress bar:** 8px pill track in Raised Graphite, filled with the brand gradient; width eases over 300ms. Indeterminate slides a 30% segment.
- **Steps:** pill-shaped step chips with a 20px circular number; done is green, current has a magenta border and a filled magenta number, stopped is red.

### Review clip list and timeline (signature)
- **Clip list:** a Graphite panel (12px radius, 4px padding) of 8px-radius rows; hover Raised Graphite. Rows carry a transparent 1px border (8px/9px padding); selected is 18% magenta-tinted inside a 1px brand-gradient edge with the neon glow, a 600-weight title, metadata lifted toward Off-White and tinted 20% Soft Magenta (secondary text on a tint stays ≥4.5:1) and a magenta-tinted score track. Dropped clips give up their color: muted title and a Fog score bar, so only kept clips carry the accent. Metadata in 11.5px tabular Fog.
- **Timeline:** a 64px Raised Graphite track with the audio as bars (#3a3f4a, Soft Magenta inside the clip), the clip's range edged top and bottom in 2px magenta, outside shaded, a 2px white playhead, and magenta trim handles with a white grip line.

### Clip detail (Review)
- **Layout:** the 9:16 preview (the default; the 16:9 choice is remembered) sits beside the clip's title, reason chips, AI note and one row of controls: Keep, a **Framing** menu (this clip's layout, following a character, cover), Captions and Cut pauses checkboxes, and the "Stands out N/100" readout. Set framing shows as a muted line under the row. Below 560px of detail width the preview stacks above.
- **Text:** the clip's text appears once; with key words on, each word is a button (one tab stop, arrow keys move). Translated captions and post text are collapsible sections with a one-line summary, and their open state carries across clips.

### Menu
- A small button with a drawn chevron; the pop-up is Raised Graphite, 10px radius, toast shadow, 4px padding. Items are 13px, 7px/10px, 6px radius; hover and keyboard focus tint them 14% magenta with a 45% inset ring. Uppercase 11px headings and 1px Seam separators group items. Arrow keys, Home/End and Escape work; focus returns to the button.

### Your clips (ready shelf)
- Kept clips with an up-to-date render, at the top of Review: a horizontal strip of 118px 9:16 tiles (play, title that opens the clip, Copy post text, show in the file manager) and "Open the clips folder". Right after a render it wears the brand-gradient edge and its hot neon glow settles over 2.4s: the session's hero moment.

### Toasts
- Bottom-right stack (max 380px), Raised Graphite, 10px radius, 13px text, a status dot on the left, rising 8px in over 180ms. A toast can carry one action (600-weight Soft Magenta text, e.g. Undo) and then stays 7s.

## Do's and Don'ts

### Do:
- **Do** build surfaces from the three graphite layers (bg, panel, panel-raised) and 1px Seam borders.
- **Do** use magenta for the one primary action, selection, the current step and keyboard focus, and let color arrive on hover, focus and selection.
- **Do** put every video, frame and preview on true black at its real aspect ratio (16:9 source, 9:16 output).
- **Do** use tabular figures for every time, duration and count.
- **Do** give every animation a `prefers-reduced-motion` fallback and keep UI transitions short (120–180ms; 300ms for progress).
- **Do** keep loading skeletons at the final size so the layout never jumps.

### Don't:
- **Don't** make it look like generic SaaS: no bright white dashboards, gradient hero cards or decorative stat tiles.
- **Don't** make it look like a professional editor: no wall of docked panels, dense toolbars or tiny icon-only controls; one page, one task at a time.
- **Don't** use the gradient or glow on headings, idle cards, backgrounds or text; it's for the wordmark, progress, the primary button and the selected edge.
- **Don't** put white text on a gradient that includes cyan.
- **Don't** fill selected items with solid color; tint them inside a gradient edge.
- **Don't** put drop shadows on cards, lists or inputs.
- **Don't** show magenta on dropped or inactive items; the accent belongs to what's kept, chosen or next.
- **Don't** restyle caption, call-to-action or hook previews for UI taste; they must match the render.
