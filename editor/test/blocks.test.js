// Photo and Gallery blocks: the exact text each operation produces.

import { test } from "node:test";
import assert from "node:assert/strict";

import { EditorSelection, EditorState } from "@codemirror/state";

import {
  blockAt, blocksOf, deleteBlock, globToRegExp, insertBlock, moveBlock, moveBlockTo,
  newBlockText, resolvePhotos, updateBlock,
} from "../src/blocks.js";

const decls = [
  { id: "galerie", label: "Galerie", kind: "gallery", src: null, caption: null, params: [] },
  {
    id: "photo", label: "Photo", kind: "photo", src: "src", caption: "legende",
    params: [{ id: "taille", label: "Taille", options: [{ value: "normale", label: "Largeur du texte" }, { value: "pleine", label: "Bord à bord" }] }],
  },
];

// "texte|suite": the cursor at |.
function state(marked, separator) {
  const at = marked.indexOf("|");
  const doc = marked.replace("|", "");
  return EditorState.create({
    doc,
    selection: EditorSelection.cursor(at < 0 ? 0 : at),
    extensions: separator ? EditorState.lineSeparator.of(separator) : [],
  });
}

function apply(s, tr) {
  assert.ok(tr, "une modification");
  const next = s.update(tr).state;
  return next;
}

const text = (s) => s.sliceDoc(0, s.doc.length);
const withCursor = (s) => {
  const t = s.doc.toString();
  const h = s.selection.main.head;
  return t.slice(0, h) + "|" + t.slice(h);
};

test("texte d'un nouveau bloc", () => {
  assert.equal(newBlockText(decls[1], { files: ["a.jpg"] }), '{{< photo "a.jpg" >}}');
  assert.equal(
    newBlockText(decls[1], { files: ["a.jpg"], caption: "Aube", params: { taille: "pleine" } }),
    '{{< photo src="a.jpg" legende="Aube" taille="pleine" >}}',
  );
  assert.equal(newBlockText(decls[0], { files: ["a.jpg", "b.jpg"] }), '{{< galerie "a.jpg, b.jpg" >}}');
  assert.equal(newBlockText(decls[0], { files: [] }), "{{< galerie >}}");
});

test("insérer sur une ligne vide, puis une galerie à la fin", () => {
  let s = state("Premier paragraphe.\n|\nSecond paragraphe.");
  s = apply(s, insertBlock(s, '{{< photo "a.jpg" >}}'));
  assert.equal(withCursor(s), 'Premier paragraphe.\n\n{{< photo "a.jpg" >}}\n\n|Second paragraphe.');
  s = s.update({ selection: EditorSelection.cursor(s.doc.length) }).state;
  s = apply(s, insertBlock(s, '{{< galerie "b.jpg, c.jpg" >}}'));
  assert.equal(
    withCursor(s),
    'Premier paragraphe.\n\n{{< photo "a.jpg" >}}\n\nSecond paragraphe.\n\n{{< galerie "b.jpg, c.jpg" >}}\n\n|',
  );
});

test("insérer au milieu d'un paragraphe : après le paragraphe", () => {
  let s = state("Une phrase| qui continue\nsur deux lignes.\n\nAutre.");
  s = apply(s, insertBlock(s, "{{< galerie >}}"));
  assert.equal(withCursor(s), "Une phrase qui continue\nsur deux lignes.\n\n{{< galerie >}}\n\n|Autre.");
});

test("insérer en début de ligne : avant la ligne ; texte vide", () => {
  let s = state("|Texte.");
  s = apply(s, insertBlock(s, "{{< galerie >}}"));
  assert.equal(withCursor(s), "{{< galerie >}}\n\n|Texte.");
  let e = state("|");
  e = apply(e, insertBlock(e, "{{< galerie >}}"));
  assert.equal(withCursor(e), "{{< galerie >}}\n\n|");
});

