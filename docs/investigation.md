# Rapport d'investigation — Logitech G HUB 2025.3

Cible : `C:\Program Files\LGHUB\lghub.exe`, version `2025.3.696161`, build `489832`,
branche `staging/2025_3`, Electron 31.3. Analyse menée le 2026-11-13 depuis WSL2, en
**lecture seule** sur l'installation Windows. Aucune requête `SET`/`REMOVE` n'a été envoyée
à l'agent.

Légende : **[V]** vérifié (artefact ou réponse live), **[I]** inféré, **[?]** inconnu.

## 1. Méthode et preuves

| # | Méthode | Outil | Preuve |
|---|---|---|---|
| E1 | Graphe statique de l'asar (`main.js`, `preload.bundle.js`, renderer) | REA `analyze_javascript_application` | `ev_9d56fc7e7a34b7b1be76ce26126819584b17b18fb34edd3a5a622cdf7fa0cc63` (asar sha256 `fb71a3c5…11bbf`, 228 modules, couverture *partielle* : bundle renderer de 5,3 Mo hors limites sémantiques) |
| E2 | Lecture ciblée des bundles extraits (`@electron/asar extract`) | scripts Python/grep | `docs/evidence/ui-renderer.md`, `docs/evidence/main-process.md` |
| E3 | Imports PE de l'agent natif | REA `inspect_pe_imports` | `ev_c7936566d414bb95b39053ed30be319287c6a7fdbf71be468b9928d46eaad47b` |
| E4 | Schéma de `settings.db` | REA `inspect_sqlite_database` | `ev_b8e651b2af07260875551d82b9396e05665c98ff98c9782eec155762194a03d1` (db sha256 `b3bb22e2…a6aaa`) |
| E5 | Requêtes **GET** live sur `ws://localhost:9010` (PowerShell `ClientWebSocket`) | script `probe.ps1` | 72 réponses, 67 chemins distincts — colonne *Live* de `docs/api-reference.md` |
| E6 | Fichiers de données livrés (`data/*.json`, dépôts `ProgramData\LGHUB\depots\489832`) | Python | `docs/evidence/main-process.md` §4–5 |
| E7 | `strings` sur `lghub_agent.exe` | binutils | `docs/evidence/main-process.md` §6 |

