// Live formatting: which marks are hidden, which lines are styled. The
// text itself never changes (decorations only).

import { test } from "node:test";
import assert from "node:assert/strict";

import { EditorSelection, EditorState } from "@codemirror/state";
import { ensureSyntaxTree } from "@codemirror/language";
import { markdownLanguage } from "@codemirror/lang-markdown";

import { buildDecorations, linkAt } from "../src/live.js";

function decorations(doc, cursor = null) {
  const state = EditorState.create({
    doc,
    selection: EditorSelection.cursor(cursor ?? 0),
    extensions: markdownLanguage,
  });
  const tree = ensureSyntaxTree(state, state.doc.length, 5000);
  const set = buildDecorations(state, { focused: cursor !== null, tree });
  const hidden = [];
  const widgets = [];
  const classes = [];
  set.between(0, doc.length, (from, to, d) => {
    if (d.spec.widget) widgets.push(doc.slice(from, to));
    else if (d.spec.class) {
      // A line decoration is empty: its text is the line's.
      const end = from === to ? (doc.indexOf("\n", from) < 0 ? doc.length : doc.indexOf("\n", from)) : to;
      classes.push([d.spec.class, doc.slice(from, end)]);
    }
    else if (from !== to) hidden.push(doc.slice(from, to));
  });
  return { hidden, widgets, classes, state, tree };
}

test("titre : # caché hors du curseur, visible dessous", () => {
  const away = decorations("# Titre\n\nTexte", 12);
  assert.deepEqual(away.hidden, ["# "]);
  assert.ok(away.classes.some(([c, t]) => c === "cm-md-h1" && t === "# Titre"));
  const on = decorations("# Titre\n\nTexte", 3);
  assert.deepEqual(on.hidden, []);
  assert.ok(on.classes.some(([c]) => c === "cm-md-h1"), "reste en grand");
});

test("gras, italique, barré, code : marques cachées hors du curseur", () => {
  const doc = "Un **gras**, *ital*, ~~barré~~ et `code`.\n\nFin";
  const away = decorations(doc, doc.length);
  assert.deepEqual(away.hidden, ["**", "**", "*", "*", "~~", "~~", "`", "`"]);
  const inBold = decorations(doc, 6);
  assert.deepEqual(inBold.hidden, ["*", "*", "~~", "~~", "`", "`"]);
});

test("lien : seul le texte reste visible", () => {
  const doc = "Voir [le site](https://exemple.fr) ici.\n\nFin";
  const away = decorations(doc, doc.length);
  assert.deepEqual(away.hidden, ["[", "](https://exemple.fr)"]);
  assert.ok(away.classes.some(([c, t]) => c === "cm-md-link" && t === "le site"));
  assert.deepEqual(decorations(doc, 8).hidden, []);
  assert.equal(linkAt(away.state, 8, away.tree), "https://exemple.fr");
  assert.equal(linkAt(away.state, 0, away.tree), null);
  const relative = decorations("[ici](/page)", null);
  assert.equal(linkAt(relative.state, 1, relative.tree), null, "adresse relative : pas ouverte");
});

test("listes et cases à cocher", () => {
  const doc = "- un\n- [ ] à faire\n- [x] fait\n\n1. premier\n\nFin";
  const away = decorations(doc, doc.length);
  assert.deepEqual(away.widgets, ["-", "[ ]", "[x]"]);
  assert.deepEqual(away.hidden, ["- ", "- "]);
  assert.ok(away.classes.some(([c, t]) => c === "cm-md-done" && t === " fait"));
  assert.ok(away.classes.some(([c, t]) => c === "cm-md-listmark" && t === "1."));
  // Cursor on a task's marker: raw text, to edit it.
  const on = decorations(doc, 7);
  assert.deepEqual(on.widgets, ["-", "[x]"]);
});

test("citation, séparateur, bloc de code, tableau", () => {
  const doc = "> une\n> citation\n\n---\n\n```\ncode\n```\n\n| a | b |\n|---|---|\n\nFin";
  const away = decorations(doc, doc.length);
  assert.deepEqual(away.hidden, ["> ", "> ", "---"]);
  const lines = (cls) => away.classes.filter(([c]) => c === cls).length;
  assert.equal(lines("cm-md-quote"), 2);
  assert.equal(lines("cm-md-hr"), 1);
  assert.equal(lines("cm-md-codeblock"), 3);
  assert.equal(lines("cm-md-table"), 2);
});

test("shortcodes : pas de mise en forme Markdown à l'intérieur", () => {
  const doc = '{{< photo src="a_b_c.jpg" legende="un *mot*" >}}\n\nFin';
  const away = decorations(doc, doc.length);
  assert.deepEqual(away.hidden, []);
  assert.ok(away.classes.some(([c]) => c === "cm-md-shortcode"));
});

test("sans le focus, toutes les marques sont cachées", () => {
  const doc = "# Titre **gras**";
  assert.deepEqual(decorations(doc, null).hidden, ["# ", "**", "**"]);
});
