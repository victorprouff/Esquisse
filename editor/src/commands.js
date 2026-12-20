// Formatting commands of the toolbar and the keyboard. Each one is a
// function of the editor state that returns a transaction (or null), so
// that they are tested without a browser; `run` turns them into
// CodeMirror commands.

import { EditorSelection } from "@codemirror/state";

/** CodeMirror command from a state → transaction function. */
export function run(fn) {
  return (view) => {
    const tr = fn(view.state);
    if (!tr) return false;
    view.dispatch(view.state.update(tr, { scrollIntoView: true, userEvent: "input.format" }));
    return true;
  };
}

// Number of `ch` characters just before / after a position.
function countBefore(state, pos, ch) {
  let n = 0;
  while (pos - n > 0 && state.sliceDoc(pos - n - 1, pos - n) === ch) n++;
  return n;
}
function countAfter(state, pos, ch) {
  let n = 0;
  while (pos + n < state.doc.length && state.sliceDoc(pos + n, pos + n + 1) === ch) n++;
  return n;
}

// Whether a run of `n` marker characters contains the mark: `*` is in 1 or
// 3 stars (italic, bold italic), `**` in 2 or 3 or more.
function holds(n, mark) {
  return mark.length === 1 ? n % 2 === 1 : n >= 2;
}

/**
 * Bold (`**`), italic (`*`) or strikethrough (`~~`) on each selection:
 * removes the marks around (or at the edges of) the selection if they are
 * there, else adds them. An empty selection gets a pair of marks with the
 * cursor in between.
 */
export function toggleWrap(mark) {
  const ch = mark[0];
  return (state) =>
    state.changeByRange((range) => {
      const { from, to } = range;
      const len = mark.length;
      // Marks around the selection: **|gras|**
      if (holds(countBefore(state, from, ch), mark) && holds(countAfter(state, to, ch), mark)) {
        return {
          changes: [
            { from: from - len, to: from },
            { from: to, to: to + len },
          ],
          range: EditorSelection.range(from - len, to - len),
        };
      }
      // Marks inside the selection: |**gras**|
      const text = state.sliceDoc(from, to);
      if (
        to - from >= 2 * len &&
        text.startsWith(mark) &&
        text.endsWith(mark) &&
        holds(countAfter(state, from, ch), mark) &&
        holds(countBefore(state, to, ch), mark)
      ) {
        return {
          changes: [
            { from, to: from + len },
            { from: to - len, to },
          ],
          range: EditorSelection.range(from, to - 2 * len),
        };
      }
      return {
        changes: [
          { from, insert: mark },
          { from: to, insert: mark },
        ],
        range: EditorSelection.range(from + len, to + len),
      };
    });
}

const LIST_PREFIX = /^(\s*)(?:[-*+]|\d+[.)])( \[[ xX]\])?( |$)/;
const HEADING_PREFIX = /^(#{1,6}) /;

// Lines touched by the selection, each once.
function selectedLines(state) {
  const lines = [];
  for (const r of state.selection.ranges) {
    const first = state.doc.lineAt(r.from).number;
    const last = state.doc.lineAt(r.to).number;
    for (let n = first; n <= last; n++) {
      const line = state.doc.line(n);
      // Several lines selected: empty lines stay empty.
      if (first !== last && line.length === 0) continue;
      if (!lines.some((l) => l.number === n)) lines.push(line);
    }
  }
  return lines;
}

/**
 * Line formats of the toolbar, on every selected line:
 * - "heading": no title → `## ` → `### ` → no title (`# ` → `## `);
 * - "bullet": `- ` added, or removed if already there (other list marks
 *   become `- `);
 * - "task": `- [ ] ` added, or removed if the line is already a task.
 */
export function toggleLine(kind) {
  return (state) => {
    const changes = [];
    for (const line of selectedLines(state)) {
      const text = line.text;
      if (kind === "heading") {
        const m = HEADING_PREFIX.exec(text);
        const level = m ? m[1].length : 0;
        const next = level <= 1 ? "## " : level === 2 ? "### " : "";
        changes.push({ from: line.from, to: line.from + (m ? m[0].length : 0), insert: next });
        continue;
      }
      const m = LIST_PREFIX.exec(text);
      const indent = m ? m[1] : /^\s*/.exec(text)[0];
      const isTask = !!(m && m[2]);
      const isDash = !!(m && text.slice(indent.length, indent.length + 1) === "-");
      const start = line.from + indent.length;
      const end = line.from + (m ? m[0].length : indent.length);
      let insert;
      if (kind === "bullet") insert = isDash && !isTask ? "" : "- ";
      else insert = isTask ? "" : "- [ ] ";
      changes.push({ from: start, to: end, insert });
    }
    return changes.length ? { changes } : null;
  };
}

/**
 * Link on each selection: `[texte](https://)`, the address selected so
 * that it can be typed or pasted over. Without selection, the text is
 * « lien », selected.
 */
export function insertLink(state) {
  return state.changeByRange((range) => {
    const label = state.sliceDoc(range.from, range.to) || "lien";
    const insert = `[${label}](https://)`;
    const urlFrom = range.from + label.length + 3;
    const sel = range.empty
      ? EditorSelection.range(range.from + 1, range.from + 1 + label.length)
      : EditorSelection.range(urlFrom, urlFrom + "https://".length);
    return { changes: { from: range.from, to: range.to, insert }, range: sel };
  });
}

/**
 * Ticks or unticks the task whose `[ ]` starts at `pos`: only the
 * character between the brackets changes.
 */
export function toggleTask(pos) {
  return (state) => {
    const marker = state.sliceDoc(pos, pos + 3);
    if (!/^\[[ xX]\]$/.test(marker)) return null;
    return { changes: { from: pos + 1, to: pos + 2, insert: marker[1] === " " ? "x" : " " } };
  };
}

const EMPTY_ITEM = /^(?:[-*+]|\d+[.)])(?: \[[ xX]\])? ?$/;
const LIST_LINE = /^\s*(?:[-*+]|\d+[.)])(?: |$)/;

/**
 * Enter on an empty item ending a top-level list: the item becomes a blank
 * line and the cursor goes below it, in a new paragraph. (CodeMirror's own
 * Enter only removes the marker: the next line would then continue the
 * last item, Markdown's « lazy » line.) Nested items: CodeMirror's Enter
 * (one level up).
 */
export function exitList(state) {
  const range = state.selection.main;
  if (state.selection.ranges.length > 1 || !range.empty) return null;
  const line = state.doc.lineAt(range.head);
  if (range.head !== line.to || !EMPTY_ITEM.test(line.text)) return null;
  if (line.number === 1 || !LIST_LINE.test(state.doc.line(line.number - 1).text) &&
      !/^\s+\S/.test(state.doc.line(line.number - 1).text)) return null;
  if (line.number < state.doc.lines && LIST_LINE.test(state.doc.line(line.number + 1).text)) return null;
  const br = state.lineBreak;
  return {
    changes: { from: line.from, to: line.to, insert: br },
    selection: EditorSelection.cursor(line.from + br.length),
  };
}