test("insérer garde les fins de ligne \\r\\n", () => {
  // Line 2 (empty) of a "\r\n" text: position 7 (a line break counts as one).
  let s = EditorState.create({
    doc: "Avant.\r\n\r\nAprès.",
    selection: EditorSelection.cursor(7),
    extensions: EditorState.lineSeparator.of("\r\n"),
  });
  s = apply(s, insertBlock(s, "{{< galerie >}}"));
  assert.equal(text(s), "Avant.\r\n\r\n{{< galerie >}}\r\n\r\nAprès.");
});

test("modifier une légende : seule la ligne du bloc change", () => {
  const doc = 'Texte.\n\n{{< photo src="a.jpg" legende="Avant" >}}\n\nSuite.';
  const s = state(doc);
  const found = blocksOf(s, decls)[0];
  const next = apply(s, updateBlock(s, found, { files: ["a.jpg"], caption: "Après" }));
  assert.equal(text(next), 'Texte.\n\n{{< photo src="a.jpg" legende="Après" >}}\n\nSuite.');
  assert.equal(updateBlock(s, found, { files: ["a.jpg"], caption: "Avant" }), null, "rien à changer");
});

test("monter et descendre : le bloc saute le paragraphe voisin", () => {
  const doc = "Un.\n\nDeux,\nsur deux lignes.\n\n{{< galerie >}}\n\nTrois.";
  const s = state(doc);
  const found = blocksOf(s, decls)[0];
  const up = apply(s, moveBlock(s, found, -1));
  assert.equal(text(up), "Un.\n\n{{< galerie >}}\n\nDeux,\nsur deux lignes.\n\nTrois.");
  assert.equal(up.sliceDoc(up.selection.main.from, up.selection.main.to), "{{< galerie >}}", "bloc sélectionné");
  const upAgain = apply(up, moveBlock(up, blocksOf(up, decls)[0], -1));
  assert.equal(text(upAgain), "{{< galerie >}}\n\nUn.\n\nDeux,\nsur deux lignes.\n\nTrois.");
  assert.equal(moveBlock(upAgain, blocksOf(upAgain, decls)[0], -1), null, "déjà en haut");
  const down = apply(s, moveBlock(s, found, 1));
  assert.equal(text(down), "Un.\n\nDeux,\nsur deux lignes.\n\nTrois.\n\n{{< galerie >}}");
  assert.equal(moveBlock(down, blocksOf(down, decls)[0], 1), null, "déjà en bas");
});

test("supprimer un bloc : une seule ligne vide reste ; les photos restent dans l'entrée", () => {
  const s = state('Un.\n\n{{< photo "a.jpg" >}}\n\nDeux.\n');
  assert.equal(text(apply(s, deleteBlock(s, blocksOf(s, decls)[0]))), "Un.\n\nDeux.\n");
  const first = state("{{< galerie >}}\n\nTexte.");
  assert.equal(text(apply(first, deleteBlock(first, blocksOf(first, decls)[0]))), "Texte.");
  const last = state("Texte.\n\n{{< galerie >}}");
  assert.equal(text(apply(last, deleteBlock(last, blocksOf(last, decls)[0]))), "Texte.");
  const inline = state("Voir {{< galerie >}} ici.");
  assert.equal(text(apply(inline, deleteBlock(inline, blocksOf(inline, decls)[0]))), "Voir  ici.");
});

test("glisser-déposer : avant le paragraphe visé", () => {
  const s = state("Un.\n\nDeux.\n\n{{< galerie >}}\n\nTrois.");
  const found = blocksOf(s, decls)[0];
  assert.equal(text(apply(s, moveBlockTo(s, found, 0))), "{{< galerie >}}\n\nUn.\n\nDeux.\n\nTrois.");
  assert.equal(text(apply(s, moveBlockTo(s, found, 2))), "Un.\n\n{{< galerie >}}\n\nDeux.\n\nTrois.");
  assert.equal(text(apply(s, moveBlockTo(s, found, 7))), "Un.\n\nDeux.\n\nTrois.\n\n{{< galerie >}}");
  assert.equal(moveBlockTo(s, found, 4), null, "sur lui-même");
});

