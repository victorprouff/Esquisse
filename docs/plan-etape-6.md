# Plan détaillé — étape 6 : finitions

Objectif : **qu'Esquisse puisse être installé et utilisé sans moi.** Michel peut voir ce qui a été publié et annuler une erreur ; chaque problème est expliqué en français simple, avec quoi faire ; un technicien installe l'outil sur Dokploy en suivant une seule page de documentation.

Quatre chantiers, repris du cadrage (feuille de route, point 6) : **historique et annulation**, **messages d'erreur clairs**, **image Docker publiée**, **documentation d'installation**.

Même méthode que les étapes précédentes : chaque sous-étape = tests d'abord, puis code, `fmt` + `clippy` + `test`, un commit, `PROGRESS.md` à jour. Branche `dev/etape-6`, créée depuis `main` une fois `dev/etapes-4-5` fusionnée (sinon depuis `dev/etapes-4-5`, à rebaser par Victor). `CLAUDE.md` mis à jour au début de l'étape (branche, ce plan, commandes Docker).

---

## 6.1 Historique (lecture)

Ce que le cadrage demande : « un historique simple (date, auteur, quoi) […]. Le détail Git n'est jamais montré. »

- **Bibliothèque** (module `history`) : les dernières publications, lues dans le clone par `git log` (une seule commande, format fixe, délai maximal comme toute commande Git) : date, nom de l'auteur, message, fichiers touchés avec leur état (ajouté, modifié, supprimé). Les fichiers sont rattachés aux **entrées du contrat** (série, page, page unique) ; une photo compte pour son entrée. Une publication qui touche des fichiers hors des dossiers du contrat (thème, configuration) est marquée **« faite en dehors d'Esquisse »**.
- **Page « Historique »** (`/history`), liée depuis la liste des contenus :
  - une ligne par publication, la plus récente en haut : « **Michel** · aujourd'hui à 14 h 32 · nouvelle série « Printemps » » ; le prénom en tête du message (« Michel : ») n'est pas répété ;
  - dates en clair : « aujourd'hui », « hier », « le 12 décembre », l'année seulement si ce n'est pas l'année en cours (heure locale du serveur, `TZ`) ;
  - les entrées touchées, en liens vers leur formulaire si elles existent encore, avec le nombre de photos ajoutées ou retirées (« 3 photos ajoutées ») ;
  - 30 publications par page, « Plus ancien » ensuite ; jamais de hash, de nom de fichier technique ni de diff ;
  - une publication **enregistrée mais pas encore envoyée** (push échoué) est signalée « pas encore en ligne ».
- **Historique d'une entrée** : lien « Historique de cette série » dans le formulaire, vers la même page filtrée (`/history?entry=serie/printemps`, `git log -- <dossier>`).
- **Sans JavaScript**, comme toutes les pages.
- **Tests** : historique du site de test après des enregistrements (ordre, auteur, date, message, entrées) ; création, modification de photos, suppression ; commit hors Esquisse (fichier du thème) marqué comme tel ; filtre par entrée ; entrée supprimée = plus de lien ; pagination ; aucun hash dans la page ; nom d'auteur avec caractères HTML échappé.

## 6.2 Annuler la dernière publication

- **Bouton « Annuler cette publication »** sur la ligne la plus récente de l'historique seulement (le cadrage limite la v1 à la dernière publication).
- **Page de confirmation** qui dit ce qui va se passer, en clair, d'après le contenu de la publication :
  - « La série « Printemps » sera supprimée du site » (publication = création) ;
  - « La série « Printemps » sera rétablie, avec ses 12 photos » (publication = suppression) ;
  - « La série « Printemps » reviendra à sa version du 12 décembre à 14 h 32 ; les 3 photos ajoutées seront retirées » (modification).
