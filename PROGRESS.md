# Avancement

Journal tenu par l'agent de développement (voir `CLAUDE.md`). Dernière mise à jour : 2026-11-12 (étape 1.3)

## État des étapes

| Sous-étape | État | Commit |
| --- | --- | --- |
| 1.1 Squelette | fait | |
| 1.2 Ligne de commande | fait (serve/check complétés en 1.3–1.8) | |
| 1.3 Configuration | fait | |
| 1.4 Dépôt | à faire | |
| 1.5 Contrat de thème | à faire | |
| 1.6 Index des contenus | à faire | |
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

## Points à valider par Victor

## Résumé de fin de session

_(ce qui marche, comment le tester à la main, ce qui reste)_
