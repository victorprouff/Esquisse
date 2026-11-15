# Esquisse

Outil d'édition web, léger et pensé d'abord pour le téléphone, pour publier texte et photos sur un site Hugo. Le site publié reste 100 % statique : Esquisse écrit dans le dépôt Git du site (un commit par enregistrement), le déploiement existant (webhook → build Hugo) fait le reste.

Projet privé en cours de développement (destiné à devenir open source après la v1).

## Où en est le projet

| Étape | État | Branche |
| --- | --- | --- |
| 1. Socle : configuration, connexion, clone du dépôt, contrat de thème, liste des contenus | fait | `main` |
| 2. Édition des champs, écriture sans perte du front matter, publication (commit + push), création, suppression, verrou d'édition | fait | `main` |
| 3. Photos : envoi, réduction, nettoyage des EXIF, vignettes, ordre, couverture, légendes, migration du thème « galerie » | fait, sauf le HEIC (3.7) | `dev/etape-3` (pas encore fusionnée) |
| 4. Aperçu Hugo · 5. Texte riche · 6. Finitions et image Docker · 7. Test avec Michel | à faire | — |

Le détail (décisions, points ouverts, commits) est dans [PROGRESS.md](PROGRESS.md).

## Lancer Esquisse en local

### Prérequis

