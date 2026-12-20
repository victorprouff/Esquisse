# Esquisse — consignes pour l'agent

Esquisse est un outil d'édition web, en Rust, pour publier texte et photos sur un site Hugo. Le site publié reste statique ; Esquisse écrit dans le dépôt Git du site, et le déploiement existant (webhook → build Hugo) fait le reste.

## Documents de référence (à lire avant de coder)

- `docs/cadrage.md` : vision, principes, périmètre, sécurité, choix techniques. **Fait foi.**
- `docs/contrat-theme.md` : spécification exacte du fichier `cms.toml` (contrat de thème).
- `docs/plan-etape-6.md` : découpage détaillé, critères d'acceptation et décisions de l'étape 6 (finitions : historique et annulation, messages d'erreur, image Docker, documentation d'installation), **étape en cours**.
- `docs/plan-etapes-4-5.md` : plan des étapes 4 et 5 (aperçu Hugo, éditeur de texte riche), terminées sur `dev/etapes-4-5` (fusion dans `main` à faire par Victor), pour référence.
- `docs/plan-etape-3.md` : plan de l'étape 3 (photos), terminée et fusionnée dans `main` (sauf le HEIC, sous-étape 3.7, reporté), pour référence.
- `docs/plan-etapes-1-2.md` : plan des étapes 1 et 2 (terminées, fusionnées dans `main`), pour référence.
- `PROGRESS.md` : journal d'avancement, à tenir à jour (voir plus bas).

En cas de contradiction : plan de l'étape en cours (`plan-etape-6.md`) > `contrat-theme.md` > `cadrage.md`. Signale toute contradiction dans `PROGRESS.md`.

## Commandes

```bash
cargo fmt --all                     # formatage (obligatoire avant chaque commit)
cargo clippy --all-targets -- -D warnings
cargo test                          # tous les tests doivent passer avant chaque commit
cargo run -- serve                  # lancer en local (voir .env.example)
cargo run -- hash-password          # générer un hash pour CMS_USERS
cargo run -- check                  # valider configuration et contrat de thème

# Éditeur (dossier editor/, Node ≥ 20) : seulement si on modifie l'éditeur
npm ci && npm run build             # reconstruit static/editor.js (versionné)
npm test                            # tests JavaScript, avant tout commit qui touche editor/

# Image Docker (étape 6) : besoin du réseau, jamais dans cargo test
scripts/essai-image.sh              # construit l'image (Hugo 0.169.0) et l'essaie de bout en bout
```

Compiler et tester Esquisse ne demande jamais Node : `static/editor.js` est versionné. Un test `cargo test` échoue si ce fichier n'est plus à jour par rapport aux sources de `editor/`.

Hugo est attendu dans le `PATH` pour les tests qui en ont besoin ; si `hugo` est absent, ces tests sont ignorés proprement (message explicite), jamais en échec.

## Conventions

- **Langues** : code, identifiants et commentaires techniques en anglais ; **tout ce que voit l'utilisateur est en français** (interface, messages d'erreur, messages de commit générés par l'outil). Documentation et messages de commit du projet en français.
- **Rust stable**, édition 2021 ou plus récente. Une seule crate `esquisse` (bibliothèque + binaire), modules par domaine :
  `config`, `auth`, `contract`, `content` (lecture/écriture des entrées et du front matter), `repo` (Git), `locks`, `images` (traitement des photos, étape 3), `preview` (aperçu Hugo, étape 4), `web` (routes axum + gabarits askama), `cli`.
