# Plan détaillé — étape 3 : photos

Objectif : **créer une série complète depuis l'outil**, téléphone compris : envoi de plusieurs photos (JPEG, PNG, WebP, HEIC), réduction et nettoyage des EXIF sur le serveur, vignettes, ordre, couverture, titre et légende par photo, écrits dans le champ `photos` du front matter. Migration du thème « galerie » vers `photos`.

Même méthode que les étapes 1 et 2 : chaque sous-étape = tests d'abord, puis code, `fmt` + `clippy` + `test`, un commit, `PROGRESS.md` à jour. Branche `dev/etape-3`, créée depuis `dev/etapes-1-2`.

Décisions déjà prises par Victor (13 novembre 2026) :

- **Réduction sur le serveur** : le téléphone envoie l'original ; Esquisse décode, réduit, nettoie les EXIF. Plus de données mobiles, mais EXIF intacts et HEIC lisible partout.
- **HEIC dans cette étape, mais en dernier** (3.7), via `libheif` (seule dépendance C autorisée) : pas d'échantillon disponible pour l'instant. Victor installe `libheif-dev` et `libheif-plugin-libde265` avant 3.7 ; les tests HEIC sont ignorés proprement (message explicite) tant que la bibliothèque ou l'échantillon manquent.

---

## 3.1 Champ `photos` : lecture et écriture sans perte

- Modèle `Photo { src, title, caption }` et `cover`, lus depuis le front matter d'une entrée d'un type `photos = true`. Une valeur `photos` mal formée (pas une liste de tables avec `src`) rend le gestionnaire de photos **en lecture seule** pour cette entrée, comme les champs trop complexes de l'étape 2.
- Écriture par l'éditeur ciblé de l'étape 2.1, étendu à une **liste de tables** en style bloc, comme dans le cadrage :

  ```yaml
  cover: DSCF1262.jpeg
  photos:
    - src: DSCF1262.jpeg
      title: Face à face
      caption: Le lapin n'a jamais vu le renard.
    - src: DSCF1227.jpeg
  ```

  Clés `title`/`caption` vides : absentes. `cover` absente si c'est la première photo de la liste ou si aucune n'est choisie. Une liste vide retire la clé `photos`.
- Les clés inconnues **à l'intérieur** d'une photo (ex. `alt`, ajoutée à la main) sont conservées quand on change l'ordre, le titre ou la légende : la photo est réécrite à partir de sa table d'origine, champ par champ.
- **Tests** (sur toutes les entrées du site de test, comme en 2.1) : lire puis écrire sans changement = octet pour octet ; réordonner ne change que le bloc `photos` ; `resources`, `fediverse`, commentaires intacts ; aller-retour (le YAML relu redonne la liste écrite) ; test aléatoire sur titres et légendes piégeux.

## 3.2 Traitement d'une image (bibliothèque, sans web)

Module `images`, entrée = octets envoyés, sortie = JPEG prêt à commiter + métadonnées.

