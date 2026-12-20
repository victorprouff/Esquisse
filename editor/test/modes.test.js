// Édition ↔ Source: the same document, never changed by a switch.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import { EditorSelection } from "@codemirror/state";

import { blockExtension, catalogField, setCatalog } from "../src/blockview.js";
import { createState, documentText } from "../src/document.js";
import { livePreview } from "../src/live.js";
import { createModes, rememberMode, rememberedMode } from "../src/modes.js";
import { slashMenu } from "../src/sheet.js";

const decls = [
  { id: "galerie", label: "Galerie", kind: "gallery", src: null, caption: null, params: [] },
  { id: "photo", label: "Photo", kind: "photo", src: "src", caption: "legende", params: [] },
];

const fixture = (path) => readFileSync(new URL(`../../tests/fixtures/site-photo/${path}`, import.meta.url), "utf8");

function setup(text, mode = "edit") {
  const modes = createModes([livePreview, blockExtension(decls, { onEdit() {} }), slashMenu(decls)]);
  const state = createState(text, [catalogField, modes.of(mode)]);
  assert.ok(state, "texte accepté");
  return { modes, state };
}

test("Édition → Source → Édition : aucune modification du document", () => {
  const texts = [
    fixture("content/carnet-vexin/index.md"),
    "Ligne\r\nautre ligne\r\n\r\n{{< galerie >}}\r\n",
    "Sans saut de ligne final {{< photo \"a.jpg\" >}}",
    "",
  ];
  for (const text of texts) {
    let { modes, state } = setup(text);
    state = state.update({ selection: EditorSelection.single(Math.min(3, state.doc.length), Math.min(9, state.doc.length)) }).state;
    const selection = state.selection;
    assert.equal(modes.current(state), "edit");
    for (const mode of ["source", "edit", "source", "edit"]) {
      const tr = state.update(modes.switchTo(mode));
      assert.equal(tr.docChanged, false, `bascule vers ${mode}`);
      state = tr.state;
      assert.equal(modes.current(state), mode);
      assert.equal(documentText(state), text, "texte identique à l'octet près");
      assert.ok(state.selection.eq(selection), "sélection gardée");
    }
  }
});

test("démarrer en mode Source", () => {
  const { modes, state } = setup("# Titre\n", "source");
  assert.equal(modes.current(state), "source");
  assert.equal(modes.current(state.update(modes.switchTo("edit")).state), "edit");
});

test("le mode choisi est mémorisé dans le navigateur", () => {
  const store = new Map();
  const storage = { getItem: (k) => store.get(k) ?? null, setItem: (k, v) => store.set(k, v) };
  assert.equal(rememberedMode(storage), "edit", "par défaut");
  rememberMode("source", storage);
  assert.equal(rememberedMode(storage), "source");
  store.set("esquisse-mode", "n'importe quoi");
  assert.equal(rememberedMode(storage), "edit", "valeur inconnue");
  const broken = { getItem() { throw new Error("navigation privée"); }, setItem() { throw new Error("pleine"); } };
  assert.equal(rememberedMode(broken), "edit");
  rememberMode("source", broken);
  assert.equal(rememberedMode(undefined), "edit");
});

test("les photos de la page restent connues après un passage en Source", () => {
  let { modes, state } = setup("{{< galerie >}}");
  const catalog = { available: true, photos: [{ src: "a.jpg", thumb: "/t/a", listed: true }] };
  state = state.update({ effects: setCatalog.of(catalog) }).state;
  state = state.update(modes.switchTo("source")).state;
  state = state.update(modes.switchTo("edit")).state;
  assert.equal(state.field(catalogField), catalog);
});
