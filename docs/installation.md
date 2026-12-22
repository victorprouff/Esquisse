# Installer Esquisse

Pour la personne qui installe Esquisse à côté d'un site Hugo. Compter une demi-heure la première fois.

Esquisse ne publie rien lui-même : il écrit dans le dépôt Git du site (un commit poussé par publication). Le déploiement que le site a déjà (webhook → build Hugo) fait le reste.

## 1. Ce qu'il faut

- Un **site Hugo dans un dépôt Git** (GitHub, ou toute forge joignable en SSH ou HTTPS), avec `hugo.toml` à la racine.
- Un **déploiement déjà en place** qui reconstruit le site à chaque `git push` (Dokploy avec l'Auto Deploy, un webhook, une CI…).
- Un **hôte Docker derrière un proxy HTTPS** : Dokploy (Traefik), ou Caddy, nginx… Esquisse écoute en HTTP sur le port 8080 et ne doit **jamais** être exposé directement sur Internet (voir « Sécurité »).
- L'image : `ghcr.io/victorprouff/esquisse:<version>` (amd64). Tant que le dépôt d'Esquisse est privé, l'image l'est aussi : il faut un jeton GitHub en lecture des paquets (`read:packages`) déclaré dans Dokploy (**Settings → Registry**, registre `ghcr.io`).

## 2. Préparer le thème

Esquisse ne modifie que ce que le thème déclare dans un fichier **`cms.toml`** : types de contenu (dossiers), champs du front matter, pages uniques, blocs Photo et Galerie de l'éditeur. Il se place dans `themes/<thème>/cms.toml`, ou à la racine du site pour le remplacer. La spécification complète est dans [contrat-theme.md](contrat-theme.md) ; un exemple complet : `tests/fixtures/site-photo/themes/galerie/cms.toml`.

Le valider, depuis un clone du site :

```bash
docker run --rm -v "$PWD:/site:ro" ghcr.io/victorprouff/esquisse:0.6.0 check --site /site
```

« Contrat valide (…) » : c'est bon. Sinon, toutes les erreurs sont listées d'un coup, en français. Commitez et poussez `cms.toml` avant d'aller plus loin.

## 3. Clé de déploiement

Esquisse pousse sur le dépôt du site avec une clé SSH qui lui est propre (jamais une clé personnelle) :

```bash
ssh-keygen -t ed25519 -N "" -C "esquisse@mon-site" -f esquisse_deploy_key
```

- Sur GitHub : dépôt du site → **Settings → Deploy keys → Add deploy key**, collez `esquisse_deploy_key.pub`, cochez **Allow write access**.
- Gardez `esquisse_deploy_key` (la clé privée) pour l'étape 5, puis supprimez-la de votre machine.
- Les clés publiques de GitHub sont dans l'image : rien à faire. Pour une autre forge, donnez ses clés dans `GIT_SSH_KNOWN_HOSTS` (sortie de `ssh-keyscan forge.example.fr`) ; sans elles, la clé du serveur est acceptée au premier contact, avec un avertissement dans le journal.
- Variante HTTPS : un jeton avec droit d'écriture sur le dépôt dans `GIT_TOKEN_FILE`, et `GIT_REPO` en `https://…`. Le jeton n'est jamais écrit dans l'adresse ni dans la configuration Git du clone.

## 4. Comptes

Chaque personne a un compte `identifiant:hash:Nom affiché:email`. Le nom et l'email signent ses publications dans Git. Le hash se génère avec l'image (le mot de passe est demandé deux fois, sans écho) :

```bash
docker run --rm -it ghcr.io/victorprouff/esquisse:0.6.0 hash-password
```

Un compte par ligne dans un fichier `esquisse_users` :

```
michel:$argon2id$v=19$m=19456,t=2,p=1$…:Michel Prouff:michel@example.fr
victor:$argon2id$v=19$m=19456,t=2,p=1$…:Victor Prouff:victor@example.fr
```

La clé de session (32 octets aléatoires), dans un fichier `esquisse_secret` :

```bash
docker run --rm ghcr.io/victorprouff/esquisse:0.6.0 secret > esquisse_secret
```

## 5. Le service dans le compose

Esquisse s'ajoute au compose du site, sur le **même domaine**, sous `/edition` : un seul certificat, un seul enregistrement DNS. Exemple complet : [`deploy/compose.example.yml`](../deploy/compose.example.yml).

Dans Dokploy :

1. Projet du site → service compose → **Advanced → Mounts** : créez les fichiers `esquisse_users`, `esquisse_secret` et `esquisse_deploy_key` (contenu des fichiers des étapes 3 et 4). Ils doivent être lisibles par l'uid 1000 (l'utilisateur d'Esquisse dans l'image) : la clé SSH en `600` et propriété de `1000:1000`.
2. Ajoutez le service `esquisse` de l'exemple au compose, et dans **Environment** : `SITE_DOMAIN=photo.example.fr` et `GITHUB_REPO=compte/depot-du-site`.
3. **Deploy**.

