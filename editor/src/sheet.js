// The sheet of a Photo or Gallery block: choose its photos (and their
// order), its caption and parameters, or send new photos. Used to insert a
// block (toolbar, « / » at the start of an empty line) and to modify one
// (touching the block). Full screen on a phone.

import { EditorSelection, Prec } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { isolateHistory } from "@codemirror/commands";

import { blocksOf, insertBlock, newBlockText, updateBlock } from "./blocks.js";
import { catalogField } from "./blockview.js";

function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

function button(label, cls, onClick, aria) {
  const b = el("button", cls, label);
  b.type = "button";
  if (aria) b.setAttribute("aria-label", aria);
  b.addEventListener("click", onClick);
  return b;
}

/**
 * Opens the sheet. `found`: the block to modify, or null to insert one of
 * kind `decl` at the cursor.
 */
export function openSheet(view, decl, found = null) {
  const catalog = () => view.state.field(catalogField);
  const block = found?.block;
  const values = {
    files: block && !block.all && !block.pattern ? [...block.files] : [],
    caption: block?.caption ?? "",
    params: Object.fromEntries(block?.params ?? []),
  };
  const at = found?.tag.start ?? null;
  const isPhoto = decl.kind === "photo";

  const dialog = el("dialog", "sheet");
  dialog.setAttribute("aria-labelledby", "sheet-title");
  const form = el("form", "sheet-form");
  form.method = "dialog";
  dialog.append(form);
  document.body.append(dialog);

  const close = () => {
    dialog.close();
    dialog.remove();
    view.focus();
  };
  dialog.addEventListener("cancel", (e) => {
    e.preventDefault();
    close();
  });

  const thumbOf = (src) => catalog().photos.find((p) => p.src === src) ?? null;
  const image = (src, cls) => {
    const p = thumbOf(src);
    if (!p?.thumb) return el("span", `${cls} sc-thumb-name`, src);
    const img = el("img", cls);
    img.src = p.thumb;
    img.alt = "";
    img.loading = "lazy";
    return img;
  };

  let status = "";
  // A photo, or a gallery whose list is between its tags, needs a file.
  const incomplete = () => (isPhoto || decl.inner) && !values.files.length;

  function render() {
    form.replaceChildren();
    const head = el("div", "sheet-head");
    head.append(el("h2", null, `${found ? "Modifier" : "Ajouter"} : ${decl.label}`));
    head.firstChild.id = "sheet-title";
    form.append(head);
    const body = el("div", "sheet-body");
    form.append(body);
    const cat = catalog();

    if (!isPhoto && block?.pattern && values.files.length === 0) {
      body.append(el("p", "hint", `Cette galerie montre les photos du dossier qui correspondent à « ${block.pattern} ». Choisir des photos ci-dessous la remplace par une liste.`));
    }
    if (isPhoto && found && block.files[0] && values.files[0] === block.files[0] && !thumbOf(block.files[0]) && cat.available) {
      body.append(el("p", "notice notice-warn", `Photo introuvable : ${block.files[0]}. Choisissez-en une autre.`));
    }

    if (!isPhoto) {
      body.append(el("h3", null, "Photos de la galerie, dans l'ordre"));
      if (!values.files.length) {
        body.append(el("p", "hint", decl.inner
          ? "Aucune photo choisie : ajoutez-en au moins une."
          : block?.pattern
          ? "Aucune photo choisie : le motif est gardé."
          : "Aucune photo choisie : la galerie montrera toutes les photos de la série, dans leur ordre."));
      }
      const ol = el("ol", "sheet-chosen");
      values.files.forEach((src, i) => {
        const li = el("li", "sheet-chosen-item");
        li.append(image(src, "sheet-thumb"), el("span", "sheet-name", src));
        const move = (d) => () => {
          const j = i + d;
          if (j < 0 || j >= values.files.length) return;
          [values.files[i], values.files[j]] = [values.files[j], values.files[i]];
          render();
        };
        li.append(
          button("↑", "icon-button", move(-1), `Monter ${src}`),
          button("↓", "icon-button", move(1), `Descendre ${src}`),
          button("Retirer", "small-button danger-text", () => {
            values.files.splice(i, 1);
            render();
          }, `Retirer ${src} de la galerie`),
        );
        ol.append(li);
      });
      body.append(ol);
    }

    // Photos to choose from: the entry's (published, then pending, then the
    // folder's others).
    body.append(el("h3", null, isPhoto ? "Photo" : "Ajouter à la galerie"));
    if (!cat.available) {
      body.append(el("p", "hint", "Cette page n'a pas de gestionnaire de photos : saisissez le nom du fichier."));
      const input = el("input", "sheet-input");
      input.type = "text";
      input.value = values.files.join(", ");
      input.setAttribute("aria-label", "Nom du fichier");
      input.addEventListener("input", () => {
        values.files = input.value.split(",").map((s) => s.trim()).filter(Boolean);
        if (isPhoto) values.files = values.files.slice(0, 1);
        validate.disabled = incomplete();
      });
      body.append(input);
    } else {
      const grid = el("div", "sheet-grid");
      const choices = cat.photos.filter((p) => isPhoto || !values.files.includes(p.src));
      for (const p of choices) {
        const chosen = isPhoto && values.files[0] === p.src;
        const b = button("", `sheet-pick${chosen ? " is-chosen" : ""}${p.listed ? "" : " is-unlisted"}`, () => {
          if (isPhoto) values.files = [p.src];
          else values.files.push(p.src);
          render();
        }, `${isPhoto ? "Choisir" : "Ajouter"} ${p.src}`);
        b.setAttribute("aria-pressed", String(chosen));
        b.append(image(p.src, "sheet-thumb"), el("span", "sheet-name", p.title || p.src));
        if (p.pending) b.append(el("span", "badge badge-draft", "À enregistrer"));
        if (!p.listed) b.append(el("span", "badge", "Non publiée"));
        grid.append(b);
      }
      if (!choices.length) grid.append(el("p", "hint", "Aucune autre photo dans cette entrée."));
      body.append(grid);
    }

    // New photos: same path as the photo manager (reduced, pending, added
    // to the entry's list when saving).
    if (window.EsquissePhotos) {
      const upload = el("div", "sheet-upload");
      const input = el("input");
      input.type = "file";
      input.accept = "image/jpeg,image/png,image/webp,image/*";
      input.multiple = !isPhoto;
      input.id = "sheet-file";
      input.className = "visually-hidden";
      const label = el("label", "button", isPhoto ? "Envoyer une photo" : "Envoyer des photos");
      label.htmlFor = input.id;
      input.addEventListener("change", async () => {
        const files = [...input.files];
        if (!files.length) return;
        status = files.length > 1 ? `Envoi de ${files.length} photos…` : "Envoi de la photo…";
        render();
        const names = (await window.EsquissePhotos.upload(files)).filter(Boolean);
        status = names.length === files.length ? "" : "Certaines photos ne sont pas arrivées : voir « Photos » plus haut dans la page.";
        if (isPhoto && names[0]) values.files = [names[0]];
        else values.files.push(...names);
        if (dialog.open) render();
      });
      upload.append(label, input);
      if (status) upload.append(el("p", "hint", status));
      body.append(upload);
    }

    if (decl.caption && isPhoto) {
      const label = el("label", "sheet-field", "Légende");
      const input = el("input", "sheet-input");
      input.type = "text";
      input.value = values.caption;
      input.addEventListener("input", () => {
        values.caption = input.value;
      });
      label.append(input);
      body.append(label);
    }
    for (const p of decl.params) {
      const label = el("label", "sheet-field", p.label);
      let input;
      if (p.options?.length) {
        input = el("select", "sheet-input");
        input.append(new Option("(par défaut)", ""));
        for (const o of p.options) input.append(new Option(o.label, o.value));
      } else {
        input = el("input", "sheet-input");
        input.type = "text";
      }
      input.value = values.params[p.id] ?? "";
      input.addEventListener("input", () => {
        values.params[p.id] = input.value;
      });
      label.append(input);
      body.append(label);
    }

    const foot = el("div", "sheet-foot");
    const validate = button(found ? "Valider" : "Insérer", "button button-primary", apply);
    validate.disabled = incomplete();
    foot.append(button("Annuler", "button", close), validate);
    form.append(foot);
  }

  function apply() {
    let tr;
    if (found) {
      const fresh = blocksOf(view.state, [decl]).find((b) => b.tag.start === at);
      tr = fresh ? updateBlock(view.state, fresh, values) : null;
    } else {
      // The dialog does not move the text's cursor: the block goes there.
      tr = insertBlock(view.state, newBlockText(decl, values));
    }
    close();
    // Its own step in the history: « Annuler » undoes this block only.
    if (tr) view.dispatch({ ...tr, userEvent: found ? "input.block" : "input.block.insert", annotations: isolateHistory.of("full"), scrollIntoView: true });
  }

  render();
  dialog.showModal();
}

