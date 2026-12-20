// Entry point of static/editor.js: replaces the « Texte » text area of the
// edit form with the editor. Without this script (or if the text cannot be
// given back byte for byte), the text area stays: everything works with it.

import { EditorView, drawSelection, keymap } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentLess, indentMore } from "@codemirror/commands";
import { markdownKeymap, markdownLanguage } from "@codemirror/lang-markdown";
import { LanguageSupport } from "@codemirror/language";
import { Prec } from "@codemirror/state";
import { searchKeymap } from "@codemirror/search";

import { blockExtension, setCatalog } from "./blockview.js";
import { readCatalog } from "./catalog.js";
import { exitList, insertLink, run, toggleWrap } from "./commands.js";
import { createState, documentText } from "./document.js";
import { livePreview } from "./live.js";
import * as shortcodes from "./shortcodes.js";
import { openSheet, slashMenu } from "./sheet.js";
import { createToolbar } from "./toolbar.js";

const SIMPLE_MODE = "Ce texte est affiché en mode simple pour ne rien modifier (ses fins de ligne sont mélangées).";

/**
 * Replaces a text area with the editor; the text area stays in the form,
 * hidden, and receives every change. Returns the view, or null when the
 * text must stay in the plain text area (see document.js).
 * `decls`: the theme's photo and gallery shortcodes (shown as blocks).
 */
export function mount(textarea, { onSave, decls = [] } = {}) {
  const sync = EditorView.updateListener.of((update) => {
    if (update.docChanged) {
      textarea.value = documentText(update.state);
      textarea.dispatchEvent(new Event("input", { bubbles: true }));
    }
  });
  const keys = [
    { key: "Mod-b", run: run(toggleWrap("**")) },
    { key: "Mod-i", run: run(toggleWrap("*")) },
    { key: "Mod-k", run: run(insertLink) },
    { key: "Mod-s", run: () => (onSave ? (onSave(), true) : false), preventDefault: true },
    // Tab changes a list's level; Escape then Tab leaves the text.
    { key: "Tab", run: indentMore, shift: indentLess },
  ];
  const state = createState(textarea.value, [
    history(),
    drawSelection(),
    EditorView.lineWrapping,
    markdownSupport(),
    // Before Markdown's own Enter (list continuation).
    Prec.highest(keymap.of([{ key: "Enter", run: run(exitList) }])),
    livePreview,
    blockExtension(decls, { onEdit: (view, found) => openSheet(view, found.decl, found) }),
    slashMenu(decls),
    Prec.high(keymap.of(keys)),
    keymap.of([...defaultKeymap, ...historyKeymap, ...searchKeymap]),
    EditorView.contentAttributes.of({
      "aria-label": "Texte",
      spellcheck: "true",
      autocorrect: "on",
      autocapitalize: "sentences",
      lang: document.documentElement.lang || "fr",
    }),
    // CodeMirror adds one <style> element; the page's security policy
    // allows it through this response's nonce (see src/web/mod.rs).
    EditorView.cspNonce.of(document.querySelector('meta[name="csp-nonce"]')?.content ?? ""),
    sync,
  ]);
  if (!state) return null;
  const view = new EditorView({ state });
  // The photo manager's photos, for the blocks' thumbnails.
  const loadCatalog = () => view.dispatch({ effects: setCatalog.of(readCatalog()) });
  loadCatalog();
  document.addEventListener("esquisse:photos", loadCatalog);
  const inserts = decls.map((d) => ({
    id: `block-${d.kind}`,
    label: d.label,
    title: `Insérer : ${d.label} (ou « / » en début de ligne vide)`,
    command: (v) => (openSheet(v, d), true),
    opensDialog: true,
  }));
  const wrapper = document.createElement("div");
  wrapper.className = "editor";
  wrapper.append(createToolbar(view, inserts), view.dom);
  textarea.after(wrapper);
  textarea.hidden = true;
  // The label pointed at the text area: it now gives the focus to the editor.
  if (textarea.id) {
    for (const label of document.querySelectorAll(`label[for="${textarea.id}"]`)) {
      label.addEventListener("click", (e) => {
        e.preventDefault();
        view.focus();
      });
    }
  }
  return view;
}

// Markdown with GitHub's extensions (task lists, strikethrough, tables) and
// its list keys (Enter continues a list, Backspace removes a marker).
// Not `markdown()`: it also loads HTML, CSS and JavaScript parsers for
// embedded code (about 70 KB compressed) that a photo notebook does not
// need.
function markdownSupport() {
  return new LanguageSupport(markdownLanguage, [Prec.high(keymap.of(markdownKeymap))]);
}

// The edit form's text, when the page can be changed.
function start() {
  const textarea = document.querySelector("textarea.body-text:not([readonly])");
  if (!textarea) return;
  const form = textarea.form;
  const view = mount(textarea, {
    decls: readDecls(form),
    // Ctrl+S: same as « Valider » (the form's default button).
    onSave: () => form?.requestSubmit(form.querySelector(".default-submit") ?? undefined),
  });
  if (!view) {
    const note = document.createElement("p");
    note.className = "hint";
    note.textContent = SIMPLE_MODE;
    textarea.after(note);
  }
}

// Declarations given by the page (`data-shortcodes` on the form, built by
// src/web/edit.rs), kept to the kinds the editor knows.
function readDecls(form) {
  try {
    const all = JSON.parse(form?.dataset.shortcodes ?? "[]");
    return Array.isArray(all) ? all.filter((d) => d.kind === "photo" || d.kind === "gallery") : [];
  } catch {
    return [];
  }
}

if (typeof document !== "undefined") {
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start);
  else start();
}

globalThis.EsquisseEditor = { mount, shortcodes };
