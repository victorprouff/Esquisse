# Esquisse — surcouche d'édition pour Hugo (cadrage)

12 novembre 2026 · Victor

> Copie du document de cadrage. La version de référence est le document partagé ; ce fichier sert de contexte au développement.

## Vision et public visé

Esquisse est un outil d'édition web, écrit en Rust, qui permet de publier du texte et des images sur un site Hugo sans se prendre la tête. Le site publié reste du HTML et du CSS statiques ; toute la lourdeur se limite au moment de l'édition et de la compilation.

**Public visé** : une personne qui veut publier simplement, dans un endroit épuré, sans la lourdeur de WordPress, mais avec assez de fonctionnalités pour ne pas se sentir bridée. Premiers utilisateurs : Victor (site photo) et Michel (site de peinture).

**Ce que l'outil n'est pas** :

- un éditeur universel pour n'importe quel thème Hugo : il édite les thèmes qui déclarent leur contrat (voir plus bas) ;
- un clone de WordPress : pas d'extensions, pas de constructeur de pages, pas de base de données de contenu ;
- un outil de gestion de Git : Git est un détail d'implémentation invisible pour l'utilisateur.

**Ce qui a motivé le projet** : Ghost consomme plus de 600 Mo de RAM pour un site vitrine, et l'essai de Sveltia CMS a montré qu'un CMS générique basé sur Git gère mal les photos (images non enregistrées, photos du dossier invisibles, interface trop complexe pour un utilisateur non technicien).

## Principes directeurs

1. **Le site publié est statique.** L'outil ne sert jamais le site public ; il produit des fichiers que Hugo compile.
2. **Git est la seule source de vérité.** Contenu et photos vivent dans le dépôt. L'outil n'a pas de base de données de contenu : on peut le supprimer, le site et son historique restent.
3. **Une instance par site.** Un conteneur léger par site, déployé dans le même compose que le site. Le multi-sites = plusieurs instances.
4. **Configuration par variables d'environnement.** Un technicien installe l'outil ; l'utilisateur ne voit jamais de réglage technique.
5. **Authentification indépendante de Git.** Les utilisateurs ont un identifiant et un mot de passe, sans compte sur une forge.
6. **Ce qu'on voit est ce qui sera publié.** L'aperçu est rendu par Hugo avec le vrai thème, pas par une imitation.
7. **Rien d'implicite entre le thème et l'outil.** Ce que l'outil affiche et ce que le thème publie viennent des mêmes déclarations (le contrat de thème), pour éviter le décalage vu avec Sveltia.
8. **Léger par défaut.** Cible : un binaire unique, moins de 30 Mo de RAM au repos, aucune dépendance JavaScript lourde côté interface.

## Parcours utilisateurs clés

**Publier une nouvelle série (le parcours qui doit être parfait)**

1. Se connecter (identifiant et mot de passe).
2. Cliquer sur « Nouvelle série », saisir un titre.
3. Glisser-déposer un lot de photos : elles apparaissent en vignettes au fur et à mesure de leur réduction.
4. Réordonner par glisser-déposer, choisir la couverture, ajouter un titre ou une légende sur les photos qui le méritent.
5. Écrire quelques lignes de présentation, ajouter le lieu et la date (préremplie depuis les EXIF).
6. Cliquer sur « Aperçu » : la série s'affiche exactement comme sur le site.
7. Cliquer sur « Publier » : un message indique que le site sera à jour dans une ou deux minutes.

**Corriger un texte ou une légende** : ouvrir la série depuis la liste, modifier, publier. Moins d'une minute.

**Écrire une page ou un article** : un éditeur de texte simple (titres, gras, liens, listes) avec des blocs « Photo » et « Galerie » qui choisissent parmi les photos de la page.

**Revenir en arrière** : chaque publication est un commit ; un historique simple (date, auteur, quoi) permet d'annuler la dernière publication. Le détail Git n'est jamais montré.

**Installer (technicien)** : ajouter le service au compose du site, définir les variables d'environnement, générer les mots de passe hachés avec la commande fournie, déployer.

## Interface : le téléphone d'abord

L'interface est conçue d'abord pour le téléphone, puis élargie pour l'ordinateur : le parcours « publier une série » doit pouvoir se faire entièrement au téléphone, photos comprises. C'est là que Michel a ses photos, et c'est là qu'il est le plus à l'aise pour les envoyer.

**Ajout de photos**

- Un gros bouton « Ajouter des photos » ouvre la photothèque du téléphone (sélection multiple) ou l'appareil photo.
- Formats des téléphones acceptés dès la v1, y compris HEIC (iPhone).
- Envoi photo par photo, avec une progression visible sur chaque vignette ; une photo qui échoue (réseau mobile coupé) se relance sans tout recommencer.
- On peut continuer à saisir le titre et le texte pendant l'envoi.

