// The entry's photos, as the page's photo manager (templates/photos.html,
// static/photos.js) shows them: published ones in order, pending ones,
// then the folder's unlisted ones. Read again on each `esquisse:photos`
// event (a photo sent, moved or removed).

/** { available, photos: [{ src, thumb, title, pending, listed }] } */
export function readCatalog(root = document) {
  const section = root.querySelector("section#photos");
  if (!section) return { available: false, photos: [] };
  const photos = [];
  for (const card of section.querySelectorAll(".photo-card[data-src]")) {
    const src = card.dataset.src;
    if (photos.some((p) => p.src === src)) continue;
    const img = card.querySelector("img");
    const title = card.querySelector('input[name="ph.title"]')?.value ?? "";
    photos.push({
      src,
      thumb: img?.getAttribute("src") ?? null,
      title,
      pending: card.classList.contains("is-pending"),
      listed: !card.classList.contains("is-unlisted"),
    });
  }
  return { available: true, photos };
}
