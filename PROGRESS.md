# Avancement

Journal tenu par l'agent de développement (voir `CLAUDE.md`). Dernière mise à jour : 2026-11-12 (étape 1.6)

## État des étapes

| Sous-étape | État | Commit |
| --- | --- | --- |
| 1.1 Squelette | fait | |
| 1.2 Ligne de commande | fait (serve/check complétés en 1.3–1.8) | |
| 1.3 Configuration | fait | |
| 1.4 Dépôt | fait | |
| 1.5 Contrat de thème | fait | |
| 1.6 Index des contenus | fait | |
| 1.7 Authentification | à faire | |
| 1.8 Interface : liste | à faire | |
| 2.1 Front matter sans perte | à faire | |
| 2.2 Formulaire d'une entrée | à faire | |
| 2.3 Enregistrer et publier | à faire | |
| 2.4 Créer et supprimer | à faire | |
| 2.5 Verrou d'édition | à faire | |
| 2.6 Pages uniques | à faire | |

## Décisions prises en autonomie

_(quoi, pourquoi, alternative écartée)_

- **Édition Rust 2024** (1.1) : `cargo init` la propose par défaut avec Rust 1.99 ; CLAUDE.md demande « 2021 ou plus récente ». `rust-version = 1.85` (première version qui la prend en charge).
- **`argon2` et `blake2` compilés en `opt-level = 3` même en debug** (1.1) : sans cela, chaque vérification de mot de passe prend plusieurs secondes dans les tests.
- **Variable `CMS_LISTEN`** (1.1) : adresse d'écoute (défaut `0.0.0.0:8080`, le port du compose du cadrage). Non prévue par le cadrage, mais indispensable pour lancer plusieurs instances en local.

- **Dépendances ajoutées en 1.2** : `getrandom` (aléa du système pour `esquisse secret` et les jetons), `base64` (encodage de la clé et des cookies), `rpassword` (saisie sans écho). Toutes très répandues ; `getrandom` était déjà une dépendance indirecte d'`argon2`.
- **Format de `esquisse secret`** (1.2) : 32 octets en base64url sans remplissage (43 caractères). `CMS_SECRET` est utilisée telle quelle comme clé HMAC (au moins 32 caractères exigés), sans décodage : on peut donc aussi y mettre une phrase longue.
- **`serve` et `check` en 1.2** : sous-commandes déclarées mais renvoyant « pas encore disponible » jusqu'à ce que la configuration (1.3), le dépôt (1.4) et le contrat (1.5) existent.

- **Séparateur de `CMS_USERS`** (1.3) : un hash Argon2id contient des virgules (`m=19456,t=2,p=1`), ce que le plan n'avait pas vu. Une virgule ne sépare deux comptes qu'une fois la 4ᵉ partie (e-mail) commencée ; le retour à la ligne reste le séparateur le plus sûr (recommandé dans `.env.example`).
- **`GIT_REPO` facultative si `SITE_DIR` est définie** (1.3), puisque rien n'est cloné. **`GIT_SSH_KEY_FILE` obligatoire** quand `GIT_REPO` est une adresse SSH (`git@…:…` ou `ssh://`) ; clé SSH et jeton à la fois = erreur. `GIT_TOKEN` est accepté en plus de `GIT_TOKEN_FILE` (le fichier est prioritaire).
- **`CMS_PUBLIC_URL` en `http://` refusée hors `localhost`/`127.0.0.1`/`[::1]`** (1.3) : les cookies `Secure` n'y seraient jamais envoyés et la connexion serait impossible ; mieux vaut une erreur claire au démarrage.
- **Identifiants de compte** limités à `[A-Za-z0-9._-]` (1.3), pour pouvoir les placer sans échappement dans le cookie de session.
- **Dépendance `url`** (1.3) : analyse de `CMS_PUBLIC_URL` (schéma, hôte, chemin de base). Crate de référence de l'écosystème.
- **Secrets jamais affichés** (1.3) : type `Secret<T>` dont le `Debug` masque la valeur (secret, hashes, jeton) ; les erreurs de configuration ne citent jamais un hash.

