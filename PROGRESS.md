# Avancement

Journal tenu par l'agent de développement (voir `CLAUDE.md`). Dernière mise à jour : 2026-12-20 (étape 5.1)

## État des étapes

| Sous-étape | État | Commit |
| --- | --- | --- |
| 1.1 Squelette | fait | 77b87f8 |
| 1.2 Ligne de commande | fait | 592b879 |
| 1.3 Configuration | fait | f4016a8 |
| 1.4 Dépôt | fait | 5342fdd |
| 1.5 Contrat de thème | fait | 5b59a2c |
| 1.6 Index des contenus | fait | c2313e6 |
| 1.7 Authentification | fait | 3579c4a |
| 1.8 Interface : liste | fait | 0b2ae4f |
| 2.1 Front matter sans perte | fait | e84341f |
| 2.2 Formulaire d'une entrée | fait | 49d290f, 4ca13c7 |
| 2.3 Enregistrer et publier | fait | f709d71 |
| 2.4 Créer et supprimer | fait | 197b13f |
| 2.5 Verrou d'édition | fait | a5851b5 |
| 2.6 Pages uniques | fait | 45cca5f |
| 3.1 Champ `photos` sans perte | fait | d8b8bdd |
| 3.2 Traitement d'une image | fait | e485c09 |
| 3.3 Envoi et fichiers en attente | fait | b3f179c |
| 3.4 Gestionnaire de photos | fait | b1087ae |
| 3.5 Date depuis les EXIF | fait | 512bdaa |
| 3.6 Migration du thème « galerie » | fait | 193c571 |
| 3.7 HEIC | reporté (décision de Victor, 15 novembre 2026) | |
| 4.1 Compilation d'aperçu | fait | de15406 |
| 4.2 Routes d'aperçu | fait | 5b2b80f |
| 4.3 Panneau d'aperçu | fait | ec775d4 |
| 5.1 Shortcodes : contrat et lecture sans perte | fait | (ce commit) |
| 5.2 Paquet de l'éditeur | à faire | |
| 5.3 Mode Édition : le texte | à faire | |
| 5.4 Mode Édition : blocs Photo et Galerie | à faire | |
| 5.5 Mode Source et bascule | à faire | |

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

