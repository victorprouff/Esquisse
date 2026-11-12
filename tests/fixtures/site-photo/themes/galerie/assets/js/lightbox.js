// Visionneuse plein écran, commune à toute la page : toutes les galeries
// ([data-gallery]) et les photos isolées ([data-lightbox]) se suivent dans l'ordre de la page.
// Clavier (← → Début Fin Échap), glisser sur mobile, lien direct (#photo-3), préchargement.
// Sans JavaScript, chaque image reste un lien vers sa version grand format.
const links = [...document.querySelectorAll("[data-gallery] a, a[data-lightbox]")];

if (links.length) {
  const dlg = document.createElement("dialog");
  dlg.className = "lightbox";
  dlg.setAttribute("aria-label", "Visionneuse");
  dlg.innerHTML = `
    <figure>
      <img alt="">
      <figcaption>
        <span class="lb-count"></span>
        <strong class="lb-title"></strong>
        <span class="lb-caption"></span>
        <span class="lb-exif"></span>
      </figcaption>
    </figure>
    <button class="lb-btn lb-prev" type="button" aria-label="Photo précédente">‹</button>
    <button class="lb-btn lb-next" type="button" aria-label="Photo suivante">›</button>
    <button class="lb-btn lb-close" type="button" aria-label="Fermer">×</button>`;
  document.body.append(dlg);

  const img = dlg.querySelector("img");
  const $ = (s) => dlg.querySelector(s);
  const single = links.length === 1;
  let index = 0;

  if (single) dlg.classList.add("lb-single");

  const preload = (i) => {
    const a = links[(i + links.length) % links.length];
    if (a) new Image().src = a.href;
  };

  const show = (i) => {
    index = (i + links.length) % links.length;
    const a = links[index];
    img.classList.add("loading");
    img.onload = () => img.classList.remove("loading");
    img.src = a.href;
    img.width = a.dataset.w;
    img.height = a.dataset.h;
    img.alt = a.querySelector("img")?.alt || "";
    $(".lb-count").textContent = single ? "" : `${index + 1} / ${links.length}`;
    $(".lb-title").textContent = a.dataset.title || "";
    $(".lb-caption").textContent = a.dataset.caption || "";
    $(".lb-exif").textContent = a.dataset.exif || "";
    history.replaceState(null, "", `#photo-${index + 1}`);
    preload(index + 1);
    preload(index - 1);
  };

  const open = (i) => {
    show(i);
    if (!dlg.open) dlg.showModal();
    document.documentElement.style.overflow = "hidden";
  };

  const close = () => dlg.open && dlg.close();

  dlg.addEventListener("close", () => {
    document.documentElement.style.overflow = "";
    history.replaceState(null, "", location.pathname + location.search);
    // Revenir sur l'image regardée
    links[index]?.focus({ preventScroll: true });
    links[index]?.scrollIntoView({ block: "nearest" });
  });

  links.forEach((a, i) =>
    a.addEventListener("click", (e) => {
      if (e.metaKey || e.ctrlKey || e.shiftKey) return; // ouverture dans un onglet
      e.preventDefault();
      open(i);
    })
  );

  $(".lb-prev").addEventListener("click", () => show(index - 1));
  $(".lb-next").addEventListener("click", () => show(index + 1));
  $(".lb-close").addEventListener("click", close);

  // Clic sur le fond (hors image et boutons) : fermer
  dlg.addEventListener("click", (e) => {
    if (e.target === dlg || e.target.tagName === "FIGURE") close();
  });

  document.addEventListener("keydown", (e) => {
    if (!dlg.open || single) return;
    if (e.key === "ArrowRight") show(index + 1);
    else if (e.key === "ArrowLeft") show(index - 1);
    else if (e.key === "Home") show(0);
    else if (e.key === "End") show(links.length - 1);
  });

  // Glisser horizontalement sur mobile
  let x0 = null, y0 = null;
  img.addEventListener("pointerdown", (e) => { x0 = e.clientX; y0 = e.clientY; });
  img.addEventListener("pointerup", (e) => {
    if (x0 === null || single) return;
    const dx = e.clientX - x0, dy = e.clientY - y0;
    if (Math.abs(dx) > 50 && Math.abs(dx) > Math.abs(dy)) show(index + (dx < 0 ? 1 : -1));
    x0 = null;
  });

  // Lien direct : /series/renards/#photo-3
  const m = location.hash.match(/^#photo-(\d+)$/);
  if (m && links[m[1] - 1]) open(m[1] - 1);
}
