// The editor's previews copy numbers from the Rust renderer by hand (sizes,
// timings, platform logos): CLAUDE.md says "change both together". This
// reads both sides' source and fails when they disagree.
//
// Run: pnpm test (node --test, no dependencies).

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const read = (path) => readFileSync(root + path, "utf8");

const ctaRs = read("src-tauri/src/cta.rs");
const captionsRs = read("src-tauri/src/captions.rs");
const layoutRs = read("src-tauri/src/layout.rs");
const platformsRs = read("src-tauri/src/platforms.rs");
const ctaTs = read("src/views/CtaEditor.tsx");
const previewTs = read("src/views/CaptionPreview.tsx");
const layoutTs = read("src/views/LayoutEditor.tsx");
const platformsTs = read("src/lib/platforms.ts");
const hookRs = read("src-tauri/src/hook.rs");
const hookTs = read("src/views/HookEditor.tsx");
const css = read("src/App.css");

/** A number expression like `1080.0 - 2.0 * 60.0`, without Rust's type suffixes. */
function number(expr, what) {
  const clean = expr.replace(/(\d)_(\d)/g, "$1$2").trim();
  assert.match(clean, /^[\d.\s+\-*/()]+$/, `${what}: not a plain number: ${expr}`);
  return Function(`return (${clean});`)();
}

/** `const NAME: T = value;` (Rust) or `const NAME = value;` (TS), as a number. */
function constant(src, name, file) {
  const m = src.match(new RegExp(`(?:pub(?:\\(crate\\))? )?const ${name}(?::[^=]+)? = ([^;]+);`));
  assert.ok(m, `${file}: no const ${name}`);
  return number(m[1], `${file} ${name}`);
}

/** The fields of a Rust struct literal `const NAME: T = T { a: 1.0, ... };`. */
function rustStruct(src, name) {
  const m = src.match(new RegExp(`const ${name}: \\w+ = \\w+ \\{([^}]+)\\}`));
  assert.ok(m, `cta.rs: no ${name}`);
  return Object.fromEntries(
    m[1]
      .split(",")
      .map((f) => f.trim())
      .filter(Boolean)
      .map((f) => {
        const [k, v] = f.split(":");
        return [k.trim(), number(v, `${name}.${k}`)];
      }),
  );
}

/** A TS object literal `const NAME = { a: 1, ... };`. */
function tsObject(src, name) {
  const m = src.match(new RegExp(`const ${name} = (\\{[^}]+\\});`));
  assert.ok(m, `no TS const ${name}`);
  return Function(`return (${m[1]});`)();
}

/** The strings of an array constant, Rust or TS. */
function strings(src, name) {
  const m = src.match(new RegExp(`const ${name}[^=]*= \\[([^\\]]+)\\]`));
  assert.ok(m, `no array ${name}`);
  return [...m[1].matchAll(/"([^"]+)"/g)].map((x) => x[1]);
}

/** The text inside the braces that open at `src[at]`. */
function block(src, at) {
  let depth = 0;
  for (let i = at; i < src.length; i++) {
    if (src[i] === "{") depth++;
    if (src[i] === "}" && --depth === 0) return src.slice(at + 1, i);
  }
  throw new Error("unbalanced braces");
}

/** A CSS animation's length in ms and its keyframes block. */
function keyframes(name, frames = name) {
  const use = css.match(new RegExp(`\\.${name} \\{[^}]*animation: ${frames} (\\d+)ms`));
  const at = css.indexOf(`@keyframes ${frames} {`);
  assert.ok(use && at >= 0, `App.css: no .${name} animation`);
  return { ms: Number(use[1]), frames: block(css, css.indexOf("{", at)) };
}

const camel = (s) => s.replace(/_(\w)/g, (_, c) => c.toUpperCase());
const close = (a, b, what, tolerance = 0.011) => assert.ok(Math.abs(a - b) <= tolerance, `${what}: ${a} vs ${b}`);

test("call-to-action geometry matches cta.rs", () => {
  for (const name of ["PILL", "BADGE"]) {
    const rust = rustStruct(ctaRs, name);
    const ts = tsObject(ctaTs, name);
    for (const [k, v] of Object.entries(rust)) {
      // Line positions (label_y, handle_y) come from CSS line boxes in the preview.
      if (k.endsWith("_y")) continue;
      assert.equal(ts[camel(k)], v, `${name}.${k}`);
    }
  }
  for (const name of ["SLIDE_FROM", "STACK_GAP", "STAGGER_MS", "MAX_MORE", "CARD_PAD_Y", "CARD_PAD_X", "CARD_RADIUS", "CARD_MIN_W", "BANNER_W", "BANNER_RADIUS", "BANNER_STRIPE"]) {
    assert.equal(constant(ctaTs, name, "CtaEditor.tsx"), constant(ctaRs, name, "cta.rs"), name);
  }
  assert.deepEqual(strings(ctaTs, "LAYOUTS"), strings(ctaRs, "LAYOUTS"));
  assert.deepEqual(strings(ctaTs, "STYLES"), strings(ctaRs, "STYLES"));
  assert.deepEqual(strings(ctaTs, "ANIMATIONS"), strings(ctaRs, "ANIMATIONS"));
});