**Manipulation au doigt**

- Réordonner : appui long puis glisser, et des boutons « monter / descendre » pour qui n'y arrive pas.
- Toucher une photo ouvre une fiche plein écran : titre, légende, « Mettre en couverture », « Retirer ».
- Cibles tactiles d'au moins 44 px, aucune action cachée derrière un survol.
- Actions principales toujours accessibles en bas d'écran, à portée de pouce : « Aperçu » et « Publier ».

**Lisibilité et confort**

- Texte de 17 px minimum, contrastes suffisants, mode sombre selon le réglage du téléphone.
- Un seul niveau de navigation : liste des entrées, puis l'entrée. Pas de menus imbriqués.
- Le clavier ne masque jamais le champ en cours de saisie ; barre d'outils de texte réduite (gras, titre, lien, liste) juste au-dessus du clavier.
- Session longue (14 jours) et champs compatibles avec les gestionnaires de mots de passe, pour ne pas retaper le mot de passe sur un petit clavier.
- Installable sur l'écran d'accueil comme une application (manifeste web et icône), sans passer par un magasin d'applications. Pas de mode hors ligne en v1.
- Pages légères : moins de 100 Ko hors images, vignettes de petite taille, pour rester rapide en 4G.

**Sur ordinateur**

La même interface, élargie : grille de vignettes plus grande, glisser-déposer de fichiers ou d'un dossier entier depuis l'explorateur, aperçu à côté du formulaire, raccourcis clavier pour enregistrer et publier.

**Validation** : chaque étape de la feuille de route est testée sur un vrai iPhone (Safari) et un vrai téléphone Android (Chrome), pas seulement dans le simulateur d'un navigateur de bureau.

## Périmètre de la première version

La v1 est terminée quand Michel peut publier seul une nouvelle série de peintures, de la connexion à la mise en ligne.

| Dans la v1 | Plus tard |
| --- | --- |
| Connexion par comptes déclarés en variables d'environnement | Gestion des comptes depuis l'interface |
| Liste, création, modification et suppression des entrées (séries, pages) | Brouillons partagés, relecture avant publication |
| Glisser-déposer de photos, réduction automatique, vignettes, réordonnancement, couverture, titre et légende par photo | Recadrage et retouches simples |
| Champs déclarés par le contrat de thème (texte, texte long, date, liste, choix, nombre, case à cocher) | Champs avancés (relations entre entrées, champs répétés complexes) |
| Éditeur de texte simple (Markdown) avec blocs Photo et Galerie | Édition visuelle directement sur la page |
| Aperçu réel par Hugo | Aperçu partageable par lien |
| Publication : commit, push, déploiement par webhook | Publication programmée |
| Historique simple et annulation de la dernière publication | Comparaison entre versions |
| Accueil et À propos modifiables | Menus et réglages du site depuis l'interface |
| Interface en français, pensée d'abord pour le téléphone, installable sur l'écran d'accueil | Application native, mode hors ligne, autres langues |

Hors projet : newsletter, ActivityPub et commentaires restent gérés par le thème et des services externes (Listmonk, n8n, fédivers).

## Architecture générale et flux de publication

Seul l'outil d'édition écrit dans le dépôt ; le site reste statique.

```
Navigateur ──HTTPS──▶ Esquisse (Rust, /edition) ──push──▶ Dépôt Git ──webhook──▶ Dokploy (build Hugo)
(Michel, Victor)          │  photos, aperçu                (contenu, photos,              │
                          │                                 source de vérité)              ▼
                          ▼                                                          Site statique
                 Volume /data : clone du dépôt,                                     (nginx, HTML/CSS)
                 caches (jetable)
```

L'outil garde un clone du dépôt dans son volume : il y écrit les fichiers, y lance Hugo pour l'aperçu, puis pousse un commit. La suite ne change pas par rapport à aujourd'hui : le webhook déclenche le build Dokploy, qui remplace le site statique. Si l'outil est arrêté, le site continue de fonctionner normalement.

## Configuration : variables d'environnement

Toute la configuration passe par l'environnement ; les secrets peuvent aussi être lus depuis un fichier (`*_FILE`), pour les secrets Docker.

