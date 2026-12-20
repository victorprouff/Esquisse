// « Édition » mode: Markdown shown formatted. The text does not change: only
// its display. Markdown marks (`#`, `**`, `[…](…)`, `>`…) are hidden, and
// come back when the cursor reaches them, to be edited.

import { syntaxTree } from "@codemirror/language";
import { Decoration, EditorView, ViewPlugin, WidgetType } from "@codemirror/view";

import { toggleTask } from "./commands.js";
import { parse as parseShortcodes } from "./shortcodes.js";

const hidden = Decoration.replace({});
const mark = (cls) => Decoration.mark({ class: cls });
const line = (cls) => Decoration.line({ class: cls });

const MARKS = {
  StrongEmphasis: mark("cm-md-strong"),
  Emphasis: mark("cm-md-em"),
  Strikethrough: mark("cm-md-strike"),
  InlineCode: mark("cm-md-code"),
};
const INLINE_MARK_NODES = new Set(["EmphasisMark", "StrikethroughMark", "CodeMark"]);

class BulletWidget extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const span = document.createElement("span");
    span.className = "cm-md-bullet";
    span.textContent = "•";
    return span;
  }
}

class CheckboxWidget extends WidgetType {
  constructor(checked) {
    super();
    this.checked = checked;
  }
  eq(other) {
    return other.checked === this.checked;
  }
  toDOM(view) {
    const box = document.createElement("input");
    box.type = "checkbox";
    box.className = "cm-md-task";
    box.checked = this.checked;
    box.setAttribute("aria-label", this.checked ? "Fait (décocher)" : "À faire (cocher)");
    // Keep the cursor where it is; the click changes one character.
    box.addEventListener("mousedown", (e) => e.preventDefault());
    box.addEventListener("click", (e) => {
      e.preventDefault();
      const tr = toggleTask(view.posAtDOM(box))(view.state);
      if (tr) view.dispatch({ ...tr, userEvent: "input.task" });
    });
    return box;
  }
  ignoreEvent() {
    return true;
  }
}

const bullet = Decoration.replace({ widget: new BulletWidget() });
const checkbox = (checked) => Decoration.replace({ widget: new CheckboxWidget(checked) });

/**
 * Decorations of the visible text. `focused`: without focus, every mark is
 * hidden; with it, the ones the selection touches are shown.
 * Exported for the tests.
 */