- **Rust** stable, 1.85 ou plus récent (`rustup update`).
- **Git** (Esquisse appelle le binaire `git`).
- **Hugo** (facultatif) pour voir le site publié à côté de l'éditeur, et pour les tests qui compilent le site (ignorés sinon).
- Plus tard, pour le HEIC (photos d'iPhone, sous-étape 3.7) : `sudo apt install libheif-dev libheif-plugin-libde265`.

### 1. Préparer une copie du site de test

Esquisse travaille sur un dépôt Git. Le plus simple : une copie du site de test, à part (dans ton dossier personnel plutôt que `/tmp`, que Hugo installé en snap ne voit pas).

```bash
cp -r tests/fixtures/site-photo ~/site-essai
```

```bash
cargo run -q -- migrate-photos ~/site-essai
```

```bash
git -C ~/site-essai init -q -b main && git -C ~/site-essai add -A && git -C ~/site-essai -c user.name=Essai -c user.email=essai@example.fr commit -qm "Site d'essai"
```

`migrate-photos` remplit le champ `photos` des séries (étape 3) ; sans lui, leurs images apparaissent dans « Photos du dossier non publiées ».

### 2. Créer un compte et une clé de session

```bash
cargo run -q -- hash-password
```

Tape deux fois un mot de passe (sans écho) ; la commande affiche un hash `$argon2id$…`.

```bash
cargo run -q -- secret
```

### 3. Écrire la configuration locale

Crée le fichier `.env.local` à la racine du projet (ignoré par Git) en remplaçant `HASH` et `CLE` par les deux sorties ci-dessus. Garde les apostrophes autour de `CMS_USERS` : le hash contient des `$`.

```sh
CMS_USERS='michel:HASH:Michel Prouff:michel@example.fr'
CMS_SECRET='CLE'
CMS_PUBLIC_URL=http://localhost:8080/edition
SITE_DIR=/home/victor/site-essai
SITE_PUBLIC_URL=http://localhost:1313
```

Avec `SITE_DIR`, Esquisse modifie directement ce dossier (sans cloner ni pousser : les commits restent dans `~/site-essai`) et range ses fichiers de travail (photos en attente, vignettes) dans `/tmp/esquisse-data`. Toutes les variables sont décrites dans [.env.example](.env.example).

### 4. Démarrer

Terminal 1, l'éditeur :

```bash
set -a && . ./.env.local && set +a && cargo run -- serve
```

Ouvre <http://localhost:8080/edition/> et connecte-toi avec `michel` et ton mot de passe. `cargo run -- check` (avec les mêmes variables) vérifie la configuration et le contrat du thème sans démarrer le serveur.

Terminal 2, le site (facultatif) :

```bash
hugo server -s ~/site-essai --buildDrafts --port 1313
```

Le site est sur <http://localhost:1313/> et se met à jour à chaque enregistrement dans Esquisse (retire `--buildDrafts` pour ne voir que ce qui est publié). Le lien « Voir le site » de l'éditeur y mène.

Pour suivre ce qu'Esquisse écrit :

```bash
git -C ~/site-essai log -p -3
```

### Variante : tester le push vers un dépôt distant

Pour reproduire la production (clone, pull, commit, **push**), remplace `SITE_DIR` par un dépôt nu local :

```bash
git clone -q --bare ~/site-essai ~/site-essai.git
```

Dans `.env.local`, retire `SITE_DIR` et ajoute :

```sh
GIT_REPO=/home/victor/site-essai.git
DATA_DIR=/home/victor/esquisse-data
```

Esquisse clone alors le dépôt dans `DATA_DIR/repo`, y travaille et pousse chaque enregistrement vers `~/site-essai.git` (`git -C ~/site-essai.git log` pour le voir). Pour le site, lance `hugo server` sur `~/esquisse-data/repo`.

### Essayer à plusieurs

Ajoute un deuxième compte dans `CMS_USERS` (une ligne par compte, ou séparés par une virgule), puis ouvre une fenêtre de navigation privée : quand l'un modifie une série, l'autre voit « … modifie cette série » et le formulaire en lecture seule.

## Commandes utiles

| Commande | Rôle |
| --- | --- |
| `cargo run -- serve` | démarre l'éditeur |
| `cargo run -- check` | valide la configuration, le dépôt et le contrat de thème (toutes les erreurs d'un coup) |
| `cargo run -- check --site <dossier>` | valide seulement le contrat d'un site, sans configuration |
| `cargo run -- hash-password` | hash Argon2id d'un mot de passe, pour `CMS_USERS` |
| `cargo run -- secret` | clé aléatoire pour `CMS_SECRET` |
| `cargo run -- migrate-photos <dossier> [--dry-run]` | remplit le champ `photos` des entrées existantes (ne commite rien) |
| `cargo test` | tous les tests (sans réseau ; ceux qui demandent Hugo sont ignorés s'il manque) |
| `cargo fmt --all` et `cargo clippy --all-targets -- -D warnings` | formatage et vérifications, obligatoires avant chaque commit |

## Organisation du code

| Dossier | Contenu |
| --- | --- |
| `src/config.rs` | configuration par variables d'environnement |
| `src/auth/` | mots de passe (Argon2id), sessions signées, CSRF, freinage des connexions |
| `src/contract.rs` | lecture et validation du contrat de thème `cms.toml` |
| `src/content/` | lecture et écriture sans perte des fichiers Markdown, formulaires, photos, migration |
| `src/images/` | traitement des photos (réduction, orientation, EXIF), photos en attente |
| `src/repo.rs` | pilotage de `git` (clone, pull, commit, push, transactions) |
| `src/locks.rs` | verrous d'édition (« Michel modifie cette série ») |
| `src/web/` | routes axum ; `templates/` (askama) et `static/` (CSS, script, icônes) sont embarqués dans le binaire |
| `tests/` | tests d'intégration ; `tests/fixtures/site-photo` (site de test, thème « galerie » déjà migré, contenu non migré) et `tests/images/` (vraies photos) |

## Documents

- Cadrage (fait foi) : [docs/cadrage.md](docs/cadrage.md)
- Contrat de thème (`cms.toml`) : [docs/contrat-theme.md](docs/contrat-theme.md)
- Plan de l'étape en cours : [docs/plan-etape-3.md](docs/plan-etape-3.md) ; étapes 1 et 2 : [docs/plan-etapes-1-2.md](docs/plan-etapes-1-2.md)
- Avancement, décisions, points ouverts : [PROGRESS.md](PROGRESS.md)
- Consignes de développement : [CLAUDE.md](CLAUDE.md)

## Notes de déploiement

À reprendre dans la documentation d'installation (étape 6).

- **Proxy inverse obligatoire.** Esquisse est prévu pour tourner derrière un proxy inverse (Traefik, Caddy, nginx…) qui termine le HTTPS. Le freinage des tentatives de connexion par adresse IP utilise la **dernière** valeur de l'en-tête `X-Forwarded-For`, c'est-à-dire celle ajoutée par le proxy. Sans proxy devant lui, un client pourrait choisir cette valeur et contourner le freinage par IP (le freinage par identifiant reste actif). N'exposez donc pas le port d'Esquisse directement sur Internet, et configurez le proxy pour qu'il **ajoute** l'adresse du client à `X-Forwarded-For`.
- **Fuseau horaire.** La date du jour proposée pour une nouvelle entrée et l'heure affichée dans « Michel modifie cette série depuis 14 h 32 » suivent l'heure locale du serveur. Dans un conteneur, définissez `TZ` (par exemple `TZ=Europe/Paris`), sinon l'heure sera celle de l'UTC.
