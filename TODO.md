# TODO — Open G HUB

Légende : ☐ à faire · ◐ en cours · ☑ terminé (testé) · ⚠ bloqué / incertain

## Phase 1 — Investigation & documentation
- ☑ Analyse REA de l'asar (main, preload, renderer) et de l'agent natif (imports, strings)
- ☑ Capture live lecture seule de l'API agent (67 chemins)
- ☑ docs/data-model.md, docs/architecture.md, docs/api-reference.md, docs/evidence/main-process.md
- ☑ Analyse UI (écrans, routes, tokens visuels) → docs/ui-components.md, docs/user-flows.md (16 parcours)
- ☑ docs/features.md (283 fonctionnalités : 69 P0 / 92 P1 / 122 P2), docs/investigation.md
- ☑ Textes : tables de chaînes importées (20 langues, assets/locales)

## Phase 2 — Socle
- ☑ Workspace Cargo (7 crates)
- ☑ ogh-protocol : enveloppe, verbes, codes résultat, routeur de chemins templatés
- ◐ ogh-model : types serde (forme JSON G HUB), règles métier, validation
- ☐ ogh-store : SQLite + import settings.db
- ☑ ogh-hid : transport HID++ (hidraw Linux / hidapi Windows), features 0x0000/0001/0003/0005/1B04/2201/8060/8070/8100, G502 simulé — 47 tests
- ⚠ ogh-hid : validation sur la vraie G502 (probe lecture seule) — nécessite un build Windows
- ◐ ogh-ui : shell GPUI + gpui-kit, design system, animations spring
- ☐ ogh-agent : routeur API, abonnements, moteur de profils
- ☐ ogh-input : macros (SendInput / uinput), bascule auto par processus

## Phase 3 — Fonctionnalités (une par une, testées)
- ☐ Accueil : liste/carrousel des appareils, état de connexion
- ☐ Profils & applications (création, détection jeux, bascule auto, profil persistant)
- ☐ Assignations (slot → card) : touches, souris, média, macros, système
- ☐ Sensibilité DPI (niveaux, DPI shift, défaut, report rate)
- ☐ LIGHTSYNC (effets firmware : fixe, cycle, respiration, off ; palettes)
- ☐ Mémoire intégrée (onboard profiles)
- ☐ Éditeur de macros
- ☐ Réglages application
- ☐ Webcam (StreamCam) — UVC
- ☐ Scripts Lua (API G-series)
