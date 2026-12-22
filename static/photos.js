/* Esquisse — gestionnaire de photos (amélioration progressive).
   Sans ce script, tout fonctionne par simples formulaires. Avec lui :
   envoi photo par photo avec progression et relance, glisser-déposer de
   fichiers, réordonnancement à la souris ou au doigt, actions sans
   rechargement. Aucune dépendance. */
(function () {
  "use strict";
  var section = document.getElementById("photos");
  if (!section || !section.querySelector("[data-photo-list]")) return;
  document.documentElement.classList.add("js");

  var list = section.querySelector("[data-photo-list]");
  var input = section.querySelector("#photo-input");
  var progress = section.querySelector("[data-upload-progress]");
  var coverInput = section.querySelector("[data-cover-input]");
  var uploadUrl = section.getAttribute("data-upload-url");
  var csrf = section.getAttribute("data-csrf");
  var form = section.closest("form");
  var editUrl = form ? form.getAttribute("action") : "";
  var queue = [];
  var busy = false;

  /* Date proposée d'après les photos (brouillons dont la date vaut « exif »). */
  var dateField = section.getAttribute("data-exif-field")
    ? document.getElementById(section.getAttribute("data-exif-field"))
    : null;
  var dateTouched = false;
  if (dateField) {
    dateField.addEventListener("input", function () { dateTouched = true; });
  }
  var MONTHS = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet",
    "août", "septembre", "octobre", "novembre", "décembre"];
  function proposeDate(taken) {
    if (!dateField || dateTouched || !taken) return;
    if (dateField.value && taken >= dateField.value) return;
    dateField.value = taken;
    var hint = dateField.parentNode.querySelector("[data-exif-hint]");
    if (!hint) {
      hint = document.createElement("p");
      hint.className = "hint";
      hint.setAttribute("data-exif-hint", "");
      dateField.insertAdjacentElement("afterend", hint);
    }
    var p = taken.split("-");
    var day = p[2] === "01" ? "1er" : String(parseInt(p[2], 10));
    hint.textContent = "Date proposée d'après vos photos : prise de vue la plus ancienne, le "
      + day + " " + MONTHS[parseInt(p[1], 10) - 1] + " " + p[0] + ". Modifiez-la si besoin.";
  }

  function refresh() {
    // The preview panel (preview.js) refreshes itself on this event.
    document.dispatchEvent(new CustomEvent("esquisse:photos"));
    var cards = list.querySelectorAll(".photo-card");
    var count = section.querySelector("[data-photo-count]");
    if (count) count.textContent = String(cards.length);
    var empty = section.querySelector("[data-photo-empty]");
    if (empty) empty.hidden = cards.length > 0;
    var cover = coverInput ? coverInput.value : "";
    cards.forEach(function (card) {
      var isCover = card.getAttribute("data-src") === cover;
      card.classList.toggle("is-cover", isCover);
      var badge = card.querySelector("[data-cover-badge]");
      if (badge) badge.hidden = !isCover;
    });
  }

  function button(label, action, cls, aria) {
    var b = document.createElement("button");
    b.type = "button";
    b.className = cls;
    b.textContent = label;
    b.setAttribute("data-photo-action", action);
    if (aria) b.setAttribute("aria-label", aria);
    return b;
  }

  function hidden(name, value) {
    var i = document.createElement("input");
    i.type = "hidden";
    i.name = name;
    i.value = value;
    return i;
  }

  function addHandle(card) {
    if (card.querySelector(".drag-handle")) return;
    var actions = card.querySelector(".photo-actions");
    if (!actions) return;
    var h = button("⠿", "drag", "icon-button drag-handle", "Déplacer (glisser)");
    h.title = "Glisser pour déplacer";
    actions.insertBefore(h, actions.firstChild);
  }

  /* Card for a photo just uploaded (pending until saved). */
  function newCard(name, thumb) {
    var li = document.createElement("li");
    li.className = "photo-card is-pending";
    li.setAttribute("data-src", name);
    var img = document.createElement("img");
    img.src = thumb;
    img.alt = "";
    li.appendChild(img);
    var badges = document.createElement("span");
    badges.className = "photo-badges";
    var cover = document.createElement("span");
    cover.className = "badge badge-cover";
    cover.setAttribute("data-cover-badge", "");
    cover.textContent = "Couverture";
    cover.hidden = true;
    var pend = document.createElement("span");
    pend.className = "badge badge-draft";
    pend.textContent = "À enregistrer";
    badges.appendChild(cover);
    badges.appendChild(pend);
    li.appendChild(badges);
    li.appendChild(hidden("ph.src", name));
    li.appendChild(hidden("ph.pending", "1"));
    var details = document.createElement("details");
    details.className = "photo-details";
    var summary = document.createElement("summary");
    summary.textContent = name;
    details.appendChild(summary);
    [["Titre", "ph.title"], ["Légende", "ph.caption"]].forEach(function (f) {
      var label = document.createElement("label");
      label.className = "photo-field";
      label.textContent = f[0];
      var field = document.createElement("input");
      field.type = "text";
      field.name = f[1];
      label.appendChild(field);
      details.appendChild(label);
    });
    li.appendChild(details);
    var actions = document.createElement("div");
    actions.className = "photo-actions";
    actions.appendChild(button("↑", "up", "icon-button", "Monter"));
    actions.appendChild(button("↓", "down", "icon-button", "Descendre"));
    actions.appendChild(button("Couverture", "cover", "small-button"));
    actions.appendChild(button("Retirer", "remove", "small-button danger-text"));
    li.appendChild(actions);
    addHandle(li);
    return li;
  }

  /* ------------------------------------------------------------ Envoi */
  function pump() {
    if (busy || queue.length === 0) return;
    busy = true;
    var job = queue.shift();
    var xhr = new XMLHttpRequest();
    xhr.open("POST", uploadUrl);
    xhr.setRequestHeader("X-CSRF-Token", csrf);
    xhr.setRequestHeader("Accept", "application/json");
    xhr.upload.onprogress = function (e) {
      if (e.lengthComputable) job.bar.value = e.loaded / e.total;
    };
    function fail(message) {
      if (job.done) { job.done(null); job.done = null; }
      job.bar.remove();
      job.status.textContent = message;
      job.status.className = "upload-error";
      var retry = document.createElement("button");
      retry.type = "button";
      retry.className = "small-button";
      retry.textContent = "Réessayer";
      retry.addEventListener("click", function () {
        retry.remove();
        job.status.textContent = "";
        job.status.className = "";
        job.bar = document.createElement("progress");
        job.bar.max = 1;
        job.row.insertBefore(job.bar, job.status);
        queue.push(job);
        pump();
      });
      job.row.appendChild(retry);
    }
    xhr.onload = function () {
      var data = null;
      try { data = JSON.parse(xhr.responseText); } catch (e) { data = null; }
      if (data && data.ok) {
        list.appendChild(newCard(data.name, data.thumb));
        proposeDate(data.taken);
        job.row.remove();
        refresh();
        if (job.done) job.done(data.name);
      } else {
        fail(data && data.error ? data.error : "Envoi impossible (erreur " + xhr.status + ").");
      }
      busy = false;
      pump();
    };
    xhr.onerror = function () {
      fail("Connexion perdue : la photo n'est pas arrivée.");
      busy = false;
      pump();
    };
    var body = new FormData();
    body.append("photo", job.file, job.file.name);
    xhr.send(body);
  }

  /* Returns a promise of the names given to the photos (null for a photo
     that did not arrive; « Réessayer » stays offered under the list). */
  function enqueue(files) {
    var done = [];
    Array.prototype.forEach.call(files, function (file) {
      var row = document.createElement("li");
      var name = document.createElement("span");
      name.textContent = file.name;
      var bar = document.createElement("progress");
      bar.max = 1;
      bar.value = 0;
      var status = document.createElement("span");
      row.appendChild(name);
      row.appendChild(bar);
      row.appendChild(status);
      progress.appendChild(row);
      var job = { file: file, row: row, bar: bar, status: status };
      done.push(new Promise(function (resolve) { job.done = resolve; }));
      queue.push(job);
    });
    pump();
    return Promise.all(done);
  }

  /* For the text editor (editor.js): photos sent from its « Photo » and
     « Galerie » blocks take the same path, and join this list. */
  window.EsquissePhotos = { upload: enqueue };

  if (input) {
    input.addEventListener("change", function () {
      enqueue(input.files);
      input.value = "";
    });
  }
  ["dragenter", "dragover"].forEach(function (type) {
    section.addEventListener(type, function (e) {
      if (e.dataTransfer && Array.prototype.indexOf.call(e.dataTransfer.types, "Files") >= 0) {
        e.preventDefault();
        section.classList.add("is-dragover");
      }
    });
  });
  ["dragleave", "drop"].forEach(function (type) {
    section.addEventListener(type, function () { section.classList.remove("is-dragover"); });
  });
  section.addEventListener("drop", function (e) {
    if (e.dataTransfer && e.dataTransfer.files.length) {
      e.preventDefault();
      enqueue(e.dataTransfer.files);
    }
  });

  /* Whether a shortcode of the text names this file (rough check: the
     server checks precisely when the script is not there). */
  function citedInText(src) {
    var text = document.getElementById("body");
    if (!text) return false;
    var tags = text.value.match(/\{\{[<%][\s\S]*?[>%]\}\}/g) || [];
    return tags.some(function (t) { return t.indexOf(src) >= 0 && !/^\{\{[<%]\s*\/\*/.test(t); });
  }

  /* ------------------------------------------------------------ Actions */
  list.addEventListener("click", function (e) {
    var b = e.target.closest("[data-photo-action]");
    if (!b || !list.contains(b)) return;
    var card = b.closest(".photo-card");
    var action = b.getAttribute("data-photo-action");
    if (action === "drag") { e.preventDefault(); return; }
    e.preventDefault();
    var src = card.getAttribute("data-src");
    if (action === "up" && card.previousElementSibling) {
      list.insertBefore(card, card.previousElementSibling);
    } else if (action === "down" && card.nextElementSibling) {
      list.insertBefore(card.nextElementSibling, card);
    } else if (action === "cover") {
      coverInput.value = src;
    } else if (action === "remove") {
      if (citedInText(src) && !window.confirm("La photo « " + src
          + " » est aussi placée dans le texte. Si vous la retirez, elle disparaîtra aussi "
          + "de cet endroit de la page. La retirer quand même ?")) {
        return;
      }
      if (coverInput.value === src) coverInput.value = "";
      if (card.classList.contains("is-pending")) {
        // A pending photo also leaves the server's waiting area.
        var body = new URLSearchParams();
        body.append("csrf", csrf);
        body.append("action", "ph-remove-anyway:" + src);
        fetch(editUrl, { method: "POST", body: body, credentials: "same-origin" });
      }
      card.remove();
    }
    if (action === "up" || action === "down") b.focus();
    refresh();
  });

  /* Réordonner en glissant la poignée (souris ou doigt). */
  var dragging = null;
  list.addEventListener("pointerdown", function (e) {
    var handle = e.target.closest(".drag-handle");
    if (!handle) return;
    e.preventDefault();
    dragging = handle.closest(".photo-card");
    dragging.classList.add("is-dragging");
    try { handle.setPointerCapture(e.pointerId); } catch (err) { /* capture is optional */ }
  });
  list.addEventListener("pointermove", function (e) {
    if (!dragging) return;
    var under = document.elementFromPoint(e.clientX, e.clientY);
    var target = under && under.closest(".photo-card");
    if (!target || target === dragging || !list.contains(target)) return;
    var rect = target.getBoundingClientRect();
    var after = (e.clientY - rect.top) > rect.height / 2 || (e.clientX - rect.left) > rect.width / 2;
    list.insertBefore(dragging, after ? target.nextElementSibling : target);
  });
  function stop() {
    if (!dragging) return;
    dragging.classList.remove("is-dragging");
    dragging = null;
    refresh();
  }
  list.addEventListener("pointerup", stop);
  list.addEventListener("pointercancel", stop);

  list.querySelectorAll(".photo-card").forEach(addHandle);
  refresh();
})();