- **Erreurs** : `thiserror` dans la bibliothèque, `anyhow` seulement dans `main`/`cli`. Pas de `unwrap()`/`expect()` hors tests et hors invariants prouvés (commentés).
- **Dépendances** : préférer des crates répandues et maintenues ; justifier chaque ajout non prévu par le cadrage dans `PROGRESS.md`. Pas de dépendance C sauf `libheif`, réservée au HEIC (sous-étape 3.7, reportée à plus tard) et placée derrière la fonctionnalité Cargo `heic` : le projet doit toujours compiler et passer ses tests avec `--no-default-features`.
- **Interface** : HTML rendu côté serveur (askama), un seul fichier CSS écrit à la main, conçu d'abord pour le téléphone. JavaScript minimal et facultatif : chaque page doit fonctionner avec de simples formulaires. **Seule exception, validée par Victor : l'éditeur de texte** (CodeMirror 6, construit dans `editor/`, embarqué en `static/editor.js`), avec repli sur la zone de texte simple sans JavaScript. Aucun CDN, aucune ressource tierce : tout est servi par le binaire (fichiers embarqués).
- **Sous-chemin** : l'application est servie sous le chemin de `CMS_PUBLIC_URL` (ex. `/edition`). Toutes les routes et tous les liens en tiennent compte.

## Règles impératives

1. **Ne jamais perdre de contenu.** Une entrée enregistrée sans modification doit rester identique à l'octet près. Modifier un champ ne doit changer que ce champ. Les clés inconnues du contrat (ex. `resources`, `menus`, `fediverse`) sont conservées telles quelles. Ces garanties sont couvertes par des tests.
2. **Ne jamais écrire hors des dossiers déclarés par le contrat**, ni utiliser un nom fourni par l'utilisateur sans normalisation (pas de `..`, pas de chemin absolu).
3. **Git** : appeler le binaire `git` (pas de bibliothèque), avec un délai maximal par commande. Jamais de `push --force`, jamais de réécriture d'historique. Un verrou (mutex) sérialise toutes les écritures dans le clone.
4. **Sécurité dès l'étape 1** : Argon2id, cookies `HttpOnly; Secure; SameSite=Strict` (option `Secure` désactivable uniquement si `CMS_PUBLIC_URL` est en `http://localhost`), jeton CSRF sur tout `POST`, freinage des tentatives de connexion. Aucun secret ni mot de passe dans les journaux.
5. **Tests sans réseau** : les tests d'intégration copient `tests/fixtures/site-photo` dans un dossier temporaire (sous `target/tmp`, que Hugo en snap peut lire), en font un dépôt Git, créent un dépôt « distant » nu (`git init --bare`) local, et testent clone/commit/push contre lui. Ne jamais modifier `tests/fixtures/` ni `tests/images/` pendant un test. Images de test : synthétiques, fabriquées en mémoire par les tests ; `tests/images/` est une petite banque de vraies photos ajoutée **à la main** par Victor — un test qui en a besoin est ignoré avec un message explicite si le fichier manque.
6. **Périmètre** : ne réalise que les étapes demandées. Ne commence pas l'étape suivante, même s'il reste du temps : améliore plutôt les tests, la robustesse et les messages d'erreur de l'étape en cours.

## Git du projet Esquisse

- Travaille sur la branche `dev/etape-6` (créée depuis `dev/etapes-4-5`, pas encore fusionnée dans `main`).
- Un commit par sous-étape terminée (tests verts, fmt, clippy), message en français : `Étape 6.1 : historique`. Si un commit doit être corrigé, ajouter un commit de correction plutôt que réécrire l'historique.
- **Ne jamais pousser** (`git push` est interdit) ; Victor relira, décidera de la fusion dans `main` et poussera lui-même.

## Journal `PROGRESS.md`

Mettre à jour à chaque commit :
- l'état de chaque sous-étape (à faire / en cours / fait) ;
- les **décisions prises en autonomie** (quoi, pourquoi, alternative écartée) ;
- les points bloquants ou à valider par Victor ;
- en fin de session : un résumé de ce qui marche, comment le tester à la main, et ce qui reste.

## Quand une décision n'est pas couverte

Choisis l'option la plus simple qui respecte le cadrage, note-la dans `PROGRESS.md` (section « Décisions ») et continue. Ne t'arrête que si une règle impérative ci-dessus serait violée.
