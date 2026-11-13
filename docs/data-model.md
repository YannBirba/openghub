# Modèle de données — G HUB (observé) et Open G HUB (proposé)

> Sources : captures live en lecture seule de l'agent G HUB 2025.3 (build 489832) via
> `ws://localhost:9010`, document persisté `%LOCALAPPDATA%\LGHUB\settings.db`, base
> d'appareils `C:\ProgramData\LGHUB\depots\489832\core\data\devices\*.json`.
> Légende : **[V]** vérifié (observé dans un artefact ou une réponse live), **[I]** inféré,
> **[?]** inconnu / non analysé. Les identifiants de preuve renvoient à `investigation.md`.

## 1. Vue d'ensemble

```
Application (jeu / « Bureau »)
 └─ Profile (1..n par application, un seul "activeForApplication")
     ├─ assignments[] : { slotId → cardId }      ← cœur du modèle
     ├─ syncLightingCard : cardId (LIGHTSYNC global du profil)
     ├─ lightingCard     : cardId (legacy)
     └─ scriptId         : script Lua lié au profil
Card (unité de configuration réutilisable, typée par `attribute`)
 ├─ MACRO_PLAYBACK   → macro { KEYSTROKE | MOUSE | MEDIA | SEQUENCE | ACTION | DEVICE | AUDIO | LIGHTING | GHUB | TEXT? }
 ├─ MOUSE_SETTINGS   → { reportRate, dpiTable }
 ├─ FIRMWARE_LIGHTING_SETTINGS / SYNC_LIGHTING_SETTINGS → effets par zone
 ├─ EQUALIZER / PRO_EQUALIZER / CENTURION_EQUALIZER     → audio
 └─ CROP / EXPOSURE / FOCUS / IMAGE / VIDEO / CAMERA / WEBCAM_MICROPHONE_SETTINGS → webcam
Slot : point d'assignation d'un appareil (bouton, réglage, zone…), préfixé par `slotPrefix`
Device : appareil connecté (instance), décrit par un Model (catalogue) + capabilities
PersistentFeatures : assignations « verrouillées » qui s'appliquent quel que soit le profil
OnboardProfiles : profils stockés dans la mémoire interne de l'appareil (5 pour G502 HERO)
```

## 2. Entités observées

### 2.1 Application **[V]** (`GET /applications`, `settings.db › applications.applications[]`)
| Champ | Type | Notes |
|---|---|---|
| `applicationId` / `databaseId` | UUID | identiques dans les captures |
| `name` | string | nom ou clé de localisation (`APPLICATION_NAME_DESKTOP` pour « Bureau ») |
| `applicationPath`, `applicationFolder` | string | chemin d'install détecté |
| `userPaths[]` | string[] | exécutables surveillés pour la bascule automatique de profil |
| `commands[]` | `{name, category, cardId}` | « commandes » de jeu pré-mappées (cards) |
| `categoryColors[]` | `{tag, hex}` | couleur par catégorie de commandes |
| `isCustom`, `isDisabled`, `isInstalled` | bool | |
| `posterUrl`, `posterPath`, `posterTitlePosition` | string | jaquette (servie par `127.0.0.1:9180/core_apps/images/…`) |
| `lastRunTime` | string `YYYYMMDDTHHMMSS.micro` | |
| `processId`, `sessionId`, `version`, `bundleId`, `commandLine` | | |

Catalogue de jeux livré : `C:\Program Files\LGHUB\data\applications.json` (3,8 Mo) **[V]**.
L'application spéciale « Bureau » (`APPLICATION_NAME_DESKTOP`) sert de profil par défaut **[V]**.

### 2.2 Profile **[V]** (`GET /profiles`)
| Champ | Type | Notes |
|---|---|---|
| `id` | UUID | le profil par défaut d'une application partage l'UUID de l'application **[V]** |
| `name` | string | `PROFILE_NAME_DEFAULT` = clé localisée |
| `applicationId` | UUID | |
| `activeForApplication` | bool | profil actif pour cette application |
| `assignments[]` | `{slotId, cardId}` | 29 assignations sur le profil G502 + StreamCam observé |
| `lightingCard`, `syncLightingCard`, `scriptId` | string | références |
| `hasPersistentAssignments`, `disabled` | bool | |

Profil actif global : `GET /profile/active` → `{id}` **[V]**. Profil « persistant » (verrou) :
`GET /profile/persistent` **[V]**.

### 2.3 Slot **[V]**
Identifiant texte composé :
- bouton : `<slotPrefix>_g<N>_m<M>` (+ `_shifted` pour la couche G-Shift), ex. `g502hero_g5_m1_shifted` ;
  `M` = M-state (banque de touches G) ;
- réglage : `<slotPrefix>_mouse_settings`, `<slotPrefix>_lighting_setting_firmware` ;
- par instance d'appareil (mode « individualité ») : `<deviceSignature>:<ATTRIBUTE>`,
  ex. `CAMERA.streamcam.1.ABCD0001:CROP_SETTINGS`.

