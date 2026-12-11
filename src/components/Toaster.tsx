import { useEffect, useState } from "react";
import { dismiss, subscribe, Toast } from "../lib/toast";
import { useT } from "../i18n";

/** Toasts in the bottom-right corner, newest last. */
export default function Toaster() {
  const [toasts, setToasts] = useState<Toast[]>([]);
  const text = useT();
  useEffect(() => subscribe(setToasts), []);
  return (
    <div className="toaster" aria-live="polite">
      {toasts.map((t) => (
        <div key={t.id} className={`toast ${t.kind}`} role={t.kind === "error" ? "alert" : "status"}>
          <span>{t.text}</span>
          {t.action && (
            <button
              className="toast-action"
              onClick={() => {
                dismiss(t.id);
                t.action!.run();
              }}
            >
              {t.action.label}
            </button>
          )}
          <button className="toast-close" onClick={() => dismiss(t.id)} aria-label={text.common.dismiss}>
            ×
          </button>
        </div>
      ))}
    </div>
  );
}