- **Sessions sans stockage** (1.7) : cookie `esquisse_session` = `v1|identifiant|émis|expire|nonce` en base64url + HMAC-SHA256 (clé `CMS_SECRET`). Durée 14 jours, renouvelée (nouveau cookie, même nonce) dès que le cookie a plus d'une heure : 14 jours **glissants** sans réécrire le cookie à chaque requête. Un compte retiré de `CMS_USERS` perd aussitôt sa session.
- **CSRF** (1.7) : jeton = HMAC du nonce de session, vérifié par un middleware sur **tout** `POST` protégé (le corps du formulaire est lu puis rendu au gestionnaire) ; pour un envoi qui n'est pas un formulaire classique (étape 3, envois de photos en JS), le jeton est attendu dans l'en-tête `X-CSRF-Token`. Le formulaire de connexion a aussi son jeton, lié à un cookie pré-connexion (`esquisse_login`, double soumission).
- **Freinage des connexions** (1.7) : compteurs en mémoire par identifiant **et** par IP ; à partir du 5ᵉ échec, chaque tentative doit attendre 5 s, puis 10 s, 20 s… (plafond 15 min), même avec le bon mot de passe ; un succès remet les compteurs à zéro ; oubli après 24 h sans échec. Un identifiant inconnu fait vérifier un hash factice, pour ne pas révéler par le temps de réponse quels comptes existent.
- **Adresse IP du client** (1.7) : dernière valeur de `X-Forwarded-For` (celle ajoutée par Traefik), sinon l'adresse de la connexion. À valider : si l'outil était exposé **sans** proxy, un attaquant pourrait choisir cette valeur et contourner le freinage par IP (le freinage par identifiant reste actif).
- **En-têtes de sécurité** (1.7) : CSP stricte (`default-src 'self'`, aucun script tiers, `frame-ancestors 'none'`), `nosniff`, `Referrer-Policy: same-origin`, `X-Frame-Options: DENY`, `Cache-Control: no-store` sur les pages (les fichiers statiques sont mis en cache 24 h).
- **Routes préfixées explicitement** (1.7) : `Router::nest` d'axum 0.8 ne sert pas `/edition/` ; chaque route est donc déclarée avec le chemin de base en préfixe. `/edition` et `/` redirigent vers `/edition/`.
- **Horloge injectable** (1.7) : module `clock` (trait `Clock`, `ManualClock` pour les tests), utilisé par les sessions, le freinage et, en 2.5, les verrous d'édition.
- **Dépendances `hmac` et `sha2`** (1.7) : signature des cookies et jetons CSRF (RustCrypto, déjà la famille d'`argon2`). `sha2` reste en 0.11.0 : 0.11.1 exige Rust 1.88, au-delà du `rust-version` déclaré.
- **Icônes** (1.7) : `icon.svg` écrite à la main, `icon-192.png` et `icon-512.png` générées par un petit script (iOS n'accepte pas le SVG pour l'écran d'accueil). Le manifeste utilise des adresses relatives, valables quel que soit le chemin de base.

- **Liens de l'accueil vers l'étape 2** (1.8) : les boutons « Nouvelle … » (`/new/<type>`) et les liens des entrées (`/edit/<type>/<slug>`, `/single/<id>`) sont posés dès l'étape 1 ; leurs pages arrivent en 2.2 à 2.6.
- **Accord en genre des libellés** (1.8) : le contrat ne donne que « Série », « Page »… L'outil en déduit « Nouvelle série », « de la série », « l'œuvre » par une règle simple (dernier mot terminé par « e » = féminin ; voyelle = élision). Faux pour quelques mots (« article »), sans conséquence autre que de style. Une clé `gender` dans le contrat serait plus juste : à décider pour une version 2 du contrat.
- **Rafraîchissement du clone** (1.8) : l'accueil (et, en étape 2, l'ouverture d'un formulaire) fait un `pull` au plus toutes les 30 s, sans attendre si une écriture est en cours, pour voir les changements faits ailleurs. Les écritures font toujours leur propre `pull` avant de modifier.
- **Messages après redirection** (1.8) : code dans l'adresse (`?ok=saved`) traduit en message fixe ; aucun texte libre n'est relu depuis l'adresse (pas d'injection possible).
- **`serve` démarre même si le contrat est invalide** (1.8) : l'erreur est journalisée au démarrage et l'interface l'explique ; le site peut être corrigé par un push sans redémarrer l'outil. Configuration invalide ou dépôt inaccessible, en revanche, empêchent le démarrage (message complet).
- **Message « non modifiable »** (1.8) : reformulé pour un non-technicien (« l'en-tête de ce fichier est écrit en TOML… »), tout en restant précis pour un technicien.

- **Édition ciblée du front matter** (2.1) : module `content::yaml`, qui travaille ligne par ligne sur le texte. Un « bloc » de clé = sa ligne + les lignes plus indentées (ou les `- ` d'une liste écrite au niveau de la clé) ; les lignes vides et commentaires qui suivent un bloc au même niveau n'en font pas partie et ne sont jamais touchés. `Document::set` ne fait **rien** si la clé a déjà la valeur demandée, puis vérifie après écriture que le fichier se relit et redonne exactement la valeur (sinon erreur et document inchangé).
- **Style d'écriture des valeurs** (2.1) : chaînes entre guillemets doubles (échappements YAML), sauf si l'ancienne valeur était sans guillemets et que la nouvelle peut le rester sans ambiguïté (`layout: page` → `layout: gallery`) ; dates et nombres sans guillemets ; listes en style « en ligne » `["a", "b"]` comme dans le site ; texte multiligne en bloc littéral `|-` (avec indicateur d'indentation si une ligne commence par un blanc ; repli sur une chaîne entre guillemets pour les textes que YAML ne peut pas relire à l'identique en bloc). Le commentaire en fin de ligne d'une clé modifiée est conservé (`tootId: "…"   # ID du pouet…`).
- **Clé imbriquée vidée** (2.1) : si `fediverse.tootId` était la seule sous-clé, le parent `fediverse:` est retiré aussi (sinon il resterait une clé `null`). S'il reste un commentaire dans le bloc, le parent est gardé.
- **Test aléatoire déterministe** (2.1) : 3 000 chaînes piégeuses (guillemets, `#`, `: `, tabulations, `\u2028`, emoji, « true », « null »…) écrites dans 5 documents types (CRLF, BOM, sans en-tête…) doivent se relire à l'identique. Il a trouvé deux vrais défauts (blocs littéraux commençant par une tabulation ; séparateur de ligne Unicode), corrigés. Passé une fois à 60 000 cas.

- **Modèle de formulaire hors du web** (2.2) : `content::form::EntryForm` lit les valeurs actuelles, normalise saisie **et** valeur actuelle de la même façon (espaces de bord, fins de ligne, lignes vides des listes) et n'écrit que les champs dont la forme normalisée a changé. Conséquence : une date `2026-09-03T10:00:00+02:00` affichée `2026-09-03` et non modifiée garde son heure ; un titre avec espace final non modifié n'est pas réécrit.
- **Valeurs non représentables en lecture seule** (2.2) : une valeur qui ne correspond pas au `kind` (table pour un champ `list`, nombre décimal pour `number`, date dans un format inconnu…) est affichée en lecture seule avec « Valeur trop complexe pour ce formulaire : elle est conservée telle quelle », et n'est jamais écrite.
- **Case à cocher décochée** (2.2) : écrit `false` si la clé existait, n'ajoute rien sinon. Un `choice` dont la valeur actuelle n'est pas dans les options l'affiche « Valeur actuelle : … » et l'accepte tant qu'elle n'est pas changée.
- **Saut de ligne protecteur des `<textarea>`** (2.2) : HTML ignore un saut de ligne placé juste après `<textarea>` ; les gabarits en émettent toujours un, pour qu'un texte commençant par une ligne vide ne la perde pas à l'enregistrement.
- **Noms de champs** (2.2) : `f.<id>` (ex. `f.fediverse.tootId`), pour ne jamais entrer en collision avec `body`, `csrf`, `base` ou `action`.
- **Empreinte du fichier** (2.2) : le formulaire porte un champ caché `base` = SHA-256 du fichier lu ; il sert en 2.3 à détecter une modification faite ailleurs entre l'ouverture et l'enregistrement.

- **Transaction d'écriture** (2.3) : `Repo::transaction` prend le mutex, fait `pull`, appelle l'étape de modification (qui relit le fichier, vérifie l'empreinte, applique, écrit de façon atomique), puis `add`, `commit`, `push`. Push refusé (le distant a avancé) : le commit local est retiré (`reset --keep` vers le commit d'avant), on refait `pull` et on **rejoue l'étape une fois** sur le nouvel état — si un autre fichier a changé, l'enregistrement passe ; si c'est le même fichier, l'empreinte diffère et l'utilisateur voit « Le site a été modifié ailleurs entre-temps : rechargez la page », sa saisie réaffichée. Tout autre échec (réseau, Git) remet le clone dans l'état publié et réaffiche la saisie : le clone ne garde jamais de commit non poussé.
- **Retrait d'un commit local non poussé** (2.3) : c'est la seule « réécriture » faite, sur un commit qui n'a jamais quitté le clone (jamais de `push --force`). Voir « Points à valider ».
- **Publier = retirer `draft`** (2.3) : « Publier » retire la ligne `draft: true` plutôt que d'écrire `draft: false` (valeur par défaut de Hugo, front matter plus propre). Si l'entrée n'était pas en brouillon, « Publier les modifications » se comporte comme « Enregistrer ».
- **Messages de commit** (2.3) : `Michel : modification de la série « Titre »`, `Michel : publication de la série « Titre »` (prénom = premier mot du nom affiché ; titre **après** modification). Auteur et committer = l'utilisateur connecté.
- **Après enregistrement, retour à la liste** (2.3) avec le message adapté : « Brouillon enregistré. Il n'est pas visible sur le site. », « Enregistré. Le site sera à jour dans une à deux minutes. », « Publié. … », « Aucune modification. ».
- **Messages d'erreur Git** (2.3) : les lignes `hint:` de Git sont retirées du résumé, et la classification (push refusé, etc.) se fait sur la sortie complète — défaut réel trouvé par le test de push concurrent.

- **Formulaire de création** (2.4) : le titre (champ `title`) et les champs `required`, préremplis avec les valeurs `default` du contrat (`exif`/`today` → date du jour, en heure locale du serveur). Le fichier créé suit l'ordre des champs du contrat (saisies, sinon valeurs par défaut), puis `draft: true`, sans texte. Une case décochée n'est pas écrite.
- **Slugs** (2.4) : règle du contrat (minuscules, sans accents, `[a-z0-9-]`, 60 caractères au plus, coupés de préférence entre deux mots). Le suffixe `-2`, `-3`… est ajouté si le nom est **pris sur le disque ou exclu par le contrat** (une page « Séries » dans `content/` devient `series-2`, jamais `series`). Un titre sans caractère utilisable (« 🦊 ! ») donne `sans-titre`. Le slug est calculé **après** le `pull`, dans la transaction.
- **Suppression** (2.4) : page de confirmation (« Supprimer définitivement la série « … » et ses photos ? », « et ses photos » seulement si le type a `photos = true`), puis `git rm -r` du dossier dans une transaction. Le dossier est revérifié après le `pull` : nom d'entrée valide, dossier parent canonique = dossier du type (pas de lien symbolique), `index.md` présent. Les fichiers non suivis par Git qui traîneraient dans le dossier ne sont pas effacés.
- **Messages de commit** (2.4) : `Michel : nouvelle série « Titre »`, `Michel : suppression de la série « Titre »`.

- **Verrou d'édition** (2.5) : module `locks`, en mémoire, une entrée par contenu (`serie/<slug>`, `single/<id>`). Ouvrir le formulaire prend ou prolonge le verrou, chaque requête sur l'entrée le prolonge, 15 min d'inactivité le rendent « expiré ». Un verrou expiré n'est **pas** donné silencieusement : l'autre utilisateur voit « Michel modifiait … mais n'a rien fait depuis plus de 15 minutes » et le bouton « Reprendre la main » (exigence du plan). Enregistrer, Publier (y compris sans modification) et Annuler le libèrent ; supprimer l'efface.
- **Écrire exige le verrou** (2.5) : un enregistrement ou une suppression est refusé si quelqu'un d'autre détient le verrou, même expiré (il faut le reprendre explicitement). Son propre verrou expiré, s'il n'a pas été repris, permet encore d'enregistrer. La saisie refusée est réaffichée en lecture seule (`readonly`, donc sélectionnable et copiable, plutôt que `disabled`).
- **Heure du verrou** (2.5) : heure locale du serveur (« 14 h 32 ») ; dans le conteneur, régler `TZ=Europe/Paris` (à documenter à l'étape 6).
- **Liste** (2.5) : pastille « Michel modifie » sur les entrées verrouillées par quelqu'un d'autre (verrous actifs seulement).
- **Verrous oubliés après 24 h** (2.5) sans activité, pour borner la mémoire.

- **Pages uniques** (2.6) : même formulaire, même enregistrement, même verrou que les entrées (type `Target` commun), sans création ni suppression. Commit : `Michel : modification de la page « À propos »`. Un fichier absent est signalé dans la liste et n'est pas éditable (pas de création implicite).
- **Critère de l'étape 2** (2.6) : `tests/e2e.rs` — connexion par le formulaire, modification du titre de « Forêt de brume », vérification sur le dépôt distant nu : **un** commit, auteur « Michel Prouff », **seul** `content/series/foret-de-brume/index.md` modifié, **seule** la ligne `title`. Puis, si `hugo` est présent, clone du distant, compilation, et le nouveau titre figure dans `public/series/foret-de-brume/index.html` (≈ 25 s : Hugo traite les photos du site de test). Sans Hugo : message explicite, test réussi.

- **Barre d'actions sur téléphone** (vérification manuelle) : en 375 px, trois boutons débordaient. La barre fixe du bas ne garde que « Enregistrer » et « Publier » ; « Annuler les modifications » (qui libère le verrou) passe sous le formulaire, à côté de « Supprimer… ».

- **Renforcement après l'étape 2** : tests ajoutés — aucun mot de passe, secret, jeton Git, cookie de session ni jeton CSRF dans les journaux (journal capturé au niveau TRACE, y compris lors d'un échec de push) ; formulaire de plus de 2 Mo refusé (413) ; trois enregistrements simultanés sérialisés par le mutex (trois commits, clone propre) ; fichier en CRLF modifié qui garde ses CRLF ; compte retiré de `CMS_USERS` ou `CMS_SECRET` changée → session invalide ; `check` avec configuration complète, contrat invalide (toutes les erreurs listées), `SITE_DIR` qui n'est pas un dépôt.
- **Message d'en-tête YAML invalide** : « l'en-tête YAML est invalide à la ligne 4 du fichier (détail technique : …) », numéro de ligne du **fichier** ; clé dupliquée → « l'en-tête YAML contient deux fois la même clé ».
- **Test des journaux isolé** dans son propre binaire (`tests/logs.rs`) : `tracing` met en cache l'intérêt de chaque point de journalisation pour tout le processus, ce qui rend un abonné local au fil d'exécution peu fiable quand d'autres tests tournent en parallèle.

- **Avertissements au démarrage** (`serve` et `check`) : fichiers modifiés non enregistrés dans le clone, ou commits locaux non publiés (traces d'un arrêt brutal entre l'écriture et le push). Rien n'est effacé automatiquement — par prudence, même si le clone de `DATA_DIR` est jetable. Un commit local resté là partira avec le prochain enregistrement.
- **Nom affiché** : `<`, `>` et caractères de contrôle refusés dans `CMS_USERS` (Git les refuse dans `--author`).

- **Clé SSH absente ignorée avec `SITE_DIR`** (retour de Victor, 15 novembre) : en local, une variable `GIT_SSH_KEY_FILE` restée dans l'environnement (copiée de `.env.example`) empêchait de démarrer alors que la clé ne sert qu'à pousser sur le dépôt distant en production. Avec `SITE_DIR`, une clé introuvable est désormais ignorée (Git utilise la configuration du développeur) ; sans `SITE_DIR`, le message d'erreur explique à quoi elle sert.

- **Entrées sans liste `photos`** (retour de Victor, 15 novembre) : Esquisse affichait « 0 photo publiée » et rangeait toutes les images dans « non publiées », alors que le thème, dans son repli, les publie toutes ; pire, ajouter une photo puis enregistrer écrivait une liste réduite à cette photo et le site perdait les autres. Désormais (`photos::effective`), une entrée sans `photos` montre exactement ce que publie le site (toutes les images du dossier par nom, titres et légendes de `resources`), avec une explication ; enregistrer sans toucher aux photos n'écrit rien ; la première vraie modification écrit la liste complète (le site garde toutes ses photos).

### Étape 3

- **Écriture de `photos`** (3.1) : nouvelle variante `YamlValue::Records` (liste de tables en style bloc). Les valeurs simples sont écrites sans guillemets quand c'est sans ambiguïté (`src: DSCF1262.jpeg`, `title: Face à face`), entre guillemets sinon ; les clés non gérées d'une photo (`alt`…) sont gardées, leur valeur réécrite en style « en ligne » si elle est complexe (seule réécriture : le bloc `photos` ne contient normalement que des valeurs simples).
- **`cover`** (3.1) : écrite seulement quand l'utilisateur choisit une couverture ; « aucune couverture choisie » retire la clé (le thème prend alors la première photo). Écart avec le plan, qui retirait aussi `cover` quand elle désigne la première photo : cela aurait effacé des `cover` écrites à la main (ex. `foret-de-brume`) sans action de l'utilisateur.
- **`src` d'une photo** (3.1) : un nom de fichier simple (pas de `/`, pas de `..`, pas de fichier caché), sinon la liste est jugée invalide et le gestionnaire passe en lecture seule.

- **Traitement d'une image** (3.2) : module `images`. Format reconnu à la signature ; taille (50 Mo) et nombre de pixels (100 M, lu dans l'en-tête **avant** décodage) vérifiés ; orientation EXIF appliquée ; grand côté ramené à `IMAGE_MAX_EDGE` par Lanczos3 (`fast_image_resize`), jamais agrandi ; JPEG à `IMAGE_QUALITY` ; transparence posée sur du blanc. Dépendances : `image` (jpeg, png, webp), `fast_image_resize`, `kamadak-exif` — toutes pur Rust, versions limitées par `rust-version = 1.85`.
- **EXIF reconstruits** (3.2) : le segment EXIF de sortie est écrit par Esquisse (`images::exif`, petit écrivain TIFF) avec une liste blanche — marque, modèle, vitesse, ouverture, programme, ISO, date et fuseau de prise de vue, correction d'exposition, focale (et équivalent 24×36), marque et modèle d'objectif — plus `Orientation = 1`. GPS, numéros de série, logiciel, auteur, miniature, XMP et bloc Photoshop/IPTC disparaissent par construction. Vérifié sur les vraies photos X-S20 de `tests/images/`.
- **Profil de couleur conservé** (3.2) : écart avec le plan, qui prévoyait « profil sRGB ». Convertir vers sRGB demande un moteur de gestion des couleurs ; supprimer le profil fausserait les couleurs des photos Display P3 (téléphones) ou Adobe RGB. Le profil ICC d'origine est donc recopié tel quel dans le JPEG de sortie.
- **JPEG tronqué refusé** (3.2) : le décodeur remplit en gris la partie manquante d'un fichier coupé, sans erreur. Esquisse vérifie la présence du marqueur de fin après le début des données d'image (en parcourant les segments, pour ne pas confondre avec la fin de la miniature embarquée) et répond « fichier incomplet, l'envoi a sans doute été interrompu » : la photo pourra être renvoyée.
- **`opt-level = 1` en développement** (3.2) : le code générique d'`image` est compilé dans la crate Esquisse ; sans optimisation, traiter une vraie photo prenait 6,5 s par test (0,5 s désormais). Contrepartie : compilation un peu plus lente.
- **HEIC** (3.2) : reconnu et refusé avec « Les photos HEIC (iPhone) ne sont pas encore acceptées : exportez-la en JPEG, ou réglez l'iPhone sur « Le plus compatible » » jusqu'à la sous-étape 3.7.

- **Envoi des photos** (3.3) : `POST /photos/<type>/<slug>` en `multipart/form-data`. Avec le script (3.4), une photo par requête, jeton CSRF dans l'en-tête `X-CSRF-Token`, réponse JSON. **Sans JavaScript**, le bouton « Envoyer les photos choisies » soumet **tout le formulaire** vers cette adresse (`formaction`, jeton CSRF dans l'adresse) : les photos sont traitées et le formulaire se réaffiche avec la saisie en cours, rien n'est perdu ni enregistré. Pour ces envois, le middleware CSRF ne lit pas le corps (jusqu'à 400 Mo, chaque photo limitée à 50 Mo, lue par morceaux et abandonnée au-delà).
- **Photos en attente** (3.3) : `DATA_DIR/pending/<type>/<slug>/<utilisateur>/` + `order.txt` (ordre d'envoi). Noms uniques par rapport au dossier de l'entrée et aux autres envois. « Enregistrer »/« Publier » les **copie** dans le dossier de l'entrée, les ajoute à la fin de `photos` et fait **un seul commit** (« … (2 photos ajoutées) ») ; l'attente n'est vidée qu'après le push réussi — en cas d'échec, rien n'est perdu. « Annuler » et la suppression de l'entrée la vident ; au démarrage, les attentes de plus de 24 h sont supprimées.
- **`DATA_DIR` doit être accessible en écriture** (3.3) : `serve` crée `pending/` et `cache/thumbs/` et s'arrête avec un message clair sinon. **Avec `SITE_DIR` et sans `DATA_DIR`**, le défaut est `esquisse-data` dans le répertoire temporaire du système (au lieu de `/data`, non accessible sur un poste de travail) : essayer l'outil en local ne demande aucun réglage de plus (retour de Victor, 13 novembre).
- **Vignettes** (3.3) : `GET /thumb/<type>/<slug>/<fichier>?w=…` (`&pending=1` pour ses propres photos en attente), largeurs limitées à 160, 320 et 640 px, JPEG qualité 75 sans métadonnées, mises en cache dans `DATA_DIR/cache/thumbs` (clé : chemin, taille et date du fichier), jamais commitées.
- **Traitement en parallèle borné** (3.3) : un sémaphore limite le nombre de photos traitées en même temps au nombre de cœurs ; le décodage tourne dans `spawn_blocking`.

- **Gestionnaire de photos sans JavaScript** (3.4) : l'état (ordre, titres, légendes, photos en attente, couverture) voyage dans des champs cachés du formulaire (`ph.src`, `ph.pending`, `ph.title`, `ph.caption` répétés dans l'ordre, `ph.cover`, `ph.state`). Chaque action (« ↑ », « ↓ », « Couverture », « Retirer », « Ajouter à la série ») est un bouton du formulaire : le serveur applique l'action et réaffiche la page, **toute la saisie conservée**, sans rien enregistrer ; l'adresse se termine par `#photos` pour revenir à la section. Un bouton « par défaut » invisible en tête de formulaire fait qu'Entrée dans un champ enregistre au lieu de déclencher la première action photo.
- **Enregistrement** (3.4) : l'ordre, les titres, les légendes et la couverture viennent de cet état ; les photos en attente sont copiées dans le dossier (renommées si besoin, la couverture suit) ; les photos **retirées** de la liste voient leur fichier supprimé (`git rm`, toujours dans l'historique) ; les fichiers du dossier hors liste ne sont jamais touchés ; les clés non gérées d'une photo (`alt`…) sont conservées. Une `cover` qui désigne un fichier hors liste (anciennes séries) est conservée telle quelle. Commit : « … (2 photos ajoutées, 1 photo retirée) ». Une photo en attente non mentionnée par le formulaire (envoyée depuis un autre onglet) est ajoutée à la fin plutôt qu'oubliée.
- **Script `photos.js`** (3.4), facultatif, servi par le binaire (compatible CSP) : envoi photo par photo avec barre de progression et bouton « Réessayer » en cas d'échec, envois successifs (un à la fois, pour ne pas saturer la 4G), dépôt de fichiers sur la section, actions sans rechargement, réordonnancement en glissant une poignée « ⠿ » (souris ou doigt, `pointer events`) en plus de « ↑/↓ ». Retirer une photo en attente prévient le serveur pour l'effacer de l'attente. Choix : une poignée plutôt qu'un appui long sur la photo, plus fiable au doigt (pas de conflit avec le défilement) — à valider sur vrai téléphone.