Le service du site et son build ne changent pas.

Hors Dokploy, le principe est le même : un conteneur avec les variables ci-dessous et un volume sur `/data`, derrière un proxy qui envoie `https://<domaine>/edition` vers le port 8080 **sans retirer le préfixe** `/edition`.

## 6. Variables d'environnement

Toute variable notée « secret » peut être donnée dans un fichier, avec le suffixe `_FILE` (`CMS_SECRET_FILE=/run/secrets/esquisse_secret`) : c'est la forme recommandée.

| Variable | Obligatoire | Défaut | Rôle et exemple |
| --- | --- | --- | --- |
| `CMS_USERS` | oui, secret | — | Comptes, un par ligne (ou séparés par des virgules) : `michel:<hash>:Michel Prouff:michel@example.fr` |
| `CMS_SECRET` | oui, secret | — | Clé de session, au moins 32 octets (`esquisse secret`) |
| `CMS_PUBLIC_URL` | oui | — | Adresse publique d'Esquisse, sous-chemin compris : `https://photo.example.fr/edition` |
| `SITE_PUBLIC_URL` | oui | — | Adresse du site publié (lien « Voir le site », aperçu) : `https://photo.example.fr` |
| `GIT_REPO` | oui (sauf `SITE_DIR`) | — | Dépôt du site : `git@github.com:compte/site.git` ou `https://github.com/compte/site.git` |
| `GIT_BRANCH` | non | `main` | Branche publiée |
| `GIT_SSH_KEY_FILE` | pour un dépôt SSH | — | Fichier de la clé de déploiement : `/run/secrets/esquisse_deploy_key` |
| `GIT_TOKEN` | pour un dépôt HTTPS privé, secret | — | Jeton d'accès en écriture (plutôt `GIT_TOKEN_FILE`) ; exclusif avec `GIT_SSH_KEY_FILE` |
| `GIT_SSH_KNOWN_HOSTS` | non | clés de GitHub dans l'image | Clés du serveur Git, fichier ou contenu (`forge.example.fr ssh-ed25519 AAAA…`) : vérification stricte |
| `DATA_DIR` | non | `/data` | Dossier des données (clone, photos en attente, caches) |
| `CMS_LISTEN` | non | `0.0.0.0:8080` | Adresse d'écoute |
| `CMS_LOG` | non | `info` | Niveau du journal (`warn`, `info`, `debug`) |
| `HUGO_BIN` | non | `hugo` | Programme Hugo pour l'aperçu (fourni dans l'image, version du build du site) |
| `IMAGE_MAX_EDGE` | non | `3000` | Plus grand côté des photos publiées, en pixels |
| `IMAGE_QUALITY` | non | `85` | Qualité JPEG des photos publiées (1 à 100) |
| `SITE_DIR` | non | — | Développement seulement : travailler directement dans ce clone, sans `GIT_REPO` |

