// Step 5 acceptance scenario, editor side: the exact text the editor
// writes. tests/editor/etape5-texte.md holds it; tests/e2e_editor.rs
// publishes that same text with the photos and checks the commit and the
// page Hugo builds.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import { EditorSelection, EditorState } from "@codemirror/state";

import { blocksOf, insertBlock, moveBlock, newBlockText } from "../src/blocks.js";

const decls = [
  { id: "galerie", label: "Galerie", kind: "gallery", src: null, caption: null, params: [] },
  {
    id: "photo", label: "Photo", kind: "photo", src: "src", caption: "legende",
    params: [{ id: "taille", label: "Taille", options: [{ value: "normale", label: "Largeur du texte" }, { value: "large", label: "Large" }, { value: "pleine", label: "Bord à bord" }] }],
  },
];

test("scénario de l'étape 5 : titre, liste à cocher, galerie, photo déplacée", () => {
  // Typed: a heading, a paragraph, a task list (one box ticked).
  const typed = "# Une matinée au marais\n\nSortie à l'aube, au bord de l'étang.\n\n- [x] Repérer l'affût\n- [ ] Revenir au printemps";
  let s = EditorState.create({ doc: typed, selection: EditorSelection.cursor(typed.length) });
  const run = (tr) => (s = s.update(tr).state);
  // « Galerie » : the two photos sent from its sheet.
  run(insertBlock(s, newBlockText(decls[0], { files: ["heron.jpg", "roseaux.jpg"] })));
  // « Photo » : the third one, edge to edge, with a caption.
  run(insertBlock(s, newBlockText(decls[1], { files: ["etang.jpg"], caption: "L'étang au lever du soleil", params: { taille: "pleine" } })));
  // ↑ on the photo: above the gallery.
  const photo = blocksOf(s, decls).find((b) => b.decl.id === "photo");
  run(moveBlock(s, photo, -1));
  const expected = readFileSync(new URL("../../tests/editor/etape5-texte.md", import.meta.url), "utf8");
  assert.equal(s.doc.toString(), expected);
});
