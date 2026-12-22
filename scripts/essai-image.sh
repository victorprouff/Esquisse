#!/usr/bin/env bash
# Essai de bout en bout de l'image Docker d'Esquisse (étape 6.4).
#
# Construit l'image, affiche sa taille, puis la lance contre une copie du
# site de test et un dépôt « distant » nu, tous deux locaux : santé, page de
# connexion, publication puis annulation par HTTP, utilisateur non root,
# aucun mot de passe dans le journal. A besoin du réseau (images de base,
# Hugo) ; jamais lancé par `cargo test`.
#
#   scripts/essai-image.sh            # construit puis essaie
#   SANS_CONSTRUCTION=1 scripts/essai-image.sh   # essaie l'image existante
set -euo pipefail

cd "$(dirname "$0")/.."
IMAGE="${IMAGE:-esquisse:essai}"
PORT="${PORT:-8097}"
NOM="esquisse-essai-$$"
DOSSIER="$PWD/target/tmp/essai-image"
MOT_DE_PASSE="essai-image-$(date +%s)"
BASE="http://localhost:$PORT/edition"

etape() { printf '\n== %s\n' "$*"; }
echec() { printf '\nÉCHEC : %s\n' "$*" >&2; docker logs "$NOM" 2>&1 | tail -30 >&2 || true; exit 1; }
nettoyer() {
  docker rm -f "$NOM" >/dev/null 2>&1 || true
  docker volume rm -f "$NOM-donnees" >/dev/null 2>&1 || true
}
trap nettoyer EXIT

if [ -z "${SANS_CONSTRUCTION:-}" ]; then
  etape "Construction de $IMAGE"
  docker build -t "$IMAGE" .
fi

etape "Taille"
# Ce qu'un serveur télécharge : les couches compressées (gzip).
compressee=$(docker save "$IMAGE" | gzip -1 | wc -c)
printf 'à télécharger (couches compressées, approximatif) : %s Mo (objectif : < 100 Mo)\n' \
  "$((compressee / 1000000))"
[ "$compressee" -lt 100000000 ] || echec "image de plus de 100 Mo compressés"

etape "Site de test et dépôt distant"
rm -rf "$DOSSIER"
mkdir -p "$DOSSIER"
cp -r tests/fixtures/site-photo "$DOSSIER/site"
git -C "$DOSSIER/site" init --quiet --initial-branch=main
git -C "$DOSSIER/site" add --all
git -C "$DOSSIER/site" -c user.name=Essai -c user.email=essai@example.fr commit --quiet -m "Site de test"
git clone --quiet --bare "$DOSSIER/site" "$DOSSIER/distant.git"
# Le conteneur écrit dans le dépôt nu avec l'uid 1000.
chmod -R a+rwX "$DOSSIER/distant.git"

etape "Configuration (hash et clé générés par l'image)"
hash=$(printf '%s\n' "$MOT_DE_PASSE" | docker run --rm -i "$IMAGE" hash-password)
secret=$(docker run --rm "$IMAGE" secret)

etape "Démarrage"
docker volume create "$NOM-donnees" >/dev/null
docker run -d --name "$NOM" -p "127.0.0.1:$PORT:8080" \
  -v "$NOM-donnees:/data" \
  -v "$DOSSIER/distant.git:/distant/site.git" \
  -e "CMS_USERS=essai:$hash:Camille Essai:camille@example.fr" \
  -e "CMS_SECRET=$secret" \
  -e "CMS_PUBLIC_URL=$BASE" \
  -e "GIT_REPO=/distant/site.git" \
  -e "SITE_PUBLIC_URL=https://photo.example.fr" \
  "$IMAGE" >/dev/null
for _ in $(seq 1 60); do
  docker exec "$NOM" esquisse health >/dev/null 2>&1 && break
  sleep 1
done
docker exec "$NOM" esquisse health || echec "esquisse health ne répond pas"

