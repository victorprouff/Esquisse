// Photo and Gallery blocks in the editor: each declared shortcode is shown
// as a block (thumbnails, caption) instead of its text. A block is atomic:
// the cursor passes over it; Backspace first selects it, a second press
// deletes it (undoable). Its buttons move it, delete it or open its sheet.

import { StateEffect, StateField, EditorSelection, Prec } from "@codemirror/state";
import { Decoration, EditorView, WidgetType, keymap } from "@codemirror/view";
import { isolateHistory } from "@codemirror/commands";

import { blocksOf, deleteBlock, moveBlock, moveBlockTo, resolvePhotos, wholeLines } from "./blocks.js";

/** New photo catalog (the page's photo manager changed). */
export const setCatalog = StateEffect.define();

const EMPTY_CATALOG = { available: false, photos: [] };

/** The page's photos; outside the modes, kept across switches. */
export const catalogField = StateField.define({
  create: () => EMPTY_CATALOG,
  update(value, tr) {
    for (const e of tr.effects) if (e.is(setCatalog)) value = e.value;
    return value;
  },
});

/** Range a block covers: its whole lines, or its tag inside a paragraph. */
export function blockRange(state, found) {
  const span = wholeLines(state, found.tag);
  if (!span) return { from: found.tag.start, to: found.tag.outerEnd, block: false };
  return { from: state.doc.line(span.s + 1).from, to: state.doc.line(span.e + 1).to, block: true };
}

/** Bigger thumbnail for a single photo shown across the text. */
function large(thumb) {
  return thumb ? thumb.replace(/([?&])w=\d+/, "$1w=640") : thumb;
}

// What a block shows; compared to decide whether to redraw it.
function describe(found, catalog, selected) {
  const { block, decl } = found;
  const photos = resolvePhotos(block, catalog);
  const params = block.params.map(([id, value]) => {
    const p = decl.params.find((x) => x.id === id);
    const option = p?.options?.find((o) => o.value === value);
    return option ? option.label : `${p?.label ?? id} : ${value}`;
  });
  // Width of a photo: index of its value in the first parameter with
  // options (« normale », « large », « pleine » : 0, 1, 2).
  const sized = decl.params.find((p) => p.options?.length);
  const sizeValue = sized ? block.params.find(([id]) => id === sized.id)?.[1] : undefined;
  const size = sized && sizeValue !== undefined ? sized.options.findIndex((o) => o.value === sizeValue) : -1;
  return {
    kind: decl.kind,
    label: decl.label,
    photos: decl.kind === "photo" ? photos.map((p) => ({ ...p, thumb: large(p.thumb) })) : photos,
    caption: block.caption ?? "",
    params,
    size,
    pattern: block.pattern,
    all: block.all,
    empty: decl.kind === "photo" && block.files.length === 0,
    selected,
  };
}

function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

function thumbnail(photo, cls) {
  if (photo.missing) {
    const m = el("span", `${cls} sc-thumb-missing`, photo.src);
    m.title = `Photo introuvable : ${photo.src}`;
    return m;
  }
  if (!photo.thumb) return el("span", `${cls} sc-thumb-name`, photo.src);
  const img = el("img", cls);
  img.src = photo.thumb;
  img.alt = photo.src;
  img.loading = "lazy";
  img.decoding = "async";
  img.draggable = false;
  return img;
}

class BlockWidget extends WidgetType {
  constructor(info, actions) {
    super();
    this.info = info;
    this.key = JSON.stringify(info);
    this.actions = actions;
  }
  eq(other) {
    return other.key === this.key;
  }
  get estimatedHeight() {
    return this.info.kind === "photo" ? 260 : 200;
  }
  toDOM(view) {
    const i = this.info;
    const missing = i.empty || i.photos.some((p) => p.missing);
    const root = el("div", `sc-block sc-${i.kind}${i.selected ? " is-selected" : ""}${missing ? " is-missing" : ""}`);
    if (i.size >= 0) root.classList.add(`sc-size-${Math.min(i.size, 2)}`);
    root.setAttribute("role", "group");
    const names = i.photos.map((p) => p.src).join(", ");
    root.setAttribute("aria-label", `${i.label}${names ? ` : ${names}` : ""}`);
    const act = (name) => () => this.actions[name](view, root);

    const body = el("div", "sc-body");
    body.title = "Modifier";
    body.addEventListener("click", act("edit"));
    if (i.kind === "photo") {
      if (i.empty) body.append(el("p", "sc-missing", "Bloc photo sans photo"));
      else if (i.photos[0].missing) body.append(el("p", "sc-missing", `Photo introuvable : ${i.photos[0].src}`));
      else body.append(thumbnail(i.photos[0], "sc-photo-img"));
      if (i.caption) body.append(el("p", "sc-caption", i.caption));
    } else {
      let title = i.label;
      if (i.all) title += " : toutes les photos de la série";
      if (i.pattern) title += ` : photos « ${i.pattern} »`;
      body.append(el("p", "sc-title", title));
      const grid = el("div", "sc-grid");
      for (const p of i.photos) grid.append(thumbnail(p, "sc-grid-img"));
      if (!i.photos.length) grid.append(el("p", "sc-hint", "Aucune photo pour l'instant."));
      body.append(grid);
      const lost = i.photos.filter((p) => p.missing).map((p) => p.src);
      if (lost.length) body.append(el("p", "sc-missing", `Photo introuvable : ${lost.join(", ")}`));
    }
    if (i.params.length) body.append(el("p", "sc-params", i.params.join(" · ")));
    root.append(body);

    const bar = el("div", "sc-actions");
    const button = (label, action, aria, cls = "") => {
      const b = el("button", `sc-button ${cls}`.trim(), label);
      b.type = "button";
      if (aria) b.setAttribute("aria-label", aria);
      b.addEventListener("mousedown", (e) => e.preventDefault());
      b.addEventListener("click", act(action));
      bar.append(b);
    };
    const isMissingPhoto = i.kind === "photo" && (i.empty || i.photos[0]?.missing);
    button(isMissingPhoto ? "Choisir une autre photo" : "Modifier", "edit", `Modifier le bloc ${i.label}`);
    button("↑", "up", "Monter le bloc");
    button("↓", "down", "Descendre le bloc");
    button(isMissingPhoto ? "Supprimer le bloc" : "Supprimer", "remove", "Supprimer le bloc (les photos restent dans l'entrée)", "sc-danger");
    root.append(bar);

    // Drag and drop, with a mouse.
    if (window.matchMedia?.("(pointer: fine)").matches) {
      root.draggable = true;
      root.addEventListener("dragstart", (e) => {
        dragged = { view, pos: view.posAtDOM(root) };
        e.dataTransfer.setData("application/x-esquisse-block", "1");
        e.dataTransfer.effectAllowed = "move";
        root.classList.add("is-dragging");
      });
      root.addEventListener("dragend", () => {
        dragged = null;
        root.classList.remove("is-dragging");
      });
    }
    return root;
  }
  ignoreEvent() {
    return true;
  }
}