Hors tableau, mais à définir dans le conteneur : **`TZ`** (`Europe/Paris`, déjà dans l'image) : la date proposée pour une nouvelle entrée et les heures affichées suivent l'heure locale du serveur.

## 7. Premier démarrage

- Le journal du conteneur dit « dépôt cloné », puis « Esquisse est prêt ». Une erreur de configuration est expliquée en français, toutes d'un coup, et le conteneur s'arrête.
- Vérifier la configuration complète (comptes, dépôt, contrat) : `docker exec <conteneur> esquisse check`.
- Contrôle de santé : intégré à l'image (`esquisse health`, qui interroge `/edition/health`) ; Docker et Dokploy affichent « healthy ».
- Ouvrir `https://<domaine>/edition`, se connecter, modifier un titre et publier : un commit « Michel : modification de … » apparaît sur le dépôt, puis le site se met à jour après son build habituel.
- **Le volume `/data`** contient le clone du site, les photos envoyées mais pas encore publiées et les caches d'aperçu. Rien à sauvegarder : tout ce qui est publié est dans Git, et Esquisse reclone au démarrage si le volume est vide (seules les photos envoyées et pas encore publiées seraient perdues).

## 8. Mettre à jour

Changer l'étiquette de l'image (`ghcr.io/victorprouff/esquisse:0.6.0` → la nouvelle version, voir les publications du dépôt), puis **Deploy**. Le pied de page de chaque page d'Esquisse affiche la version en marche. Les publications en cours de saisie sont perdues si l'on redémarre pendant qu'une personne écrit : prévenir avant.

## 9. Dépannage

Les messages affichés aux utilisateurs donnent un **numéro d'incident** : `docker logs <conteneur> | grep <numéro>` retrouve la cause exacte.

| Message vu par l'utilisateur | Cause probable | Remède |
| --- | --- | --- |
| « Esquisse n'a plus le droit d'écrire dans le dépôt du site » | Clé de déploiement retirée, sans droit d'écriture, ou jeton expiré | Refaire l'étape 3, redéployer |
| « Le dépôt du site est injoignable pour le moment » | Réseau, panne de la forge, `GIT_REPO` erroné | Attendre, ou corriger `GIT_REPO` |
| « Le serveur ne peut plus écrire sur son disque » | Disque plein, volume en lecture seule ou mauvais propriétaire | Libérer de la place ; le volume doit appartenir à l'uid 1000 |
| « Contrat d'édition invalide » (avec « Détail technique ») | `cms.toml` modifié ou cassé par un changement du thème | Corriger d'après le détail, vérifier avec `check --site` |
| « L'aperçu est indisponible : Hugo n'est pas installé » | `HUGO_BIN` erroné (image personnalisée) | Revenir à l'image officielle ou corriger `HUGO_BIN` |
| « Le site a été modifié ailleurs entre-temps » | Quelqu'un a poussé sur le dépôt pendant la saisie | Normal : recharger, la saisie est gardée |
| « le dépôt local et le dépôt distant ont divergé » (journal) | Historique du dépôt réécrit (`push --force`) | Vider le volume `/data` et redémarrer : Esquisse reclone |
| Page de connexion en boucle | `CMS_PUBLIC_URL` en `https` mais servi en `http`, ou proxy qui retire `/edition` | Corriger l'adresse ou la règle du proxy |

## 10. Sécurité

- **Proxy inverse obligatoire.** Le freinage des tentatives de connexion par adresse IP utilise la **dernière** valeur de `X-Forwarded-For`, celle ajoutée par le proxy. Sans proxy, un client pourrait choisir cette valeur et contourner le freinage par IP (le freinage par identifiant reste actif). Configurez le proxy pour qu'il **ajoute** l'adresse du client à `X-Forwarded-For` (Traefik le fait par défaut).
- **Cookies** `Secure` (HTTPS obligatoire), `HttpOnly`, `SameSite=Strict` ; jeton contre la falsification de requêtes sur chaque formulaire.
- **Changer `CMS_SECRET`** déconnecte tout le monde immédiatement (à faire si la clé a pu fuiter).
- **Retirer un compte** : supprimer sa ligne de `CMS_USERS`, redéployer ; sa session est refusée dès la requête suivante. Ses publications passées restent dans l'historique.
- **Aucun mot de passe ni secret** n'est écrit dans le journal.
- Le conteneur tourne sans droits root (uid 1000) et n'a besoin d'écrire que dans `/data`.
