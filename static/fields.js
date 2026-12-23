// Lists (« Mots-clés ») as labels above a small input (optional: without
// this script, the list stays a text area, one item per line).
//
// The text area stays in the form, hidden, and holds what is sent. Until
// the page is saved, the labels show what changes: added in green, removed
// greyed out (a click brings it back). `data-saved` is the published list.
(function () {
  "use strict";

  function lines(text) {
    return text.split(/\r?\n/).map(function (l) { return l.trim(); }).filter(Boolean);
  }

  function make(tag, cls, text) {
    var e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text) e.textContent = text;
    return e;
  }

  function enhance(area) {
    var label = document.querySelector('label[for="' + area.id + '"]');
    var name = label ? label.firstChild.textContent.trim() : "Liste";
    var isTags = area.name === "f.tags";
    var readonly = area.readOnly;

    // Saved items first (removed ones included), then the added ones.
    var current = lines(area.value);
    var items = lines(area.getAttribute("data-saved") || "").map(function (value) {
      var at = current.indexOf(value);
      if (at >= 0) current.splice(at, 1);
      return { value: value, saved: true, removed: at < 0 };
    });
    current.forEach(function (value) { items.push({ value: value, saved: false, removed: false }); });

    var box = make("div", "tags");
    var list = make("ul", "tags-list");
    var input = make("input", "tags-input");
    input.type = "text";
    input.id = area.id + "-ajout";
    input.placeholder = "Ajouter, puis Entrée";
    input.autocomplete = "off";
    input.setAttribute("enterkeyhint", "enter");
    box.appendChild(list);
    if (!readonly) box.appendChild(input);

    function button(cls, text, title, action) {
      var b = make("button", cls, text);
      b.type = "button";
      b.title = title;
      b.setAttribute("aria-label", title);
      b.addEventListener("click", function () {
        action();
        changed();
        // The clicked button is gone. Not on a phone: the keyboard would open.
        if (window.matchMedia("(hover: hover)").matches) input.focus({ preventScroll: true });
      });
      return b;
    }

    function render() {
      list.textContent = "";
      items.forEach(function (item) {
        var text = (isTags ? "#" : "") + item.value;
        var li = make("li");
        if (item.removed) {
          li.appendChild(button("tag is-removed", text, "Annuler la suppression de " + text, function () {
            item.removed = false;
          }));
        } else {
          var tag = make("span", "tag" + (item.saved ? "" : " is-added"), text);
          if (!item.saved) tag.title = "Ajouté, pas encore enregistré";
          if (!readonly) {
            tag.appendChild(button("tag-remove", "×", (item.saved ? "Supprimer " : "Ne pas ajouter ") + text, function () {
              if (item.saved) item.removed = true;
              else items.splice(items.indexOf(item), 1);
            }));
          }
          li.appendChild(tag);
        }
        list.appendChild(li);
      });
      list.hidden = items.length === 0;
    }

    // Same event as typing in the text area: the preview follows.
    function changed() {
      area.value = items.filter(function (i) { return !i.removed; })
        .map(function (i) { return i.value; }).join("\n");
      render();
      area.dispatchEvent(new Event("input", { bubbles: true }));
    }

    function add() {
      var values = input.value.split(isTags ? "," : "\n").map(function (v) {
        return (isTags ? v.trim().replace(/^#+/, "") : v).trim();
      }).filter(Boolean);
      input.value = "";
      if (!values.length) return;
      values.forEach(function (value) {
        var known = items.filter(function (i) { return i.value === value; })[0];
        if (known) known.removed = false;
        else items.push({ value: value, saved: false, removed: false });
      });
      changed();
    }

    input.addEventListener("keydown", function (e) {
      if (e.isComposing) return;
      if (e.key === "Enter") {
        e.preventDefault();
        add();
      }
    });
    // A comma too; read from the text, as phone keyboards send no key.
    input.addEventListener("input", function () {
      if (isTags && input.value.indexOf(",") >= 0) add();
    });
    // A click on a label must not first leave the input: that would add its
    // text, redraw the labels, and lose the click.
    list.addEventListener("mousedown", function (e) { e.preventDefault(); });
    // Nothing typed is lost: leaving the input, or saving, adds it.
    input.addEventListener("change", add);
    if (area.form) area.form.addEventListener("submit", add);

    // « Un mot-clé par ligne. » is about the text area.
    var hint = area.parentNode.querySelector(".hint");
    if (hint) {
      hint.textContent = hint.textContent.replace(/^[^.]*\spar ligne\s*\.\s*/i, "");
      hint.hidden = !hint.textContent;
    }

    render();
    area.hidden = true;
    // A hidden required field would block the form without a message; the
    // server checks it.
    area.required = false;
    area.after(box);
    if (readonly) list.setAttribute("aria-label", name);
    else if (label) label.htmlFor = input.id;
  }

  document.querySelectorAll("textarea[data-saved]").forEach(enhance);
})();