- **Effet** : une **nouvelle publication** qui défait la précédente (`git revert --no-edit` puis message réécrit), jamais de réécriture d'historique. Auteur = la personne connectée. Message : `Michel : annulation de la dernière publication (nouvelle série « Printemps »)`. Elle apparaît dans l'historique et peut à son tour être annulée (ce qui rétablit).
- **Garde-fous**, vérifiés dans la transaction, après le `pull` :
  - la dernière publication est toujours celle affichée sur la page de confirmation (sinon : « Quelqu'un a publié entre-temps : voici l'historique à jour ») ;
  - elle ne touche **que des dossiers déclarés par le contrat** (règle impérative 2) ; sinon pas de bouton : « Cette modification a été faite en dehors d'Esquisse » ;
  - ce n'est pas une fusion de branches (même message) ;
  - aucune entrée touchée n'est **en cours de modification par quelqu'un d'autre** (verrou, même expiré) : « Michel modifie cette série : attendez qu'il ait fini » ;
  - échec du push : même traitement qu'un enregistrement (rien n'est perdu, message, nouvelle tentative possible).
- **Formulaire ouvert sur une entrée annulée** par soi-même dans un autre onglet : la détection de conflit existante (`base_hash`) s'applique, la saisie est gardée.
- **Photos en attente** d'une entrée supprimée par l'annulation : effacées avec elle (même nettoyage qu'une suppression).
- **Tests** : annuler une modification de titre = fichier identique **à l'octet près** à l'état précédent ; annuler une création (dossier et photos retirés) ; annuler une suppression (dossier rétabli, photos comprises) ; annuler l'annulation ; refus si une autre publication est arrivée entre-temps, si la publication touche le thème, si l'entrée est verrouillée par un autre ; push refusé ; CSRF exigé ; message et auteur du commit sur le dépôt distant.

## 6.3 Messages d'erreur clairs

Règle pour chaque message : **ce qui s'est passé · si le travail est en sécurité · quoi faire**. La sortie brute de Git ou de Hugo n'apparaît que repliée sous « Détail technique » (`<details>`), jamais en premier. Aucun secret, jamais (règle existante, testée).

- **Inventaire** de tous les messages que l'utilisateur peut voir (erreurs de dépôt, de transaction, de photos, d'aperçu, de contrat, de configuration), relus et réécrits si besoin. L'inventaire est gardé dans `PROGRESS.md` (tableau : situation → message).
- **Situations couvertes, avec un test chacune** :
  - dépôt distant injoignable au moment de publier (réseau, GitHub en panne) : « Vos modifications sont enregistrées dans Esquisse mais pas encore en ligne. Réessayez dans quelques minutes. » ;
  - clé de déploiement refusée (droits retirés, clé changée) : message pour Michel (« Esquisse ne peut plus publier : prévenez la personne qui l'a installé ») et cause précise dans le journal ;
  - disque plein pendant un envoi de photos ou un enregistrement ;
  - session expirée pendant la saisie : la saisie n'est pas perdue (formulaire réaffiché après reconnexion, ou message qui dit de copier le texte si ce n'est pas possible — à vérifier, état actuel à mesurer) ;
  - jeton CSRF périmé (page ouverte depuis longtemps) : « Cette page a expiré, vos modifications sont gardées ci-dessous, renvoyez-les » plutôt qu'une page d'erreur nue ;
  - Hugo absent ou trop lent pour l'aperçu ;
  - contrat de thème devenu invalide après un changement du thème : la liste l'explique, sans planter.
- **Pages d'erreur** 404, 413 (formulaire trop gros), 500 : dans la mise en page d'Esquisse, en français, avec un lien de retour ; la 500 donne un **numéro d'incident** court, repris dans le journal avec la cause, pour que Victor retrouve l'erreur sans que l'utilisateur voie de détail.
- **Tests** : un par situation ci-dessus (simulée : distant supprimé, clé invalide, disque plein simulé par un dossier en lecture seule, session expirée, CSRF faux) ; aucune page d'erreur ne contient de chemin du serveur, de hash ni de sortie brute hors « Détail technique ».

## 6.4 Image Docker