Les captures brutes (qui contiennent numéros de série, chemins utilisateur et identifiants
d'analytics) restent hors dépôt ; seules des versions anonymisées servent de fixtures de test.

## 2. Architecture constatée **[V]**
Voir `docs/architecture.md`. Résumé :
1. `lghub.exe` = UI Electron (React 18, Redux + redux-saga, Immutable.js, react-router v5 en
   mémoire). Aucune logique matérielle.
2. `lghub_agent.exe` = backend C++/Qt5 (websocketpp/asio, libcurl, SQLite 3.45.2, protobuf,
   Lua 5.4) qui expose ~642 gabarits de routes ; l'UI en utilise 248.
3. Canal UI ↔ agent : WebSocket `ws://localhost:9010`, sous-protocole `json`, port codé en dur
   dans le JS (absent du binaire de l'agent).
4. Serveurs HTTP locaux de l'agent : `127.0.0.1:9180` (assets appareils/jaquettes) et
   `127.0.0.1:9080` (icônes d'intégrations) **[V]** (URL observées dans les payloads).
5. Persistance : `%LOCALAPPDATA%\LGHUB\settings.db`, un unique document JSON dans `data.file`.
6. Côté Electron : `%APPDATA%\lghub\window-state.json`, `frontend-store.json`, `account.json`
   (chiffré, clé keytar `com.logi.ghub/shared`).
7. Tray WinUI 3 séparé (`lghub_system_tray.exe`) ; fermer la fenêtre quitte Electron mais
   l'agent et le tray restent actifs.

## 3. Protocole agent **[V]**
- Requête : `{"msg_id":"<compteur>","verb":"GET|SET|REMOVE|SUBSCRIBE|UNSUBSCRIBE","path":"/…","payload":{…}}`
- Réponse : `{"msgId":"…","verb":"…","path":"…","origin":…,"result":{"code":"SUCCESS",…},"payload":{"@type":"type.googleapis.com/logi.protocol.<pkg>.<Msg>",…}}`
- Diffusion : `verb:"BROADCAST"`, aiguillée côté client par `path`.
- À la connexion, l'agent émet un message `OPTIONS` sur `/`.
- Codes : SUCCESS, NO_SUCH_PATH, INVALID_ARG, NOT_FOUND, NOT_SUPPORTED, NOT_IMPLEMENTED,
  NOT_CONNECTED, TIMEOUT, RUNTIME_ERROR, SYNTAX_ERROR…
- Les payloads sont des messages Protobuf `logi.protocol.*` sérialisés en JSON (proto3 JSON :
  camelCase, int64 en chaîne, valeurs par défaut incluses dans les réponses).
- Le client UI s'abonne au démarrage à ~40 chemins (table `{verb, path, action}`).
- Reconnexion côté main : 1, 2, 4, 8 s puis toutes les 16 s. Au-delà de 60 s sans agent, `find-process`
  relance l'agent.

## 4. Fonctionnalités
Inventaire complet : `docs/features.md`. Parcours : `docs/user-flows.md`. UI : `docs/ui-components.md`.

## 5. Appareils de l'utilisateur (live) **[V]**
| Appareil | Données clés |
|---|---|
| G502 HERO (`046d:c08b`, USB, fw U127) | souris RGB zonale (PRIMARY + LOGO ; OFF/FIXED/CYCLE/BREATHING) ; DPI 100–25600 pas 50, défaut 1000 ; report rate 1000/500/250/125 ; 5 profils onboard ; DPI lighting ; mode onboard pris en charge ; 11 boutons + couche G-Shift |
| StreamCam (`046d:0893`, USB) | pan/tilt ±72000 pas 3600, zoom 100–400 ; exposition (table auto/manuel), gain 100–1600, HDR, luminosité/contraste/saturation/netteté 0–255, anti-flicker 50/60, mode « individualité » par instance |

## 6. Règles métier relevées
Limites numériques **[V]** (détails : `docs/evidence/ui-renderer.md` §5) :
- DPI : bornes et pas fournis par l'appareil ; 5 niveaux maximum dans le panneau classique.
- Nom de profil ≤ 64 caractères ; script Lua : nom ≤ 100, description ≤ 1000.
- Noms des profils onboard : caractères Unicode refusés.
- Macros : délai par défaut 50 ms, validation côté agent (`/macros/validate`).
- Éclairage : période 1000–20000 ms, luminosité 1–100, saturation 0–255, étoiles 5–100, ripple 2–200.
- EQ : ±6 dB, Q 0,031–7,969.
- Notifications : fermeture automatique après 5 s sauf si une confirmation est demandée.

Mécanismes du modèle **[V]** :
- Résolution du profil actif par application, avec repli sur l'application « Bureau ».
- Assignations `slot → card`, avec couche G-Shift (`_shifted`) et M-states (`_m<N>`).
- Fonctionnalités persistantes : verrou indépendant du profil.
- Identifiants déterministes pour les cards intégrées.

## 7. Zones non analysées ou incertaines **[?]**
- Comportement interne de l'agent (algorithmes de bascule auto, priorité des processus,
  application concrète des effets, timing des macros) : observé seulement via ses entrées/sorties,
  sans décompilation profonde (binaire de 66 Mo, analyse Ghidra non lancée). Les règles
  correspondantes sont **reconstruites comme hypothèses** et marquées `HYPOTHESIS:` dans le code.
- Formats des requêtes `SET` : déduits des appels UI (forme du payload) mais **pas testés
  en live**, par sécurité (ils modifient l'appareil ou les réglages).
- 40 des 47 fichiers de la base d'appareils et certaines images sont chiffrés (AES, clés dans
  `keys.json`). Non déchiffrés volontairement. La prise en charge d'appareils absents des fichiers
  en clair reposera sur la découverte HID++ et sur des descripteurs écrits à la main.
- Broadcasts : leur format est connu par le code client. Aucune capture live n'a été faite, faute
  d'événement matériel pendant la fenêtre d'écoute.
- Protocole « Centurion » (nouveaux casques), Bluetooth/GATT, LampArray Windows, DFU : identifiés,
  non analysés.
- Éditeur Lua : fenêtre native pilotée par l'agent, non visible dans le bundle web.
- Services cloud (compte Logi ID, communauté, pipeline de mises à jour, analytics, recommandations) :
  identifiés et **hors périmètre** d'une application indépendante.

## 8. Écarts assumés (différences connues prévues)
Voir `docs/differences.md` (alimenté au fil du développement). Principes : pas de compte ni de
cloud, pas de télémétrie, pas de mise à jour firmware au premier jalon. Les images et textes Logitech
sont remplacés par des ressources originales, et la configuration matérielle passe par HID++ au
lieu de l'agent propriétaire.
