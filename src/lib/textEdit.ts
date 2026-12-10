// Turning a clip's text, fixed by hand in a text box, back into fixes to
// single timed words (so captions keep their word-by-word timing).

export interface TimedWord {
  start: number;
  text: string;
}

export interface WordFix {
  /** Start (ms) of the word, which identifies it. */
  start: number;
  /** Its new text; several words stay timed as one; empty removes it. */
  text: string;
}

/**
 * Compare the clip's words with the typed text, word by word (longest common
 * sequence), and say what each changed word became:
 * - a word replaced by others: the new words take its place, spread evenly
 *   (earliest words first) when a run of words is replaced by a different
 *   number of words;
 * - words added between two others: joined to the word before (or, at the
 *   very start, to the first word);
 * - words deleted: the word becomes empty, which removes it.
 */
export function wordFixes(words: TimedWord[], typed: string): WordFix[] {
  // A word can hold several (an earlier fix); compare them one by one.
  const old: { word: number; text: string }[] = [];
  words.forEach((w, i) =>
    w.text
      .split(/\s+/)
      .filter(Boolean)
      .forEach((text) => old.push({ word: i, text })),
  );
  const next = typed.split(/\s+/).filter(Boolean);
  const n = old.length;
  const m = next.length;
  if (n === 0) return [];

  // lcs[i][j]: longest common sequence of old[i..] and next[j..].
  const lcs = Array.from({ length: n + 1 }, () => new Uint16Array(m + 1));
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      lcs[i][j] = old[i].text === next[j] ? lcs[i + 1][j + 1] + 1 : Math.max(lcs[i + 1][j], lcs[i][j + 1]);
    }
  }

  const out: string[][] = words.map(() => []);
  let changedOld: number[] = [];
  let added: string[] = [];
  let i = 0;
  let j = 0;
  const flush = () => {
    if (changedOld.length > 0) {
      const L = changedOld.length;
      changedOld.forEach((t, k) => {
        const from = Math.ceil((k * added.length) / L);
        const to = Math.ceil(((k + 1) * added.length) / L);
        out[old[t].word].push(...added.slice(from, to));
      });
    } else if (added.length > 0) {
      out[i > 0 ? old[i - 1].word : old[0].word].push(...added);
    }
    changedOld = [];
    added = [];
  };
  while (i < n && j < m) {
    if (old[i].text === next[j]) {
      flush();
      out[old[i].word].push(next[j]);
      i++;
      j++;
    } else if (lcs[i + 1][j] >= lcs[i][j + 1]) {
      changedOld.push(i++);
    } else {
      added.push(next[j++]);
    }
  }
  while (i < n) changedOld.push(i++);
  while (j < m) added.push(next[j++]);
  flush();

  return words
    .map((w, k) => ({ start: w.start, text: out[k].join(" ") }))
    .filter((fix, k) => fix.text !== words[k].text);
}
