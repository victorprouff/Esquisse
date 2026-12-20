// Formatting commands: the exact text they produce.

import { test } from "node:test";
import assert from "node:assert/strict";

import { EditorSelection, EditorState } from "@codemirror/state";

import { exitList, insertLink, toggleLine, toggleTask, toggleWrap } from "../src/commands.js";

// "a|b|c" → selection from the first | to the second (a single | is a cursor).
function state(marked) {
  const parts = marked.split("|");
  const doc = parts.join("");
  const from = parts[0].length;
  const to = parts.length > 2 ? from + parts[1].length : from;
  return EditorState.create({ doc, selection: EditorSelection.single(from, to), extensions: EditorState.allowMultipleSelections.of(true) });
}

// Applies a command; returns the text with the selection marked the same way.
function apply(fn, marked) {
  const s = state(marked);
  const tr = fn(s);
  if (!tr) return null;
  const next = s.update(tr).state;
  const r = next.selection.main;
  const doc = next.doc.toString();
  return r.empty
    ? doc.slice(0, r.from) + "|" + doc.slice(r.from)
    : doc.slice(0, r.from) + "|" + doc.slice(r.from, r.to) + "|" + doc.slice(r.to);
}

test("gras : ajout, retrait, curseur seul", () => {
  const bold = toggleWrap("**");
  assert.equal(apply(bold, "Un |mot| ici"), "Un **|mot|** ici");
  assert.equal(apply(bold, "Un **|mot|** ici"), "Un |mot| ici");
  assert.equal(apply(bold, "Un |**mot**| ici"), "Un |mot| ici");
  assert.equal(apply(bold, "Un | ici"), "Un **|** ici");
});

test("italique : ne confond pas avec le gras", () => {
  const em = toggleWrap("*");
  assert.equal(apply(em, "Un |mot| ici"), "Un *|mot|* ici");
  assert.equal(apply(em, "Un *|mot|* ici"), "Un |mot| ici");
  // Inside bold: italic is added, not bold removed.
  assert.equal(apply(em, "Un **|mot|** ici"), "Un ***|mot|*** ici");
  assert.equal(apply(em, "Un ***|mot|*** ici"), "Un **|mot|** ici");
});

test("titre : ## puis ### puis rien", () => {
  const h = toggleLine("heading");
  assert.equal(apply(h, "Mon |titre"), "## Mon |titre");
  assert.equal(apply(h, "## Mon |titre"), "### Mon |titre");
  assert.equal(apply(h, "### Mon |titre"), "Mon |titre");
  assert.equal(apply(h, "# Mon |titre"), "## Mon |titre");
});

test("liste à puces : ajout, retrait, autres marques", () => {
  const b = toggleLine("bullet");
  assert.equal(apply(b, "un |élément"), "- un |élément");
  assert.equal(apply(b, "- un |élément"), "un |élément");
  assert.equal(apply(b, "  * un |élément"), "  - un |élément");
  assert.equal(apply(b, "1. un |élément"), "- un |élément");
  assert.equal(apply(b, "- [ ] un |élément"), "- un |élément");
  // Several lines; empty lines stay empty.
  assert.equal(apply(b, "|a\n\nb|"), "- |a\n\n- b|");
});

test("case à cocher : ajout et retrait", () => {
  const t = toggleLine("task");
  assert.equal(apply(t, "acheter du |pain"), "- [ ] acheter du |pain");
  assert.equal(apply(t, "- acheter du |pain"), "- [ ] acheter du |pain");
  assert.equal(apply(t, "- [x] acheter du |pain"), "acheter du |pain");
});

test("lien : texte sélectionné, adresse à saisir", () => {
  assert.equal(apply(insertLink, "Voir |le site| ici"), "Voir [le site](|https://|) ici");
  assert.equal(apply(insertLink, "Voir | ici"), "Voir [|lien|](https://) ici");
});

test("cocher une case ne change qu'un caractère", () => {
  const s = EditorState.create({ doc: "- [ ] pain\n- [x] lait\n" });
  const tick = s.update(toggleTask(2)(s)).state.doc.toString();
  assert.equal(tick, "- [x] pain\n- [x] lait\n");
  const untick = s.update(toggleTask(13)(s)).state.doc.toString();
  assert.equal(untick, "- [ ] pain\n- [ ] lait\n");
  assert.equal(toggleTask(0)(s), null, "pas une case");
});

test("les commandes gardent les fins de ligne \\r\\n", () => {
  const s = EditorState.create({
    doc: "a\r\nb\r\n",
    selection: EditorSelection.single(0, 3),
    extensions: EditorState.lineSeparator.of("\r\n"),
  });
  const next = s.update(toggleLine("bullet")(s)).state;
  assert.equal(next.sliceDoc(0, next.doc.length), "- a\r\n- b\r\n");
});

test("Entrée sur un élément vide en fin de liste : ligne vide puis paragraphe", () => {
  assert.equal(apply(exitList, "- [ ] pain\n- [ ] lait\n- [ ] |"), "- [ ] pain\n- [ ] lait\n\n|");
  assert.equal(apply(exitList, "- un\n- |"), "- un\n\n|");
  assert.equal(apply(exitList, "1. un\n2. |"), "1. un\n\n|");
  // Not at the end of the list, not empty, nested, alone: CodeMirror's own Enter.
  assert.equal(apply(exitList, "- un\n- |\n- trois"), null);
  assert.equal(apply(exitList, "- un\n- deux|"), null);
  assert.equal(apply(exitList, "- un\n  - |"), null);
  assert.equal(apply(exitList, "- |"), null);
});
