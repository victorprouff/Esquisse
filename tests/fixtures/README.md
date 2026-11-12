# Sites de test

`site-photo/` : copie du site photo de Victor (thème `galerie`, photos factices légères). **Ne jamais le modifier pendant un test** : le copier dans un dossier temporaire.

Ce qu'il contient, et pourquoi :

| Entrée | Intérêt pour les tests |
| --- | --- |
| `content/series/renards-a-l-aube` | `resources` (titres et légendes), clé imbriquée `fediverse.tootId`, **commentaire YAML** en fin de ligne, liste `tags` |
| `content/series/foret-de-brume`, `littoral-breton`, `nuits-urbaines` | front matter simples, `cover`, `tags` en liste YAML en ligne (`["a", "b"]`) |
| `content/lapinRenard` | page en dossier à la racine (type `page`), `layout: gallery`, nom de dossier avec majuscules |
| `content/carnet-vexin` | `menus`, `weight`, `linkTitle`, apostrophes dans le titre, shortcodes `galerie` et `photo` dans le texte (dont une légende entre accents graves) |
| `content/archives` | front matter **TOML** (`+++`) : doit être listé mais non modifiable |
| `content/_index.md`, `content/a-propos.md` | pages uniques (`singles`) |
| `content/series/_index.md` | page de section : ne doit **pas** apparaître comme une entrée |
| `themes/galerie/cms.toml` | contrat d'édition de référence |

Le site compile avec `hugo` (testé avec Hugo 0.169) : `hugo -s tests/fixtures/site-photo -d /tmp/site-test`.
