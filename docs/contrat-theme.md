# Contrat de thème — `cms.toml` (version 1)

Le contrat décrit à Esquisse ce qu'un thème Hugo permet d'éditer. Esquisse génère ses écrans **uniquement** à partir de ce fichier ; il n'interprète rien d'autre du thème.

Exemple complet et à jour : `tests/fixtures/site-photo/themes/galerie/cms.toml`.

## Emplacement et résolution

1. Lire `hugo.toml` à la racine du site (seul format pris en charge en v1 ; `config.toml` accepté comme repli). Clé `theme` : chaîne, ou tableau dont on prend le premier élément.
2. Si `cms.toml` existe à la racine du site, il est utilisé **tel quel** (remplacement complet, pas de fusion en v1).
3. Sinon, `themes/<theme>/cms.toml`.
4. Sinon : erreur claire « Ce site n'a pas de contrat d'édition (cms.toml) ».

## Structure

```toml
version = 1                      # obligatoire ; toute autre valeur = erreur

[[types]]                        # un type de contenu en dossiers (page bundles)
id = "serie"                     # identifiant stable, [a-z0-9-]+, unique
label = "Série"                  # nom affiché (singulier)
label_plural = "Séries"          # facultatif ; défaut : label + "s"
folder = "content/series"        # dossier relatif à la racine du site
exclude = []                     # facultatif : sous-dossiers ignorés (noms)
photos = true                    # facultatif, défaut false (gestionnaire de photos : étape 3)
body = true                      # facultatif, défaut true : l'entrée a un texte Markdown
sort = "date-desc"               # facultatif : "date-desc" (défaut), "date-asc", "title", "weight"
gender = "f"                     # facultatif : genre du libellé, "m" ou "f" (voir plus bas)

  [[types.fields]]
  id = "title"                   # clé du front matter ; chemin pointé pour une clé imbriquée
  label = "Titre"
  kind = "text"
  required = true

[[singles]]                      # une page unique, à un emplacement fixe
id = "accueil"
label = "Accueil"
file = "content/_index.md"
body = true

  [[singles.fields]]
  id = "title"
  label = "Titre"
  kind = "text"
```

### Entrées d'un type

- Une entrée = un sous-dossier **direct** de `folder` contenant `index.md` : `<folder>/<slug>/index.md`.
- Les sous-dossiers listés dans `exclude`, ceux qui commencent par `_` ou `.`, et les fichiers `_index.md` sont ignorés.
- Le slug d'une nouvelle entrée est dérivé du titre : minuscules, accents retirés, caractères hors `[a-z0-9]` remplacés par `-`, tirets multiples fusionnés, 60 caractères maximum. Si le dossier existe déjà : suffixe `-2`, `-3`…

### Genre du libellé (`gender`)

L'interface et les messages de commit accordent les mots avec le libellé : « Nouvelle série », « de la série », « Nouvel album », « l'œuvre ». Sans `gender`, Esquisse devine : un libellé dont le dernier mot se termine par « e » est féminin, les autres masculins (élision devant une voyelle ou un « h »). La règle se trompe pour quelques mots (« article », « livre ») : déclarer alors `gender = "m"` ou `gender = "f"`. Toute autre valeur est une erreur.

### Pages uniques absentes

Le fichier d'une page unique (`file`) peut ne pas exister encore ; son **dossier**, lui, doit exister. La page apparaît alors dans la liste avec « Cette page n'existe pas encore » ; l'ouvrir propose « Créer la page ». Le fichier est créé avec les valeurs `default` des champs (et le libellé comme titre si un champ `title` n'a pas de défaut), **sans** `draft: true` : dans Hugo, un `content/_index.md` en brouillon fait disparaître la page d'accueil du site. La création est un commit (« Michel : création de la page « À propos » »).

### Champs (`fields`)

| Clé | Obligatoire | Description |
| --- | --- | --- |
| `id` | oui | Clé du front matter. Un point désigne une clé imbriquée : `fediverse.tootId` ↔ `fediverse: { tootId: … }` |
| `label` | oui | Libellé affiché |
| `kind` | oui | Voir tableau suivant |
| `required` | non | Défaut `false` |
| `hint` | non | Aide affichée sous le champ |
| `default` | non | Valeur à la création d'une entrée. Pour `date` : `"today"` ou `"exif"` (`"exif"` = aujourd'hui tant que l'étape 3 n'existe pas) |
| `options` | pour `choice` | Liste de chaînes, ou de tables `{ value = "…", label = "…" }` |
| `empty_label` | non (`choice`) | Libellé de l'option « aucune valeur » ; si absent et champ non requis : « — » |

| `kind` | Formulaire | Valeur écrite dans le front matter |
| --- | --- | --- |
| `text` | champ une ligne | chaîne |
| `textarea` | zone multiligne | chaîne (style bloc YAML si plusieurs lignes) |
| `date` | sélecteur de date | `AAAA-MM-JJ` |
| `number` | champ numérique | entier |
| `bool` | case à cocher | `true` / `false` |
| `choice` | liste déroulante | chaîne (la `value`) |
| `list` | étiquettes (une valeur par ligne sans JavaScript) | liste de chaînes |

**Ordre à l'écran** : celui du contrat, à deux exceptions près. Le champ `date` partage la ligne du champ `title`, et les listes (`list`) passent après le dernier `textarea` qui les suit (le résumé avant les mots-clés). Dans une aide de liste, une première phrase du type « Un mot-clé par ligne. » est masquée quand les étiquettes sont affichées.