- **Garde d'écriture typée** (1.4) : les opérations Git qui écrivent (`add`, `rm`, `commit`, `push`, `pull`, `reset_keep`) exigent un `WriteGuard`, qu'on n'obtient qu'en prenant le mutex du dépôt. Oublier le verrou devient une erreur de compilation.
- **`pull` = `fetch` + `merge --ff-only`** (1.4), après vérification par `merge-base --is-ancestor` : à jour ou en avance → rien ; en retard → avance rapide ; divergé → erreur `Diverged` sans rien toucher.
- **Jeton HTTPS** (1.4) : transmis dans un en-tête `Authorization: Basic` (utilisateur `x-access-token`, format GitHub) via `GIT_CONFIG_COUNT/KEY/VALUE` dans l'environnement : jamais dans l'URL, ni dans `.git/config`, ni dans les arguments du processus ; il est en plus masqué (`***`) dans tout message d'erreur.
- **Committer = auteur** (1.4) : le clone n'a pas d'identité Git ; `GIT_COMMITTER_NAME/EMAIL` reprennent l'utilisateur connecté. Les commits se font avec `--no-verify` et `commit.gpgsign=false` (aucun crochet du dépôt du site n'est exécuté).
- **`SITE_DIR` doit être la racine d'un dépôt** (1.4) : sinon Git remonterait jusqu'à un dépôt parent (cas réel rencontré : les dossiers temporaires des tests sont dans `target/`, à l'intérieur du dépôt Esquisse). `SITE_DIR` sans remote `origin` : les commits restent locaux, `pull`/`push` sont sans effet.
- **Dossiers temporaires des tests sous `target/tmp`** (`CARGO_TARGET_TMPDIR`) plutôt que `/tmp` (1.4) : Hugo installé en snap ne voit pas le `/tmp` de l'hôte.

- **Validation manuelle du contrat** (1.5) : le TOML est lu en table générique puis validé à la main, pour lister **toutes** les erreurs d'un coup (serde s'arrête à la première). Les clés inconnues proposent la clé la plus proche (« vouliez-vous dire « label » ? »).
- **Contradiction relevée** (1.5) : `contrat-theme.md` classe « `file` absent » en erreur bloquante, alors que le plan (1.6) prévoit d'afficher la « présence du fichier » d'une page unique. Choix : pour un `single`, un fichier absent est un **avertissement** (affiché par `check`) ; son dossier, lui, doit exister. Le dossier d'un type absent reste une erreur.
- **Règles de validation ajoutées** (1.5), non écrites dans la spécification mais dans son esprit : identifiants uniques entre types **et** pages uniques (ils partagent l'espace des adresses) ; champs `draft` (toujours), `photos` et `cover` (si `photos = true`) refusés car gérés par Esquisse ; deux champs qui se chevauchent (`a` et `a.b`) refusés ; `options`/`empty_label` refusés hors `choice` ; valeur `default` vérifiée selon le `kind` ; liens symboliques menant hors du site refusés ; un contrat sans aucun type ni page unique refusé.
- **`esquisse check --site <dossier>`** (1.5) : valide seulement le contrat d'un dossier, sans configuration — pratique pour l'auteur d'un thème. Sans option, `check` valide la configuration, ouvre (ou clone) le dépôt comme `serve`, puis valide le contrat.
- **Dépendance `chrono`** (1.5) : validation des dates `AAAA-MM-JJ` (défauts du contrat, puis formulaires), date du jour, heure locale du verrou d'édition. Sans les fonctionnalités par défaut (seulement `clock` et `std`).
- **Contrats invalides de test** (1.5) : `tests/contracts/*.toml`, chacun annoté de lignes `# attendu : …` que le test vérifie dans le message d'erreur.

- **Index des contenus** (1.6) : les liens symboliques dans un dossier de type sont ignorés (ils pourraient mener hors du site) ; les entrées sans date sont listées en dernier (puis par titre) pour les tris par date ; le tri par titre ignore la casse et les accents. Une entrée au front matter YAML illisible est listée « non modifiable » avec la raison, jamais masquée. Les clés YAML dupliquées rendent l'entrée non modifiable (refus de `serde_yaml_ng`), ce qui évite d'écrire sur un fichier ambigu.
- **Dépendance `unicode-normalization`** (1.6) : retrait des accents pour le tri et, en 2.4, pour les slugs. Crate de référence (Servo).

## Points à valider par Victor

## Résumé de fin de session

_(ce qui marche, comment le tester à la main, ce qui reste)_
