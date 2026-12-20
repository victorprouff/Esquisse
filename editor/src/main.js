// Entry point of static/editor.js.
//
// Step 5.2 builds the package and its tested foundations (shortcodes,
// lossless document). The page does not load it yet: the editing mode
// (5.3) replaces the « Texte » text area with `mount`.

import { EditorView, drawSelection, keymap } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { markdownKeymap, markdownLanguage } from "@codemirror/lang-markdown";
import { LanguageSupport } from "@codemirror/language";
import { Prec } from "@codemirror/state";
import { searchKeymap } from "@codemirror/search";

import { createState, documentText } from "./document.js";
import * as shortcodes from "./shortcodes.js";

/**
 * Replaces a text area with the editor; the text area stays in the form,
 * hidden, and receives every change. Returns the view, or null when the
 * text must stay in the plain text area (see document.js).
 */
export function mount(textarea) {
  const sync = EditorView.updateListener.of((update) => {
    if (update.docChanged) {
      textarea.value = documentText(update.state);
      textarea.dispatchEvent(new Event("input", { bubbles: true }));
    }
  });
  const state = createState(textarea.value, [
    history(),
    drawSelection(),
    EditorView.lineWrapping,
    markdownSupport(),
    keymap.of([...defaultKeymap, ...historyKeymap, ...searchKeymap, indentWithTab]),
    // CodeMirror adds one <style> element; the page's security policy
    // allows it through this response's nonce (see src/web/mod.rs).
    EditorView.cspNonce.of(document.querySelector('meta[name="csp-nonce"]')?.content ?? ""),
    EditorView.contentAttributes.of({ "aria-label": textarea.getAttribute("aria-label") ?? "Texte" }),
    sync,
  ]);
  if (!state) return null;
  const view = new EditorView({ state });
  textarea.after(view.dom);
  textarea.hidden = true;
  return view;
}

// Markdown with GitHub's extensions (task lists, strikethrough, tables) and
// its list keys (Enter continues a list, Backspace removes a marker).
// Not `markdown()`: it also loads HTML, CSS and JavaScript parsers for
// embedded code (about 100 KB compressed) that a photo notebook does not
// need.
function markdownSupport() {
  return new LanguageSupport(markdownLanguage, [Prec.high(keymap.of(markdownKeymap))]);
}

globalThis.EsquisseEditor = { mount, shortcodes };