etape "Utilisateur non root"
uid=$(docker exec "$NOM" id -u)
[ "$uid" = 1000 ] || echec "le processus tourne avec l'uid $uid"
docker top "$NOM" -eo uid,pid,args | awk 'NR > 1 && $1 == 0 { found = 1 } END { exit !found }' \
  && echec "un processus tourne en root"
echo "uid $uid"

etape "Connexion"
jar="$DOSSIER/cookies"
page=$(curl -fsS -c "$jar" "$BASE/login") || echec "page de connexion"
csrf=$(grep -o 'name="csrf" value="[^"]*"' <<<"$page" | head -1 | sed 's/.*value="//;s/"$//')
code=$(curl -sS -o /dev/null -w '%{http_code}' -b "$jar" -c "$jar" "$BASE/login" \
  --data-urlencode "username=essai" --data-urlencode "password=$MOT_DE_PASSE" --data-urlencode "csrf=$csrf")
[ "$code" = 303 ] || echec "connexion refusée ($code)"

jeton() { curl -fsS -b "$jar" -c "$jar" "$1" | grep -o 'name="csrf" value="[^"]*"' | head -1 | sed 's/.*value="//;s/"$//'; }
# Dernier commit du dépôt distant (pas de `git log | head` : avec pipefail,
# head qui ferme le tube fait échouer git log par intermittence).
dernier_commit() { git --git-dir="$DOSSIER/distant.git" log -1 --format='%an|%s' main; }

etape "Publication"
csrf=$(jeton "$BASE/new/serie")
code=$(curl -sS -o /dev/null -w '%{http_code}' -b "$jar" -c "$jar" "$BASE/new/serie" \
  --data-urlencode "csrf=$csrf" --data-urlencode "f.title=Essai de l'image" --data-urlencode "f.date=2026-12-20")
[ "$code" = 303 ] || echec "création refusée ($code)"
grep -q "^Camille Essai|Camille : nouvelle série « Essai de l'image »" <<<"$(dernier_commit)" \
  || echec "commit absent du dépôt distant : $(dernier_commit)"
dernier_commit

etape "Historique et version de Hugo"
historique=$(curl -fsS -b "$jar" "$BASE/history")
grep -q "Nouvelle série « Essai de l&#39;image »\|Nouvelle série « Essai de l'image »" <<<"$historique" \
  || echec "historique"
docker exec "$NOM" hugo version

etape "Annulation"
confirmation=$(curl -fsS -b "$jar" -c "$jar" "$BASE/history/undo")
csrf=$(grep -o 'name="csrf" value="[^"]*"' <<<"$confirmation" | head -1 | sed 's/.*value="//;s/"$//')
id=$(grep -o 'name="id" value="[^"]*"' <<<"$confirmation" | sed 's/.*value="//;s/"$//')
code=$(curl -sS -o /dev/null -w '%{http_code} %{redirect_url}' -b "$jar" -c "$jar" "$BASE/history/undo" \
  --data-urlencode "csrf=$csrf" --data-urlencode "id=$id")
echo "réponse : $code"; [[ "$code" == "303 "*"ok=undone" ]] || echec "annulation refusée ($code)"
grep -q "^Camille Essai|Camille : annulation de la dernière publication" <<<"$(dernier_commit)" \
  || echec "annulation absente du dépôt distant : $(dernier_commit)"
git --git-dir="$DOSSIER/distant.git" cat-file -e "main:content/series/essai-de-l-image/index.md" 2>/dev/null \
  && echec "la série annulée est toujours là"
dernier_commit

etape "Journal sans secret"
journal=$(docker logs "$NOM" 2>&1)
for s in "$MOT_DE_PASSE" "$secret"; do
  grep -qF "$s" <<<"$journal" && echec "un secret apparaît dans le journal"
done
echo "aucun secret dans $(wc -l <<<"$journal") lignes de journal"

printf '\nImage %s : tout est bon.\n' "$IMAGE"
