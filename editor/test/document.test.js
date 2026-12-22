// The editor's document gives back the text area's text byte for byte.

import { test } from "node:test";
import assert from "node:assert/strict";

import { createState, documentText, lineSeparator } from "../src/document.js";

test("fins de ligne détectées", () => {
  assert.equal(lineSeparator(""), "\n");
  assert.equal(lineSeparator("une ligne"), "\n");
  assert.equal(lineSeparator("a\nb\n"), "\n");
  assert.equal(lineSeparator("a\r\nb\r\n"), "\r\n");
  assert.equal(lineSeparator("a\r\nb\n"), null, "mélangées");
  assert.equal(lineSeparator("a\rb"), null, "\\r seul");
});

const texts = [
  "",
  "Sans saut de ligne final",
  "# Titre\n\nParagraphe.\n",
  "# Titre\r\n\r\nParagraphe avec \\r\\n.\r\n",
  "Espaces en fin de ligne   \nTabulation\t\n\n\n",
  "- [ ] à faire\n- [x] fait\n\n{{< photo src=\"a.jpg\" legende=`Il a dit \"non\"` >}}\n",
  "Emoji 🌄 et accents : été, forêt, Œuvre\r\n",
  "\n\n\nLignes vides au début",
];

for (const text of texts) {
  test(`aller-retour : ${JSON.stringify(text).slice(0, 40)}`, () => {
    const state = createState(text);
    assert.ok(state, "le texte doit être accepté");
    assert.equal(documentText(state), text);
  });
}

test("une modification garde les fins de ligne du texte", () => {
  const state = createState("a\r\nb\r\n");
  const line = state.doc.line(2);
  const next = state.update({ changes: { from: line.to, insert: "c" } }).state;
  assert.equal(documentText(next), "a\r\nbc\r\n");
  // A new line typed in the editor uses the text's separator.
  const split = next.update({ changes: { from: 1, insert: next.lineBreak } }).state;
  assert.equal(documentText(split), "a\r\n\r\nbc\r\n");
});

test("fins de ligne mélangées : zone de texte simple", () => {
  assert.equal(createState("a\r\nb\nc"), null);
  assert.equal(createState("a\rb"), null);
});
