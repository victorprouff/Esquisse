// Hugo shortcodes in an entry's text: reading them without loss, and
// rewriting one of them without touching anything else.
//
// Port of src/content/shortcodes.rs: both must agree, and are checked
// against the same vectors (tests/shortcodes/vecteurs.json). Positions are
// UTF-16 indexes here (byte offsets in Rust).

const END = { "<": ">}}", "%": "%}}" };

const SPACE = /\s/u;
const NAME_CHAR = /[\p{Alphabetic}\p{N}_\-/.]/u;

/**
 * Every shortcode tag of a text, in order.
 * Tag: { start, end, name, delim: "<" | "%", closing, selfClosing,
 *        params: [{ name: string|null, value, quote, start, end }], paired,
 *        inner: [start, end] | null (text up to the closing tag, if paired),
 *        outerEnd (end of the closing tag, or of the tag itself) }
 * quote: "double" | "raw" | "bare".
 */
export function parse(text) {
  const tags = [];
  let pos = 0;
  for (;;) {
    const start = text.indexOf("{{", pos);
    if (start < 0) break;
    const delim = text[start + 2];
    if (delim !== "<" && delim !== "%") {
      pos = start + 1;
      continue;
    }
    const commentEnd = endOfComment(text, start + 3, delim);
    if (commentEnd !== null) {
      pos = commentEnd;
      continue;
    }
    const tag = lexTag(text, start, delim);
    if (tag) {
      pos = tag.end;
      tags.push(tag);
    } else {
      pos = start + 3;
    }
  }
  pair(tags);
  return tags;
}

function skipSpaces(text, i) {
  while (i < text.length && SPACE.test(text[i])) i++;
  return i;
}

// End of a comment `{{</* … */>}}` starting after `{{<`, if it is one.
function endOfComment(text, i, delim) {
  i = skipSpaces(text, i);
  if (!text.startsWith("/*", i)) return null;
  const close = text.indexOf("*/", i + 2);
  if (close < 0) return null;
  const after = skipSpaces(text, close + 2);
  const end = END[delim];
  return text.startsWith(end, after) ? after + end.length : null;
}

function lexTag(text, start, delim) {
  const endMark = END[delim];
  const selfEnd = "/" + endMark;
  let i = skipSpaces(text, start + 3);
  const closing = text[i] === "/";
  if (closing) i = skipSpaces(text, i + 1);
  const nameStart = i;
  while (i < text.length) {
    if (text.startsWith(selfEnd, i) || text.startsWith(endMark, i)) break;
    const c = String.fromCodePoint(text.codePointAt(i));
    if (!NAME_CHAR.test(c)) break;
    i += c.length;
  }
  const name = text.slice(nameStart, i);
  if (!name) return null;
  const params = [];
  const tag = (end, selfClosing) => ({
    start, end, name, delim, closing, selfClosing, params, paired: false, inner: null, outerEnd: end,
  });
  for (;;) {
    i = skipSpaces(text, i);
    if (text.startsWith(endMark, i)) return tag(i + endMark.length, false);
    if (text.startsWith(selfEnd, i)) return tag(i + selfEnd.length, true);
    // A new tag starting inside this one: this one is broken.
    if (i >= text.length || closing || text.startsWith("{{", i)) return null;
    const pStart = i;
    const first = lexValue(text, i, endMark);
    if (!first) return null;
    i = first.end;
    const j = skipSpaces(text, i);
    if (first.quote === "bare" && text[j] === "=") {
      const value = lexValue(text, skipSpaces(text, j + 1), endMark);
      if (!value) return null;
      i = value.end;
      params.push({ name: first.value, value: value.value, quote: value.quote, start: pStart, end: i });
    } else {
      params.push({ name: null, value: first.value, quote: first.quote, start: pStart, end: i });
    }
  }
}

// A value at `i`: `"…"`, `` `…` `` or a bare word.
function lexValue(text, i, endMark) {
  if (text[i] === '"') {
    let value = "";
    for (let k = i + 1; k < text.length; k++) {
      const c = text[k];
      if (c === "\\" && text[k + 1] === '"') {
        value += '"';
        k++;
      } else if (c === '"') {
        return { value, quote: "double", end: k + 1 };
      } else {
        value += c;
      }
    }
    return null;
  }
  if (text[i] === "`") {
    const close = text.indexOf("`", i + 1);
    if (close < 0) return null;
    return { value: text.slice(i + 1, close), quote: "raw", end: close + 1 };
  }
  let k = i;
  while (k < text.length) {
    const c = text[k];
    if (
      SPACE.test(c) || c === "=" || c === '"' || c === "`" ||
      text.startsWith(endMark, k) || (c === "/" && text.startsWith(endMark, k + 1))
    ) break;
    k++;
  }
  return k > i ? { value: text.slice(i, k), quote: "bare", end: k } : null;
}

