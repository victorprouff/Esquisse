# Plan détaillé — étapes 4 et 5 : aperçu Hugo et éditeur de texte riche

Objectif : **écrire un article ou une série avec le confort de Ghost**, sans jamais perdre un octet de Markdown. Un éditeur où le texte s'affiche mis en forme (titres, listes, cases à cocher…) et où les photos et galeries apparaissent en vraies vignettes, à l'endroit où elles seront publiées ; un panneau d'aperçu qui montre la vraie page compilée par Hugo ; un mode source pour le Markdown brut.

Les étapes 4 (aperçu) et 5 (texte riche) du cadrage sont traitées ensemble : le panneau d'aperçu fait partie de l'éditeur demandé.

Même méthode que les étapes précédentes : chaque sous-étape = tests d'abord, puis code, `fmt` + `clippy` + `test`, un commit, `PROGRESS.md` à jour. Branche `dev/etapes-4-5`, créée depuis `main`.

Décisions prises par Victor (20 décembre 2026) :

- **Trois modes** : **Édition** (texte mis en forme et photos visibles, mode par défaut), **Source** (Markdown brut, shortcodes en texte, sans images), **Aperçu** (la vraie page compilée par Hugo, dans un panneau à droite de l'éditeur ; plein écran sur téléphone).
- **Aperçu = vrai rendu Hugo** avec le thème du site (principe 6 du cadrage), pas une imitation.
- **Les photos dans le texte sont des shortcodes Hugo** (`photo`, `galerie`) déclarés par le contrat. La liste `photos` du front matter est **conservée** : les deux coexistent.
- **Éditeur : CodeMirror 6 en « aperçu en direct »** (à la manière d'Obsidian). Le document reste du Markdown à chaque instant ; l'éditeur ne fait que l'**afficher** mis en forme. Écarté : un éditeur WYSIWYG à modèle propre (Tiptap/ProseMirror, Milkdown — celui de Ghost), qui régénère le Markdown à l'enregistrement et le reformate (`*` → `-`, espacements, shortcodes inconnus), en contradiction avec la règle « une entrée enregistrée sans modification reste identique à l'octet près ».
- **Écart accepté au cadrage** : le principe « JavaScript minimal, aucune dépendance JavaScript lourde » est assoupli **pour l'éditeur seulement**, au nom du confort d'édition. Garde-fous : sans JavaScript (ou si le script échoue), la page retombe sur la zone de texte actuelle, qui contient le même Markdown ; le script est construit une fois, versionné et embarqué dans le binaire (ni CDN, ni Node pour compiler Esquisse).

---

## Étape 4 — Aperçu Hugo

### 4.1 Compilation d'aperçu (bibliothèque, sans web)

Module `preview`.

- **Espace d'aperçu par utilisateur** : `DATA_DIR/preview/<utilisateur>/site`, copie du clone **synchronisée** avant chaque compilation (seuls les fichiers modifiés sont recopiés, comparaison taille + date puis contenu ; fichiers disparus supprimés ; `.git` exclu). Le clone n'est **jamais** modifié par l'aperçu.
- **Surcouche de l'entrée en cours** : le texte et les champs **non enregistrés** du formulaire sont écrits dans la copie (même code d'écriture que l'enregistrement, donc mêmes garanties), et les **photos en attente** (étape 3.3) y sont copiées, avec la liste `photos` correspondante. L'aperçu montre donc exactement ce que « Publier » produirait.
- **Compilation** : `hugo --buildDrafts --buildFuture --baseURL <CMS_PUBLIC_URL>/apercu/<utilisateur>/ --destination DATA_DIR/preview/<utilisateur>/public --cacheDir DATA_DIR/cache/hugo`, avec un délai maximal (60 s) et sortie capturée. Le cache des images traitées par Hugo (`resources/_gen` + `--cacheDir`) est conservé d'une compilation à l'autre : seule la première est lente.
- **Une compilation à la fois par utilisateur** ; une demande arrivée pendant une compilation remplace celle en file (la plus récente gagne, les intermédiaires sont abandonnées). Nombre de compilations simultanées, tous utilisateurs confondus, borné (sémaphore, 2 par défaut) pour ne pas saturer le VPS.
- **Adresse de la page** : correspondance fichier → adresse obtenue par `hugo list all` (chemin, permalien), lue à chaque compilation. Une entrée qui n'a pas de page publiée (ex. `_build: render: never`) : message « Cette entrée n'a pas de page à elle sur le site ».
- **Erreurs** : une compilation échouée renvoie les lignes `ERROR` de Hugo, précédées d'un message en français (« Hugo n'a pas pu construire l'aperçu : »). Les avertissements (`WARN`, ex. « photo introuvable ») sont aussi remontés : ils seront affichés au-dessus de l'aperçu.
- **Nettoyage** : l'espace d'aperçu d'un utilisateur est supprimé à sa déconnexion et au démarrage s'il a plus de 24 h ; il peut être perdu sans dommage.
- **Tests** (ignorés proprement si `hugo` est absent) : aperçu d'une série sans modification = même HTML que `hugo` lancé sur le clone (hors `baseURL`) ; titre modifié non enregistré → visible dans l'aperçu, **clone inchangé** octet pour octet et aucun commit ; photo en attente visible dans l'aperçu ; brouillon visible ; erreur de gabarit → message contenant la ligne Hugo ; deux demandes rapprochées → une seule compilation de la plus récente ; synchronisation : fichier supprimé du clone → supprimé de la copie.

### 4.2 Routes d'aperçu

- `POST /apercu/<type>/<slug>` (et l'équivalent pour les pages uniques) : reçoit le formulaire complet (comme « Enregistrer »), exige le **verrou d'édition** et le jeton CSRF, lance la compilation, répond par l'adresse de la page (JSON avec JavaScript ; redirection sans JavaScript).
- `GET /apercu/<utilisateur>/<chemin…>` : sert les fichiers compilés. Connexion exigée, et un utilisateur ne voit que **son** aperçu. Chemin normalisé (pas de `..`, pas de lien symbolique hors du dossier), `index.html` pour un dossier, types MIME selon l'extension.
- **Isolement** : le HTML d'aperçu vient du thème et peut contenir du JavaScript (visionneuse, commentaires Mastodon). Servi sur la même origine qu'Esquisse, il pourrait lire le jeton CSRF de la page parente. Il est donc servi avec `Content-Security-Policy: sandbox allow-scripts allow-popups` (origine opaque : scripts du thème actifs, mais aucun accès à Esquisse ni à ses cookies) et chargé dans un `<iframe sandbox="allow-scripts allow-popups">`.
- Les liens absolus vers le site publié restent ce qu'ils sont ; les liens internes pointent vers l'aperçu (grâce au `baseURL`).
- **Sans JavaScript** : le bouton « Aperçu » du formulaire (`formaction`, `formtarget="_blank"`) ouvre la page compilée dans un nouvel onglet.
- **Tests** : aperçu sans session → redirection vers la connexion ; aperçu d'un autre utilisateur → 404 ; `..` refusé ; en-tête `sandbox` présent ; `POST` sans CSRF ou sans verrou refusé ; enchaînement « Aperçu » sans JS → onglet avec la page.

### 4.3 Panneau d'aperçu

- **Sur ordinateur** (écran ≥ 1000 px) : le bouton « Aperçu » partage l'écran en deux, éditeur à gauche, page compilée à droite dans l'iframe. Le panneau se **met à jour tout seul** 1,5 s après la dernière frappe (et immédiatement après l'ajout d'une photo), en gardant la position de défilement. Un indicateur discret « Mise à jour… » ; une erreur Hugo s'affiche dans le panneau sans effacer la dernière version réussie. Le bouton referme le panneau.
- **Sur téléphone** : « Aperçu » affiche la page en plein écran, avec « Retour à l'édition » en bas, à portée de pouce. Pas de mise à jour automatique (économie de données et de batterie).
- Les avertissements Hugo (photo introuvable…) sont listés au-dessus de l'aperçu, en français quand on sait les traduire, sinon tels quels.
- Le choix « panneau ouvert ou fermé » est mémorisé dans le navigateur (`localStorage`).
- **Tests** : le gabarit du formulaire contient le bouton et l'iframe ; logique de déclenchement (délai, abandon des demandes dépassées) testée dans les tests JavaScript (voir 5.2) ; validation manuelle sur ordinateur, iPhone et Android.

**Critère de l'étape 4** : sur une copie du site de test, modifier le titre et le texte d'une série sans enregistrer, puis demander l'aperçu : la page affichée est identique, octet pour octet hors `baseURL`, à celle que Hugo produit sur le site après « Publier ».

---

## Étape 5 — Éditeur de texte riche

### 5.1 Shortcodes : contrat et lecture sans perte (bibliothèque)

- **Contrat** (`docs/contrat-theme.md`, section « Shortcodes », jusqu'ici réservée) : chaque `[[shortcodes]]` déclare `id`, `label`, `kind` et ses paramètres :

  ```toml
  [[shortcodes]]
  id = "photo"
  label = "Photo"
  kind = "photo"            # une photo de l'entrée
  src = "src"               # paramètre du fichier ; position 0 acceptée aussi
  caption = "legende"       # facultatif : paramètre de légende
    [[shortcodes.params]]   # paramètres simples affichés dans la fiche du bloc
    id = "taille"
    label = "Taille"
    options = [
      { value = "normale", label = "Largeur du texte" },
      { value = "large", label = "Large" },
      { value = "pleine", label = "Bord à bord" },
    ]

  [[shortcodes]]
  id = "galerie"
  label = "Galerie"
  kind = "gallery"          # plusieurs photos
  # forme d'écriture : un seul paramètre positionnel, liste "a.jpeg, b.jpeg" ;
  # sans paramètre = toutes les photos de « photos » ; un motif (*) est affiché tel quel
  ```

  `kind` vaut `photo` ou `gallery` en v1. `esquisse check` valide ces tables comme les autres (erreurs toutes listées, clé inconnue signalée). Un shortcode du texte **non déclaré** reste du texte, affiché tel quel, jamais modifié.
- **Analyseur** (Rust) : repère les shortcodes `{{< … >}}` et `{{% … %}}` du texte, **hors blocs de code**, avec leurs arguments positionnels et nommés, guillemets `"…"` (avec échappements) et `` `…` `` (bruts) ; chaque occurrence garde sa **position exacte** dans le texte. Les shortcodes appariés (`{{< x >}}…{{< /x >}}`) et les commentaires `{{</* … */>}}` sont reconnus pour être laissés intacts.
- **Réécriture** : modifier un bloc ne régénère **que son propre texte** (ex. ajout d'une photo dans une galerie), en gardant le style d'origine quand c'est possible (position ou `src=`, type de guillemets). Tout le reste du texte est inchangé.
- **Vecteurs de test partagés** : `tests/shortcodes/*.json` (texte, occurrences attendues, réécritures attendues) servent **à la fois** aux tests Rust et aux tests JavaScript (5.2), pour garantir que l'analyseur du serveur et celui de l'éditeur sont d'accord.
- **Vérifications côté serveur** : à l'enregistrement, une photo citée dans le texte mais absente du dossier (et des envois en attente) donne un **avertissement** non bloquant (« Le texte cite une photo introuvable : dscf1262.jpeg ») ; « Retirer » une photo encore citée dans le texte demande confirmation (« Cette photo est aussi placée dans le texte : la retirer quand même ? ») pour ne pas casser la page.
- **Tests** : analyse des quatre shortcodes du site de test (`carnet-vexin`) ; cas piégeux (guillemets échappés, `` ` `` avec `"` dedans, shortcode dans un bloc de code ignoré, shortcode sur plusieurs lignes, apparié, commentaire) ; réécriture d'une galerie ne change que sa ligne ; tout le contenu du site de test : analyse puis réécriture sans modification = octet pour octet ; validation du contrat (kind inconnu, `options` mal formées).

### 5.2 Paquet de l'éditeur (JavaScript)

- Dossier `editor/` : sources (JavaScript moderne, modules), `package.json` et `package-lock.json` (versions figées), construction par `esbuild` en un seul fichier minifié `static/editor.js`, **versionné** et embarqué dans le binaire comme les autres ressources. Commande : `npm ci && npm run build` dans `editor/` ; **compiler Esquisse ne demande pas Node**.
- Dépendances : `@codemirror/state`, `@codemirror/view`, `@codemirror/commands`, `@codemirror/language`, `@codemirror/lang-markdown` (avec l'extension GFM pour les cases à cocher, le barré et les tableaux), `@codemirror/search`. Licence MIT. Rien d'autre sans justification dans `PROGRESS.md`.
- **Taille visée** : ≤ 90 Ko compressé (gzip). *Mesuré en 5.2 : 113 Ko, voir `PROGRESS.md` (point à valider).* Servi avec un nom versionné et un cache long (`immutable`), comme `style.css` : téléchargé une fois par appareil. Si la compression n'est pas déjà assurée, le fichier est embarqué **précompressé** (gzip) et servi tel quel quand le navigateur l'accepte.
- **Fichier à jour** : la construction écrit aussi `static/editor.js.sources` (empreinte SHA-256 des sources et du `package-lock.json`). Un test `cargo test` recalcule l'empreinte et échoue avec « static/editor.js n'est plus à jour : lancez `npm run build` dans editor/ » si on a oublié de reconstruire.
- **Tests JavaScript** : `npm test` dans `editor/` (`node --test`, sans navigateur) : analyseur de shortcodes sur les vecteurs partagés, commandes de mise en forme, aller-retour du texte. Ils ne font pas partie de `cargo test` (pas de Node exigé) ; ils sont lancés avant chaque commit qui touche `editor/`.
- **Compatible CSP** : aucun `eval`, aucun style ou script en ligne injecté (les styles de CodeMirror passent par une feuille fournie, pas par `style-src 'unsafe-inline'` si on peut l'éviter ; sinon noté dans `PROGRESS.md`).

### 5.3 Mode Édition : le texte

L'éditeur remplace la zone de texte « Texte » de toute entrée `body = true` (séries, pages, Accueil, À propos). La zone de texte reste dans la page, cachée, et reçoit le contenu de l'éditeur à chaque modification : l'envoi du formulaire, l'enregistrement et la publication ne changent pas.

- **Mise en forme en direct** : les marques Markdown disparaissent quand le curseur n'est pas dessus, et réapparaissent pour être modifiées :
  - `#` à `######` : titres H1 à H6 en grand, dans la typographie de l'interface ;
  - `**gras**`, `*italique*`, `~~barré~~`, `` `code` `` ;
  - liens : seul le texte du lien s'affiche, souligné ; Ctrl/Cmd + clic (ou appui long) l'ouvre ;
  - listes à puces et numérotées, avec retrait ; **cases à cocher** `- [ ]` / `- [x]` affichées en vraies cases **cliquables** (un clic ne change que le caractère entre crochets) ;
  - citations, séparateur `---`, blocs de code en police à chasse fixe ;
  - tableaux : affichés en Markdown brut à chasse fixe en v1 (édition visuelle des tableaux : plus tard).
- **Saisie** : Entrée prolonge une liste (et la termine sur une ligne vide), Tab / Maj+Tab change le niveau ; Ctrl+B, Ctrl+I, Ctrl+K (lien) ; Ctrl+S enregistre ; annuler / rétablir.
- **Barre d'outils** (cadrage) : titre, gras, italique, lien, liste, case à cocher, **Photo**, **Galerie**. Sur téléphone, collée au-dessus du clavier ; cibles de 44 px ; aucune action cachée derrière un survol.
- **Aucune perte** : le contenu de la zone de texte cachée est **exactement** celui de l'éditeur. Les fins de ligne sont détectées au chargement et conservées (`\r\n` reste `\r\n`) ; un texte aux fins de ligne **mélangées**, ou que l'éditeur ne sait pas reproduire à l'identique, garde la zone de texte simple avec un message (« Ce texte est affiché en mode simple pour ne rien modifier »). La normalisation actuelle des fins de ligne à la réception du formulaire (étape 2) est conservée.
- Thème clair / sombre selon le réglage du téléphone ; texte de 17 px minimum.
- **Tests** : Rust — chaque entrée du site de test chargée dans le formulaire puis renvoyée sans modification = fichier identique octet pour octet (le contrat du textarea ne change pas) ; JavaScript — chargement puis lecture du document = texte d'origine, y compris `\r\n`, espaces en fin de ligne, absence de saut de ligne final ; clic sur une case = un seul caractère modifié ; commandes de la barre d'outils. Validation manuelle sur iPhone et Android (sélection, clavier, barre d'outils).

### 5.4 Mode Édition : les blocs Photo et Galerie

- Chaque shortcode déclaré (5.1) est remplacé à l'écran par un **bloc** :
  - **Photo** : la vignette à sa taille (normale, large, pleine), la légende en dessous ;
  - **Galerie** : la grille de vignettes, dans l'ordre ; sans argument, les photos de la liste `photos` ; avec un motif (`DSCF12*.jpeg`), les photos du dossier qui correspondent (le motif est affiché, non modifiable visuellement) ;
  - vignettes servies par les routes de l'étape 3.3, **photos en attente comprises** ;
  - photo introuvable : bloc rouge « Photo introuvable : dscf1262.jpeg », avec « Choisir une autre photo » et « Supprimer le bloc ».
- **Insérer** : bouton Photo / Galerie de la barre d'outils, ou `/` en début de ligne vide. Un sélecteur affiche les photos de l'entrée (liste `photos`, photos du dossier hors liste, photos en attente) et un bouton « Ajouter des photos » qui envoie de nouvelles photos par le même chemin que le gestionnaire de photos (3.3 : réduction, attente, même verrou). Le shortcode est inséré sur sa propre ligne, entouré de lignes vides.
- **Modifier** : toucher le bloc ouvre une fiche (plein écran sur téléphone) : photos et ordre (galerie), légende et taille (photo). Seul le texte du shortcode est réécrit (5.1).
- **Déplacer** : boutons « Monter » / « Descendre » (le bloc saute le paragraphe voisin), glisser-déposer sur ordinateur. **Supprimer** : bouton sur le bloc ; la photo reste dans l'entrée (seul le bloc disparaît).
- Le bloc est **atomique** : le curseur passe par-dessus, Retour arrière le sélectionne d'abord, puis le supprime au second appui (annulable).
- **Photos envoyées depuis l'éditeur** : ajoutées à l'entrée comme dans le gestionnaire de photos, donc aussi à la liste `photos` (comportement de l'étape 3, inchangé) — voir la question 1 plus bas.
- **Tests** : JavaScript — insertion d'une photo puis d'une galerie (texte produit exact) ; modification d'une légende (seule la ligne change) ; déplacement ; suppression ; shortcode non déclaré laissé en texte. Rust — enregistrer après insertion : un commit avec le texte attendu et les photos envoyées ; avertissement « photo introuvable » ; confirmation avant de retirer une photo citée.

### 5.5 Mode Source et bascule entre les modes

- En haut de l'éditeur, un sélecteur à trois boutons : **Édition** · **Source** · **Aperçu**. Édition et Source s'excluent ; Aperçu ouvre ou ferme le panneau (4.3) et se combine avec l'un ou l'autre sur ordinateur.
- **Source** : le même éditeur, sans mise en forme ni blocs : Markdown brut en police à chasse fixe, shortcodes en texte, coloration discrète de la syntaxe. La bascule est instantanée et **ne modifie rien** (c'est le même document, aucune conversion).
- Le dernier mode choisi est mémorisé dans le navigateur.
- **Sans JavaScript** : la zone de texte actuelle (équivalent du mode Source) et le bouton « Aperçu » en nouvel onglet (4.2).
- **Tests** : JavaScript — Édition → Source → Édition sans aucune modification du document ; Rust — la page fonctionne sans le script (formulaire complet, enregistrement).

**Critère de l'étape 5** : test de bout en bout sur une copie du site de test (+ dépôt distant nu) : ouvrir « Carnet du Vexin » et l'enregistrer sans rien toucher → **aucun commit** (texte identique) ; dans une nouvelle page, écrire un titre `#`, une liste avec une case cochée, insérer une galerie de deux photos envoyées et une photo pleine largeur avec légende, déplacer la photo au-dessus de la galerie, « Publier ». Vérifier sur le distant : un commit avec le Markdown attendu exact et les photos ; si `hugo` est disponible, la page compilée contient la photo puis la galerie dans cet ordre, avec la légende.

Validation manuelle (cadrage) : écrire une page complète avec photos sur ordinateur (Firefox, Chrome) et sur un vrai iPhone (Safari) et un vrai Android (Chrome).

---

## Dépendances prévues

| Dépendance | Usage | Remarque |
| --- | --- | --- |
| CodeMirror 6 (`@codemirror/*`, `@lezer/*`) | éditeur | JavaScript, MIT ; construit une fois et embarqué, pas de CDN |
| `esbuild` | construction du paquet | outil de développement seulement, pas dans le binaire |
| `sha2` (Rust) | empreinte des sources de l'éditeur (test « fichier à jour ») | dépendance de développement ; peut-être déjà présente indirectement |
| `flate2` (Rust) | précompression de `editor.js` si nécessaire | seulement si le service des ressources ne compresse pas déjà |

Hugo reste un binaire externe (déjà prévu au cadrage, déjà dans l'image Docker cible).

## À fournir ou à trancher par Victor

Les cinq points ci-dessous ont été **validés par Victor le 20 décembre 2026**, tels que proposés.

1. **Photo envoyée depuis l'éditeur** : elle est ajoutée à l'entrée **et** à la liste `photos` (même comportement que le gestionnaire de photos). Pour une série, elle apparaîtra donc aussi dans la galerie de la série. Proposition : garder ce comportement en v1 (simple, rien de caché) ; alternative : ne pas l'ajouter à `photos` quand elle n'est placée que dans le texte (mais Hugo affichera alors l'avertissement « photo hors liste »).
2. **Taille du script** (≈ 80–90 Ko compressé, une fois par appareil) au-dessus de l'objectif « pages de moins de 100 Ko » du cadrage pour la première visite : à valider.
3. **Mise à jour automatique de l'aperçu** sur ordinateur seulement (pas sur téléphone, pour la batterie et les données) : à valider.
4. **Node** est nécessaire pour **modifier** l'éditeur (pas pour compiler Esquisse) : à valider, et à installer sur la machine de développement (`node` ≥ 20).
5. **`CLAUDE.md`** : à mettre à jour pour ces étapes (branche `dev/etapes-4-5`, ce plan, commandes `npm` de `editor/`, écart « JS minimal » limité à l'éditeur).

## Hors périmètre

Édition visuelle des tableaux, glisser une image directement depuis le bureau dans le texte (à étudier après 5.4), aperçu partageable par lien, édition visuelle directement sur la page publiée, historique et annulation (étape 6), HEIC (3.7, reporté).
