# Esquisse

Outil d'édition web, léger et pensé d'abord pour le téléphone, pour publier texte et photos sur un site Hugo. Le site publié reste 100 % statique : Esquisse écrit dans le dépôt Git du site, le déploiement existant fait le reste.

Projet privé en cours de développement (destiné à devenir open source après la v1).

- Cadrage : [docs/cadrage.md](docs/cadrage.md)
- Contrat de thème (`cms.toml`) : [docs/contrat-theme.md](docs/contrat-theme.md)
- Plan des étapes en cours : [docs/plan-etapes-1-2.md](docs/plan-etapes-1-2.md)
- Avancement : [PROGRESS.md](PROGRESS.md)
- Consignes de développement : [CLAUDE.md](CLAUDE.md)

## Notes de déploiement

À reprendre dans la documentation d'installation (étape 6).

- **Proxy inverse obligatoire.** Esquisse est prévu pour tourner derrière un proxy inverse (Traefik, Caddy, nginx…) qui termine le HTTPS. Le freinage des tentatives de connexion par adresse IP utilise la **dernière** valeur de l'en-tête `X-Forwarded-For`, c'est-à-dire celle ajoutée par le proxy. Sans proxy devant lui, un client pourrait choisir cette valeur et contourner le freinage par IP (le freinage par identifiant reste actif). N'exposez donc pas le port d'Esquisse directement sur Internet, et configurez le proxy pour qu'il **ajoute** l'adresse du client à `X-Forwarded-For`.
- **Fuseau horaire.** La date du jour proposée pour une nouvelle entrée et l'heure affichée dans « Michel modifie cette série depuis 14 h 32 » suivent l'heure locale du serveur. Dans un conteneur, définissez `TZ` (par exemple `TZ=Europe/Paris`), sinon l'heure sera celle de l'UTC.
