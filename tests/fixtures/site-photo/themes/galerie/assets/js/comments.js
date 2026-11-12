// Commentaires du fédivers : récupère les réponses publiques au pouet d'annonce
// via l'API publique Mastodon, uniquement quand le visiteur le demande.
const section = document.querySelector(".comments[data-id]");

const esc = (s) =>
  String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

// Ne garde que les balises inoffensives du HTML renvoyé par Mastodon
function sanitize(html) {
  const tpl = document.createElement("template");
  tpl.innerHTML = html;
  const allowed = new Set(["P", "BR", "A", "SPAN", "EM", "STRONG"]);
  tpl.content.querySelectorAll("*").forEach((el) => {
    if (!allowed.has(el.tagName)) { el.replaceWith(...el.childNodes); return; }
    [...el.attributes].forEach((at) => {
      if (!(el.tagName === "A" && at.name === "href" && /^https?:/i.test(at.value))) el.removeAttribute(at.name);
    });
    if (el.tagName === "A") { el.rel = "nofollow noopener ugc"; el.target = "_blank"; }
  });
  return tpl.innerHTML;
}

if (section) {
  const { host, id } = section.dataset;
  const list = section.querySelector(".comment-list");
  const btn = section.querySelector("[data-load-comments]");

  btn.addEventListener("click", async () => {
    btn.disabled = true;
    btn.textContent = "Chargement…";
    try {
      const r = await fetch(`https://${host}/api/v1/statuses/${encodeURIComponent(id)}/context`);
      if (!r.ok) throw new Error(r.status);
      const { descendants } = await r.json();
      const visible = descendants.filter((s) => ["public", "unlisted"].includes(s.visibility));
      if (!visible.length) {
        list.innerHTML = "<li>Pas encore de réaction. Soyez la première personne à répondre !</li>";
      } else {
        list.innerHTML = visible
          .map((s) => {
            const a = s.account;
            const isReply = s.in_reply_to_id && s.in_reply_to_id !== id;
            const date = new Date(s.created_at).toLocaleDateString("fr-FR", { dateStyle: "medium" });
            return `<li class="comment${isReply ? " reply" : ""}">
              <img class="avatar" src="${esc(a.avatar_static)}" alt="" loading="lazy" width="44" height="44">
              <div class="who"><a href="${esc(a.url)}" rel="nofollow noopener ugc">${esc(a.display_name || a.username)}</a>
                @${esc(a.acct)} · <a href="${esc(s.url)}" rel="nofollow noopener ugc">${date}</a></div>
              <div class="body">${sanitize(s.content)}</div>
            </li>`;
          })
          .join("");
      }
      btn.remove();
    } catch (e) {
      btn.disabled = false;
      btn.textContent = "Réessayer";
      list.innerHTML = "<li>Impossible de charger les réactions pour le moment.</li>";
    }
  });
}