export function buildDecorations(state, { focused = true, ranges = [{ from: 0, to: state.doc.length }], tree = syntaxTree(state) } = {}) {
  const out = [];
  const sel = focused ? state.selection.ranges : [];
  // The selection touches [from, to] (inclusive ends).
  const touches = (from, to) => sel.some((r) => r.from <= to && r.to >= from);
  const lineTouched = (pos) => {
    const l = state.doc.lineAt(pos);
    return touches(l.from, l.to);
  };
  const lineDeco = (from, to, deco) => {
    for (let pos = from; pos <= to; ) {
      const l = state.doc.lineAt(pos);
      out.push(deco.range(l.from));
      pos = l.to + 1;
    }
  };
  // Shortcodes stay as they are (blocks come in step 5.4): no Markdown
  // formatting inside them (a `_` in a file name is not italics).
  const text = state.doc.toString();
  const shortcodes = parseShortcodes(text).map((t) => [t.start, t.end]);
  const inShortcode = (from, to) => shortcodes.some(([s, e]) => from < e && to > s);
  for (const [s, e] of shortcodes) out.push(mark("cm-md-shortcode").range(s, e));

  for (const { from, to } of ranges) {
    tree.iterate({
      from,
      to,
      enter: (node) => {
        const name = node.name;
        if (inShortcode(node.from, node.to) && name !== "Paragraph" && name !== "Document") return false;
        if (/^ATXHeading[1-6]$/.test(name)) {
          out.push(line(`cm-md-h${name.slice(-1)}`).range(state.doc.lineAt(node.from).from));
          const m = node.node.getChild("HeaderMark");
          if (m && !lineTouched(node.from)) {
            // `## ` with its space; a closing `##` stays (rare).
            const end = Math.min(m.to + 1, node.to);
            if (end > m.from) out.push(hidden.range(m.from, end));
          }
          return true;
        }
        if (/^SetextHeading[12]$/.test(name)) {
          const level = name.slice(-1);
          const underline = node.node.getChild("HeaderMark");
          lineDeco(node.from, underline ? underline.from - 1 : node.to, line(`cm-md-h${level}`));
          if (underline) out.push(mark("cm-md-mark").range(underline.from, underline.to));
          return true;
        }
        if (MARKS[name]) {
          out.push(MARKS[name].range(node.from, node.to));
          if (!touches(node.from, node.to)) {
            for (let c = node.node.firstChild; c; c = c.nextSibling) {
              if (INLINE_MARK_NODES.has(c.name)) out.push(hidden.range(c.from, c.to));
            }
          }
          return name !== "InlineCode";
        }
        if (name === "Link") {
          const marks = node.node.getChildren("LinkMark");
          const close = marks.find((m) => state.sliceDoc(m.from, m.to) === "]");
          if (marks.length && close && state.sliceDoc(marks[0].from, marks[0].to) === "[") {
            if (marks[0].to < close.from) out.push(mark("cm-md-link").range(marks[0].to, close.from));
            if (!touches(node.from, node.to)) {
              out.push(hidden.range(marks[0].from, marks[0].to));
              out.push(hidden.range(close.from, node.to));
            }
          }
          return true;
        }
        if (name === "URL" && node.node.parent?.name !== "Link") {
          out.push(mark("cm-md-link").range(node.from, node.to));
          return false;
        }
        if (name === "ListItem") {
          const lm = node.node.getChild("ListMark");
          const task = node.node.getChild("Task");
          const tm = task?.getChild("TaskMarker");
          if (lm && tm) {
            const checked = /x/i.test(state.sliceDoc(tm.from, tm.to));
            if (checked) out.push(mark("cm-md-done").range(tm.to, task.to));
            if (!touches(lm.from, tm.to)) {
              out.push(hidden.range(lm.from, tm.from));
              out.push(checkbox(checked).range(tm.from, tm.to));
            }
          } else if (lm && /^[-*+]$/.test(state.sliceDoc(lm.from, lm.to)) && !touches(lm.from, lm.to)) {
            out.push(bullet.range(lm.from, lm.to));
          } else if (lm) {
            out.push(mark("cm-md-listmark").range(lm.from, lm.to));
          }
          return true;
        }
        if (name === "Blockquote") {
          lineDeco(node.from, node.to, line("cm-md-quote"));
          return true;
        }
        if (name === "QuoteMark") {
          if (!lineTouched(node.from)) {
            const space = state.sliceDoc(node.to, node.to + 1) === " " ? 1 : 0;
            out.push(hidden.range(node.from, node.to + space));
          } else {
            out.push(mark("cm-md-mark").range(node.from, node.to));
          }
          return false;
        }
        if (name === "HorizontalRule") {
          out.push(line("cm-md-hr").range(state.doc.lineAt(node.from).from));
          if (!lineTouched(node.from)) out.push(hidden.range(node.from, node.to));
          return false;
        }
        if (name === "FencedCode" || name === "CodeBlock") {
          lineDeco(node.from, node.to, line("cm-md-codeblock"));
          return false;
        }
        if (name === "Table") {
          lineDeco(node.from, node.to, line("cm-md-table"));
          return false;
        }
        return true;
      },
    });
  }
  return Decoration.set(out, true);
}

const livePlugin = ViewPlugin.fromClass(
  class {
    constructor(view) {
      this.decorations = this.build(view);
    }
    update(u) {
      if (u.docChanged || u.selectionSet || u.viewportChanged || u.focusChanged ||
          syntaxTree(u.startState) !== syntaxTree(u.state)) {
        this.decorations = this.build(u.view);
      }
    }
    build(view) {
      return buildDecorations(view.state, { focused: view.hasFocus, ranges: view.visibleRanges });
    }
  },
  { decorations: (p) => p.decorations },
);

// Ctrl/Cmd + click on a link opens it in a new tab (a plain click puts
// the cursor in it, to edit it).
const openLinks = EditorView.domEventHandlers({
  mousedown(e, view) {
    if (!(e.ctrlKey || e.metaKey) || e.button !== 0) return false;
    const pos = view.posAtCoords({ x: e.clientX, y: e.clientY });
    if (pos === null) return false;
    const url = linkAt(view.state, pos);
    if (!url) return false;
    e.preventDefault();
    window.open(url, "_blank", "noopener,noreferrer");
    return true;
  },
});

/** Address of the link at `pos`, if it is an absolute web or mail one. */
export function linkAt(state, pos, tree = syntaxTree(state)) {
  for (let n = tree.resolveInner(pos, 1); n; n = n.parent) {
    let url = null;
    if (n.name === "URL") url = state.sliceDoc(n.from, n.to);
    else if (n.name === "Link") {
      const u = n.getChild("URL");
      if (u) url = state.sliceDoc(u.from, u.to);
    }
    if (url !== null) return /^(https?:\/\/|mailto:)/i.test(url) ? url : null;
  }
  return null;
}

export const livePreview = [livePlugin, openLinks];