test("call-to-action animations match cta.rs timings", () => {
  const c = (n) => constant(ctaRs, n, "cta.rs");
  const pop = keyframes("cta-pop");
  assert.equal(pop.ms, c("POP_GROW") + c("POP_SETTLE"), "cta-pop length");
  assert.match(pop.frames, new RegExp(`${Math.round((100 * c("POP_GROW")) / pop.ms)}% \\{ transform: scale\\(${c("POP_PEAK")}\\)`));
  assert.match(pop.frames, new RegExp(`0% \\{ transform: scale\\(${c("POP_FROM")}\\)`));

  const slide = keyframes("cta-slide");
  assert.equal(slide.ms, c("SLIDE_FAST") + c("SLIDE_EASE"), "cta-slide length");
  const at = Number(slide.frames.match(/(\d+)% \{ transform: translateY\(calc/)[1]);
  close(at / 100, c("SLIDE_FAST") / slide.ms, "cta-slide fast phase");
  const left = Number(slide.frames.match(/var\(--cta-slide\) \* ([\d.]+)\)/)[1]);
  close(left, 1 - c("SLIDE_SHARE"), "cta-slide share");

  assert.equal(keyframes("cta-fade").ms, c("FADE_MS"), "cta-fade length");
  for (const out of ["cta-pop-out", "cta-slide-out", "cta-fade-out"]) {
    assert.equal(keyframes(out).ms, c("EXIT_MS"), `${out} length`);
  }
  assert.match(keyframes("cta-pop-out").frames, new RegExp(`scale\\(${c("POP_FROM")}\\)`));
});

test('"Follow me on" matches cta.rs in every language', () => {
  const rust = Object.fromEntries([...ctaRs.matchAll(/"(\w\w)" => "([^"]+)",/g)].map((m) => [m[1], m[2]]));
  const leads = block(ctaTs, ctaTs.indexOf("{", ctaTs.indexOf("const LEADS")));
  const ts = Object.fromEntries([...leads.matchAll(/(\w\w): "([^"]+)"/g)].map((m) => [m[1], m[2]]));
  assert.deepEqual(ts, rust);
  assert.match(ctaRs, /_ => "Follow me on",/);
  assert.match(ctaTs, /\?\? "Follow me on"/);
});

test("caption box and pop-in match captions.rs", () => {
  for (const name of ["BOX_PAD_X", "BOX_INSET_Y", "BOX_RADIUS", "BOX_SPACE"]) {
    assert.equal(constant(previewTs, name, "CaptionPreview.tsx"), constant(captionsRs, name, "captions.rs"), name);
  }
  const c = (n) => constant(captionsRs, n, "captions.rs");
  // The class and its keyframes are named differently here.
  const { ms, frames } = keyframes("pv-word-appear", "word-appear");
  assert.equal(ms, c("REVEAL_SETTLE_MS"), "word-appear length");
  const peak = frames.match(/(\d+)% \{ transform: scale\((1\.\d+)\)/);
  close(Number(peak[1]) / 100, c("REVEAL_GROW_MS") / c("REVEAL_SETTLE_MS"), "word-appear peak time");
  close(Number(peak[2]) * 100, c("REVEAL_OVERSHOOT"), "word-appear overshoot", 0.01);
});

test("hook preview matches hook.rs", () => {
  for (const name of ["MAX_W", "MAX_LINES", "MIN_SIZE", "SHRINK_STEP", "PAD_X", "BOX_H", "RADIUS", "LINE_STEP", "OUTLINE"]) {
    assert.equal(constant(hookTs, name, "HookEditor.tsx"), constant(hookRs, name, "hook.rs"), name);
  }
  assert.equal(constant(hookTs, "SLIDE_FROM", "HookEditor.tsx"), constant(ctaRs, "SLIDE_FROM", "cta.rs"), "SLIDE_FROM");
  assert.deepEqual(strings(hookTs, "STYLES"), strings(hookRs, "STYLES"));
  assert.deepEqual(strings(hookTs, "ANIMATIONS"), strings(ctaRs, "ANIMATIONS"));
});

test("layout preview matches layout.rs", () => {
  for (const name of ["OUT_W", "OUT_H", "CORNER"]) {
    assert.equal(constant(layoutTs, name, "LayoutEditor.tsx"), constant(layoutRs, name, "layout.rs"), name);
  }
});

test("platform logos and colors match platforms.rs", () => {
  const parse = (src, re) => [...src.matchAll(re)].map((m) => ({ id: m[1], name: m[2], color: m[3].toLowerCase(), path: m[4] }));
  const rust = parse(platformsRs, /id: "(\w+)", name: "([^"]+)", color: "(#[0-9A-Fa-f]{6})", path: "([^"]+)"/g);
  const ts = parse(platformsTs, /id: "(\w+)", name: "([^"]+)", color: "(#[0-9A-Fa-f]{6})", path: "([^"]+)"/g);
  assert.ok(rust.length >= 6, `read ${rust.length} platforms from platforms.rs`);
  assert.deepEqual(ts, rust);
});