### 2.4 Card **[V]** (`GET /cards` payload `{}` → `Card.FilteredCollection`, 810 cards)
Champs communs : `id` (UUID), `name`, `attribute`, `category`, `readOnly`, `applicationId`,
`profileId`, `deviceSignature` + un sous-objet selon `attribute`.

Répartition observée : MACRO_PLAYBACK 731, SYNC_LIGHTING_SETTINGS 15, EQUALIZER 13,
PRO_EQUALIZER 8, CROP_SETTINGS 7, VIDEO/IMAGE/EXPOSURE_SETTINGS 6, MOUSE_SETTINGS 4,
CAMERA_SETTINGS 4, CENTURION_EQUALIZER 3, FIRMWARE_LIGHTING_SETTINGS 3, FOCUS_SETTINGS 2,
WEBCAM_MICROPHONE_SETTINGS 1, INVALID 1 (sentinelle `ffffffff-…`).

**Identifiants des cards intégrées [V]** : `0f82f693-5b78-4cf5-867e-TTVV00000000`
| TT | Catégorie | VV | Exemple |
|---|---|---|---|
| 01 | Touche clavier | code HID usage | `…-014300000000` = F10 (code 67 = 0x43) |
| 02 | Bouton souris | n° de bouton | `…-020100000000` = clic principal |
| 03 | Média | usage | `…-030500000000` = piste suivante |
| 04 | Action souris | action | DPI_SHIFT, WHEEL_UP/LEFT/RIGHT, double-clic… |
| 06 | Audio | action | BASS_DECREASE, SIDETONE_DECREASE… |
| 07 | Éclairage | action | CYCLE_FIRMWARE_BRIGHTNESS… |
| 08 | G HUB | action | CYCLE_GHUB_PROFILE |
| 09 | Appareil | action | G_SHIFT, PROFILE_CYCLE, BATTERY_LIFE, G_SHIFT_DEFAULT |

#### Macro (`macro`) **[V]**
`{type, id, name, icon, actionName, onboardable, targetSignatures[], <payload>}` avec :
- `KEYSTROKE` : `keystroke {code (HID usage page 7), modifiers[] (usages 224–231), displayCharacter}`
- `MOUSE` : `mouse {action: BUTTON|WHEEL_UP|WHEEL_LEFT|WHEEL_RIGHT|DPI_SHIFT|BUTTON_DOUBLE_CLICK…, hidUsage}`
- `MEDIA` : `media {usage: PLAY_PAUSE|NEXT_TRACK|PREVIOUS_TRACK|…}`
- `SEQUENCE` : `sequence {simpleSequence, pressSequence, heldSequence(, releaseSequence?)}` chacune
  `{components[], interruptible}` ; composant = `keyboard{hidUsage(str), isDown, displayName}` |
  `delay{durationMs}` | `mouseMacro{action, hidUsage}` (+ `type`, `name`)
- `ACTION` : `action {actionId, parameters{}, erroneousParameters{}, integrationId}` (applets)
- `DEVICE` / `AUDIO` / `LIGHTING` / `GHUB` : `{action, …}`
- `TEXT`, `LAUNCH_APPLICATION`, `SYSTEM` **[?]** : présents dans l'UI (cf. ui-components) mais non observés en live.

#### MOUSE_SETTINGS **[V]**
`{reportRate {value: Hz, wirelessRate}, dpiTable {levels[] (Hz/DPI), defaultDpi, shiftDpi, activeDpi}}`
Ex. `levels [800,2400,3200,6400]`. Limites appareil (`GET /mouse/<id>/info`) : G502 HERO
`dpi 100–25600 pas 50`, `defaultDpi 1000`, `reportRates [1000,500,250,125]`.

#### Éclairage **[V]**
`effects[] {id: OFF|FIXED|CYCLE|BREATHING|…, zoneType: ZONE_PRIMARY|ZONE_BRANDING|…, persistent,
fixedParams{color{hex|rgba}} | cycleParams{periodInMs, intensity, saturation} | breathingParams…}`
Couleurs : `{tag, hex:"#RRGGBB"}` ou `{rgba{red,green,blue,alpha} ∈ [0,1]}`.

### 2.5 Device **[V]** (`GET /devices/list` → `deviceInfos[]`)
`id` (`dev00000000`, séquentiel par session), `pid`, `firmwareName`, `state` (ACTIVE…),
`connectionType`/`displayConnectionType` (USB, LIGHTSPEED, BLUETOOTH), `deviceType`
(MOUSE, KEYBOARD, HEADSET, CAMERA, MICROPHONE, SPEAKER, CHARGE_PAD, HID_DEVICE…),
`deviceModel`, `deviceBaseModel`, `displayName`, `extendedDisplayName`, `slotPrefix`,
`thumbnail` (`pipeline://…`), `deviceExt`, `deviceUnitId` (n° de série),
`deviceSignature` = `<TYPE>.<model>.<ext>.<unitId>`, `givenName` (renommage utilisateur),
`onboardMode`, `individualMode`, `isSubdevice`, `parentId`, `capabilities{…}`.