| Variable | Obligatoire | Rôle | Exemple |
| --- | --- | --- | --- |
| `CMS_USERS` | oui | Comptes : identifiant, hash Argon2id, nom et e-mail affichés dans les commits | `michel:$argon2id$…:Michel Prouff:michel@…` |
| `CMS_SECRET` | oui | Clé de signature des sessions (32 octets aléatoires minimum) | générée par `esquisse secret` |
| `CMS_PUBLIC_URL` | oui | Adresse de l'outil (cookies, liens) | `https://photo.victorprouff.fr/edition` |
| `GIT_REPO` | oui | Dépôt du site | `git@github.com:victor/site-photo.git` |
| `GIT_BRANCH` | non | Branche publiée (défaut `main`) | `main` |
| `GIT_SSH_KEY_FILE` | oui (SSH) | Clé de déploiement en écriture, limitée à ce dépôt | `/run/secrets/deploy_key` |
| `GIT_TOKEN_FILE` | alternative | Jeton HTTPS si SSH impossible | `/run/secrets/git_token` |
| `SITE_PUBLIC_URL` | oui | Adresse du site, pour l'aperçu et le lien « Voir le site » | `https://photo.victorprouff.fr` |
| `HUGO_BIN` | non | Chemin du binaire Hugo (défaut : celui de l'image) | `/usr/local/bin/hugo` |
| `IMAGE_MAX_EDGE` | non | Grand côté maximal des photos envoyées, en px (défaut 3000) | `3000` |
| `IMAGE_QUALITY` | non | Qualité JPEG après réduction (défaut 85) | `85` |
| `DATA_DIR` | non | Volume : clone du dépôt, fichiers en attente, sessions (défaut `/data`) | `/data` |
| `CMS_LOG` | non | Niveau de journalisation | `info` |

Une commande `esquisse hash-password` produit le hash à coller dans `CMS_USERS` ; aucun mot de passe en clair n'est jamais stocké.

## Contrat avec le thème

Le thème décrit ses types de contenu dans un fichier livré avec lui ; l'outil génère ses formulaires à partir de ce fichier et n'interprète rien d'autre. Un thème sans ce fichier n'est pas éditable.

**Emplacement** : `themes/<thème>/cms.toml`, surchargeable par `cms.toml` à la racine du site (même logique que Hugo pour les gabarits).

```toml
version = 1

[[types]]
id = "serie"
label = "Série"
folder = "content/series"   # une entrée = content/series/<slug>/index.md + ses photos
photos = true               # active le gestionnaire de photos et le champ `photos`

  [[types.fields]]
  id = "title"
  label = "Titre"
  kind = "text"
  required = true

  [[types.fields]]
  id = "date"
  label = "Date"
  kind = "date"
  default = "exif"          # date de prise de vue de la première photo

  [[types.fields]]
  id = "location"
  label = "Lieu"
  kind = "text"

[[types]]
id = "oeuvre"               # exemple pour le site de peinture
label = "Œuvre"
folder = "content/oeuvres"
photos = true

  [[types.fields]]
  id = "technique"
  label = "Technique"
  kind = "choice"
  options = ["Huile", "Acrylique", "Aquarelle"]

  [[types.fields]]
  id = "vendue"
  label = "Vendue"
  kind = "bool"
```

**Champ `photos`, source de vérité unique** : pour un type `photos = true`, la liste ordonnée des photos est écrite dans le front matter. Le thème publie exactement cette liste ; une photo présente dans le dossier mais absente de la liste n'est pas publiée (avertissement Hugo).

```yaml
cover: DSCF1262.jpeg        # facultatif : sinon la première de la liste
photos:
  - src: DSCF1262.jpeg
    title: Face à face
    caption: Le lapin n'a jamais vu le renard.
  - src: DSCF1227.jpeg
```

**Blocs dans le texte** : le contrat déclare aussi les shortcodes éditables (`galerie`, `photo`), leurs paramètres et leur format, pour que l'éditeur les affiche en blocs et les réécrive à l'identique.

**Conséquence pour le thème « galerie »** : remplacer `resources` par `photos`, lire l'ordre dans `photos`, et fournir un script de migration qui remplit `photos` à partir des fichiers existants.

## Traitement des images

Chaque photo est réduite à l'envoi, avant tout commit : le dépôt ne reçoit jamais d'original de 11 Mo.

- **Formats acceptés** : JPEG, PNG, WebP, HEIC (photos d'iPhone) dès la v1. Sortie en JPEG pour garder les EXIF lus par le thème.
- **Réduction** : grand côté ramené à `IMAGE_MAX_EDGE` (3000 px par défaut), jamais agrandi ; orientation EXIF appliquée puis remise à zéro.
- **Métadonnées** : on garde boîtier, objectif, focale, ouverture, vitesse, ISO, date de prise de vue ; on retire toujours la géolocalisation et le numéro de série du boîtier.
- **Nom de fichier** : nom d'origine nettoyé (minuscules, sans accents ni espaces) ; suffixe en cas de doublon.
- **Vignettes de l'interface** : générées à la volée et mises en cache dans `DATA_DIR`, jamais commitées.
- **Envoi** : plusieurs fichiers à la fois, progression par photo, traitement en parallèle borné au nombre de cœurs pour ne pas saturer le VPS.
- **Les versions WebP du site** restent produites par Hugo à la compilation, comme aujourd'hui.

Ordre de grandeur visé : 2 à 4 Mo par photo réduite, soit 100 à 200 Mo pour un site de 50 photos.

## Sécurité

L'outil peut écrire dans le dépôt du site : une compromission permettrait de défigurer le site. Il est donc traité comme une interface d'administration exposée sur Internet.

- **Mots de passe** : Argon2id uniquement, comparaison en temps constant, jamais journalisés.
- **Sessions** : cookie signé `HttpOnly`, `Secure`, `SameSite=Strict`, durée limitée (14 jours glissants), invalidation par changement de `CMS_SECRET`.
- **Protection CSRF** sur toutes les actions qui modifient (jeton par session).
- **Freinage des connexions** : délai croissant par identifiant et par IP après 5 échecs ; journal des connexions.
- **Envois de fichiers** : taille maximale, vérification du vrai format (pas de l'extension), décodage dans une tâche isolée avec limite de pixels contre les « bombes de décompression ».
- **Chemins** : aucun nom de fichier ou slug fourni par l'utilisateur n'est utilisé sans normalisation ; écriture limitée aux dossiers déclarés par le contrat.
- **Contenu** : le Markdown est écrit tel quel ; l'outil n'injecte jamais de HTML brut. Le rendu final reste celui de Hugo.
- **Accès Git** : clé de déploiement dédiée au seul dépôt du site, jamais une clé personnelle.
- **Conteneur** : utilisateur non root, système de fichiers en lecture seule hors `DATA_DIR`, en-têtes de sécurité (CSP stricte, pas de script tiers).
- **Option** : pour un site personnel, l'outil peut aussi être placé derrière NetBird (middleware `vpn-only`), comme les autres services d'administration.

## Choix techniques (Rust)

Un binaire Rust unique qui sert l'interface (HTML rendu côté serveur, peu de JavaScript), pilote Git et lance Hugo. Les bibliothèques ci-dessous sont des candidates à valider au démarrage du développement.

| Besoin | Choix proposé | Pourquoi |
| --- | --- | --- |
| Serveur web | `axum` + `tokio` | Standard de l'écosystème, léger, bien documenté |
| Gabarits HTML | `askama` (compilés) | Erreurs détectées à la compilation, aucun coût à l'exécution |
| Interactions | htmx + quelques lignes de JS natif (glisser-déposer, envoi multiple) | Pas de framework front, pas de build JavaScript |
| Images | `image` + `fast_image_resize` ; HEIC via `libheif` dès la v1 | Pur Rust pour l'essentiel ; HEIC indispensable pour les photos d'iPhone |
| EXIF | `kamadak-exif` pour lire ; réécriture ciblée des segments pour retirer GPS et numéro de série | Garder les EXIF utiles au thème |
| Mots de passe | `argon2` | Recommandation actuelle pour le hachage |
| Sessions | cookies signés (`cookie` / `axum-extra`) | Pas de base de données de sessions |
| Front matter | YAML avec ordre des clés préservé | Ne jamais perdre une clé inconnue ni réordonner un fichier écrit à la main |
| Git | appel au binaire `git` en v1 (pas de bibliothèque) | SSH, authentification et cas limites déjà gérés ; `gix` envisageable plus tard |
| Aperçu | binaire `hugo` dans l'image, compilation dans un dossier d'aperçu | Le vrai rendu, avec le vrai thème |
| Éditeur de texte | zone de texte Markdown avec barre d'outils et aperçu | Simple et robuste ; un éditeur visuel viendra plus tard si besoin |

**Règles d'écriture des fichiers** : pull avant chaque modification, un verrou d'écriture par dépôt (distinct du verrou d'édition par entrée), écriture atomique (fichier temporaire puis renommage), un commit par publication avec un message lisible (« Michel : nouvelle série « Printemps » »).

**Image Docker** : construction multi-étapes, image finale basée sur Debian slim (Hugo extended a besoin de la glibc) avec `git`, `hugo` et le binaire ; cible inférieure à 150 Mo.

## Déploiement Dokploy

L'outil s'ajoute au compose existant du site, sur le même domaine, sous `/edition` : un seul certificat, un seul enregistrement DNS.

```yaml
  cms:
    image: ghcr.io/<compte>/esquisse:<version>
    restart: unless-stopped
    environment:
      CMS_USERS: ${CMS_USERS}
      CMS_SECRET: ${CMS_SECRET}
      CMS_PUBLIC_URL: https://${SITE_DOMAIN}/edition
      SITE_PUBLIC_URL: https://${SITE_DOMAIN}
      GIT_REPO: ${GIT_REPO}
      GIT_SSH_KEY_FILE: /run/secrets/deploy_key
    volumes:
      - cms-data:/data
    networks: [dokploy-network]
    labels:
      - traefik.enable=true
      - traefik.http.routers.site-cms.rule=Host(`${SITE_DOMAIN}`) && PathPrefix(`/edition`)
      - traefik.http.routers.site-cms.entrypoints=websecure
      - traefik.http.routers.site-cms.tls.certresolver=letsencrypt
      - traefik.http.routers.site-cms.priority=200
      - traefik.http.services.site-cms.loadbalancer.server.port=8080
```

- Le service `site` et son build Hugo ne changent pas : la publication reste « commit, push, webhook GitHub, Dokploy recompile » (procédure P05).
- Le volume `cms-data` contient le clone et les caches : il peut être perdu sans dommage, l'outil reclone au démarrage. Il n'a pas besoin d'être sauvegardé.
- Contrôle de santé : `GET /edition/health`.
- Le relais OAuth et la configuration Sveltia ajoutés au projet de test sont supprimés.

## Feuille de route

Chaque étape se termine par quelque chose d'utilisable et de testé sur le site photo.

1. **Socle** : configuration, connexion, clone du dépôt, lecture du contrat de thème, liste des entrées. Critère : on se connecte et on voit les séries existantes.
2. **Édition des champs** : formulaires générés depuis le contrat, écriture du front matter sans perte, publication (commit et push). Critère : corriger un titre met le site à jour.
3. **Photos** : envoi multiple, réduction, EXIF, vignettes, réordonnancement, couverture, légendes, champ `photos`. Migration du thème « galerie » vers `photos`. Critère : créer une série complète depuis l'outil.
4. **Aperçu Hugo** : compilation à la demande, affichage dans l'outil. Critère : l'aperçu est identique au site publié.
5. **Texte riche** : éditeur Markdown, blocs Photo et Galerie, pages libres, Accueil et À propos.
6. **Finitions** : historique et annulation, messages d'erreur clairs, image Docker publiée, documentation d'installation.
7. **Test réel avec Michel** sur le site de peinture : il publie seul une série depuis son téléphone, on note chaque hésitation, on corrige. C'est la fin de la v1.

## Décisions et questions ouvertes

| Sujet | Décision |
| --- | --- |
| Nom | Esquisse (dépôt et binaire `esquisse`). |
| Forge | GitHub pour l'instant. L'outil ne dépend d'aucune forge : il ne parle qu'à Git (SSH ou HTTPS), Forgejo reste possible sans changement. |
| Brouillons | Brouillons natifs de Hugo : `draft: true` dans le front matter, sur la branche principale. Le site publié les ignore, l'aperçu les affiche (`hugo --buildDrafts`). « Publier » passe `draft` à `false`. Pas de branche Git ni de stockage dans le volume. |
| Édition simultanée | Verrou par entrée : « Michel modifie cette série ». Libéré à la fermeture, ou automatiquement après 15 minutes sans activité ; un utilisateur peut reprendre un verrou expiré. Les autres entrées restent modifiables. |
| Format du contrat | TOML, comme `hugo.toml`, pour rester dans les conventions de Hugo. |
| Aperçu | Compilation du site entier, brouillons compris. Les images déjà traitées sont gardées en cache : sur un petit site, l'aperçu prend moins d'une seconde. À revoir seulement s'il dépasse 5 secondes. |
| Licence | Privé jusqu'à la v1, publication en open source ensuite. |
| Offre Dokploy | Sans lien pour l'instant ; idée notée pour plus tard. |

- [ ] Vérifier la disponibilité du nom « esquisse » sur GitHub et crates.io.
- [ ] Envoi depuis le téléphone : réduire les photos dans le navigateur avant l'envoi (moins de données mobiles, plus rapide) au risque de perdre des EXIF, ou toujours envoyer l'original ?
- [ ] Licence open source à retenir le moment venu (AGPL, qui oblige à partager les modifications d'un service hébergé, ou MIT/Apache, plus permissives).
- [ ] Brouillons : un commit de brouillon déclenche un déploiement Dokploy inutile (site inchangé). Acceptable, ou faut-il filtrer ces commits ?
