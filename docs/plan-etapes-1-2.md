# Plan détaillé — étapes 1 et 2

Objectif de la session : un outil qui démarre, se connecte, liste les contenus du site de test et permet de modifier, créer, supprimer et publier des entrées (sans photos), avec des garanties fortes de non-perte. Chaque sous-étape = tests verts + `fmt` + `clippy` + commit + `PROGRESS.md` à jour.

Site de test : `tests/fixtures/site-photo` (thème `galerie`, contrat `themes/galerie/cms.toml`). Il contient volontairement des front matter variés : clés hors contrat (`resources`, `menus`, `fediverse`, `linkTitle`, `layout`), listes, chaînes avec apostrophes, et une page en front matter TOML.

---

## Étape 1 — Socle

### 1.1 Squelette

- Crate `esquisse` (lib + bin), dépendances de base : `tokio`, `axum`, `askama`, `serde`, `toml`, une crate YAML maintenue pour la **lecture** (`serde_yaml_ng` ou équivalent), `argon2`, `thiserror`, `anyhow`, `tracing`, `clap`.
- `.env.example` documentant toutes les variables (valeurs fictives).
- **Test** : `cargo test` passe sur un projet vide.

### 1.2 Ligne de commande

- `esquisse serve` : démarre le serveur.
- `esquisse hash-password` : lit un mot de passe (deux fois, sans écho si terminal ; depuis stdin sinon) et affiche le hash Argon2id.
- `esquisse secret` : affiche une clé aléatoire de 32 octets encodée (base64 ou hexadécimal).
- `esquisse check` : valide la configuration et le contrat, affiche toutes les erreurs.
- **Test** : un hash produit est vérifié avec succès par le module `auth`.

### 1.3 Configuration

- Lecture des variables listées dans `docs/cadrage.md` (§ Configuration), avec la variante `NOM_FILE` pour `CMS_USERS`, `CMS_SECRET`, `GIT_TOKEN_FILE`/`GIT_SSH_KEY_FILE`.
- Variable supplémentaire pour le développement et les tests : `SITE_DIR` — si définie, Esquisse travaille directement sur ce dossier local (déjà un dépôt Git) au lieu de cloner `GIT_REPO` dans `DATA_DIR/repo`.
- `CMS_USERS` : entrées séparées par des virgules ou des retours à la ligne, format `identifiant:hash:Nom affiché:email`. Attention : un hash Argon2id contient des `$` mais pas de `:` → découper sur `:` en 4 parties exactement.
- Toutes les erreurs de configuration sont rapportées ensemble, en français.
- **Tests** : configuration valide ; variable manquante ; `_FILE` prioritaire ; utilisateur mal formé.

### 1.4 Dépôt

