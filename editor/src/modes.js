// Édition and Source modes: the same document, shown two ways. Switching
// only swaps extensions (a compartment): the text is never converted, so
// switching back and forth changes nothing.

import { Compartment } from "@codemirror/state";
import { syntaxHighlighting } from "@codemirror/language";
import { tagHighlighter, tags as t } from "@lezer/highlight";

export const MODES = ["edit", "source"];
const STORE = "esquisse-mode";

// Markdown's tags → CSS classes (static/style.css): colours follow the
// page's light or dark theme.
const markdownClasses = tagHighlighter([
  { tag: t.heading, class: "tok-heading" },
  { tag: t.strong, class: "tok-strong" },
  { tag: t.emphasis, class: "tok-emphasis" },
  { tag: t.strikethrough, class: "tok-strike" },
  { tag: [t.link, t.url], class: "tok-link" },
  { tag: [t.processingInstruction, t.contentSeparator, t.labelName], class: "tok-mark" },
  { tag: [t.monospace, t.quote], class: "tok-quiet" },
]);

/** Source mode: raw Markdown, discreet colours. */
export const sourceExtension = [syntaxHighlighting(markdownClasses)];

/**
 * The mode's place in the editor. `edit`: the extensions of the Édition
 * mode (formatting, blocks).
 */
export function createModes(edit) {
  const compartment = new Compartment();
  const extensionFor = (mode) => (mode === "source" ? sourceExtension : edit);
  return {
    /** Initial extension. */
    of: (mode) => compartment.of(extensionFor(mode)),
    /** Transaction spec switching to `mode` (no change to the text). */
    switchTo: (mode) => ({ effects: compartment.reconfigure(extensionFor(mode)) }),
    /** The current mode of a state. */
    current: (state) => (compartment.get(state) === sourceExtension ? "source" : "edit"),
  };
}

/** Last mode chosen in this browser (Édition by default). */
export function rememberedMode(storage = globalThis.localStorage) {
  try {
    const m = storage?.getItem(STORE);
    return MODES.includes(m) ? m : "edit";
  } catch {
    return "edit";
  }
}

export function rememberMode(mode, storage = globalThis.localStorage) {
  try {
    storage?.setItem(STORE, mode);
  } catch {
    // Private browsing: the mode is simply not kept.
  }
}
