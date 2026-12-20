// Runs inside the preview pages (sandboxed frame): tells Esquisse where the
// page is scrolled, and goes back there after a refresh (`?esq-y=…`).
(function () {
  "use strict";
  var match = /[?&]esq-y=(\d+)/.exec(location.search);
  if (match) {
    var y = parseInt(match[1], 10);
    var restore = function () { window.scrollTo(0, y); };
    restore();
    document.addEventListener("DOMContentLoaded", restore);
    window.addEventListener("load", restore);
  }
  if (window.parent === window) {
    return;
  }
  var timer = null;
  window.addEventListener("scroll", function () {
    clearTimeout(timer);
    timer = setTimeout(function () {
      window.parent.postMessage(
        { esquissePreview: true, path: location.pathname, y: Math.round(window.scrollY) },
        "*"
      );
    }, 120);
  }, { passive: true });
})();
