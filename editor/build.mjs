// Builds static/editor.js from src/, then writes
// static/editor.js.sources: fingerprints that `cargo test` checks, so that
// a forgotten rebuild is caught without Node.
//
//   npm ci && npm run build

import { createHash } from "node:crypto";
import { readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

import { build } from "esbuild";

const here = dirname(fileURLToPath(import.meta.url));
const out = join(here, "..", "static", "editor.js");

const banner = `/*! Esquisse : éditeur de texte (sources : editor/, construit par npm run build).
 * Contient CodeMirror 6, Lezer, style-mod, w3c-keyname, crelt et find-cluster-break,
 * sous licence MIT : (c) Marijn Haverbeke et les contributeurs de ces projets. */`;

await build({
  entryPoints: [join(here, "src", "main.js")],
  outfile: out,
  bundle: true,
  minify: true,
  format: "iife",
  target: ["es2020", "safari15"],
  legalComments: "none",
  banner: { js: banner },
  charset: "utf8",
  logLevel: "warning",
});

const js = readFileSync(out);
// Esquisse compresses the file itself when serving it; the size here is
// for information (target in docs/plan-etapes-4-5.md).
const gz = gzipSync(js, { level: 9 });

const sha = (bytes) => createHash("sha256").update(bytes).digest("hex");
writeFileSync(
  out + ".sources",
  "# Empreintes écrites par `npm run build` (editor/), vérifiées par `cargo test`.\n" +
    `sources ${sourcesDigest()}\n` +
    `editor.js ${sha(js)}\n`,
);
console.log(`static/editor.js : ${(js.length / 1024).toFixed(1)} Ko, ${(gz.length / 1024).toFixed(1)} Ko compressé`);

// Fingerprint of everything the build reads: package files, this script
// and src/. Same computation in tests/editor_bundle.rs: for each file,
// sorted by path relative to editor/, "<path>\n<length>\n<bytes>".
function sourcesDigest() {
  const files = ["package.json", "package-lock.json", "build.mjs", ...walk("src")].sort();
  const h = createHash("sha256");
  for (const f of files) {
    const bytes = readFileSync(join(here, f));
    h.update(`${f}\n${bytes.length}\n`);
    h.update(bytes);
  }
  return h.digest("hex");
}

function walk(dir) {
  return readdirSync(join(here, dir)).flatMap((name) => {
    const rel = `${dir}/${name}`;
    return statSync(join(here, rel)).isDirectory() ? walk(rel) : [rel];
  });
}