let dragged = null;

/**
 * The blocks, for the theme's declarations. `onEdit(view, found)` opens
 * the block's sheet (sheet.js).
 */
export function blockExtension(decls, { onEdit }) {
  // The block a widget shows, found again from its place in the text.
  const locate = (view, dom) => {
    const pos = view.posAtDOM(dom);
    return blocksOf(view.state, decls).find((b) => {
      const r = blockRange(view.state, b);
      return r.from <= pos && pos <= r.to;
    }) ?? null;
  };
  const apply = (view, tr, userEvent) => {
    if (!tr) return;
    // Its own step in the history: « Annuler » undoes this operation only.
    view.dispatch({ ...tr, userEvent, annotations: isolateHistory.of("full"), scrollIntoView: true });
    view.focus();
  };
  const actions = {
    edit: (view, dom) => {
      const found = locate(view, dom);
      if (found) onEdit(view, found);
    },
    up: (view, dom) => {
      const found = locate(view, dom);
      if (found) apply(view, moveBlock(view.state, found, -1), "move.block");
    },
    down: (view, dom) => {
      const found = locate(view, dom);
      if (found) apply(view, moveBlock(view.state, found, 1), "move.block");
    },
    remove: (view, dom) => {
      const found = locate(view, dom);
      if (found) apply(view, deleteBlock(view.state, found), "delete.block");
    },
  };

  const build = (state) => {
    const catalog = state.field(catalogField);
    const sel = state.selection.main;
    const out = [];
    for (const found of blocksOf(state, decls)) {
      const r = blockRange(state, found);
      const selected = !sel.empty && sel.from <= r.from && sel.to >= r.to;
      const widget = new BlockWidget(describe(found, catalog, selected), actions);
      out.push(Decoration.replace({ widget, block: r.block }).range(r.from, r.to));
    }
    return Decoration.set(out, true);
  };

  const blockField = StateField.define({
    create: build,
    update(deco, tr) {
      if (tr.docChanged || tr.selection || tr.effects.some((e) => e.is(setCatalog))) return build(tr.state);
      return deco;
    },
    provide: (f) => [EditorView.decorations.from(f), EditorView.atomicRanges.of((view) => view.state.field(f))],
  });

  // Backspace / Delete next to a block: select it; with it selected: delete
  // it (one blank line less, see deleteBlock).
  const nextTo = (view, dir) => {
    const { state } = view;
    const sel = state.selection.main;
    for (const found of blocksOf(state, decls)) {
      const r = blockRange(state, found);
      if (!sel.empty) {
        if (sel.from === r.from && sel.to === r.to) {
          apply(view, deleteBlock(state, found), "delete.block");
          return true;
        }
        continue;
      }
      const h = sel.head;
      const touching = dir < 0 ? h === r.to || (r.block && h === r.to + 1) : h === r.from || (r.block && h === r.from - 1);
      if (touching) {
        view.dispatch({ selection: EditorSelection.single(r.from, r.to), scrollIntoView: true });
        return true;
      }
    }
    return false;
  };

  // Dropping a dragged block: before the paragraph under the pointer.
  const dropping = EditorView.domEventHandlers({
    dragover(e) {
      if (!dragged) return false;
      e.preventDefault();
      e.dataTransfer.dropEffect = "move";
      return true;
    },
    drop(e, view) {
      if (!dragged || dragged.view !== view) return false;
      e.preventDefault();
      const from = dragged.pos;
      dragged = null;
      const found = blocksOf(view.state, decls).find((b) => {
        const r = blockRange(view.state, b);
        return r.from <= from && from <= r.to;
      });
      const pos = view.posAtCoords({ x: e.clientX, y: e.clientY });
      if (!found || pos === null) return true;
      const line = view.state.doc.lineAt(pos);
      const end = view.coordsAtPos(line.to);
      const target = end && e.clientY > end.bottom ? line.number : line.number - 1;
      apply(view, moveBlockTo(view.state, found, target), "move.block");
      return true;
    },
  });

  // catalogField is not here: it must outlive a switch to Source mode
  // (modes.js), so main.js adds it once, outside the modes.
  return [
    blockField,
    dropping,
    Prec.high(keymap.of([
      { key: "Backspace", run: (v) => nextTo(v, -1) },
      { key: "Delete", run: (v) => nextTo(v, 1) },
    ])),
  ];
}

export { EMPTY_CATALOG };