// Marks opening tags closed by a later `{{< /name >}}`.
function pair(tags) {
  for (let close = 0; close < tags.length; close++) {
    if (!tags[close].closing) continue;
    const name = tags[close].name;
    let depth = 0;
    for (let open = close - 1; open >= 0; open--) {
      const t = tags[open];
      if (t.name !== name || t.selfClosing) continue;
      if (t.closing) depth++;
      else if (t.paired) continue;
      else if (depth === 0) {
        t.paired = true;
        t.inner = [t.end, tags[close].start];
        t.outerEnd = tags[close].end;
        break;
      } else depth--;
    }
  }
}

export function named(tag, name) {
  return tag.params.find((p) => p.name === name) ?? null;
}

export function positional(tag, index) {
  return tag.params.filter((p) => p.name === null)[index] ?? null;
}

// Hugo refuses tags that mix named and positional parameters.
export function mixed(tag) {
  return tag.params.some((p) => p.name !== null) && tag.params.some((p) => p.name === null);
}

// ------------------------------------------------------------------ blocks

/**
 * The blocks of a text (`tags`: its parse()): tags of declared shortcodes
 * the editor shows and rewrites. Declaration: { id, label,
 * kind: "photo" | "gallery", src, inner, insert, caption,
 * params: [{ id, label, options }] } (from the theme contract).
 * Block: { tag (index), kind, files, pattern, all, caption, params: [[id, value]] }.
 */
export function blocks(text, tags, decls) {
  const out = [];
  tags.forEach((t, i) => {
    if (t.closing || mixed(t)) return;
    const decl = decls.find((d) => d.id === t.name);
    if (!decl) return;
    if (!decl.inner) {
      if (!t.paired) out.push(blockOf(i, t, decl));
      return;
    }
    // Without a plain list (nothing, or another shortcode between the
    // tags), what it shows is unknown: text.
    if (!t.inner) return;
    const inner = text.slice(...t.inner);
    const files = innerLines(inner).map(([src]) => src);
    if (!files.length || inner.includes("{{") || positional(t, 0)) return;
    out.push({ ...blockOf(i, t, decl), files, all: false });
  });
  return out;
}

// Photos listed between two tags, one per line, `file | description`:
// [file, whole line].
function innerLines(inner) {
  return inner
    .split(/\r?\n/)
    .map((line) => [line.split("|")[0].trim(), line])
    .filter(([src]) => src);
}

// The text between two tags for a new list: a photo already there keeps its
// line (and its description). Unchanged if the list is the same, or if the
// new one is empty.
function renderInner(inner, files) {
  const old = innerLines(inner);
  if (!files.length || (old.length === files.length && old.every(([src], i) => src === files[i]))) return inner;
  const eol = inner.includes("\r\n") ? "\r\n" : "\n";
  const lines = files.map((f) => {
    const k = old.findIndex(([src]) => src === f);
    return k < 0 ? f : old.splice(k, 1)[0][1];
  });
  // Spaces before the closing tag.
  const last = inner.includes("\n") ? inner.slice(inner.lastIndexOf("\n") + 1) : "";
  return eol + lines.map((l) => l + eol).join("") + (last.trim() ? "" : last);
}