/**
 * « / » typed at the start of an empty line: a small menu of the blocks;
 * choosing one removes the « / » and opens its sheet. Escape, or typing
 * anything else, keeps the « / » as text.
 */
export function slashMenu(decls) {
  let menu = null;
  let index = 0;
  const choices = decls.filter((d) => (d.kind === "photo" || d.kind === "gallery") && d.insert !== false);

  const closeMenu = () => {
    menu?.el.remove();
    menu = null;
  };
  const choose = (view, decl) => {
    const { slash } = menu;
    closeMenu();
    view.dispatch({ changes: { from: slash, to: slash + 1 }, selection: EditorSelection.cursor(slash), annotations: isolateHistory.of("before") });
    openSheet(view, decl);
  };
  const highlight = () => {
    menu.el.querySelectorAll("button").forEach((b, i) => b.setAttribute("aria-selected", String(i === index)));
  };

  const watch = EditorView.updateListener.of((u) => {
    if (!u.docChanged && !u.selectionSet) return;
    const head = u.state.selection.main.head;
    const line = u.state.doc.lineAt(head);
    const onSlash = u.state.selection.main.empty && line.text === "/" && head === line.to;
    if (menu && !(onSlash && menu.slash === line.from)) closeMenu();
    const typed = u.transactions.some((t) => t.isUserEvent("input.type"));
    if (!menu && onSlash && typed && choices.length) open(u.view, head, line.from);
  });

  function open(view, head, slash) {
    const el = document.createElement("div");
    el.className = "slash-menu";
    el.setAttribute("role", "listbox");
    el.setAttribute("aria-label", "Insérer un bloc");
    choices.forEach((d) => {
      const b = document.createElement("button");
      b.type = "button";
      b.setAttribute("role", "option");
      b.textContent = d.label;
      b.addEventListener("mousedown", (e) => e.preventDefault());
      b.addEventListener("click", () => choose(view, d));
      el.append(b);
    });
    document.body.append(el);
    const c = view.coordsAtPos(head);
    if (c) {
      // Below the line, or above it when the window (or the phone's
      // keyboard) leaves no room.
      const visible = window.visualViewport?.height ?? window.innerHeight;
      const height = el.offsetHeight;
      el.style.left = `${Math.max(8, Math.min(c.left, window.innerWidth - el.offsetWidth - 8))}px`;
      el.style.top = `${c.bottom + 4 + height > visible ? Math.max(8, c.top - 4 - height) : c.bottom + 4}px`;
    }
    menu = { el, slash };
    index = 0;
    highlight();
  }

  const keys = Prec.highest(keymap.of([
    { key: "ArrowDown", run: () => (menu ? ((index = (index + 1) % choices.length), highlight(), true) : false) },
    { key: "ArrowUp", run: () => (menu ? ((index = (index + choices.length - 1) % choices.length), highlight(), true) : false) },
    { key: "Enter", run: (view) => (menu ? (choose(view, choices[index]), true) : false) },
    { key: "Escape", run: () => (menu ? (closeMenu(), true) : false) },
  ]));
  const blur = EditorView.domEventHandlers({ blur: () => setTimeout(closeMenu, 150) });
  return [watch, keys, blur];
}
