import { useEffect } from "react";
import { useT } from "../i18n";

interface Props {
  open: boolean;
  onClose: () => void;
}

export default function ShortcutsModal({ open, onClose }: Props) {
  const es = useT().locale.startsWith("es");
  const mod = /mac/i.test(navigator.platform) ? "⌘" : "Ctrl";

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;

  const groups = es
    ? [
        {
          title: "Navegación",
          items: [
            [`${mod} + 1`, "Inicio"],
            [`${mod} + 2 / N`, "Nuevos clips"],
            [`${mod} + 3`, "Mis canales"],
            [`${mod} + 4`, "Mis clips"],
            [`${mod} + 5`, "Estilo"],
            [`${mod} + 6 / ,`, "Ajustes"],
            [`${mod} + / o ?`, "Atajos de teclado"],
          ],
        },
        {
          title: "Revisión de clips",
          items: [
            ["Espacio", "Reproducir / pausar clip"],
            ["K", "Alternar Conservar / Omitir"],
            ["X", "Omitir clip"],
            ["J / L", "Clip anterior / siguiente"],
          ],
        },
        {
          title: "Vista previa de Estilo",
          items: [
            ["Flechas", "Mover CTA o gancho"],
            ["Shift + Flechas", "Ajuste fino"],
          ],
        },
      ]
    : [
        {
          title: "Navigation",
          items: [
            [`${mod} + 1`, "Home"],
            [`${mod} + 2 / N`, "New clips"],
            [`${mod} + 3`, "My channels"],
            [`${mod} + 4`, "My clips"],
            [`${mod} + 5`, "Look"],
            [`${mod} + 6 / ,`, "Settings"],
            [`${mod} + / or ?`, "Keyboard shortcuts"],
          ],
        },
        {
          title: "Reviewing clips",
          items: [
            ["Space", "Play / pause clip"],
            ["K", "Toggle Keep / Skip"],
            ["X", "Skip clip"],
            ["J / L", "Previous / next clip"],
          ],
        },
        {
          title: "Look preview",
          items: [
            ["Arrow keys", "Nudge CTA or Hook"],
            ["Shift + Arrows", "Fine nudge"],
          ],
        },
      ];

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal card" role="dialog" aria-modal="true" aria-label={es ? "Atajos de teclado" : "Keyboard shortcuts"} onClick={(e) => e.stopPropagation()}>
        <div className="row spread">
          <h2>{es ? "Atajos de teclado" : "Keyboard shortcuts"}</h2>
          <button className="small-btn" onClick={onClose} aria-label="Close">
            ×
          </button>
        </div>
        <div className="shortcuts-groups">
          {groups.map((g) => (
            <section key={g.title} className="shortcuts-group">
              <h3>{g.title}</h3>
              {g.items.map(([keys, label]) => (
                <div key={keys} className="shortcut-row">
                  <span>{label}</span>
                  <kbd className="shortcut-key">{keys}</kbd>
                </div>
              ))}
            </section>
          ))}
        </div>
      </div>
    </div>
  );
}
