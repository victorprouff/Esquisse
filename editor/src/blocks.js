// Photo and Gallery blocks: what they show, and the text operations on
// them (insert, rewrite, move, delete). Pure functions of the editor state
// returning transactions, tested without a browser.
//
// Positions are CodeMirror's: a line break counts as one character, and
// `state.doc.toString()` joins lines with "\n". Inserted line breaks use
// the text's own separator (`state.lineBreak`, "\r\n" for some texts).

import { EditorSelection } from "@codemirror/state";

import { blocks, parse, rewrite } from "./shortcodes.js";

/** Declared blocks of a state: [{ block, tag, decl }]. */
export function blocksOf(state, decls) {
  const text = state.doc.toString();
  const tags = parse(text);
  return blocks(text, tags, decls).map((block) => ({
    block,
    tag: tags[block.tag],
    decl: decls.find((d) => d.id === tags[block.tag].name),
  }));
}

/** The block whose tag starts at `pos`. */
export function blockAt(state, decls, pos) {
  return blocksOf(state, decls).find((b) => b.tag.start === pos) ?? null;
}

/**
 * Text of a new block: `{{< id … >}}` with the given values, and its
 * closing tag when the list is between the tags.
 */
export function newBlockText(decl, values) {
  const empty = `{{< ${decl.id} >}}` + (decl.inner ? `\n{{< /${decl.id} >}}` : "");
  return rewrite(empty, parse(empty)[0], decl, normalize(values));
}

function normalize(values) {
  return { files: values.files ?? [], caption: values.caption ?? "", params: values.params ?? {} };
}

// ------------------------------------------------------------- text edits

/**
 * The smallest change from `before` to `after` (both "\n"-joined), with
 * line breaks in the text's own separator.
 */
export function diff(state, before, after) {
  if (before === after) return null;
  let start = 0;
  while (start < before.length && start < after.length && before[start] === after[start]) start++;
  let endB = before.length;
  let endA = after.length;
  while (endB > start && endA > start && before[endB - 1] === after[endA - 1]) {
    endB--;
    endA--;
  }
  return { from: start, to: endB, insert: after.slice(start, endA).split("\n").join(state.lineBreak) };
}

/** Rewrites a block with new values: only its tag changes (5.1). */
export function updateBlock(state, found, values) {
  const text = state.doc.toString();
  const out = rewrite(text, found.tag, found.decl, normalize(values));
  const change = diff(state, text, out);
  return change ? { changes: change } : null;
}

const blank = (l) => l.trim() === "";

function linesOf(state) {
  return state.doc.toString().split("\n");
}

function offsetOfLine(lines, index) {
  let pos = 0;
  for (let i = 0; i < index; i++) pos += lines[i].length + 1;
  return pos;
}

/**
 * Line indexes (0-based) of a tag (up to its closing tag, if paired) that
 * stands alone on its lines (spaces around allowed), or null for a tag inside a paragraph.
 */
export function wholeLines(state, tag) {
  const first = state.doc.lineAt(tag.start);
  const last = state.doc.lineAt(tag.outerEnd);
  if (state.sliceDoc(first.from, tag.start).trim() || state.sliceDoc(tag.outerEnd, last.to).trim()) return null;
  return { s: first.number - 1, e: last.number - 1 };
}

// Result of a line-based edit: the change, and the block selected at its
// new place (so that « Monter » can be pressed again).
function result(state, lines, newLines, blockStart, blockLen) {
  const before = lines.join("\n");
  const after = newLines.join("\n");
  const change = diff(state, before, after);
  if (!change) return null;
  const from = offsetOfLine(newLines, blockStart);
  const to = offsetOfLine(newLines, blockStart + blockLen - 1) + newLines[blockStart + blockLen - 1].length;
  return { changes: change, selection: EditorSelection.single(from, to) };
}

/**
 * Moves a block above the previous paragraph (dir = -1) or below the next
 * one (dir = 1). Null at the start / end of the text.
 */
export function moveBlock(state, found, dir) {
  const span = wholeLines(state, found.tag);
  if (!span) return null;
  const lines = linesOf(state);
  const { s, e } = span;
  const block = lines.slice(s, e + 1);
  if (dir < 0) {
    let k = s - 1;
    while (k >= 0 && blank(lines[k])) k--;
    if (k < 0) return null;
    let runStart = k;
    while (runStart > 0 && !blank(lines[runStart - 1])) runStart--;
    const gap = lines.slice(k + 1, s);
    const run = lines.slice(runStart, k + 1);
    const out = [...lines.slice(0, runStart), ...block, ...gap, ...run, ...lines.slice(e + 1)];
    return result(state, lines, out, runStart, block.length);
  }
  let k = e + 1;
  while (k < lines.length && blank(lines[k])) k++;
  if (k >= lines.length) return null;
  let runEnd = k;
  while (runEnd < lines.length - 1 && !blank(lines[runEnd + 1])) runEnd++;
  const gap = lines.slice(e + 1, k);
  const run = lines.slice(k, runEnd + 1);
  const out = [...lines.slice(0, s), ...run, ...gap, ...block, ...lines.slice(runEnd + 1)];
  return result(state, lines, out, s + run.length + gap.length, block.length);
}

// Lines without the block, and one blank line less where two would meet.
function withoutLines(lines, s, e, isBlank = blank) {
  const out = [...lines.slice(0, s), ...lines.slice(e + 1)];
  const blankBefore = s === 0 || isBlank(out[s - 1]);
  const blankAfter = s >= out.length || isBlank(out[s]);
  if (blankBefore && blankAfter && out.length > 0) {
    if (s < out.length) out.splice(s, 1);
    else out.splice(s - 1, 1);
  }
  return out;
}