- **Vrai format** détecté par la signature (pas l'extension) : JPEG, PNG, WebP ; HEIC/HEIF reconnu mais refusé jusqu'à 3.7. Autre chose : erreur claire « Ce fichier n'est pas une photo (formats acceptés : JPEG, PNG, WebP, HEIC) ».
- **Limites** : 50 Mo par fichier ; dimensions lues **avant** décodage, refus au-delà de 100 millions de pixels (« bombe de décompression ») ; décodage dans `spawn_blocking`, nombre de traitements simultanés borné au nombre de cœurs (sémaphore).
- **Orientation EXIF** appliquée aux pixels, puis remise à 1.
- **Réduction** : grand côté ramené à `IMAGE_MAX_EDGE` (3000), jamais agrandi ; filtre Lanczos ; sortie JPEG qualité `IMAGE_QUALITY` (85), profil sRGB.
- **EXIF conservés** : boîtier (marque, modèle), objectif, focale, ouverture, vitesse, ISO, date de prise de vue — ce que lit `exif.html` du thème. Le segment EXIF de sortie est **reconstruit** à partir de cette liste blanche (plutôt que nettoyé) : GPS, numéro de série du boîtier et de l'objectif, miniature embarquée et tout le reste disparaissent par construction.
- **Nom de fichier** : nom d'origine nettoyé (minuscules, sans accents ni espaces, extension `.jpg`), suffixe `-2`, `-3`… si le nom existe déjà dans l'entrée ou parmi les envois en attente. `IMG_1234.HEIC` → `img-1234.jpg`.
- **Tests** : deux sources d'images. (1) Des images **synthétiques fabriquées en mémoire** par les tests, petites et déterministes (quelques millisecondes) : JPEG avec EXIF complet (GPS, numéro de série, orientation 6), PNG, WebP. (2) Une petite **banque de vraies photos** dans `tests/images/`, ajoutée à la main et jamais écrite par les tests : JPEG de boîtiers réels, pour vérifier que les EXIF produits par un vrai appareil (balises propriétaires, miniature, MakerNote) sont bien filtrés. Les tests qui s'en servent sont ignorés avec un message si le fichier manque. Les deux servent à : vérifier dimensions, orientation appliquée, EXIF gardés et retirés (GPS absent), petite image non agrandie, faux JPEG (texte renommé), PNG annonçant 100 000 × 100 000 px refusé sans être décodé, fichier tronqué.

## 3.3 Envoi et fichiers en attente

- Route `POST /photos/<type>/<slug>` (multipart), **un fichier par requête** quand JavaScript est disponible (progression par photo, relance d'une photo échouée sans tout recommencer), plusieurs fichiers par requête sans JavaScript (simple `<input type="file" multiple accept="image/*">`). Jeton CSRF : en-tête `X-CSRF-Token` (déjà accepté par le middleware) ou champ du formulaire.
- Exige le **verrou d'édition** de l'entrée (étape 2.5), comme l'enregistrement.
- Les photos traitées vont dans `DATA_DIR/pending/<type>/<slug>/<utilisateur>/`, **pas** dans le clone : rien n'est commité tant qu'on n'a pas cliqué sur « Enregistrer » ou « Publier ». « Annuler » ou l'expiration du verrou les efface ; un nettoyage au démarrage retire celles de plus de 24 h.
- « Enregistrer »/« Publier » : déplacement des photos en attente dans le dossier de l'entrée, mise à jour de `photos`, **un seul commit** pour le tout (texte + photos), dans la transaction de l'étape 2.3 (reprise si le distant a avancé, retour à l'état publié en cas d'échec — les photos restent alors en attente, rien n'est perdu).
- **Vignettes** : `GET /thumb/<type>/<slug>/<fichier>?w=…` (et l'équivalent pour les photos en attente), générées à la volée, mises en cache dans `DATA_DIR/cache/thumbs` (clé = empreinte du fichier + largeur), jamais commitées, petites (≈ 20 Ko) pour la 4G.
- **Tests** : envoi d'un JPEG puis d'un PNG → deux fichiers en attente, aucun commit ; enregistrer → un commit avec `index.md` et les deux `.jpg`, distant à jour ; annuler → rien dans le clone, attente vidée ; envoi sans jeton CSRF refusé ; envoi par un autre utilisateur que le détenteur du verrou refusé ; fichier trop gros (413) ; vignette servie et mise en cache ; nom de fichier fourni avec `../` normalisé.

## 3.4 Gestionnaire de photos dans le formulaire

- Section « Photos » du formulaire d'une entrée `photos = true` : grille de vignettes (2 colonnes sur téléphone, plus sur ordinateur), gros bouton « Ajouter des photos » (photothèque ou appareil photo).
- Sur chaque photo, sans survol : « Monter », « Descendre », « Couverture » (marquée d'un badge), « Retirer » ; titre et légende dans une fiche (repliable `<details>` sans JavaScript, plein écran avec). Cibles de 44 px.
- **Fonctionne sans JavaScript** : chaque action est un bouton du formulaire ; l'ordre, la couverture, les titres et légendes voyagent dans des champs cachés et la page se réaffiche, **la saisie du reste du formulaire conservée**. Avec JavaScript (`static/photos.js`, servi par le binaire, compatible CSP) : glisser-déposer (appui long au doigt), envoi avec progression, sans rechargement.
- Photos présentes dans le dossier mais **absentes de `photos`** (anciennes séries, fichiers ajoutés à la main) : listées à part, « non publiées », avec « Ajouter à la série ».
- « Retirer » : la photo quitte la liste **et** son fichier est supprimé du dossier au prochain enregistrement (`git rm` ; elle reste dans l'historique Git). Une photo en attente retirée est simplement effacée.
- **Tests** : réordonner, couverture, titre, légende, retirer, ajouter une photo du dossier — chacun par simple soumission de formulaire (sans JS) ; vérifier le front matter écrit et qu'aucune autre ligne ne change.

## 3.5 Date depuis les EXIF

- Champ `date` avec `default = "exif"` : à la création, aujourd'hui (comme en 2.4) ; quand on ajoute des photos à une entrée **en brouillon** dont la date n'a pas été modifiée à la main, le formulaire propose la date de prise de vue **la plus ancienne** des photos (valeur préremplie, visible, enregistrée seulement avec le reste).
- **Tests** : création, envoi de deux photos datées → date proposée = la plus ancienne ; entrée publiée ou date modifiée → date inchangée ; photos sans date EXIF → date inchangée.

## 3.6 Migration du thème « galerie »

- **Gabarits** (`themes/galerie/layouts`) : la série, la page `gallery`, la carte de série et la couverture lisent `photos` (ordre, titre, légende) et `cover` ; le compteur de photos compte `photos` ; les shortcodes `galerie` et `photo` prennent titre et légende dans `photos`. Une photo du dossier absente de `photos` n'est pas publiée et Hugo affiche un avertissement (`warnf`). Repli **temporaire** : une page sans `photos` garde l'ancien comportement (toutes les images du dossier par nom), pour que le site reste correct pendant la migration.
- **Commande `esquisse migrate-photos [--site <dossier>] [--dry-run]`** : pour chaque entrée d'un type `photos = true` sans `photos`, écrit `photos` à partir des images du dossier (ordre actuel = nom de fichier), en reprenant titres et légendes de `resources` ; `cover` conservée. `resources` est **laissée telle quelle** (jamais de perte) ; le rapport indique ce qui a été repris. Un seul commit si elle est lancée sur le dépôt.
- La référence est mise à jour dans `tests/fixtures/site-photo` (thème et contenu migrés par la commande), puis Victor applique le même changement à son dépôt.
- **Tests** : la commande sur une copie du site de test (contenu attendu exact, idempotence, `--dry-run` n'écrit rien) ; si `hugo` est disponible, compilation du site migré : ordre de la galerie = ordre de `photos`, légende affichée, couverture respectée, photo hors liste absente de la page avec avertissement.

## 3.7 HEIC (reporté le 15 novembre 2026 : Michel n'a pas d'iPhone, fonctionnalité secondaire)

- Implémenté **après** tout le reste : Victor n'a pas d'iPhone, donc pas d'échantillon HEIC pour l'instant. Jusque-là, un HEIC envoyé est refusé avec un message clair (« Les photos HEIC (iPhone) ne sont pas encore acceptées : exportez-la en JPEG »).
- Décodage via la crate `libheif-rs`, derrière une **fonctionnalité Cargo `heic`** activée par défaut : `cargo build --no-default-features` reste possible sans `libheif` (le HEIC est alors refusé avec un message clair).
- EXIF lus dans le bloc de métadonnées HEIF, puis même liste blanche qu'en 3.2.
- **Tests** : un échantillon HEIC réel dans `tests/images/` dès qu'on en aura un ; d'ici là, test ignoré avec un message explicite. Le décodage pourra être vérifié à la main avec une photo HEIC empruntée, puis sur un vrai iPhone (validation du cadrage).

## Critère de l'étape 3

Test de bout en bout : copie du site de test (thème migré) + dépôt distant nu ; connexion ; « Nouvelle série » ; envoi de trois photos fabriquées par le test (dont une avec GPS et orientation 6) ; réordonnancement ; couverture sur la deuxième ; légende sur la première ; « Publier ». Vérifier sur le distant : **un** commit (après celui de la création) contenant `index.md` et trois `.jpg` réduits, sans GPS ni numéro de série, orientation appliquée ; `photos` et `cover` exacts dans le front matter. Si `hugo` est disponible : la page de la série affiche les trois photos dans l'ordre choisi avec la légende, et la carte de l'accueil utilise la couverture.

Validation manuelle (cadrage) : sur un vrai iPhone (Safari, photos HEIC) et un vrai téléphone Android (Chrome).

---

## Dépendances prévues

| Crate | Usage | Remarque |
| --- | --- | --- |
| `image` (jpeg, png, webp) | décodage, encodage JPEG | pur Rust |
| `fast_image_resize` | réduction rapide (Lanczos) | pur Rust |
| `kamadak-exif` | lecture des EXIF | pur Rust ; l'écriture du segment de sortie est faite par Esquisse (liste blanche) |
| `libheif-rs` | HEIC | **dépendance C** (`libheif`), derrière la fonctionnalité `heic` |
| `axum` (fonctionnalité `multipart`) | réception des envois | déjà utilisé |

## À fournir ou à trancher par Victor

1. **Échantillons de vraies photos** : **fournis** — cinq JPEG Fujifilm X-S20 en pleine résolution (jusqu'à 6240 × 4160 px), avec EXIF complets dont les numéros de série du boîtier et de l'objectif, un bloc XMP, un bloc Photoshop/IPTC et une miniature. Pas de GPS (couvert par les images synthétiques). Le HEIC viendra plus tard (3.7), avec une photo d'iPhone empruntée.
2. **« Retirer » supprime le fichier** de la série : **validé**.
3. **`resources` conservée** après migration, à retirer à la main une fois le thème vérifié : **validé**. Le nom `photos` (plutôt que de réutiliser `resources`) est confirmé.
4. **Un seul commit par enregistrement** (texte + photos) : **validé**.
5. **Limites** : 50 Mo et 100 Mpx par photo, sans limite du nombre de photos par série : **validé pour l'instant**, ajustable.
6. **`CLAUDE.md`** : **mis à jour** pour l'étape 3 (branche `dev/etape-3`, ce plan, `libheif` derrière la fonctionnalité `heic`, banque `tests/images/`).

## Hors périmètre

Recadrage et retouches, aperçu Hugo dans l'outil (étape 4), éditeur Markdown et blocs Photo/Galerie (étape 5), suppression automatique de `resources`.
