# Architecture — G HUB (observée) et Open G HUB (proposée)

## 1. Architecture de G HUB 2025.3 **[V]**

```
┌──────────────────────────────┐  IPC Electron (contextBridge: electron,
│ lghub.exe  (Electron 31)     │  electronStore, utils, env)
│  main.js  ── preload.bundle  │◄──────────────┐
│  renderer: React 18, Redux,  │               │
│  redux-saga, react-router 5  │               │
└──────────────┬───────────────┘               │
               │ WebSocket ws://localhost:9010, sous-protocole "json"
               │ {msg_id, verb, path, payload}  ⇄  {msgId, verb, path, result{code}, payload}
               ▼
┌──────────────────────────────────────────────────────────────┐
│ lghub_agent.exe (C++/Qt5, 66 Mo) — tout le métier            │
│  • API « REST-like » sur WebSocket (≈254 chemins, Protobuf   │
│    `logi.protocol.*` sérialisé en JSON avec `@type`)          │
│  • HTTP assets  127.0.0.1:9180 (images appareils, jaquettes)  │
│  • HTTP intégrations 127.0.0.1:9080 (icônes applets)          │
│  • HID (hid.dll), WinUSB, SetupDi, hooks clavier/souris,      │
│    D3D11/DXGI (screen sampler), Media Foundation (audio),     │
│    WinHTTP (mises à jour), NCrypt/CryptoAPI                   │
│  • Persistance : %LOCALAPPDATA%\LGHUB\settings.db (blob JSON) │
│  • Moteur Lua (scripts), applets (OBS, Discord, Overwolf…)    │
└──────────────────────────────────────────────────────────────┘
  lghub_updater.exe (service) · lghub_system_tray.exe (WinUI 3)
  lghub_software_manager.exe · lghub_sso_handler.exe (compte)
  Dépôts modulaires : C:\ProgramData\LGHUB\depots\<build>\<depot>\
  (core, core_apps, core_assets, g502_hero, g502_hero_dfu, streamcam, lua_scripting,
   driver_hid_virtual, driver_logi_lamparray, applet_*, …)
```

Points clés :
- L'UI est un **client léger** ; toute la logique (appareils, profils, bascule auto, macros,
  éclairage, Lua) vit dans l'agent. L'UI ne fait que GET / SET / REMOVE / SUBSCRIBE.
- Le flux est **réactif** : l'UI s'abonne (SUBSCRIBE) à ~40 chemins au démarrage et reçoit des
  `BROADCAST` (ex. `/devices/state/changed`, `/profile/active`, `/battery/state/changed`).
- Les réponses portent `result.code` ∈ {SUCCESS, NO_SUCH_PATH, INVALID_ARG, NOT_FOUND,
  NOT_SUPPORTED, NOT_IMPLEMENTED, NOT_CONNECTED, TIMEOUT, RUNTIME_ERROR, …}.

## 2. Architecture proposée pour Open G HUB

Objectif : **indépendance totale** vis-à-vis des binaires Logitech, en conservant la même séparation
UI / agent et la même sémantique d'API, pour pouvoir comparer les comportements chemin par chemin.

```
open-g-hub/ (workspace Cargo)
├─ crates/
│  ├─ ogh-protocol   Types du protocole (enveloppe {msg_id, verb, path, payload}, codes résultat),
│  │                 messages serde (camelCase, forme proto3-JSON), routeur de chemins templatés.
│  ├─ ogh-model      Domaine : Application, Profile, Assignment, Card (+ Macro, MouseSettings,
│  │                 Lighting…), Device/Model/Capabilities, OnboardProfiles, Configuration.
│  │                 Règles métier pures + validation (testées unitairement).
│  ├─ ogh-store      Persistance SQLite (rusqlite) + migrations ; import/export du blob
│  │                 settings.db de G HUB.
│  ├─ ogh-hid        Pilotes appareils : HID++ 1.0/2.0 via `hidapi` (découverte, features
│  │                 0x0000/0x0001/0x0003/0x0005, 0x2201 DPI, 0x8060 report rate, 0x8070/0x8071
│  │                 LED, 0x8100 onboard profiles, 0x1b04 reprog…). Implémentation à partir de la
│  │                 documentation publique HID++ 2.0 et des projets libres (libratbag, Solaar),
│  │                 jamais du code Logitech. Backend « simulé » pour tests et dev sans matériel.
│  ├─ ogh-input      Émission d'entrées (macros) : SendInput (Windows) / uinput (Linux) ;
│  │                 surveillance du processus au premier plan pour la bascule de profils.
│  ├─ ogh-agent      Service : bus d'événements (tokio), routeur d'API, abonnements/broadcasts,
│  │                 moteur de profils, exécution des macros. Expose le même protocole
│  │                 WebSocket (port configurable, 127.0.0.1 uniquement).
│  └─ ogh-ui         Application GPUI + gpui-kit 0.9 : navigation, écrans, animations spring.
│                    Parle à l'agent via le client du crate ogh-protocol (in-process ou WS).
└─ docs/  TODO.md  README.md
```

### Choix techniques (tous libres et auto-hébergeables)
| Besoin | Choix | Licence |
|---|---|---|
| UI | GPUI (Zed) + **gpui-kit 0.9.1** (Longbridge) — composants, thèmes, `spring()`, `transition()`, `Presence`, `Stagger` | Apache-2.0 |
| Async / bus | tokio, tokio-tungstenite | MIT |
| Sérialisation | serde, serde_json | MIT/Apache |
| Stockage | rusqlite (SQLite embarqué) | MIT |
| HID | hidapi (crate) | MIT |
| Entrées | windows-rs (SendInput) / evdev-uinput (Linux) | MIT/Apache |
| Lua (scripts) | mlua (Lua 5.4) — API reproduite d'après le PDF public « G-series Lua API » | MIT |
| Tests | cargo test, insta (snapshots), proptest | MIT/Apache |

Aucun service SaaS : pas de compte, pas de télémétrie, pas de Sentry, pas de mises à jour en ligne
imposées (différences documentées).

### Mode de communication UI ↔ agent
- Par défaut l'agent tourne **dans le même processus** que l'UI (thread tokio) → une seule app ;
- option `--agent-only` pour le lancer en service (démarrage avec la session, zone de notification) et
  laisser l'UI se connecter en WebSocket, comme G HUB.

### Plateformes
- Cible principale : **Windows 10/11** (là où sont branchés les appareils ; G HUB y tourne).
- Linux (WSL2/WSLg pour le développement de l'UI avec le backend simulé ; Linux natif possible via
  hidraw/uinput).
- WSL2 ne voit pas les périphériques USB HID sans `usbipd-win` : le pilotage réel du matériel se
  teste sous Windows.

## 3. Conception de l'interface (direction artistique)
- Fidélité de **structure et de navigation** à G HUB (accueil carrousel/grille d'appareils, barre
  supérieure profil actif, page appareil avec panneau d'outils latéral, panneaux d'assignation,
  LIGHTSYNC, sensibilité DPI, mémoire intégrée, réglages…).
- Identité visuelle **originale** : thème sombre « gaming » sobre, accent unique, typographie libre
  (Inter / JetBrains Mono, SIL OFL), icônes Lucide (ISC). Aucune ressource Logitech réutilisée
  (images d'appareils remplacées par des silhouettes vectorielles originales).
- Animations organiques à ressort (gpui-kit `spring` avec amortissement ~0.7–0.8), retargetables :
  sélection d'appareil dans le carrousel, ouverture des panneaux (`Presence` + slide), curseurs DPI,
  pastilles de boutons qui « respirent », transitions de page ; respect de « réduire les animations ».