Champ facultatif laissé vide : la clé est **retirée** du front matter si elle n'existait pas, **conservée vide** jamais. Si elle existait, elle est retirée (l'utilisateur a vidé le champ).

### Champs gérés par Esquisse, hors `fields`

- `draft` : brouillon natif de Hugo. Une nouvelle entrée est créée avec `draft: true` ; « Publier » le passe à `false` (ou retire la clé). Ne pas le déclarer dans `fields`.
- Le texte de l'entrée (après le front matter) si `body = true`.
- `photos` et `cover` si `photos = true` (étape 3 — ne pas implémenter pendant les étapes 1 et 2 ; ces clés doivent être **préservées** si elles existent).

### Shortcodes : blocs Photo et Galerie de l'éditeur (étape 5)

Les shortcodes déclarés ici sont affichés par l'éditeur de texte comme des **blocs** (vignettes) au lieu de leur texte, et réécrits par lui. Un shortcode non déclaré reste du texte, affiché tel quel, jamais modifié.

```toml
[[shortcodes]]
id = "photo"                # nom du shortcode dans Hugo : {{< photo … >}}
label = "Photo"             # nom affiché
kind = "photo"              # "photo" (une photo de l'entrée) ou "gallery" (plusieurs)
src = "src"                 # facultatif : paramètre nommé du fichier (photo) ou de la liste (galerie)
caption = "legende"         # facultatif, photo seulement : paramètre nommé de la légende

  [[shortcodes.params]]     # facultatif : autres paramètres affichés dans la fiche du bloc
  id = "taille"
  label = "Taille"
  options = [               # facultatif : valeurs permises (sinon texte libre)
    { value = "normale", label = "Largeur du texte" },
    { value = "large", label = "Large" },
  ]

[[shortcodes]]
id = "galerie"
label = "Galerie"
kind = "gallery"

[[shortcodes]]              # galerie dont la liste est entre deux balises
id = "gallery"              # {{< gallery >}} … {{< /gallery >}}
label = "Galerie"
kind = "gallery"
inner = true                # facultatif, galerie seulement (défaut : false) ; exclut « src »
insert = false              # facultatif (défaut : true) : false = blocs existants affichés, mais pas de bouton pour en insérer
```

**Fichiers** : le fichier d'une photo, ou la liste d'une galerie, est lu dans le paramètre nommé `src`, sinon dans le **premier paramètre positionnel**. Une galerie lit sa liste ainsi : vide ou absente = toutes les photos publiées (le thème décide lesquelles) ; avec des virgules = liste de fichiers, dans l'ordre (`"a.jpg, b.jpg"`) ; avec `*`, `?` ou `[` = motif, affiché mais non modifiable visuellement ; sinon un seul fichier.

**Liste entre les balises** (`inner = true`) : un fichier par ligne, avec une description facultative après `|` (`a.jpg | Un héron`). Modifier la liste garde la ligne entière des photos conservées, donc leur description ; les lignes vides disparaissent. La liste ne peut pas être vidée depuis la fiche. Reste du texte : une galerie `inner` sans balise fermante, sans fichier entre ses balises, avec un paramètre positionnel, ou qui contient un autre shortcode.

**Réécriture** : modifier un bloc ne réécrit **que** le texte de sa balise, et dans la balise seulement les paramètres qui changent ; leur style d'écriture (`"…"`, `` `…` ``, sans guillemets, balise sur plusieurs lignes, délimiteur `%`) est conservé quand c'est possible. Hugo interdit de mélanger paramètres nommés et positionnels : dès qu'une légende ou un paramètre est ajouté, le fichier passe en paramètre nommé `src` (d'où la règle de validation ci-dessous).

**Ce qui reste du texte** : balises de shortcodes non déclarés, balises appariées (`{{< x >}}…{{< /x >}}`) sauf galeries `inner`, fermantes, balises qui mélangent déjà paramètres nommés et positionnels, commentaires `{{</* … */>}}`. Comme Hugo, Esquisse lit les shortcodes **partout** dans le texte, blocs de code compris.

**Validation** : une table sans `kind` (forme des étapes 1 à 4, alors ignorée) reste acceptée avec un avertissement, et son shortcode reste du texte. Dès que `kind` est présent : `id` (lettres sans accent, chiffres, `_`, `-`, `/`) et `label` obligatoires ; un `id` déclaré deux fois, une clé inconnue, `caption` sur une galerie, un paramètre en double, `options` vide sont des erreurs ; `src` est **obligatoire** dès qu'il y a `caption` ou des `params`, sauf avec `inner` ; `inner` sur une photo ou avec `src` est une erreur.

## Front matter : formats

- v1 : **YAML uniquement** (`---` … `---`). Une entrée en TOML (`+++`) ou JSON est **listée** mais marquée « non modifiable ici » avec une explication ; jamais modifiée.
- Fichier sans front matter : traité comme un front matter vide.
- Fins de ligne et encodage conservés ; un fichier qui ne se termine pas par un saut de ligne reste ainsi.

## Validation (`esquisse check`)

Erreurs bloquantes, en français, toutes listées d'un coup (pas seulement la première) : version absente ou inconnue, `id` dupliqué, `kind` inconnu, `choice` sans `options`, `gender` autre que `"m"`/`"f"`, `folder` hors du site ou absent (le dossier d'un type peut être vide mais doit exister), `file` hors du site ou dont le dossier est absent, clé inconnue (pour attraper les fautes de frappe).

Avertissement (non bloquant) : fichier d'une page unique absent — la page pourra être créée depuis l'interface.