/** Removes a block (the photos stay in the entry). */
export function deleteBlock(state, found) {
  const span = wholeLines(state, found.tag);
  if (!span) return { changes: { from: found.tag.start, to: found.tag.outerEnd } };
  const lines = linesOf(state);
  const out = withoutLines(lines, span.s, span.e);
  const change = diff(state, lines.join("\n"), out.join("\n"));
  return change ? { changes: change, selection: EditorSelection.cursor(Math.min(change.from, state.doc.length)) } : null;
}

// Inserts block lines at line index `at`, with a blank line before and
// after when the neighbours are text. Returns the lines and where the
// block starts.
function insertAt(lines, at, block) {
  const before = at > 0 && !blank(lines[at - 1]) ? [""] : [];
  const after = at < lines.length && !blank(lines[at]) ? [""] : [];
  return {
    lines: [...lines.slice(0, at), ...before, ...block, ...after, ...lines.slice(at)],
    start: at + before.length,
  };
}

/**
 * Inserts a block on its own line(s), with blank lines around: on the
 * cursor's line if it is empty, before it if the cursor is at its start,
 * else after the cursor's paragraph. The cursor goes after the block, on
 * the next paragraph (a new empty one at the end of the text).
 */
export function insertBlock(state, text) {
  const lines = linesOf(state);
  const head = state.selection.main.head;
  const line = state.doc.lineAt(head);
  const c = line.number - 1;
  const block = text.split("\n");
  let base = lines;
  let at;
  if (blank(line.text)) {
    base = [...lines.slice(0, c), ...lines.slice(c + 1)];
    at = c;
  } else if (head === line.from) {
    at = c;
  } else {
    let runEnd = c;
    while (runEnd < lines.length - 1 && !blank(lines[runEnd + 1])) runEnd++;
    at = runEnd + 1;
  }
  const ins = insertAt(base, at, block);
  let out = ins.lines;
  const afterBlock = ins.start + block.length;
  // Somewhere to go on typing: the next paragraph, or a new empty one.
  if (afterBlock >= out.length) out = [...out, "", ""];
  else if (afterBlock === out.length - 1 && blank(out[afterBlock])) out = [...out, ""];
  let cursorLine = afterBlock;
  while (cursorLine < out.length - 1 && blank(out[cursorLine])) cursorLine++;
  const change = diff(state, lines.join("\n"), out.join("\n"));
  return {
    changes: change,
    selection: EditorSelection.cursor(offsetOfLine(out, cursorLine)),
    scrollIntoView: true,
  };
}

/**
 * Moves a block before the paragraph that holds line `target` (0-based;
 * the number of lines = after the last one), for drag and drop. Null if
 * that changes nothing.
 */
export function moveBlockTo(state, found, target) {
  const span = wholeLines(state, found.tag);
  if (!span) return null;
  const lines = linesOf(state);
  const { s, e } = span;
  // Start of the target paragraph.
  let t = Math.min(Math.max(target, 0), lines.length);
  while (t > 0 && t < lines.length && !blank(lines[t]) && !blank(lines[t - 1])) t--;
  if (t >= s && t <= e + 1) return null;
  // Lines as objects: the target is found again after the block is removed.
  const objs = lines.map((text) => ({ text }));
  const targetObj = t < objs.length ? objs[t] : null;
  const block = lines.slice(s, e + 1);
  const rest = withoutLines(objs, s, e, (o) => blank(o.text));
  let at = targetObj ? rest.indexOf(targetObj) : rest.length;
  if (at < 0) at = rest.length;
  const ins = insertAt(rest.map((o) => o.text), at, block);
  return result(state, lines, ins.lines, ins.start, block.length);
}

// ------------------------------------------------------- what a block shows

/**
 * Photos of a block against the page's catalog: [{ src, thumb, missing }].
 * Catalog: { available, photos: [{ src, thumb, title, pending, listed }] };
 * without a photo manager (`available` false), nothing is known: no
 * thumbnail, nothing reported missing.
 */
export function resolvePhotos(block, catalog) {
  const known = catalog?.available ? catalog.photos : null;
  const find = (src) => known?.find((p) => p.src === src) ?? null;
  const item = (src) => {
    const p = find(src);
    return { src, thumb: p ? p.thumb : null, missing: known !== null && !p };
  };
  if (block.all) {
    return known ? known.filter((p) => p.listed).map((p) => item(p.src)) : [];
  }
  if (block.pattern) {
    if (!known) return [];
    const re = globToRegExp(block.pattern);
    return known
      .filter((p) => re.test(p.src))
      .map((p) => p.src)
      .sort()
      .map(item);
  }
  return block.files.map(item);
}

/** Hugo's file patterns (`*`, `?`, `[…]`), case ignored like Hugo. */
export function globToRegExp(pattern) {
  let out = "";
  for (let i = 0; i < pattern.length; i++) {
    const c = pattern[i];
    if (c === "*") out += "[^/]*";
    else if (c === "?") out += "[^/]";
    else if (c === "[") {
      const close = pattern.indexOf("]", i + 1);
      if (close < 0) out += "\\[";
      else {
        out += "[" + pattern.slice(i + 1, close).replace(/\\/g, "\\\\") + "]";
        i = close;
      }
    } else out += c.replace(/[.+^${}()|\\]/g, "\\$&");
  }
  return new RegExp(`^${out}$`, "i");
}
