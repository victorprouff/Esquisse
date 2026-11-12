# Prompt de lancement (session du 12 au 13 novembre 2026)

À coller tel quel dans Claude Code, à la racine du dépôt :

---

Lis `CLAUDE.md`, puis `docs/cadrage.md`, `docs/contrat-theme.md` et `docs/plan-etapes-1-2.md`.

Réalise les étapes 1 et 2, sous-étape par sous-étape, dans l'ordre du plan, sur la branche `dev/etapes-1-2`. Pour chaque sous-étape : écris d'abord les tests décrits, puis le code, puis vérifie `cargo fmt`, `cargo clippy --all-targets -- -D warnings` et `cargo test`, commit, et mets à jour `PROGRESS.md`.

Utilise uniquement le site de `tests/fixtures/site-photo` (copié dans des dossiers temporaires) et des dépôts Git nus locaux pour les tests : aucun accès réseau n'est nécessaire en dehors du téléchargement des crates.

Quand une décision n'est pas couverte par les documents, choisis l'option la plus simple qui respecte le cadrage, note-la dans `PROGRESS.md` et continue. Ne pousse rien. Arrête-toi après l'étape 2, même s'il reste du temps : utilise-le pour renforcer les tests et les messages d'erreur, puis rédige le résumé de fin de session dans `PROGRESS.md`.

---

## Avant de lancer

- `rustc --version` et `cargo --version` répondent (Rust stable récent).
- `hugo version` répond (sinon les tests qui en dépendent seront ignorés).
- `git config user.name` et `git config user.email` sont définis dans ce dépôt.
- Mettre en place les autorisations : `mkdir -p .claude && cp docs/claude-settings.json .claude/settings.json` (cargo, hugo et git autorisés, `git push` interdit), puis lancer Claude Code depuis la racine du dépôt.
