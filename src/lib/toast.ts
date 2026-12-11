import { error as logError } from "@tauri-apps/plugin-log";

// One-off notices ("Saved", an action that failed) shown as toasts, so they
// never push the page around. Lasting states (a failed job) stay banners.

export type ToastKind = "ok" | "error" | "info";

export interface ToastAction {
  label: string;
  run: () => void;
}

export interface Toast {
  id: number;
  kind: ToastKind;
  text: string;
  action?: ToastAction;
}

type Listener = (toasts: Toast[]) => void;

let toasts: Toast[] = [];
let nextId = 1;
const listeners = new Set<Listener>();

function emit() {
  for (const l of listeners) l(toasts);
}

export function dismiss(id: number) {
  toasts = toasts.filter((t) => t.id !== id);
  emit();
}

function show(kind: ToastKind, text: string, action?: ToastAction) {
  // The same message twice in a row: keep one (a new action replaces the old).
  const same = toasts.find((t) => t.text === text);
  if (same && !action) return;
  if (same) dismiss(same.id);
  const id = nextId++;
  toasts = [...toasts.slice(-3), { id, kind, text, action }];
  emit();
  // Errors stay longer: they usually need reading. So does a toast with an action.
  window.setTimeout(() => dismiss(id), kind === "error" ? 9000 : action ? 7000 : 3500);
}

export const toast = {
  ok: (text: string, action?: ToastAction) => show("ok", text, action),
  info: (text: string) => show("info", text),
  // Also written to the log file, for bug reports.
  error: (e: unknown) => {
    const text = String(e).replace(/^Error: /, "");
    logError(text).catch(() => {});
    show("error", text);
  },
};

export function subscribe(l: Listener): () => void {
  listeners.add(l);
  l(toasts);
  return () => {
    listeners.delete(l);
  };
}
