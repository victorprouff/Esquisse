// Toolbar above the text. On a phone, while the text has the focus, it
// sticks above the on-screen keyboard. Buttons never take the focus away
// from the text (the keyboard stays open).

import { undo, redo } from "@codemirror/commands";

import { insertLink, run, toggleLine, toggleWrap } from "./commands.js";

export const ACTIONS = [
  { id: "heading", label: "Titre", title: "Titre (## puis ###)", command: run(toggleLine("heading")) },
  { id: "bold", label: "G", title: "Gras (Ctrl+B)", command: run(toggleWrap("**")) },
  { id: "italic", label: "I", title: "Italique (Ctrl+I)", command: run(toggleWrap("*")) },
  { id: "link", label: "Lien", title: "Lien (Ctrl+K)", command: run(insertLink) },
  { id: "bullet", label: "Liste", title: "Liste à puces", command: run(toggleLine("bullet")) },
  { id: "task", label: "Case", title: "Case à cocher", command: run(toggleLine("task")) },
  { id: "undo", label: "↶", title: "Annuler (Ctrl+Z)", command: undo },
  { id: "redo", label: "↷", title: "Rétablir (Ctrl+Maj+Z)", command: redo },
];

/** `extra`: more actions (the blocks' « Photo », « Galerie »), at the end. */
export function createToolbar(view, extra = []) {
  const bar = document.createElement("div");
  bar.className = "editor-toolbar";
  bar.setAttribute("role", "toolbar");
  bar.setAttribute("aria-label", "Mise en forme du texte");
  for (const action of [...ACTIONS, ...extra]) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = `editor-tool editor-tool-${action.id}`;
    b.textContent = action.label;
    b.title = action.title;
    b.setAttribute("aria-label", action.title);
    // Keep the focus (and the phone's keyboard) in the text.
    b.addEventListener("mousedown", (e) => e.preventDefault());
    b.addEventListener("click", () => {
      action.command(view);
      // A block's sheet (a dialog) takes the focus.
      if (!action.opensDialog) view.focus();
    });
    bar.append(b);
  }
  followKeyboard(bar, view);
  return bar;
}

// On a narrow screen, while the text has the focus, the bar is fixed just
// above the keyboard (the visual viewport tells how much it hides).
function followKeyboard(bar, view) {
  const narrow = window.matchMedia("(max-width: 699px)");
  const vv = window.visualViewport;
  const place = () => {
    const floating = narrow.matches && view.hasFocus;
    bar.classList.toggle("is-floating", floating);
    document.body.classList.toggle("editor-toolbar-floating", floating);
    const hiddenBelow = vv ? Math.max(0, window.innerHeight - vv.height - vv.offsetTop) : 0;
    bar.style.setProperty("--keyboard", `${hiddenBelow}px`);
  };
  view.dom.addEventListener("focusin", place);
  view.dom.addEventListener("focusout", () => setTimeout(place, 0));
  vv?.addEventListener("resize", place);
  vv?.addEventListener("scroll", place);
  narrow.addEventListener("change", place);
}