- **Date d'après les EXIF** (3.5) : `default = "exif"` est désormais distinct de `"today"` dans le contrat (les deux donnent la date du jour à la création). Pour une entrée **en brouillon** de ce type, la date affichée devient la date de prise de vue **la plus ancienne** des photos en attente, **si elle est antérieure** à la date actuelle (typiquement le jour de la création) ; un texte d'aide l'explique sous le champ. Rien n'est écrit tant qu'on n'enregistre pas. Le script fait de même dès qu'une photo arrive (date de prise de vue renvoyée par le serveur), sauf si l'utilisateur a déjà modifié la date. Pas de proposition pour une entrée publiée, ni si la date est déjà plus ancienne que les photos. Écart avec le plan (« date non modifiée à la main ») : cette information n'est pas conservée ; la règle « seulement si plus ancienne » s'en approche sans rien stocker.

- **Thème « galerie » migré** (3.6), dans `tests/fixtures/site-photo/themes/galerie` : nouveau partiel `photos.html` (photos publiées dans l'ordre de `photos`, titre et légende ; avertissement Hugo pour un fichier du dossier hors liste ou une entrée de liste sans fichier), `photo-item.html` (une photo par nom, pour les shortcodes), `photo-data.html` reçoit titre et légende au lieu de les lire dans `resources` ; la série, la page `gallery`, la carte, la couverture, le flux RSS et les shortcodes `galerie` et `photo` utilisent `photos`. `{{< galerie >}}` sans argument = photos publiées, dans l'ordre choisi. **Repli temporaire** : une page sans `photos` garde l'ancien affichage (toutes les images par nom, titres et légendes de `resources`) — vérifié : le site actuel compile à l'identique.
- **Contenu du site de test laissé non migré** (3.6) : écart avec le plan. Garder les fixtures « avant migration » permet de tester la commande et le repli à chaque exécution ; les tests migrent une copie.
- **`esquisse migrate-photos <dossier> [--dry-run]`** (3.6) : remplit `photos` (ordre = nom de fichier, comme l'ancien thème ; titres et légendes repris de `resources`, motifs `*`/`?` compris ; `cover` conservée ; `resources` laissée en place), ignore les entrées déjà migrées ou sans photo, signale celles qu'elle ne peut pas modifier (TOML). Elle **ne commite pas** (écart avec le plan) : les gabarits du thème doivent partir dans le même commit, et une commande ne peut pas les écrire à ta place.
- **Procédure pour ton site** : copier les gabarits de `tests/fixtures/site-photo/themes/galerie/layouts` dans ton dépôt, lancer `esquisse migrate-photos <dépôt> --dry-run` puis sans `--dry-run`, vérifier avec `hugo server`, commiter le tout ; retirer `resources` à la main plus tard.

- **Critère de l'étape 3** : `tests/e2e_photos.rs` — nouvelle série, trois photos (une de 3200 px, une avec GPS et orientation 6, un PNG), réordonnancement, couverture sur la deuxième, légende sur la première, « Publier » : **un** commit après la création avec `index.md` et trois JPEG (3000 px au plus, orientation appliquée, sans GPS ni numéro de série), `photos`, `cover` et date (proposée d'après la plus ancienne photo) exacts ; avec Hugo, galerie dans l'ordre choisi avec la légende, et carte de l'accueil sur la couverture. Passe.
- **Vérification dans le navigateur** (largeur téléphone, site de test migré) : vignettes, actions sans rechargement, envoi par le script (dépôt de fichier simulé), glisser avec la poignée, enregistrement → un commit, photo en tête de liste, légende écrite. Défaut trouvé et corrigé : après mise à jour, le navigateur gardait l'ancienne feuille de style en cache (le paramètre `?v=` était la version de la crate) ; il est désormais une empreinte du contenu des fichiers statiques.

### Étapes 4 et 5 (plan, 20 décembre 2026)

- **Étapes 4 et 5 traitées ensemble** : Victor demande un éditeur « comme Ghost » avec trois modes (Édition, Source, Aperçu) ; le panneau d'aperçu dépend de l'aperçu Hugo (étape 4), qui n'était pas encore fait. Plan : `docs/plan-etapes-4-5.md`, branche `dev/etapes-4-5`.
- **Éditeur CodeMirror 6 en « aperçu en direct »** plutôt qu'un WYSIWYG à modèle propre (Tiptap/ProseMirror, Milkdown) : le document reste du Markdown, rien n'est régénéré, donc la règle « identique à l'octet près » tient par construction. Contrepartie : les marques Markdown réapparaissent sous le curseur.
- **Écart au cadrage, validé par Victor** : le cadrage prévoit « zone de texte Markdown avec barre d'outils » et « aucune dépendance JavaScript lourde ». Assoupli pour l'éditeur seulement (≈ 80–90 Ko compressé), avec repli sur la zone de texte sans JavaScript.
- **Aperçu isolé** : le HTML du thème est servi avec `Content-Security-Policy: sandbox` et dans une `iframe sandbox`, pour qu'aucun script du thème ne puisse agir sur Esquisse.

- **Module `preview`** (4.1) : espace par utilisateur `DATA_DIR/preview/<utilisateur>/` avec `site/` (copie du clone) et `public/` (site compilé). La copie est **incrémentale** : un fichier n'est recopié que si sa taille ou sa date diffère, et la copie reçoit la date de l'original ; un fichier modifié par la surcouche a donc une autre date et revient à l'original à la compilation suivante. `.git` (et les fichiers `.git` des sous-modules) et les liens symboliques sont ignorés. La copie se fait **sous le verrou d'écriture du dépôt**, pour ne jamais copier un enregistrement à moitié écrit.
- **Surcouche = même code que l'enregistrement** (4.1, pour 4.2) : `Previewer::build` reçoit une fonction qui écrit dans la copie. L'étape de transaction de « Enregistrer » (`|dir| … -> Prepared`) travaille déjà sur un dossier : en 4.2, elle sera extraite pour servir aux deux, ce qui garantit que l'aperçu montre exactement ce que « Publier » produirait.
- **Une seule compilation Hugo à la fois sur l'instance** (4.1), au lieu de deux prévues au plan : le cache des images traitées par Hugo est **partagé** par tous les utilisateurs (`DATA_DIR/cache/hugo-resources`, via `HUGO_RESOURCEDIR`) et deux Hugo qui l'écrivent en même temps pourraient abîmer une image. Avec le cache, une recompilation du site de test prend 0,14 s (la toute première : 27 s pour 198 images). Pour un même utilisateur, seule la demande la plus récente est compilée (les demandes en attente plus anciennes finissent en « remplacée »).
- **Cache de Hugo par variables d'environnement** (4.1) : `hugo list all` (correspondance fichier → adresse de la page) refuse `--cacheDir` ; `HUGO_CACHEDIR` et `HUGO_RESOURCEDIR` servent aux deux commandes, lancées en parallèle. Adresses rendues relatives à la racine du site (le chemin de base de `baseURL` est retiré), pour fonctionner aussi avec un site servi sous un sous-chemin.
- **Hugo en snap et `/tmp`** (4.1) : un Hugo installé en snap ne lit pas `/tmp`, où se trouve `DATA_DIR` par défaut en local (avec `SITE_DIR`). En cas d'échec de compilation dans `/tmp`, le message le dit et propose de placer `DATA_DIR` dans le dossier personnel. À revoir en 4.2 si c'est gênant à l'usage (ex. défaut local dans `~/.cache/esquisse`).
- **Tests d'aperçu** (4.1) : `tests/preview.rs`, ignorés proprement sans Hugo. Ils partagent un cache Hugo conservé entre deux exécutions (`target/tmp/hugo-cache-apercu`) et s'exécutent l'un après l'autre : 5 s au lieu de 30 s par test. Le premier compare l'aperçu sans modification, fichier par fichier, au site compilé à la main par Hugo : identiques.

- **Même code que l'enregistrement** (4.2) : l'étape d'écriture de « Enregistrer » est extraite en `edit::write_submission` (entrée `Submission`, possédée), appelée par la transaction Git **et** par l'aperçu sur la copie ; l'aperçu supprime en plus de la copie les photos qu'un enregistrement retirerait. Les tests d'enregistrement existants passent sans changement.
- **Adresse de l'aperçu à jeton secret, sans session** (4.2), écart avec le plan (« connexion exigée ») : les pages sont servies sous `/apercu/<jeton>/…`, où le jeton (16 octets aléatoires) est propre à l'utilisateur, gardé en mémoire et oublié à la déconnexion (et au redémarrage). Raison : la page est isolée par `sandbox` (origine opaque) ; dans ce cadre, le navigateur **n'envoie pas** le cookie `SameSite=Strict` avec les images et feuilles de style de la page, qui seraient toutes refusées. Les pages servies : `Content-Security-Policy: sandbox allow-scripts allow-popups allow-popups-to-escape-sandbox; frame-ancestors 'self'`, `X-Frame-Options: SAMEORIGIN`, `Referrer-Policy: no-referrer` (le jeton ne fuit pas vers les liens externes du thème). Le jeton ne donne accès qu'au site compilé, en lecture.
- **Routes** (4.2) : `POST /preview/entry/<type>/<slug>` et `POST /preview/single/<id>` (plutôt que `/apercu/<type>/<slug>` au plan, qui se serait mélangé avec les adresses des pages servies). Verrou d'édition et CSRF exigés comme pour « Enregistrer ». Réponse JSON (`url`, `warnings`) pour le script ; sans script, le bouton « Aperçu » (`formaction`, `formtarget="_blank"`) ouvre la page dans un nouvel onglet. Dossier sans `/` final : redirection ; `..` et liens symboliques sortant du site compilé : 404 (la page `404.html` du thème si elle existe). Images et feuilles de style : `ETag` + `no-cache` (revalidées, 304) ; HTML : `no-store`.
- **Petit script injecté dans les pages d'aperçu** (4.2, pour 4.3) : `static/preview-frame.js`, ajouté avant `</body>`, signale la position de défilement à Esquisse (`postMessage`) et y revient après une mise à jour (`?esq-y=…`) ; le reste du HTML de Hugo n'est pas modifié.
- **Tests du web** (4.2) : `tests/web_preview.rs` ; le cache d'images de Hugo de l'application de test est un lien vers le cache partagé des tests (`common::share_hugo_cache`).

- **Panneau d'aperçu** (4.3) : `static/preview.js`, facultatif. Écran ≥ 1000 px : formulaire à gauche, page à droite (moitié de l'écran chacun), mise à jour 1,5 s après la dernière frappe et aussitôt après un changement de photos (événement `esquisse:photos` émis par `photos.js`) ; une seule demande à la fois, la suivante part à la fin de la précédente ; une erreur Hugo s'affiche au-dessus de la dernière version réussie ; position de défilement gardée (message de la page d'aperçu, puis `?esq-y=`). Le choix « ouvert / fermé » est mémorisé (`localStorage`). Téléphone : plein écran, « Retour à l'édition » en bas, pas de mise à jour automatique ; Échap referme.
- **`integrity` retiré des pages d'aperçu** (4.3, trouvé à l'essai dans Firefox) : le thème protège sa feuille de style et son script par `integrity="sha256-…"` ; depuis une page isolée (origine opaque), le navigateur ne peut pas vérifier cette empreinte et **refuse** les fichiers (page sans mise en forme). Seule modification du HTML de Hugo à l'aperçu (en plus du petit script) ; le site publié garde ses attributs. Ajout de `Access-Control-Allow-Origin: *` sur les fichiers d'aperçu pour les polices (toujours chargées en mode CORS) ; la lecture exige toujours l'adresse secrète.
- **Vérification à l'essai** (4.3) : site de test local (port 8091). Dans le navigateur intégré à l'application : panneau ouvert, une seule recompilation après la saisie d'un titre, titre visible dans la page compilée, dépôt du site inchangé ; disposition téléphone (plein écran, retour en bas) correcte. Ce navigateur **refuse d'afficher les cadres** (`ERR_BLOCKED_BY_CLIENT`) : le rendu de la page dans le panneau a donc été vérifié avec Firefox en mode sans écran sur l'adresse d'aperçu (thème, polices et photos présents, titre non enregistré affiché). **À vérifier par Victor** dans un navigateur ordinaire : la page dans le panneau, à droite.

