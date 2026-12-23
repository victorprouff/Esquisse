// The editor's shortcode analysis against the vectors shared with the
// server (tests/shortcodes/vecteurs.json, also read by tests/shortcodes.rs).

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";

import { blocks, citedFiles, parse, rewrite } from "../src/shortcodes.js";

const root = new URL("../../", import.meta.url);
const vectors = JSON.parse(readFileSync(new URL("tests/shortcodes/vecteurs.json", root), "utf8"));

const decls = vectors.shortcodes.map((d) => ({
  id: d.id,
  label: d.id,
  kind: d.kind,
  src: d.src ?? null,
  inner: d.inner ?? false,
  caption: d.caption ?? null,
  params: (d.params ?? []).map((id) => ({ id, label: id, options: [] })),
}));

const source = (text, tag) => text.slice(tag.start, tag.end);

for (const c of vectors.parse) {
  test(`lecture : ${c.name}`, () => {
    const tags = parse(c.text);
    assert.equal(tags.length, c.tags.length, JSON.stringify(tags));
    tags.forEach((t, i) => {
      const w = c.tags[i];
      assert.equal(source(c.text, t), w.source);
      assert.equal(t.name, w.name);
      assert.equal(t.closing, w.closing ?? false, "closing");
      assert.equal(t.selfClosing, w.self_closing ?? false, "self_closing");
      assert.equal(t.paired, w.paired ?? false, "paired");
      assert.deepEqual(
        t.params.map((p) => [p.name, p.value, p.quote]),
        w.params,
      );
      for (const p of t.params) assert.ok(source(c.text, t).includes(c.text.slice(p.start, p.end)));
    });
  });
}

for (const c of vectors.blocks) {
  test(`blocs : ${c.name}`, () => {
    const tags = parse(c.text);
    const got = blocks(c.text, tags, decls);
    assert.equal(got.length, c.blocks.length, JSON.stringify(got));
    got.forEach((b, i) => {
      const w = c.blocks[i];
      assert.equal(source(c.text, tags[b.tag]), w.source);
      assert.equal(b.kind, w.kind);
      assert.deepEqual(b.files, w.files ?? []);
      assert.equal(b.pattern, w.pattern ?? null);
      assert.equal(b.all, w.all ?? false);
      assert.equal(b.caption, w.caption ?? null);
      assert.deepEqual(b.params, Object.entries(w.params ?? {}));
    });
  });
}

for (const c of vectors.rewrite) {
  test(`réécriture : ${c.name}`, () => {
    const tags = parse(c.text);
    const block = blocks(c.text, tags, decls)[c.block];
    const tag = tags[block.tag];
    const decl = decls.find((d) => d.id === tag.name);
    const values = {
      files: c.values.files ?? [],
      caption: c.values.caption ?? "",
      params: c.values.params ?? {},
    };
    const out = rewrite(c.text, tag, decl, values);
    assert.equal(out, c.expected);
    const again = blocks(out, parse(out), decls)[c.block];
    if (block.pattern === null || values.files.length) assert.deepEqual(again.files, values.files);
    assert.equal(again.caption ?? "", values.caption);
  });
}

test("tous les textes du site de test sont rendus à l'identique", () => {
  let seen = 0;
  for (const file of markdownFiles(new URL("tests/fixtures/site-photo/content/", root))) {
    const text = readFileSync(file, "utf8");
    const tags = parse(text);
    for (const b of blocks(text, tags, decls)) {
      seen++;
      const tag = tags[b.tag];
      const decl = decls.find((d) => d.id === tag.name);
      const values = {
        files: b.pattern !== null || b.all ? [] : b.files,
        caption: b.caption ?? "",
        params: Object.fromEntries(b.params),
      };
      assert.equal(rewrite(text, tag, decl, values), text, `${file} : ${source(text, tag)}`);
    }
  }
  assert.equal(seen, 4);
});

test("photos citées du carnet du Vexin", () => {
  const text = readFileSync(new URL("tests/fixtures/site-photo/content/carnet-vexin/index.md", root), "utf8");
  assert.deepEqual(citedFiles(text, decls), [
    "DSCF131.jpeg", "DSCF132.jpeg", "DSCF133.jpeg", "DSCF135.jpeg", "DSCF134.jpeg",
  ]);
});

function markdownFiles(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const url = new URL(e.name + (e.isDirectory() ? "/" : ""), dir);
    if (e.isDirectory()) return markdownFiles(url);
    return e.name.endsWith(".md") ? [url] : [];
  });
}