function blockOf(index, tag, decl) {
  const srcParam = (decl.src && named(tag, decl.src)) || positional(tag, 0);
  const captionParam = decl.caption ? named(tag, decl.caption) : null;
  const block = {
    tag: index,
    kind: decl.kind,
    files: [],
    pattern: null,
    all: false,
    caption: captionParam ? captionParam.value : null,
    params: (decl.params ?? [])
      .map((p) => [p.id, named(tag, p.id)])
      .filter(([, v]) => v)
      .map(([id, v]) => [id, v.value]),
  };
  const src = (srcParam ? srcParam.value : "").trim();
  if (decl.kind === "photo") {
    if (src) block.files.push(src);
  } else if (!src) {
    block.all = true;
  } else if (src.includes(",")) {
    block.files = src.split(",").map((s) => s.trim()).filter(Boolean);
  } else if (/[*?[]/.test(src)) {
    block.pattern = src;
  } else {
    block.files.push(src);
  }
  return block;
}

// Every file named by the blocks of a text (patterns excluded), in order,
// without duplicates.
export function citedFiles(text, decls) {
  const out = [];
  for (const b of blocks(text, parse(text), decls)) {
    for (const f of b.files) if (!out.includes(f)) out.push(f);
  }
  return out;
}

// --------------------------------------------------------------- rewriting

/**
 * Rewrites one block of `text`: only the tag's own source changes, and
 * within it only the parameters whose value changes; with `inner`, also
 * the list between the tags. Returns the text unchanged if nothing differs.
 * values: { files: [string], caption: string, params: { id: value } };
 * an empty value removes the parameter.
 */
export function rewrite(text, tag, decl, values) {
  const files = values.files ?? [];
  let fileValue;
  if (decl.kind === "photo") {
    fileValue = files[0] ?? "";
  } else {
    const pattern = blockOf(0, tag, decl).pattern;
    fileValue = pattern !== null && files.length === 0 ? pattern : files.join(", ");
  }
  const wanted = [];
  if (decl.caption) wanted.push([decl.caption, values.caption ?? ""]);
  for (const p of decl.params ?? []) wanted.push([p.id, values.params?.[p.id] ?? ""]);

  const fileParam = (decl.src && named(tag, decl.src)) || positional(tag, 0);
  // Hugo forbids mixing named and positional parameters: the file is named
  // as soon as another named parameter remains.
  const otherNamed =
    wanted.some(([, v]) => v !== "") ||
    tag.params.some(
      (p) => p.name !== null && p.name !== (decl.src ?? null) && !wanted.some(([k]) => k === p.name),
    );
  let fileKey = null;
  if (decl.src && ((fileParam && fileParam.name !== null) || otherNamed)) fileKey = decl.src;

  const edits = [];
  const appended = [];
  const set = (key, value, existing) => {
    if (existing) {
      if (value === "") edits.push([spacesBefore(text, tag, existing.start), existing.end, ""]);
      else if (existing.value !== value || existing.name !== key) {
        edits.push([existing.start, existing.end, renderParam(key, value, existing.quote)]);
      }
    } else if (value !== "") {
      appended.push(renderParam(key, value, "double"));
    }
  };
  if (!decl.inner) set(fileKey, fileValue, fileParam);
  for (const [k, v] of wanted) set(k, v, named(tag, k));
  if (appended.length) {
    const at = insertionPoint(text, tag);
    edits.push([at, at, " " + appended.join(" ")]);
  }
  if (decl.inner && tag.inner) {
    const [start, end] = tag.inner;
    const inner = text.slice(start, end);
    const out = renderInner(inner, files);
    if (out !== inner) edits.push([start, end, out]);
  }
  if (!edits.length) return text;
  edits.sort((a, b) => a[0] - b[0]);
  let out = "";
  let pos = 0;
  for (const [s, e, r] of edits) {
    out += text.slice(pos, s) + r;
    pos = e;
  }
  return out + text.slice(pos);
}

// Start of the spaces before a parameter, so that removing it leaves no
// double space.
function spacesBefore(text, tag, at) {
  let i = at;
  while (i > tag.start && (text[i - 1] === " " || text[i - 1] === "\t")) i--;
  return i;
}

// Where new parameters go: after the last parameter, or after the name.
function insertionPoint(text, tag) {
  const last = tag.params[tag.params.length - 1];
  if (last) return last.end;
  const src = text.slice(tag.start, tag.end);
  const at = src.indexOf(tag.name);
  return tag.start + (at < 0 ? 3 : at) + tag.name.length;
}

function renderParam(name, value, preferred) {
  const quoted = quote(value, preferred);
  return name === null ? quoted : `${name}=${quoted}`;
}

// A value written in the preferred style when it can be, else in double
// quotes (or backquotes if it ends with a backslash).
function quote(value, preferred) {
  const bareOk = value !== "" && !/[\s"`=<>%/}]/u.test(value);
  if (preferred === "bare" && bareOk) return value;
  if (preferred === "raw" && !value.includes("`")) return "`" + value + "`";
  if (value.endsWith("\\") && !value.includes("`")) return "`" + value + "`";
  return '"' + value.replaceAll('"', '\\"') + '"';
}
