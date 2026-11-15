---
name: openghub-tools
description: Outils et commandes propres au projet Open G HUB (workspace Cargo, scripts de dev, outils Python d'import et d'enregistrement, corpus de conformité, CI). Utiliser pour build, lancer l'UI, tester, importer des assets ou enregistrer le corpus.
---

# Outils du projet Open G HUB

Projet : alternative open source à Logitech G HUB, en Rust (GPUI + gpui-kit). Le projet ne contient pas de config Claude (`CLAUDE.md`, `.mcp.json`, `.claude/skills`) : ce skill est la référence partagée, versionnée dans `.agents/skills/` (le dossier `.claude/` est ignoré par git).

Pour les outils globaux (scripts `~/.claude/bin`, MCP rea, etc.), voir le skill global `tools-inventory`.

## Workspace Cargo

7 crates dans `crates/` : `ogh-agent`, `ogh-conformance`, `ogh-hid`, `ogh-input`, `ogh-model`, `ogh-protocol`, `ogh-store`, `ogh-ui`.

| Commande | Usage |
|---|---|
| `cargo test --workspace --exclude ogh-ui` | Tests (comme la CI) |
| `cargo build -p ogh-ui` | Build de l'UI |
| `cargo clippy --workspace --all-targets -- -D warnings` | Lint strict (comme la CI) |
| `cargo run -p ogh-ui` | Lance l'UI une fois |

La CI (`.github/workflows/ci.yml`) tourne sur ubuntu, windows et macos. Le test de conformité exige un score `OGH_CONFORMANCE_MIN_SCORE` de 95 minimum (`crates/ogh-conformance`, `tests/agent.rs`).

## Scripts

| Script | Usage |
|---|---|
| `scripts/dev.sh` | Mode dev : recompile et relance l'UI à chaque modif (cargo-watch requis). Démo G502 simulée par défaut (`OGH_DEMO=1`). `OGH_DEMO=0` pour le vrai agent. Non interactif, Ctrl+C pour arrêter. |
| `scripts/bench-idle.sh` | Benchmark de consommation au repos |

Dans un shell non interactif, lancer `scripts/dev.sh` relève du dev long : préférer `cargo run -p ogh-ui` ou un timeout.

## Outils Python (`tools/`)

| Fichier | Usage |
|---|---|
| `tools/import_ghub_assets.py` | Copie les ressources graphiques et la base d'appareils d'une installation G HUB dans `assets/ghub`. Usage : `python3 tools/import_ghub_assets.py <dépôt G HUB> assets/ghub`. Ignore les fichiers chiffrés. |
| `tools/import_strings.py` | Importe les tables de chaînes (20 langues) dans `assets/locales` |
| `tools/record_ghub_corpus.py` | Enregistre le corpus de conformité depuis l'agent G HUB live vers `tests/corpus/ghub-2025.3/`. Lecture seule côté G HUB. |

`tools/__pycache__/` est généré : ne pas le versionner.

## Documentation de référence

`docs/` contient l'investigation : `architecture.md`, `api-reference.md`, `data-model.md`, `features.md` (283 fonctionnalités), `user-flows.md`, `ui-components.md`, `hidpp-buttons.md`, `conformance.md`, `differences.md`, `performance.md`, `investigation.md`, et `evidence/`. Le suivi d'avancement est dans `TODO.md`.

## Règles

- Ne pas inclure de données propriétaires de G HUB dans le dépôt (le README le précise).
- Les tests de conformité comparent au comportement enregistré, ils ne réutilisent pas de code G HUB.
