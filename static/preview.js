// Preview panel of the edit page (optional: without this script, the
// "Aperçu" button opens the compiled page in a new tab).
//
// On a wide screen the page is split in two: the form on the left, the page
// compiled by Hugo on the right, refreshed 1.5 s after the last change and
// kept at the same scroll position. On a phone the preview takes the whole
// screen, with "Retour à l'édition" at the bottom; it is not refreshed while
// typing (battery, mobile data).
(function () {
  "use strict";
  var form = document.getElementById("edit-form");
  var button = document.getElementById("preview-button");
  var panel = document.getElementById("preview-panel");
  if (!form || !button || !panel || !window.fetch) return;

  var frame = panel.querySelector("iframe");
  var status = panel.querySelector("[data-preview-status]");
  var errorBox = panel.querySelector("[data-preview-error]");
  var warningList = panel.querySelector("[data-preview-warnings]");
  var close = panel.querySelector("[data-preview-close]");
  var action = button.getAttribute("formaction");
  var wide = window.matchMedia("(min-width: 1000px)");
  var STORE = "esquisse-apercu";
  var DELAY = 1500;

  var open = false;
  var timer = null;
  var running = false;
  var again = false;
  var scroll = { path: null, y: 0 };

  function remember(value) {
    try { window.localStorage.setItem(STORE, value ? "1" : "0"); } catch (e) { /* private mode */ }
  }

  function wanted() {
    try { return window.localStorage.getItem(STORE) === "1"; } catch (e) { return false; }
  }

  function setStatus(text) {
    status.textContent = text;
  }

  function showError(message) {
    errorBox.textContent = message;
    errorBox.hidden = !message;
  }

  function showWarnings(list) {
    warningList.textContent = "";
    (list || []).forEach(function (w) {
      var li = document.createElement("li");
      li.textContent = w;
      warningList.appendChild(li);
    });
    warningList.hidden = !list || list.length === 0;
  }

  function body() {
    var params = new URLSearchParams();
    new FormData(form).forEach(function (value, key) {
      if (typeof value === "string" && key !== "action") params.append(key, value);
    });
    return params;
  }

  function load(url) {
    var path = url.split("?")[0];
    var target = url;
    if (scroll.path === path && scroll.y > 0) {
      target += (url.indexOf("?") < 0 ? "?" : "&") + "esq-y=" + scroll.y;
    }
    frame.src = target;
  }

  function build() {
    if (running) { again = true; return; }
    running = true;
    again = false;
    setStatus("Mise à jour de l'aperçu…");
    panel.classList.add("is-busy");
    fetch(action, {
      method: "POST",
      credentials: "same-origin",
      headers: { "Accept": "application/json" },
      body: body()
    }).then(function (resp) {
      return resp.json().catch(function () {
        return { ok: false, error: "Réponse inattendue du serveur (erreur " + resp.status + ")." };
      });
    }).then(function (data) {
      if (data.ok) {
        showError("");
        showWarnings(data.warnings);
        load(data.url);
        setStatus("Aperçu à jour");
      } else if (!data.superseded) {
        // The last good version stays visible under the message.
        showError(data.error || "L'aperçu n'a pas pu être construit.");
        setStatus("Aperçu non mis à jour");
      }
    }).catch(function () {
      showError("Connexion perdue : l'aperçu n'a pas pu être mis à jour.");
      setStatus("Aperçu non mis à jour");
    }).then(function () {
      running = false;
      panel.classList.remove("is-busy");
      if (again && open) build();
    });
  }

  function schedule(delay) {
    if (!open || !wide.matches) return;
    clearTimeout(timer);
    timer = setTimeout(build, delay);
  }

  function labels() {
    button.textContent = open && wide.matches ? "Fermer l'aperçu" : "Aperçu";
    close.textContent = wide.matches ? "Fermer l'aperçu" : "Retour à l'édition";
  }

  function openPanel() {
    open = true;
    panel.hidden = false;
    document.body.classList.add("preview-open");
    button.setAttribute("aria-expanded", "true");
    labels();
    if (wide.matches) remember(true);
    build();
    if (!wide.matches) close.focus();
  }

  function closePanel() {
    open = false;
    clearTimeout(timer);
    panel.hidden = true;
    document.body.classList.remove("preview-open");
    button.setAttribute("aria-expanded", "false");
    labels();
    if (wide.matches) remember(false);
    button.focus();
  }

  button.setAttribute("aria-controls", "preview-panel");
  button.setAttribute("aria-expanded", "false");
  button.addEventListener("click", function (e) {
    e.preventDefault();
    if (open) closePanel(); else openPanel();
  });
  close.addEventListener("click", closePanel);
  document.addEventListener("keydown", function (e) {
    if (e.key === "Escape" && open && !wide.matches) closePanel();
  });

  form.addEventListener("input", function () { schedule(DELAY); });
  form.addEventListener("change", function () { schedule(DELAY); });
  // Photo added, moved or removed by the photo manager: refresh at once.
  document.addEventListener("esquisse:photos", function () { schedule(50); });

  window.addEventListener("message", function (e) {
    if (e.source !== frame.contentWindow || !e.data || !e.data.esquissePreview) return;
    scroll = { path: String(e.data.path), y: Number(e.data.y) || 0 };
  });

  wide.addEventListener("change", labels);

  if (wide.matches && wanted()) openPanel();
})();