- **`Dockerfile` multi-étapes** :
  - construction : image Rust officielle (Debian stable), `cargo build --release --locked --no-default-features` (pas de HEIC, pas de dépendance C), dépendances compilées dans une couche à part pour le cache ;
  - image finale : `debian:<stable>-slim` + `git`, `openssh-client`, `ca-certificates`, `tzdata` (`--no-install-recommends`), **Hugo extended** à une version fixée (`ARG HUGO_VERSION`), téléchargé depuis les publications officielles avec **vérification de la somme de contrôle** ;
  - utilisateur non root (uid 1000), `WORKDIR /data`, volume `/data` ;
  - `ENV DATA_DIR=/data CMS_LISTEN=0.0.0.0:8080 TZ=Europe/Paris`, `EXPOSE 8080` ;
  - `HEALTHCHECK` par une nouvelle commande **`esquisse health`** (requête sur `/<chemin>/health` en local, code de sortie 0/1 ; bibliothèque standard seulement, pas de `curl` dans l'image).
- **Clés d'hôte SSH** : les clés publiques de GitHub sont écrites dans l'image (`/etc/ssh/ssh_known_hosts`) : plus de confiance au premier contact pour GitHub. Pour une autre forge, variable `GIT_SSH_KNOWN_HOSTS` (contenu ou fichier) ; à défaut, comportement actuel (`accept-new`) avec un avertissement dans le journal.
- **Démarrage** : `esquisse serve` par défaut ; `docker run … esquisse check` et `esquisse hash-password` utilisables depuis l'image (documentés en 6.6).
- **`.dockerignore`** : `target/`, `editor/node_modules/`, `tests/images/`, `.git`, `.env*`.
- **Script d'essai** `scripts/essai-image.sh` (lancé à la main, il a besoin du réseau pour les images de base ; pas dans `cargo test`) : construit l'image, affiche sa taille, la lance contre une copie du site de test et un dépôt nu montés en volume, vérifie `health`, la page de connexion, puis une publication et une annulation par HTTP ; vérifie que le processus ne tourne pas en root.
- **Tests Rust** : `esquisse health` (serveur en marche → 0, arrêté → 1, sous-chemin respecté) ; lecture de `GIT_SSH_KNOWN_HOSTS` ; aucun secret dans les journaux du démarrage en conteneur (déjà couvert, vérifié avec la nouvelle variable).

## 6.5 Intégration continue et publication de l'image

- **`.github/workflows/ci.yml`** : à chaque push et pull request : `cargo fmt --check`, `clippy -D warnings`, `cargo test` (avec Hugo installé à la même version que l'image), `cargo test --no-default-features`, et `npm ci && npm test` dans `editor/` ; le test existant vérifie que `static/editor.js` est à jour.
- **`.github/workflows/image.yml`** : sur une étiquette `v*` (ex. `v0.6.0`) : construit l'image et la publie sur `ghcr.io/<compte>/esquisse:<version>` et `:latest`, avec les métadonnées OCI (source, version, licence quand elle sera choisie).
- **Version** : celle de `Cargo.toml`, affichée par `esquisse --version` et dans le pied de page de l'interface ; l'étiquette Git doit lui correspondre (vérifié par le workflow).
- **Je n'écris que les fichiers** : je ne pousse ni étiquette ni image (`git push` interdit). Victor pousse la branche et l'étiquette ; le premier lancement des workflows est vérifié avec lui.

## 6.6 Documentation d'installation

- **`docs/installation.md`**, pour un technicien, une seule page :
  1. ce qu'il faut : un site Hugo dans un dépôt Git, un déploiement déjà en place (webhook → build), Dokploy (ou tout hôte Docker derrière un proxy HTTPS) ;
  2. **préparer le thème** : le fichier `cms.toml` (renvoi vers `contrat-theme.md`), `esquisse check --site <dossier>` pour le valider ;
  3. **clé de déploiement** : créer une clé SSH dédiée, l'ajouter au dépôt avec droit d'écriture, la passer en secret Docker ;
  4. **comptes** : `docker run --rm -it ghcr.io/<compte>/esquisse hash-password`, `… secret` ;
  5. **le service dans le compose** (bloc complet repris du cadrage, étiquettes Traefik, sous-chemin `/edition`), fichier d'exemple `deploy/compose.example.yml` ;
  6. **toutes les variables d'environnement** dans un tableau (obligatoire ou non, valeur par défaut, exemple, variante `_FILE`) ;
  7. **premier démarrage** : `check`, contrôle de santé, première connexion ; ce que contient le volume `/data` (rien à sauvegarder, l'outil reclone) ;
  8. **mettre à jour** Esquisse (changer l'étiquette de l'image) ;
  9. **dépannage** : les messages de 6.3 les plus probables, avec leur cause et leur remède ;
  10. **sécurité** : proxy inverse obligatoire (`X-Forwarded-For`), `TZ`, rotation de `CMS_SECRET` (déconnecte tout le monde), retrait d'un compte.
- **README** : « Où en est le projet » à jour, les « Notes de déploiement » remplacées par un renvoi vers `installation.md`.
- **Test** : chaque variable lue par `src/config.rs` figure dans le tableau de `installation.md`, et inversement (la documentation ne peut pas dériver du code) ; le compose d'exemple est un YAML valide et utilise les mêmes noms.

---

**Critère de l'étape 6**

1. Test de bout en bout (copie du site de test + dépôt distant nu) : modifier le titre d'une série et publier ; l'historique montre la publication (auteur, date, « modification de la série « … » ») ; l'annuler ; sur le distant, un nouveau commit d'annulation, et le fichier est **identique à l'octet près** à son état d'avant ; l'historique montre l'annulation ; créer une série avec deux photos puis annuler : dossier et photos retirés du distant.
2. `scripts/essai-image.sh` réussit : image construite, taille affichée, conteneur non root, santé, connexion, publication et annulation depuis le conteneur.
3. Relecture de `installation.md` par Victor, idéalement en l'appliquant pour de vrai sur Dokploy (sur le site photo, avant le test avec Michel de l'étape 7).

---

## Dépendances prévues

Aucune nouvelle crate prévue : `git log`/`git revert` passent par le binaire `git` (règle existante), `esquisse health` par la bibliothèque standard. Côté image : paquets Debian `git`, `openssh-client`, `ca-certificates`, `tzdata` et le binaire officiel de Hugo extended.

## À fournir ou à trancher par Victor

1. **Qui peut annuler** : toute personne connectée, ou seulement l'auteur de la publication ? Proposition : **toute personne connectée** (deux utilisateurs de confiance ; la confirmation dit qui a publié quoi).
2. **Seulement la dernière publication** (comme le cadrage) ; annuler une publication plus ancienne viendra plus tard si le besoin se présente. Proposition : garder.
3. **Publications faites hors d'Esquisse** (thème, configuration, poussées depuis ton ordinateur) : **montrées** dans l'historique, marquées, **jamais annulables** depuis Esquisse. Proposition : garder.
4. **Taille de l'image** : le cadrage vise moins de 150 Mo, mais Hugo extended pèse déjà 63 Mo ; avec Debian slim et Git, l'image fera environ **190 Mo** sur le disque (environ 75 Mo à télécharger, compressée). Proposition : objectif **« moins de 100 Mo compressés »** ; alternative : Hugo standard au lieu d'extended (−10 à 15 Mo), seulement si le thème n'en a pas besoin (à vérifier : SCSS, WebP).
5. **Version de Hugo** dans l'image : elle doit être **la même que celle qui construit le site publié** (sinon l'aperçu peut différer du site). **À fournir : la version de Hugo utilisée par le build Dokploy du site.**
6. **Architecture** de l'image : `amd64` seulement, ou aussi `arm64` ? **À fournir : l'architecture du VPS.** Proposition : `amd64` seulement pour commencer.
7. **Registre** : `ghcr.io/<compte>/esquisse`. **À fournir : le compte GitHub.** Tant que le dépôt est privé, l'image l'est aussi : Dokploy aura besoin d'un identifiant de registre (jeton en lecture seule), documenté en 6.6.
8. **Numéro de version** : proposition `0.6.0` à la fin de l'étape 6 (une version mineure par étape), `1.0.0` après le test avec Michel.

## Hors périmètre

Comparaison entre versions, annulation d'une publication plus ancienne que la dernière, gestion des comptes depuis l'interface, HEIC (3.7, reporté), publication programmée. Les questions encore ouvertes du cadrage (disponibilité du nom, licence, réduction des photos dans le navigateur, commits de brouillon qui déclenchent un déploiement inutile) ne sont pas traitées ici ; la validation sur vrais téléphones et le test avec Michel relèvent de l'étape 7.