- **Shortcodes lus aussi dans les blocs de code** (5.1, écart au plan) : le plan disait « hors blocs de code », mais Hugo exécute les shortcodes **partout**, blocs de code compris ; seul le commentaire `{{</* … */>}}` les rend littéraux (vérifié avec Hugo 0.172). Esquisse suit Hugo : un bloc de code qui contient `{{< photo … >}}` affichera donc une photo dans l'éditeur, comme sur le site.
- **Déclaration des shortcodes dans `cms.toml`** (5.1) : `[[shortcodes]]` avec `id`, `label`, `kind = "photo" | "gallery"`, `src`, `caption` (photo seulement), `[[shortcodes.params]]` (avec `options` facultatives). `src` est obligatoire dès qu'il y a une légende ou des paramètres, car Hugo refuse de mélanger paramètres nommés et positionnels : ajouter une légende à `{{< photo "a.jpg" >}}` donne `{{< photo src="a.jpg" legende="…" >}}`. Les tables `[[shortcodes]]` ne sont plus « acceptées et ignorées » : elles sont validées (`docs/contrat-theme.md` mis à jour, cas d'erreur dans `tests/contracts/shortcodes.toml`). Le contrat du thème de test déclare `galerie` et `photo`.
- **Réécriture au plus juste** (5.1) : modifier un bloc ne touche que les paramètres qui changent, dans le texte de sa balise ; le style d'écriture est gardé (`"…"`, `` `…` ``, sans guillemets, plusieurs lignes, `%`). Balises appariées, fermantes, non déclarées, déjà mélangées, commentaires : du texte, jamais réécrit. Galerie : vide = toutes les photos, virgules = liste, `*`/`?`/`[` = motif (gardé tel quel).
- **Vecteurs de test partagés** (5.1) : `tests/shortcodes/vecteurs.json`, lu par `tests/shortcodes.rs` et, à l'étape 5.2, par les tests JavaScript. Les balises y sont désignées par leur **texte source**, pas par des positions (octets en Rust, unités UTF-16 en JavaScript). Ajout de **`serde_json` en dépendance de test seulement**, pour lire ces vecteurs (crate très répandue, déjà présente dans l'arbre des dépendances via axum).
- **Photos citées introuvables** (5.1) : après un enregistrement, si le texte cite une photo absente du dossier de l'entrée (ou si l'entrée n'est pas un dossier `index.md`/`_index.md`), la liste affiche un avertissement (`?missing=…`) ; l'enregistrement a bien lieu (on ne bloque pas un texte en cours d'écriture).
- **Retirer une photo placée dans le texte** (5.1) : sans JavaScript, la page redemande (« Retirer quand même » / « Garder la photo », actions `ph-remove-anyway:` et `ph-keep:`) ; avec `photos.js`, une boîte de confirmation du navigateur. C'est le texte **tel que saisi** (non enregistré) qui compte.
- **`esquisse check`** affiche aussi les shortcodes déclarés (« 2 bloc(s) pour l'éditeur (galerie, photo) »).

## Points à valider par Victor

Réponses de Victor (13 novembre 2026) :

1. **Retrait d'un commit local non poussé** (2.3) : **validé**.
2. **Deux boutons pour une entrée publiée** (2.2) : **un seul bouton** demandé. Fait : brouillon → « Enregistrer » + « Publier » ; entrée publiée → « Publier les modifications » seul.
3. **Page unique dont le fichier est absent** (1.5) : **décidé — proposer de la créer.** Fait : la liste affiche « Cette page n'existe pas encore : touchez-la pour la créer » ; la page explique qu'elle sera visible dès sa création, puis « Créer la page » écrit le fichier (défauts des champs, libellé comme titre), commite (« Michel : création de la page « À propos » ») et ouvre le formulaire. Pas de `draft: true` : vérifié avec Hugo 0.169, un `content/_index.md` en brouillon supprime la page d'accueil du site publié. `contrat-theme.md` mis à jour (avertissement au lieu d'erreur, section « Pages uniques absentes »).
4. **Adresse IP derrière le proxy** (1.7) : sans souci pour l'infrastructure de Victor (tout derrière Traefik) ; **documenté** dans le README (« Notes de déploiement ») pour les usages futurs en open source.
5. **Fuseau horaire** (2.4, 2.5) : noté ; `TZ=Europe/Paris` documenté dans le README, à reprendre dans l'image Docker (étape 6).
6. **Accord en genre des libellés** (1.8) : **décidé — clé facultative `gender`.** Fait : `gender = "m"` ou `"f"` sur un `[[types]]` ; sans elle, l'heuristique reste utilisée. Valeur inconnue = erreur de validation. `contrat-theme.md` mis à jour (section « Genre du libellé »).
7. **Validation sur vrais téléphones** : d'accord, à faire.

## Résumé de fin de session

### Ce qui marche

Étapes 1 et 2 terminées, chacune avec ses tests ; **169 tests** passaient en fin d'étape 2 (`cargo test`), `cargo fmt` et `cargo clippy --all-targets -- -D warnings` sont propres. Rien n'a été poussé ; tout est sur la branche `dev/etapes-1-2`.

- **Ligne de commande** : `esquisse serve`, `hash-password` (deux saisies sans écho, ou une ligne sur l'entrée standard), `secret`, `check` (configuration + dépôt + contrat, toutes les erreurs d'un coup ; `check --site <dossier>` pour le contrat seul).
- **Configuration** par variables d'environnement (+ variantes `_FILE`), erreurs toutes listées en français, secrets jamais affichés.
- **Dépôt** : clone de `GIT_REPO` dans `DATA_DIR/repo` (ou `SITE_DIR` tel quel), appels au binaire `git` avec délai de 60 s, clé SSH ou jeton HTTPS (jamais écrit sur disque ni dans les journaux), mutex d'écriture vérifié à la compilation, jamais de `push --force`.
- **Contrat de thème** : résolution, parseur et validation complète conformes à `contrat-theme.md` ; le contrat du site de test est valide.
- **Connexion** : Argon2id, cookie signé `HttpOnly; Secure; SameSite=Strict` de 14 jours glissants, CSRF sur tout `POST`, freinage après 5 échecs, en-têtes de sécurité (CSP stricte).
- **Liste** : séries, pages et pages uniques, brouillons, entrées non modifiables expliquées, pastille « Michel modifie ».
- **Édition** : formulaires générés depuis le contrat (7 types de champs + texte Markdown), validation côté serveur, front matter modifié **ligne par ligne sans perte** (octet pour octet si rien ne change ; clés inconnues, commentaires, CRLF, absence de saut de ligne final conservés), enregistrement / publication (commit au nom de l'utilisateur, push, reprise si le distant a avancé, saisie jamais perdue), création avec slug, suppression confirmée, verrou d'édition de 15 min avec reprise, pages Accueil et À propos.
- **Critère de l'étape 2** vérifié par `tests/e2e.rs`, compilation Hugo comprise (Hugo 0.169 présent sur la machine).
- Vérification manuelle dans le navigateur intégré, en largeur téléphone (375 px) et en mode sombre : connexion, liste, formulaire, enregistrement (un commit, une ligne modifiée). Un débordement de la barre d'actions a été trouvé et corrigé.

### Tester à la main

```bash
# 1. Une copie du site de test, en dépôt Git (sans remote : les commits restent locaux)
cp -r tests/fixtures/site-photo /tmp/site-essai
git -C /tmp/site-essai init -q -b main
git -C /tmp/site-essai add -A
git -C /tmp/site-essai -c user.name=Essai -c user.email=essai@example.fr commit -qm init

# 2. Un compte et une clé
cargo run -q -- hash-password            # taper deux fois un mot de passe, copier le hash
cargo run -q -- secret                   # copier la clé

# 3. Lancer (remplacer HASH et CLE ; mettre la valeur de CMS_USERS entre apostrophes à cause des $)
export CMS_USERS='michel:HASH:Michel Prouff:michel@example.fr'
export CMS_SECRET=CLE
export CMS_PUBLIC_URL=http://localhost:8080/edition
export SITE_DIR=/tmp/site-essai
export SITE_PUBLIC_URL=https://photo.example.fr
cargo run -- check
cargo run -- serve
```

Puis ouvrir <http://localhost:8080/edition/>, se connecter avec `michel` et le mot de passe choisi, modifier une série, et regarder le résultat avec `git -C /tmp/site-essai log -p -1`. Pour tester le push, utiliser `GIT_REPO=/chemin/vers/un/depot.git` (dépôt nu local) avec `DATA_DIR=/tmp/esquisse-data` au lieu de `SITE_DIR`. Pour voir le verrou, se connecter avec un second compte dans une fenêtre de navigation privée.

### Étape 3 (photos) — état au 13 novembre 2026

Sous-étapes 3.1 à 3.6 terminées (3.7 HEIC reportée), étape fusionnée dans `main` le 15 novembre, critère de l'étape (`tests/e2e_photos.rs`) vérifié, **215 tests** verts, branche `dev/etape-3` (non fusionnée, non poussée). Le parcours « créer une série complète » fonctionne : création, envoi (formulaire simple ou script avec progression), réduction et nettoyage des EXIF, ordre (boutons ou glisser), couverture, titres et légendes, retrait, date proposée, publication en un commit.

Pour essayer à la main : comme pour les étapes 1-2 (avec `SITE_DIR`, `DATA_DIR` n'est plus nécessaire) ; migrer d'abord une copie du site avec `esquisse migrate-photos <copie>`.

Reste :
- **3.7 HEIC : reporté** (15 novembre 2026). Michel n'a pas d'iPhone : fonctionnalité secondaire, à reprendre plus tard (installer `libheif-dev` et `libheif-plugin-libde265`, trouver une photo d'iPhone). D'ici là, un HEIC est refusé avec un message clair ; Safari sur iPhone convertit en général les photos en JPEG à l'envoi, ce qui couvre déjà une bonne partie des cas.
- Appliquer la migration du thème à ton vrai dépôt (procédure ci-dessus, section « Décisions », 3.6).
- Essais sur vrais téléphones (envoi depuis la photothèque, glisser au doigt).

### Ce qui reste (hors périmètre de cette session)

- Étape 3 (photos : envoi, réduction, EXIF, champ `photos`, migration du thème « galerie »), étape 4 (aperçu Hugo), étape 5 (éditeur Markdown, blocs Photo et Galerie), étape 6 (historique et annulation, image Docker, documentation d'installation). Pistes notées pour l'étape 3 : l'en-tête `X-CSRF-Token` est déjà accepté pour les envois en JavaScript ; `photos` et `cover` sont déjà réservés par le contrat et préservés par l'éditeur.
- Essais sur de vrais téléphones.