- Au démarrage : si `SITE_DIR` absent, cloner `GIT_REPO` dans `DATA_DIR/repo` (ou `git pull --ff-only` si le clone existe). Clé SSH via `GIT_SSH_COMMAND="ssh -i <clé> -o IdentitiesOnly=yes -o StrictHostKeyChecking=accept-new"` ; jeton HTTPS via un en-tête ou une URL réécrite **sans jamais l'écrire dans les journaux**.
- Module `repo` : `pull`, `status`, `add`, `rm`, `commit(author, message)`, `push`, chacun avec délai maximal (60 s) et erreur explicite (sortie d'erreur de Git résumée).
- Un `Mutex` global sérialise toutes les opérations d'écriture.
- **Tests** (dépôt nu local) : clone, commit, push ; `pull --ff-only` récupère un commit fait ailleurs ; un dépôt divergent produit une erreur claire, sans perte.

### 1.5 Contrat de thème

- Implémenter `docs/contrat-theme.md` : résolution du fichier, parseur, validation complète.
- **Tests** : le contrat du site de test est valide ; un jeu de contrats invalides (dans `tests/contracts/`) produit les bons messages.

### 1.6 Index des contenus

- Pour chaque type : liste des entrées (slug, titre, date, brouillon oui/non, modifiable oui/non), triées selon `sort`. Pour chaque `single` : présence du fichier.
- Lecture seule, à chaque requête (pas de cache en v1 : le site est petit).
- **Tests** : 4 séries et 3 pages dans le site de test, plus les 2 pages uniques ; la page `archives` (front matter TOML) est listée « non modifiable ».

### 1.7 Authentification

- Page de connexion, vérification Argon2id, cookie de session signé (HMAC avec `CMS_SECRET`) contenant identifiant + expiration (14 jours glissants), déconnexion.
- Jeton CSRF lié à la session, vérifié sur tout `POST`.
- Freinage : après 5 échecs pour un identifiant ou une IP, délai croissant (en mémoire).
- Toute page sauf `/login` et `/health` exige une session.
- **Tests** (requêtes HTTP sur le routeur, sans serveur réel) : connexion réussie / échouée ; page protégée redirige vers la connexion ; `POST` sans jeton CSRF refusé ; freinage actif après 5 échecs.

### 1.8 Interface : liste

- Gabarit de base conçu d'abord pour le téléphone : en-tête simple (nom du site, utilisateur, déconnexion), texte ≥ 17 px, cibles ≥ 44 px, mode sombre automatique (`prefers-color-scheme`), manifeste web et icône.
- Accueil : une section par type (libellé pluriel, nombre d'entrées, bouton « Nouvelle … »), entrées en liste (titre, date, pastille « Brouillon »), puis les pages uniques.
- `GET /health` → `200 ok`.
- **Critère de l'étape 1** : lancer `esquisse serve` avec `SITE_DIR` sur une copie du site de test, se connecter depuis un navigateur (y compris en largeur téléphone) et voir les séries existantes.

---

## Étape 2 — Édition des champs

### 2.1 Front matter : lecture et écriture sans perte

C'est la partie la plus délicate : **écrire un test avant le code.**

- Lecture : découper le fichier en (front matter brut, corps brut) ; parser le YAML pour obtenir les valeurs.
- Écriture : **modification ciblée du texte**, jamais re-sérialisation complète :
  - clé de premier niveau existante → remplacer uniquement les lignes de cette clé (sa ligne et ses lignes indentées qui suivent) ;
  - clé absente → l'ajouter à la fin du front matter ;
  - clé imbriquée (`fediverse.tootId`) → même principe à l'intérieur du bloc parent, en respectant son indentation ; créer le parent s'il n'existe pas ;
  - clé vidée → retirer ses lignes ;
  - valeur écrite en YAML correctement échappé (guillemets quand nécessaire : `:`, `#`, apostrophes, valeurs ressemblant à des booléens ou des nombres…).
- **Tests obligatoires**, sur chaque entrée du site de test :
  1. lire puis écrire sans changement → fichier identique à l'octet près ;
  2. changer `title` → seul le titre diffère (comparer ligne à ligne) ;
  3. `resources`, `menus`, `fediverse` et les commentaires YAML hors des clés modifiées sont intacts ;
  4. modifier `fediverse.tootId` ne touche pas le reste ;
  5. après chaque écriture, le front matter se parse toujours et redonne la valeur écrite (aller-retour).

### 2.2 Formulaire d'une entrée

- Formulaire généré depuis `fields` (un composant par `kind`), plus le texte de l'entrée (zone de texte Markdown simple, pleine largeur) si `body = true`.
- Validation côté serveur (requis, date valide, nombre entier, valeur de `choice` connue) ; erreurs affichées à côté du champ, saisie conservée.
- Barre d'actions fixée en bas sur téléphone : « Enregistrer » et « Publier » (ou « Publier les modifications » si l'entrée est déjà publiée).

### 2.3 Enregistrer et publier

- **Enregistrer** : écrit le fichier, commit, push. Une entrée en brouillon reste en brouillon.
- **Publier** : comme Enregistrer, avec `draft` passé à `false` (retirer la clé si elle n'existait que pour le brouillon — choisir et documenter).
- Commit : auteur = utilisateur connecté (`--author "Nom <email>"`), message en français : `Michel : modification de la série « Renards à l'aube »`, `… : publication de …`.
- Si rien n'a changé : aucun commit, message « Aucune modification ».
- Push refusé (le dépôt distant a avancé) : `pull --ff-only`, réappliquer si possible, sinon message clair « Le site a été modifié ailleurs entre-temps : rechargez la page » — **sans jamais perdre la saisie** (la réafficher).
- Après succès : message « Enregistré. Le site sera à jour dans une à deux minutes. »

### 2.4 Créer et supprimer

- « Nouvelle série » : formulaire réduit (titre + champs requis), crée `<folder>/<slug>/index.md` avec les valeurs par défaut et `draft: true`, puis ouvre le formulaire complet.
- Supprimer : page de confirmation (« Supprimer définitivement la série « … » et ses photos ? »), puis `git rm -r` du dossier, commit, push.
- **Tests** : slugs (accents, doublons, caractères spéciaux, longueur) ; création puis suppression laissent le dépôt propre ; impossible de supprimer hors du dossier du type.

### 2.5 Verrou d'édition

- Verrou en mémoire par entrée : ouvrir le formulaire prend le verrou ; chaque requête sur l'entrée le prolonge ; il expire après 15 minutes sans activité ; Enregistrer/Publier/Annuler le libère.
- Entrée verrouillée par quelqu'un d'autre : bandeau « Michel modifie cette série depuis 14 h 32 », formulaire en lecture seule ; bouton « Reprendre la main » seulement si le verrou a expiré.
- Le verrou d'édition est distinct du mutex Git (qui sérialise les écritures).
- **Tests** : prise, prolongation, expiration (horloge injectable), reprise.

### 2.6 Pages uniques

- Accueil et À propos éditables avec le même mécanisme (champs + texte), sans création ni suppression.

### Critère de l'étape 2

Test d'intégration de bout en bout : copie du site de test + dépôt distant nu ; connexion ; modification du titre de « Forêt de brume » ; vérifier que le distant a reçu **un** commit, auteur « Michel Prouff », qui ne modifie **que** `content/series/foret-de-brume/index.md` et **que** la ligne `title`. Si `hugo` est disponible : compiler le clone et vérifier que le nouveau titre apparaît dans `public/series/foret-de-brume/index.html`.

---

## Hors périmètre cette nuit

Photos (envoi, réduction, EXIF, champ `photos`), aperçu Hugo dans l'interface, éditeur riche et shortcodes, historique et annulation, image Docker. Ne pas les commencer. Les préparer est permis seulement sous forme de notes dans `PROGRESS.md`.
