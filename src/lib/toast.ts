// One-off notices ("Saved", an action that failed) shown as toasts, so they
// never push the page around. Lasting states (a failed job) stay banners.

export type ToastKind = "ok" | "error" | "info";

export interface Toast {
  id: number;
  kind: ToastKind;
  text: string;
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

function show(kind: ToastKind, text: string) {
  // The same message twice in a row: keep one.
  if (toasts.some((t) => t.text === text)) return;
  const id = nextId++;
  toasts = [...toasts.slice(-3), { id, kind, text }];
  emit();
  // Errors stay longer: they usually need reading.
  window.setTimeout(() => dismiss(id), kind === "error" ? 9000 : 3500);
}

export const toast = {
  ok: (text: string) => show("ok", text),
  info: (text: string) => show("info", text),
  error: (e: unknown) => show("error", String(e).replace(/^Error: /, "")),
};

export function subscribe(l: Listener): () => void {
  listeners.add(l);
  l(toasts);
  return () => {
    listeners.delete(l);
  };
}