`capabilities` (extraits) : `lightingSupport{deviceCategory, zones[{zoneType, supportedEffects[{id,
syncable,…}]}], isPerKey, isMonochrome, …}`, `onboardProfiles{supportsOnboardMode, …}`,
`mstateSupport{count,timeOut}`, `dpiLighting`, `hasBatteryStatus`, `sleepTimer`, `angleSnapping`,
`wirelessReportRate`, `hybridEngine`, `webcamSupport{crop{pan,tilt,zoom ranges}, exposure, image…}`, …

### 2.6 Modèle d'appareil (catalogue) **[V partiel]**
`core/data/devices/devices_NNNN.json` : 47 fichiers, **7 lisibles (70 modèles)**, 40 encodés **[?]**.
`{modelId, displayName, extendedDisplayName, slotPrefix, type, depot, dfuDepot, thumbnail,
modes[{interfaces[{type: DEVIO…, id: "046d_c08b", derivatives[]}]}], capabilities{…}}`.
Métadonnées d'image (dépôt par appareil, `metadata.json`) : origine en px + pour chaque slot
une position de `marker {x,y}` et de `label {x,y}` → positionnement des pastilles de boutons.

### 2.7 Profils onboard **[V]** (`GET /onboard_profiles/<id>/profiles`)
`ProfileDirectory {activeProfile: PROFILE_1, directoryEntries[5] {onboardSlotId, enabled, name,
mouseSettings{reportRate, dpiTable(levels[5])}, angleSnapping, lighting{effects}, buttonMappings[{button,
macro?}], gshiftMappings[], layerRemappings{}, gameModeKeys[]}}`.

### 2.8 Configuration globale **[V]** (`GET /configuration`)
`autolaunch, language (fr-FR), onboardingShown, seenCoachMarks[], notificationsEnabled,
lowBatteryNotificationsEnabled, lockNotificationsEnabled, mouseButtonsSwapped, homeLayout ("grid"),
deviceRecommendation, countryOrRegion, …`

### 2.9 Autres ressources observées **[V]**
- Palettes : `/lighting/palette/{gsignature,vibrant,pastel,mono,custom}` → `colors[{tag,hex}]`.
- Prefabs d'effets logiciels : `/lighting/effect/prefabs` (ECHO_PRESS, SOLID, COLOR_CYCLE, STARLIGHT,
  KEYFRAME (Contrastic, Ocean Wave, Verticool, Lightning, Red White and Blue), SCREEN_SAMPLER,
  AUDIO_VISUALIZER, COMMAND, LEGACY_SDK, SIGNATURE_ALGORITHMIC_*, QUICK_MACRO_RECORDING).
- Intégrations (applets) : `/api/v1/integrations` → `{guid, name, author, enabled, isOfficial,
  launchType, actionSdk{actions[{actionId, parameters[]}]}, iconUrl (127.0.0.1:9080)…}`.
- Mises à jour : `/updates/status {state: NO_UPDATES…}`, `/updates/channel`, `/updates/pipeline/info`.
- Appareils appairables : `/devices/pairable` (receiverType LS1…, pairingAction).

## 3. Persistance G HUB **[V]**
`settings.db` (SQLite, WAL) :
```sql
CREATE TABLE data(_id INTEGER PRIMARY KEY, _date_created datetime default current_timestamp, file BLOB NOT NULL);
CREATE TABLE snapshots(_id INTEGER PRIMARY KEY, _date_created datetime default current_timestamp,
                       uuid TEXT NOT NULL, label TEXT NOT NULL, file BLOB NOT NULL);
```
Une seule ligne dans `data` : **un document JSON unique** (~460 Ko) dont les clés de premier niveau
sont des « chemins » (`applications`, `cards`, `profiles`, `persistent_features`, `language`,
`/uvc/<signature>/deep/settings`, `devices/known`…). Le JSON stocké est la forme proto3 *creuse*
(valeurs par défaut omises) ; l'API renvoie la forme complète. `snapshots` (sauvegardes) vide ici.

## 4. Modèle proposé pour Open G HUB
Reprise **à l'identique de la sémantique** (Application → Profile → Assignment slot→card, Card typée,
PersistentFeatures, OnboardProfiles), implémentée en Rust (`serde`), avec :
- même format JSON camelCase que l'API G HUB pour permettre l'**import** d'un `settings.db` existant ;
- persistance SQLite (crate `rusqlite`) en tables normalisées (applications, profiles, assignments,
  cards (JSON typé), settings clé/valeur) plutôt qu'un blob unique — *choix de conception, pas une
  observation* ; un exporteur/importeur vers le format blob G HUB est prévu ;
- identifiants des cards intégrées générés avec le même schéma `TTVV` pour la compatibilité d'import.