test("shortcode non déclaré : reste du texte, pas un bloc", () => {
  const s = state("{{< youtube abc >}}\n\n{{< galerie >}}");
  const all = blocksOf(s, decls);
  assert.equal(all.length, 1);
  assert.equal(all[0].tag.name, "galerie");
  assert.equal(blockAt(s, decls, 0), null);
  assert.equal(blockAt(s, decls, 21).tag.name, "galerie");
});

test("photos d'un bloc d'après le gestionnaire de photos", () => {
  const catalog = {
    available: true,
    photos: [
      { src: "DSCF121.jpeg", thumb: "/t/121", listed: true },
      { src: "DSCF122.jpeg", thumb: "/t/122", listed: true },
      { src: "nouvelle.jpeg", thumb: "/t/n?pending=1", listed: true, pending: true },
      { src: "DSCF130.jpeg", thumb: "/t/130", listed: false },
    ],
  };
  const g = (files, extra = {}) => ({ kind: "gallery", files, pattern: null, all: false, ...extra });
  assert.deepEqual(resolvePhotos(g(["DSCF122.jpeg", "absente.jpeg"]), catalog), [
    { src: "DSCF122.jpeg", thumb: "/t/122", missing: false },
    { src: "absente.jpeg", thumb: null, missing: true },
  ]);
  assert.deepEqual(resolvePhotos(g([], { all: true }), catalog).map((p) => p.src), ["DSCF121.jpeg", "DSCF122.jpeg", "nouvelle.jpeg"]);
  assert.deepEqual(resolvePhotos(g([], { pattern: "dscf12*.jpeg" }), catalog).map((p) => p.src), ["DSCF121.jpeg", "DSCF122.jpeg"]);
  // A photo of the folder outside the list: found (the theme reads the folder).
  assert.equal(resolvePhotos(g(["DSCF130.jpeg"]), catalog)[0].missing, false);
  // No photo manager: nothing known, nothing reported missing.
  assert.deepEqual(resolvePhotos(g(["a.jpg"]), { available: false, photos: [] }), [{ src: "a.jpg", thumb: null, missing: false }]);
});

test("motifs de fichiers", () => {
  assert.ok(globToRegExp("DSCF12*.jpeg").test("dscf1234.JPEG"));
  assert.ok(!globToRegExp("DSCF12*.jpeg").test("DSCF13.jpeg"));
  assert.ok(globToRegExp("a?.jpg").test("ab.jpg"));
  assert.ok(globToRegExp("[ab].jpg").test("b.jpg"));
  assert.ok(!globToRegExp("a.jpg").test("axjpg"), "le point est littéral");
});

test("galerie écrite entre deux balises : un seul bloc, déplacé et supprimé en entier", () => {
  const inner = [{ id: "gallery", label: "Galerie", kind: "gallery", src: null, inner: true, caption: null, params: [] }];
  const gallery = "{{< gallery >}}\na.jpg\nb.jpg\n{{< /gallery >}}";
  assert.equal(newBlockText(inner[0], { files: ["a.jpg", "b.jpg"] }), gallery);
  const s = state(`Un.\n\n${gallery}\n\nDeux.`);
  const all = blocksOf(s, inner);
  assert.equal(all.length, 1);
  assert.deepEqual(all[0].block.files, ["a.jpg", "b.jpg"]);
  assert.equal(text(apply(s, moveBlock(s, all[0], -1))), `${gallery}\n\nUn.\n\nDeux.`);
  assert.equal(text(apply(s, moveBlock(s, all[0], 1))), `Un.\n\nDeux.\n\n${gallery}`);
  assert.equal(text(apply(s, deleteBlock(s, all[0]))), "Un.\n\nDeux.");
  const inline = state(`Voir ${gallery} ici.`);
  assert.equal(text(apply(inline, deleteBlock(inline, blocksOf(inline, inner)[0]))), "Voir  ici.");
});
