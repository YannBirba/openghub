# Inventaire des fonctionnalités : G HUB 2025.3 → Open G HUB

> Inventaire exhaustif, regroupé par domaine, des fonctionnalités observées dans G HUB 2025.3
> (build 489832) et de leur priorité pour Open G HUB, la réimplémentation indépendante en Rust.
>
> **Sources** : `docs/evidence/ui-renderer.md` (renderer, abrégé **UI §x**),
> `docs/evidence/main-process.md` (main Electron, données, dépôts, agent, abrégé **MP §x**),
> `docs/api-reference.md` (248 chemins de l'agent, abrégé **API**), `docs/data-model.md` (**DM §x**),
> `docs/architecture.md` (**ARCH**), plus les inventaires bruts de travail : clés de chaînes par domaine
> (`ui_string_keys_by_area.txt`), types d'actions Redux (`action_types.txt`), slices de reducers
> (`reducers.txt`) et statistiques CSS (`css_report.txt`). Les captures live de l'agent
> (`live/msgs*.json`) servent à vérifier les capacités du G502 HERO et de la StreamCam.
>
> Les **clés** de chaînes (`HOME_DEVICE_*`, …) sont citées comme preuves. Le texte anglais de
> Logitech n'est pas reproduit : seuls de courts libellés génériques le sont (onglets, noms d'effets).

## Légende

| Symbole | Sens |
|---|---|
| **[V]** | Vérifié dans un artefact (bundle, CSS, main.js, fichiers de données) ou en live sur l'agent. |
| **[I]** | Inféré (noms, structure, contexte), sans avoir suivi le chemin de code complet. |
| **[?]** | Inconnu ou non analysé. |
| **P0** | Indispensable pour les appareils de l'utilisateur (**G502 HERO** filaire et **StreamCam**) et pour le système de profils de base. |
| **P1** | Courant ou utile au plus grand nombre, à faire après le P0. |
| **P2** | Dépend d'un service cloud Logitech, de matériel absent ou d'un usage de niche. Probablement hors périmètre, ou remplacé par une alternative locale. |

**Capacités de référence des appareils cibles [V]** (`GET /devices/list`, captures live) :
- **G502 HERO** (`g502_hero`, USB, `MOUSE`, `slotPrefix g502hero`) : 11 boutons `g1`…`g11` sur une
  seule banque M (`mstateSupport {count:1}`) et leur couche G-Shift (`_shifted`), plus les slots
  `g502hero_mouse_settings` et `g502hero_lighting_setting_firmware`. Éclairage `MOUSE_RGB_ZONAL`
  sur 2 zones (`ZONE_PRIMARY`, `ZONE_BRANDING`) avec les effets `OFF`, `FIXED`, `CYCLE` et
  `BREATHING`. DPI 100–25600 par pas de 50, `defaultDpi 1000`, taux de rapport `[1000,500,250,125]`.
  `dpiLighting` est vrai. Pas de batterie, pas de taux de rapport sans fil, pas d'angle snapping
  (`NO_SUCH_PATH`). Mémoire intégrée avec `supportsOnboardMode` et 5 slots.
- **StreamCam** (`streamcam_ext1`, USB, `CAMERA`, `individuality:true`) : 6 slots par instance
  (`CAMERA.streamcam.<n>.<unitId>:{CROP,EXPOSURE,FOCUS,IMAGE,VIDEO,CAMERA,WEBCAM_MICROPHONE}_SETTINGS`)
  et des plages UVC détaillées en §10.

---

## 1. Accueil et appareils

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-HOM-01 | Liste des appareils connectés | Cartes des appareils détectés, mises à jour en temps réel à chaque changement d'état. | API `/devices/list` (GET, `Info.List`), `/devices/state/changed` (SUBSCRIBE) ; UI §1.4 | [V] | P0 |
| F-HOM-02 | États d'appareil | `ABSENT` (masqué), `PRESENT`, `NOT_CONNECTED`, `PENDING`, `LOADING_RESOURCES`, `REQUIRES_UPDATE`, `INITIALIZING`, `ACTIVE`, `BLOCKED`, chacun avec son libellé. Seul `ACTIVE` est sélectionnable. | UI §1.4 (constantes `wC..BC`) ; clés `HOME_DEVICE_*` | [V] | P0 |
| F-HOM-03 | État vide (aucun appareil) | Écran d'invitation à brancher un appareil ; modificateur `NoDevice` sur la racine. | clé `NO_DEVICES_DETECTED` ; UI §1.4 | [V] | P0 |
| F-HOM-04 | Vue liste / vue tuiles | Deux boutons bascule dans l'en-tête de l'accueil. Le choix est persisté. | `SET_HOME_LAYOUT` ; `configuration.homeLayout` (DM §2.8) ; clés `HOME_LIST_VIEW`, `HOME_CARD_VIEW` | [V] | P1 |
| F-HOM-05 | Carrousel horizontal (ancien) | Carrousel avec flèches. L'élément sélectionné est persisté par clé. | CSS `.carousel-container` ; `CAROUSEL_ITEM_SELECTED` ; UI §1.4 | [V] | P2 |
| F-HOM-06 | Infobulles de carte | Profil actif, mode mémoire intégrée, type de connexion, batterie (4 niveaux ou heures restantes), PowerPlay, volume, état DFU. | clés `HOME_TOOLTIP_*` (BATTERY×6, ONBOARD, CONNECTION, POWERPLAY…) | [V] | P1 |
| F-HOM-07 | Renommer un appareil | Nom donné par l'utilisateur. La longueur maximale est fournie par l'appareil. | API `/devices/%(id)s/given_name` (SET) ; `SET_DEVICE_GIVEN_NAME`, `GET_DEVICE_GIVEN_NAME_MAX_LENGTH` ; clé `HOME_TOOLTIP_RENAME` | [V] | P1 |
| F-HOM-08 | Sélecteur de profil dans l'en-tête | Liste déroulante des profils avec recherche et accès « gérer les profils ». En mode intégré, elle liste les slots de la mémoire intégrée. | UI §1.4 `ProfilesSelect` ; clés `HOME_SEARCH_PROFILES`, `HOME_MANAGE_PROFILES` | [V] | P0 |
| F-HOM-09 | Pilote bloqué / bloqueurs | Carte `BLOCKED` avec un lien de déblocage. Bloqueurs exposés par appareil et résolution assistée. | API `/devices/%(id)s/blockers` (GET live `devices.Blockers`), `/devices/%(id)s/blocker/resolve` ; `TRY_TO_RESOLVE_BLOCKER` ; clés `HOME_DEVICE_DRIVER*`, `HOME_DEVICE_UNBLOCK` | [V] | P2 |
| F-HOM-10 | Appareils connus | Historique des modèles déjà vus (sert aussi au téléchargement paresseux des dépôts). | API `/devices/list/known` (GET live `Known.List`) ; clé `devices/known` dans `settings.db` (MP §2.6) | [V] | P1 |
| F-HOM-11 | Sous-appareils | Appareils enfants (`isSubdevice`, `parentId`), par exemple un récepteur et ses appareils. | API `/devices/subdevices/list` (GET → `INVALID_ARG` sans charge utile) ; DM §2.5 | [I] | P2 |
| F-HOM-12 | Image d'appareil préférée | Choix de la variante d'image (couleur ou édition spéciale), persisté par appareil. | `SET_PREFERRED_DEVICE_IMAGE` ; clé de stockage `deviceImage-<id>` (MP §2.1) | [V] | P2 |
| F-HOM-13 | Tuile de recommandation | Tuile marketing « découvrir » avec bouton de fermeture, alimentée par un service web Logitech. | slice `recommendation` ; IPC `DEVICE_RECOMMENDATION` (MP §1.8, §3.1) ; clés `RECOMMENDATION_*` | [V] | P2 |
| F-HOM-14 | Assistance appareil / redémarrage | Messages d'aide (appareil à redémarrer, audio auxiliaire, récepteur). | clés `HOME_DEVICE_NEEDS*`, `HOME_DEVICE_RESTART`, `HOME_DEVICE_AUX*`, `HOME_DEVICE_RECEIVER*` | [V] | P1 |

## 2. Page appareil (structure commune)

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-DEV-01 | Canvas de l'appareil | Image de l'appareil avec pastilles de slot positionnées par `metadata.json` (`marker`, `label`) et rectangles de zones d'éclairage. | UI §1.5 ; MP §5.2 (format `metadata.json`) ; DM §2.6 | [V] | P0 |
| F-DEV-02 | Menu d'outils selon les capacités | Barre d'icônes verticale dont les entrées dépendent du type d'appareil et de ses capacités (fonction `VQ`). Souris : DPI, ASSIGNMENTS, LIGHTING, BHOP. Caméra : WEBCAM, WEBCAM_MICROPHONE. | UI §1.5 (table menu → panneau) | [V] | P0 |
| F-DEV-03 | Menu actif mémorisé par modèle | Le dernier menu ouvert est restauré pour chaque modèle. | clé de stockage `activeDeviceMenu-<model>` (UI §6.1, MP §2.1) | [V] | P1 |
| F-DEV-04 | Zoom, plein écran, légendes | Zoom du canvas, mode plein écran et affichage ou masquage des légendes de slots. | `SET_ACTIVE_DEVICE_ZOOM`, `isFullScreenCanvas`, `showLegends-<model>` | [V] | P1 |
| F-DEV-05 | Réglages globaux de l'appareil | Overlay `DEVICE_SETTINGS` (« sprocket ») qui regroupe les réglages hors profil : mode intégré, taux de rapport, veille, angle snapping, extinction des LED, effets de démarrage et d'arrêt, DPI toujours allumé, Fn, réinitialisation d'usine, renommage, hôtes Bluetooth, PowerPlay. | UI §1.3, §1.5 ; clés `DEVICE_SETTINGS_*` (275 clés) | [V] | P0 |
| F-DEV-06 | Réinitialisation d'usine | Remet l'appareil à ses valeurs d'usine, après confirmation. | `SET_FACTORY_RESET`, `RESTORE_DEFAULTS` ; clé `DEVICE_SETTINGS_DIALOG_FACTORY_RESET_TITLE` | [V] | P1 |
| F-DEV-07 | Enregistrer en mémoire non volatile | Écrit les réglages courants dans la mémoire de l'appareil. | `SAVE_TO_NON_VOLATILE_MEMORY` | [V] nom / [I] effet | P1 |
| F-DEV-08 | Notice « appareil non interactif » | Overlay d'information pour les appareils qui n'ont pas de panneau. | overlay `NON_INTERACTIVE_DEVICE_NOTICE_OVERLAY` ; clés `NON_*` | [V] | P2 |
| F-DEV-09 | Données persistantes par appareil | Blob d'état propre à l'appareil, lu, écrit et observé. | API `/devices/%(id)s/persistent_data` (GET live `devices.PersistentData`, SET, SUBSCRIBE) | [V] chemin / [?] contenu | P1 |
| F-DEV-10 | Mode « individualité » | Les slots sont propres à une instance (`<deviceSignature>:<ATTRIBUTE>`) au lieu d'être partagés par modèle (cas de la StreamCam). | DM §2.3 ; capability `individuality:true` (live) ; clé `devices/<slot>/individuality` (MP §2.6) | [V] | P0 |

## 3. Profils et applications

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-PRO-01 | Gestionnaire « Jeux et applications » | Overlay qui liste les applications, avec onglets Toutes / Actives / Désactivées / Désinstallées et une recherche. | overlay `APPLICATIONS_OVERLAY` ; clés `APPLICATION_OVERLAY_TAB_*` ; API `/applications` (GET live, SUBSCRIBE) | [V] | P0 |
| F-PRO-02 | Application « Bureau » par défaut | Application spéciale dont le profil par défaut sert hors jeu. | clé `APPLICATION_NAME_DESKTOP` ; DM §2.1 | [V] | P0 |
| F-PRO-03 | Ajout manuel d'une application | Ajoute un jeu ou une application en choisissant un exécutable. Les chemins surveillés vont dans `userPaths[]`. | `SET_CUSTOM_APPLICATION` ; API `/application` (SET) ; IPC `OPEN_DIALOG` ; DM §2.1 | [V] verbes / [I] charge utile | P0 |
| F-PRO-04 | Détection automatique des jeux (scan) | « Scanner maintenant » interroge les lanceurs connus : Steam, Epic, GOG, Uplay, registre Windows, glob, Humble, Riot, bundles macOS. | API `/applications/scan` (SET) ; `RESCAN_FOR_APPLICATIONS` ; MP §4.1 (`detection[]`) | [V] | P1 |
| F-PRO-05 | Catalogue de jeux | Base de 702 jeux avec règles de détection, jaquettes et commandes pré-mappées (fichier Logitech). | MP §4.1 (`applications.json`, 3,8 Mo) | [V] | P2 (catalogue propre à constituer) |
| F-PRO-06 | Jaquettes de jeux | Affiches servies par l'agent depuis le dépôt `core_apps`. | DM §2.1 (`posterUrl`) ; MP §4.1 (`pipeline://core_apps/…`) | [V] | P2 |
| F-PRO-07 | Modifier / supprimer / désactiver une application | La suppression rend aussi inaccessibles les profils et macros de l'application (confirmation). | API `/application` (REMOVE, SET), `/application/disable` (SET) ; `EDIT_APPLICATION`, `REMOVE_APPLICATION` ; clés `APPLICATION_OVERLAY_DELETE_*` | [V] | P0 |
| F-PRO-08 | Onglets par application | PROFILES, MACROS, INTEGRATIONS, SETTINGS. | clés `APPLICATION_OVERLAY_TAB_*` ; `SET_APPLICATION_VIEW_ACTIVE_SUB_MENU` | [V] | P1 |
| F-PRO-09 | Profils multiples par application | Créer, renommer (≤ 64 caractères), copier (nommé « {PROFILE} copy »), supprimer, désactiver ou activer, définir par défaut. | `ADD_PROFILE`, `EDIT_PROFILE`, `DELETE_PROFILE` ; API `/profile` (SET, REMOVE), `/profiles` (GET live) ; clés `USER_PROFILE_CONTEXT_MENU_*`, `PROFILE_NAME_NEW` ; UI §1.6, §5 | [V] | P0 |
| F-PRO-10 | Profil actif (bascule manuelle) | Choix du profil actif depuis l'en-tête ou le gestionnaire. | API `/profile/active` (GET live `profiles.ProfileId`, SET, SUBSCRIBE) ; `PROFILE_CHANGE` | [V] | P0 |
| F-PRO-11 | Bascule automatique de profil | Quand un exécutable surveillé passe au premier plan ou démarre, le profil actif de son application s'applique. Au retour, c'est le profil Bureau. | DM §2.1 (`userPaths`, `processId`, `lastRunTime`) ; MP §6.1 (requête WMI `__InstanceCreationEvent … Win32_Process`) ; `SELECT_CLOSEST_APPLICATION` | [I] (moteur dans l'agent, non tracé) | P0 |
| F-PRO-12 | Notification d'activation de profil | Message « profil X actif », avec option de confirmation de bascule. | clés `PROFILE_ACTIVATED_NOTIFICATION`, `PROFILE_ACTIVATED_CONFIRM*`, `PROFILE_ACTIVATION_ENABLE/DISABLE*` | [V] | P1 |
| F-PRO-13 | Profil persistant (verrou global) | Un profil choisi s'applique partout et désactive la bascule automatique. Réglable dans les paramètres et par profil (« rendre persistant »). | API `/profile/persistent` (GET live, SET, REMOVE, SUBSCRIBE) ; `SET_PERSISTENT_PROFILE` ; clés `APPLICATION_SETTINGS_PERSISTENT_*`, `PROFILE_SELECTOR_PERSISTENT`, `PROFILE_SELECTOR_LOCKED` | [V] | P0 |
| F-PRO-14 | Fonctionnalités persistantes (verrous par domaine) | Cadenas par fonctionnalité (DPI, éclairage, assignations, égaliseur, webcam, micro…) : la configuration verrouillée reste appliquée quel que soit le profil. | API `/profiles/persistent_features` (GET live `profiles.PersistentFeatures`, SET, REMOVE, SUBSCRIBE) ; clés `PERSISTENT_*_ON/OFF` (35) ; `VALIDATE_PERSISTENT_FEATURES` | [V] | P1 |
| F-PRO-15 | Cycle de profils par bouton | Commande assignable qui passe au profil G HUB suivant ou au profil intégré suivant. | cards `CYCLE_GHUB_PROFILE` (TT=08) et `PROFILE_CYCLE` (TT=09) ; DM §2.4 ; MP §4.5 | [V] | P1 |
| F-PRO-16 | Script Lua lié au profil | Un profil référence un script (`scriptId`). | API `/profile/script_id` (SET) ; `UPDATE_PROFILE_SCRIPT_ID` ; DM §2.2 | [V] | P1 |
| F-PRO-17 | Glisser un profil | Glisser-déposer de profils (réordonner ou copier vers une application, cible exacte non tracée). | `SET_DRAG_PROFILE` | [V] action / [?] effet | P2 |
| F-PRO-18 | Profils unifiés / activités | Nouvelle couche « activités » et assignations unifiées. Les chemins répondent `NO_SUCH_PATH` sur cette installation. | API `/unified_profiles/*` ; `GET_UNIFIED_PROFILES_*`, `SET_UNIFIED_PROFILES_*` | [?] | P2 |
| F-PRO-19 | Profils de configuration par appareil | Profil actif et noms de profils propres à un appareil (probablement volants et bases). | API `/configuration_profile/%(id)s/{active_profile,info,profile_names}` | [I] | P2 |
| F-PRO-20 | Profils importés (iProfile) | Notification de données de profil importées ou retirées. | API `/iprofile/%(id)s/imported_profile` ; `IPROFILE_DATA_CHANGED/REMOVED` | [?] | P2 |
| F-PRO-21 | Commandes de jeu pré-mappées | Chaque jeu du catalogue apporte des « commandes » (cards nommées et colorées par catégorie) prêtes à assigner. | DM §2.1 (`commands[]`, `categoryColors[]`) ; MP §4.1 (21 238 commandes) ; `SET_ASSIGNMENTS_COLOR_CATEGORY` | [V] | P2 |

## 4. Assignations

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-ASG-01 | Panneau d'assignations | Panneau de cards à onglets COMMANDS, KEYS, ACTIONS, MACROS et SYSTEM (plus AUDIO, PRESETS, EFFECTS, AUDIO SAMPLES et LIGHTING selon l'appareil), avec recherche. | UI §1.5 ; clés `DEVICE_ASSIGNMENTS_TAB_*` (16) ; `SET_SEARCH_FILTER` | [V] | P0 |
| F-ASG-02 | Glisser-déposer card → slot | On glisse une card depuis la liste et on la dépose sur une pastille du canvas (états survol et cible de dépôt). | `SET_DRAG_CARD`, `SET_ACTIVE_DEVICE_DRAGOVER_SLOT_MARKER` ; HTML5 `dataTransfer` ; UI §4 | [V] | P0 |
| F-ASG-03 | Écriture de l'assignation | Le couple `{slotId, cardId}` du profil est mis à jour, puis réappliqué à l'appareil. | API `/assignment` (SET), `/card` (SET), `/cards` (GET), `/cards/updated` (SUBSCRIBE), `/profiles/update` (SUBSCRIBE) ; `SET_ASSIGNMENT`, `SET_SINGLE_ASSIGNMENT` ; DM §2.2 | [V] chemins / [I] charges utiles | P0 |
| F-ASG-04 | Touches clavier | Cards intégrées TT=01 (code d'usage HID et modificateurs). | DM §2.4 (`0f82f693-…-01VV…`) ; macro `KEYSTROKE` | [V] | P0 |
| F-ASG-05 | Boutons et actions souris | Clic principal, secondaire, milieu, précédent, suivant, double-clic, molette haut/bas/gauche/droite, DPI +/−/cycle/shift/défaut. | cards TT=02 et TT=04 ; `card_presets.json` Mouse (18) (MP §4.5) ; clés `ASSIGNMENT_NAME_*` | [V] | P0 |
| F-ASG-06 | Touches média | Lecture/pause, stop, piste suivante ou précédente, volume. | cards TT=03 ; presets Media (7) | [V] | P0 |
| F-ASG-07 | Actions audio | Muet, sidetone, gain micro, basses, aigus, surround, bascule EQ. | cards TT=06 ; presets Audio (16) | [V] | P1 |
| F-ASG-08 | Actions éclairage | Cycle de la luminosité firmware ou logicielle, LIGHTSYNC on/off. | cards TT=07 ; presets Lighting (2) ; MP §6.3 (`CYCLE_LIGHTSYNC_*`) | [V] | P1 |
| F-ASG-09 | Actions appareil | G-Shift, G-Shift par défaut, cycle de profils intégrés, autonomie batterie. | cards TT=09 ; presets Device (4) | [V] | P0 (G-Shift) |
| F-ASG-10 | Système : édition et OS | Copier, coller, couper, annuler…, verrouillage de session : des raccourcis par plateforme (WIN/OSX). | presets Editing (10) et OS (2) (MP §4.5) ; sous-menus SYSTEM (UI §1.5) | [V] | P1 |
| F-ASG-11 | Lancer une application | Assigne le lancement d'un exécutable avec ses arguments (liste d'étiquettes ≤ 10, ≤ 128 caractères chacune). | overlay `APP_LAUNCH_OVERLAY` ; `EDIT_LAUNCH_APPLICATION` ; clés `APPLICATION_LAUNCH_*` ; UI §4 (Tagger) | [V] | P1 |
| F-ASG-12 | Couche G-Shift | Chaque bouton possède une deuxième assignation (`_shifted`) active tant que le bouton G-Shift est maintenu. Réassigner G-Shift désactive son emplacement précédent, après confirmation. | slots `g502hero_gN_m1_shifted` (live) ; API `/gshift` (GET live `devices.GShift`, SET, SUBSCRIBE) ; `SET_GSHIFT`, `G_SHIFT_CHANGE` ; clés `FKC_G_SHIFT*` | [V] | P0 |
| F-ASG-13 | États M (banques M1…Mn) | Banques de touches G commutables (`_mN` dans le `slotId`). Le G502 HERO n'a qu'une banque (`count:1`). | DM §2.3 ; API `/input/%(id)s/mstate` (GET → `NO_SUCH_PATH` sur G502), `/input/mstate/changed` | [V] | P1 |
| F-ASG-14 | Désassigner / rétablir par défaut | Retire l'assignation du slot. Désassigner le clic principal déclenche un avertissement avec retour arrière. | clé `DEVICE_ASSIGNMENTS_REMOVE` ; `REMOVE_ASSIGNMENT` ; clés `DEVICE_MOUSE_UNASSIGNMENT*` ; UI §4 | [V] | P0 |
| F-ASG-15 | Limitation des slots molette | Certaines macros et commandes ne sont pas assignables à la molette haut/bas. | clé `ASSIGNMENT_LIMITATION_FOR_SCROLL_TOOLTIP` ; UI §5 | [V] | P1 |
| F-ASG-16 | Presets d'assignation | 60 presets en 8 catégories (souris, appareil, média, audio, édition, OS, éclairage, G HUB). | MP §4.5 (`card_presets.json`) | [V] | P1 |
| F-ASG-17 | Actions d'intégration | Cards `ACTION` issues des applets (OBS, Discord…) ou des plugins LPS. | DM §2.4 (macro `ACTION`) ; overlay `ACTION_EDITOR_OVERLAY` ; clés `DEVICE_ASSIGNMENTS_ACTIONS_*` | [V] | P2 |
| F-ASG-18 | Personnalisation clavier complète (FKC) | Remappage par touche, couches de base et Fn, raccourcis, multi-actions, maximum de déclencheurs. | clés `FKC_*` (189) ; API `/input/%(id)s/fkc/{enabled,maximum_trigger_count}` | [V] | P2 |
| F-ASG-19 | Mode jeu / touches désactivées | Désactivation de touches (Windows, menu…) pendant le jeu. | menus `DISABLED_KEYS`, `ADVANCED_GAME_MODE` ; API `/keyboard/%(id)s/game_mode`, `/disable_key/%(id)s/disabled` ; clés `DEVICE_KEYBOARD_DISABLEDKEYS*` | [V] | P2 |
| F-ASG-20 | Inversion Fn | Inverse les touches F et les fonctions multimédia. | API `/input/%(id)s/fn_inversion` (+ `/changed`) ; `SET_FN_INVERSION` | [V] | P2 |
| F-ASG-21 | Touches analogiques (Rapid Trigger, point d'actuation) | Réglages des claviers analogiques. | clés `RAPID_TRIGGER_*`, `ACTUATION_POINT_*`, `ANALOG_*` ; `TOGGLE_RAPID_TRIGGER_STATE`, `CREATE_ANALOG_PRESET_CARD` | [V] | P2 |
| F-ASG-22 | Interrupteurs dynamiques | Fonction propre à certains claviers, avec visite guidée. | menu `DYNAMIC_SWITCHES` ; clés `DYNAMIC_SWITCHES_*` ; route `/feature-onboarding` | [V] | P2 |
| F-ASG-23 | Bunny hop (BHOP) | Réglage de sensibilité « bhop » pour les souris compatibles (HID++ `80E0`). | menu `BHOP` ; clés `DEVICE_BHOP_*` ; MP §6.2 | [V] UI / [?] G502 | P2 |
| F-ASG-24 | Couleur par catégorie de commandes | Pastilles de couleur par catégorie dans la liste des commandes. | `SET_ASSIGNMENTS_COLOR_CATEGORY` ; `categoryColors[]` | [V] | P2 |
| F-ASG-25 | Échantillonneur audio (Sampler) | Cards d'échantillons sonores (micros et casques). | menu `SAMPLER` ; clés `DEVICE_SAMPLER_*` (64) | [V] | P2 |

## 5. Macros

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-MAC-01 | Éditeur de macros | Overlay plein écran : nom, type, liste des étapes, options. | overlay `MACRO_EDITOR` ; clés `MACRO_EDITOR_*` (86) ; UI §1.7 | [V] | P0 |
| F-MAC-02 | Types de macro | Sans répétition, répéter tant que maintenu, bascule (toggle), séquence. Une séquence a trois pistes : à l'appui, pendant le maintien, au relâchement. | UI §1.7 (`pressActions`, `holdActions`, `releaseActions`, `toggleActions`, `simpleActions`) ; DM §2.4 (`SEQUENCE`) | [V] | P0 |
| F-MAC-03 | Enregistrement de frappes | Capture clavier et souris, avec délais enregistrés ou délais standard. | API `/input_tracker/{start,stop,options}` (SET), `/input_tracker/events` (SUBSCRIBE) ; `START/STOP_RECORDING_MACRO` ; CSS `blinker 1s` | [V] | P0 |
| F-MAC-04 | Étape délai | Insertion d'un délai. Affichage abrégé en ms, s, min ou h avec une décimale. | `MACRO_EDITOR_DELAY_*` ; UI §1.7 (`abbreviateNumber`) | [V] | P0 |
| F-MAC-05 | Délai standard | 50 ms par défaut (`useDefaultDelay`), sinon délais enregistrés. Un `defaultDelay` > 0 sauvegardé est prioritaire. | UI §5 (`defaultDelay:50`) ; `USE_DEFAULT_DELAY`, `SET_DEFAULT_DELAY` | [V] | P0 |
| F-MAC-06 | Étape texte et emojis | Saisie d'un texte (≤ 150 caractères) avec sélecteur d'emojis. | UI §1.7, §5 ; emoji-mart (UI §0) ; `START/STOP_EDITING_MACRO_TEXT` | [V] | P1 |
| F-MAC-07 | Étape lancer une application | Lancement d'un exécutable depuis une macro. | `START/STOP_EDITING_MACRO_APPLICATION` ; clés `MACRO_EDITOR_LAUNCH_*` | [V] | P1 |
| F-MAC-08 | Étape système | Commande système (média, édition, OS…) insérée dans la séquence. | `START/STOP_EDITING_MACRO_SYSTEM` | [V] | P1 |
| F-MAC-09 | Étapes action / preset / effet / échantillon | Étapes liées aux intégrations, presets audio, effets d'éclairage et échantillons sonores. | `START/STOP_EDITING_MACRO_{ACTION,PRESET,EFFECT,SAMPLE}` | [V] | P2 |
| F-MAC-10 | Affichage appui / relâchement | Montre séparément les événements « key down » et « key up ». | UI §1.7 | [V] | P1 |
| F-MAC-11 | Mode avancé / simple | Bascule de mode. Le retour au mode simple avertit d'une perte de modifications. | clés `MACRO_EDITOR_ADVANCED*`, `MACRO_EDITOR_SIMPLE*` | [V] | P1 |
| F-MAC-12 | Couleur de macro | Couleur associée à la macro, ou aucune couleur. | UI §1.7 | [V] | P2 |
| F-MAC-13 | Validation côté agent | Contrôle de cohérence : relâchement avant appui, appui sans relâchement (clavier et souris). | API `/macros/validate` (GET) ; `VALIDATE_MACRO` → `MACRO_VALIDATION_STATUS` ; clés `MACRO_EDITOR_ERROR_*` | [V] | P0 |
| F-MAC-14 | Liste et suppression des macros | Onglet MACROS par application. Suppression simple ou multiple, confirmée. | clés `APPLICATION_OVERLAY_MACROS_*`, `FKC_DELETE_MACRO*` ; UI §4 | [V] | P0 |
| F-MAC-15 | Annuler l'édition | Proposition d'enregistrer les changements en quittant l'éditeur. | UI §4 (copie de confirmation) | [V] | P0 |
| F-MAC-16 | Exécution des macros | Lecture des séquences, interruption, répétition. Côté agent (SendInput sous Windows). | DM §2.4 (`interruptible`) ; ARCH §2 (`ogh-input`) | [I] | P0 |
| F-MAC-17 | Macro embarquable | Indicateur `onboardable` : la macro peut être écrite dans la mémoire intégrée. | DM §2.4 | [V] champ / [I] règles | P1 |
| F-MAC-18 | Saisie numérique bornée | Pas de défilement ≤ 3 chiffres ; bornes `numberEntry.minValue/maxValue`. | UI §5 | [V] | P1 |

## 6. Sensibilité (DPI), taux de rapport et réglage de surface

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-DPI-01 | Niveaux DPI (panneau classique) | Curseur multi-poignées (≤ 5 niveaux) avec marqueurs colorés. Les niveaux sont triés par ordre croissant. | menu `DPI` ; UI §4 (`LZe`, `maxNumValues:5`), §5 (`canAddLevel`) ; clés `DEVICE_DPI_*`, `DPI_EDITOR_*` | [V] | P0 |
| F-DPI-02 | Ajouter / supprimer un niveau | Un clic sur la piste ajoute un niveau ; glisser un marqueur hors de la piste le supprime. Au-delà de 5, avertissement. | UI §4 ; `TOGGLE_DPI_LIMIT_ERROR` | [V] | P0 |
| F-DPI-03 | Niveau par défaut et niveau actif | Marqueur de forme distincte pour le niveau par défaut. Le niveau sélectionné devient actif. | UI §4 (`xZe` défaut) ; `dpiTable.defaultDpi`, `activeDpi` (DM §2.4) | [V] | P0 |
| F-DPI-04 | DPI Shift | Niveau « sniper » appliqué tant que le bouton DPI Shift est maintenu. Bouton « définir le niveau courant comme shift ». Un avertissement s'affiche si aucun bouton n'est assigné. | UI §4 (`OZe`) ; `dpiTable.shiftDpi` ; API `/mouse/%(id)s/dpi_shift` (GET live `Shift.State`, SUBSCRIBE) ; clés `DPI_EDITOR_SHIFT*` | [V] | P0 |
| F-DPI-05 | Plage et pas propres à l'appareil | Bornes min/max/pas lues sur l'appareil (G502 HERO : 100–25600, pas 50). Repli : 50–12000, pas 50. | API `/mouse/%(id)s/info` (GET live `mouse.Info`) ; UI §5 | [V] | P0 |
| F-DPI-06 | Taux de rapport | Liste fournie par l'appareil (G502 : 1000/500/250/125 Hz). Désactivé en Bluetooth ou en mode Endurance. | `SET_MOUSE_REPORT_RATE` ; clés `DEVICE_DPI_REPORT_*` ; UI §5 | [V] | P0 |
| F-DPI-07 | Persistance DPI dans le profil | Les DPI et le taux sont une card `MOUSE_SETTINGS` assignée au slot `<prefix>_mouse_settings`. | DM §2.4 (MOUSE_SETTINGS) ; slot `g502hero_mouse_settings` (live) ; `SET_MOUSE_DPI_TABLE` | [V] | P0 |
| F-DPI-08 | Indicateur DPI lumineux | LED de niveau DPI sur la souris (`dpiLighting`). | capability `dpiLighting:true` (live G502) | [V] capacité / [?] réglage UI | P1 |
| F-DPI-09 | DPI toujours allumé | Garde l'indicateur DPI allumé. | API `/mouse/%(id)s/dpi_always_on` (GET live `util.Enable`, SET) ; `SET_DPI_ALWAYS_ON` | [V] | P1 |
| F-DPI-10 | OSD de changement de DPI | Affichage à l'écran du nouveau DPI (géré par l'agent ou la barre d'état). | clé `OSD_DPI_CHANGED` (non référencée par le renderer) | [I] | P1 |
| F-DPI-11 | Taux de rapport sans fil | Taux distinct en sans fil, avec avertissement de limite du récepteur (2 kHz). | API `/wireless/%(id)s/report_rate` (`NO_SUCH_PATH` sur G502) ; `SET_WIRELESS_REPORT_RATE` | [V] | P2 |
| F-DPI-12 | DPI avancé | Tableau par niveau : DPI X/Y, LOD, couleur ; presets (créer, dupliquer, renommer, supprimer, partager) ; menus de taux filaire et sans fil. | menu `DPI_ADVANCED` ; clés `ADVANCED_DPI_*` (64), `MSA_PREFAB_*` ; `CREATE_MOUSE_SETTINGS_ADVANCED_CARD` | [V] | P2 |
| F-DPI-13 | Angle snapping | Correction des trajectoires horizontales. | API `/mouse/%(id)s/angle_snapping` (`NO_SUCH_PATH` sur G502) ; `SET_ANGLE_SNAPPING` | [V] | P2 |
| F-DPI-14 | Réglage de surface (surface tuning) | Assistant de calibration du capteur sur un tapis, avec surfaces enregistrées. | overlay `SURFACE_TUNING_OVERLAY` ; API `/surface_tuning/%(id)s/*` ; clés `SURFACE_TUNING_*` | [V] | P2 |
| F-DPI-15 | Calibration du capteur | Assistant plein écran, avec expiration à 60 s. | overlay `SENSOR_CALIBRATION_OVERLAY` ; API `/mouse/%(id)s/dpi_tune/*` ; clés `SENSOR_TUNING_*` | [V] | P2 |
| F-DPI-16 | Corrections de DPI | Corrections nommées (noms uniques). | API `/mouse/%(id)s/dpi_correction(s)` (`NO_SUCH_PATH` sur G502) | [V] | P2 |
| F-DPI-17 | Moteur hybride / mode souris | Réglages spécifiques (hybrid engine, mode gaming). | API `/mouse/%(id)s/hybrid_engine`, `/mouse/%(id)s/mode_status` ; clés `DEVICE_MOUSE_HYBRID*`, `DEVICE_MOUSE_MODE*` | [V] | P2 |

## 7. LIGHTSYNC (éclairage)

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-LGT-01 | Panneau d'éclairage par zone | Sélection d'une zone (G502 : primaire et logo), puis choix d'effet et de paramètres. | menu `LIGHTING` ; clés `DEVICE_LIGHTING_ZONE_*`, `DEVICE_LIGHTING_PANEL_*` ; capability `lightingSupport.zones` (live) | [V] | P0 |
| F-LGT-02 | Effets firmware | OFF, FIXED (couleur), CYCLE (période), BREATHING (couleur et période), exécutés par l'appareil. Card `FIRMWARE_LIGHTING_SETTINGS` au slot `<prefix>_lighting_setting_firmware`. | slot `g502hero_lighting_setting_firmware` (live) ; API `/lighting/%(id)s/firmware/effects` (SET), `/lighting/%(id)s/state` (GET live `lighting_support.Slots`) ; DM §2.4 | [V] | P0 |
| F-LGT-03 | Paramètres d'effet | Couleur, période 1000–20000 ms (inversée), luminosité 1–100 %, saturation 0–255. | UI §5 (`H1`) | [V] | P0 |
| F-LGT-04 | Sélecteur de couleur | Zone saturation/valeur, teinte, nuancier, palettes, saisie hexadécimale. | UI §4 (`.color-picker`, `.hue-picker`) ; clés `COLOR_PICKER_*` | [V] | P0 |
| F-LGT-05 | Palettes | G Signature, vibrant, pastel, mono (lecture seule), plus une palette personnalisée modifiable. | API `/lighting/palette/{gsignature,vibrant,pastel,mono,custom}` ; `SET_LIGHTING_COLOR_PALETTE_CUSTOM` | [V] | P1 |
| F-LGT-06 | Effets logiciels | FIXED, BREATHING, CYCLE, COLORWAVE, RIPPLE, KITT, DECOMPOSITION…, calculés par l'agent et diffusés à l'appareil. | UI §5 (liste des effets) ; card `SYNC_LIGHTING_SETTINGS` ; `SAVE/PLAY/STOP_SOFTWARE_LIGHTING_EFFECT` | [V] | P1 |
| F-LGT-07 | Onglets PRESETS / FREESTYLE / ANIMATIONS | Presets d'effets, peinture libre par touche (pinceau, sélection) et animations par images clés. | clés `DEVICE_LIGHTING_TAB_LABEL_*`, `DEVICE_LIGHTING_FREESTYLE_*` ; `BRUSH_MODE`, `SELECT_MODE` | [V] | P1 (presets) / P2 (freestyle, animations) |
| F-LGT-08 | Éditeur d'animation par images clés | Overlay de timeline : images (2 à 27), courbes d'easing (10 presets), vitesse 50–1000 ms par pas de 10, direction cycle/rebond/aléatoire, copier-coller d'images. | overlay `EFFECT_EDITOR_OVERLAY` ; UI §3.4 (`kb`), §5 ; MP §4.9 (`keyframeInfo`) ; `SET_DRAG_FRAME`, `SET_COPIED_FRAME` | [V] | P2 |
| F-LGT-09 | Screen sampler | Couleurs des zones calculées à partir de régions de l'écran (couleur moyenne) : éditeur de régions, fréquence, amplification des couleurs, lissage. | overlay `SCREEN_SAMPLER_REGION_EDITOR_OVERLAY` ; API `/lighting/screen_sampler/refresh_preview` ; IPC `SCREEN_CAPTURE` ; MP §4.9, §6.1 (DX9/DX11) | [V] | P2 |
| F-LGT-10 | Visualiseur audio | Effet réactif au son par bandes de fréquence, en mode fixe, dégradé ou réactif. Windows seulement. | UI §5 (`AUDIO_VISUALIZER`) ; MP §4.9 (`audioVisualizerInfo`) | [V] | P2 |
| F-LGT-11 | Effets avancés Starlight / Echo press | Étoiles (nombre 5–100) et écho à l'appui (1000–10000 ms). | UI §5 | [V] | P2 |
| F-LGT-12 | Synchronisation LIGHTSYNC | Un effet de profil (`syncLightingCard`) appliqué à tous les appareils compatibles, avec indicateur de synchronisation. | DM §2.2 (`syncLightingCard`) ; `SET_LIGHTING_SYNC_OVERLAY` ; clés `DEVICE_LIGHTING_SYNC_*`, `LIGHTSYNC_*` | [V] | P1 |
| F-LGT-13 | Aperçu sur le canvas | Animation de prévisualisation (respiration, cycle, décomposition) et viewer côté agent. | CSS `breathing-animation`, `color-cycle-animation` ; API `/lighting/viewer` (SET, REMOVE), `/lighting/viewer/update` | [V] | P1 |
| F-LGT-14 | Extinction après inactivité | Éteint l'éclairage après une période d'inactivité de l'utilisateur. | API `/lighting/turn_off_for_inactivity` (GET live `util.Enable`) ; `SET_LIGHTING_SLEEP` ; `#lighting-sleep-toggle` (UI §1.8) | [V] | P1 |
| F-LGT-15 | Luminosité globale de l'appareil | Luminosité logicielle et firmware. Presets d'atténuation 75/50/25/0 %. | API `/lighting/%(id)s/brightness` (GET live `util.Number`), `/lighting/%(id)s/firmware/brightness` ; UI §5 (`Db`) | [V] | P1 |
| F-LGT-16 | Effets de démarrage et d'arrêt | Effet joué à la mise sous tension ou à l'arrêt du PC. | API `/lighting/%(id)s/firmware/startup` (GET live `Boot.Effect`), `/firmware/shutdown`, `/firmware/pc_shutdown` ; `SET_STARTUP/SHUTDOWN_EFFECT` | [V] | P1 |
| F-LGT-17 | Économie d'énergie / extinction des LED | Mode économie et minuterie d'extinction des LED. | API `/lighting/%(id)s/power_saving` (GET live `Power.Saving`) ; `SET_LIGHTS_OFF_TIMER`, `SET_POWER_SAVING_SETTINGS` | [V] | P1 |
| F-LGT-18 | Effet de batterie faible | Effet d'alerte de batterie faible, avec possibilité de l'ignorer. | API `/lighting/%(id)s/low_battery(/dismiss)`, `/firmware/battery/warning` ; `SET_LOW_BATTERY_EFFECT` | [V] | P2 |
| F-LGT-19 | Éclairage en mémoire intégrée | Effet écrit dans le profil intégré, avec réglage de fréquence d'images 50–100 % par pas de 2. | `SET_ONBOARD_(CUSTOM_)LIGHTING_EFFECT`, `SET_ONBOARD_LIGHTING_FROM_PROFILE` ; UI §5 | [V] | P1 |
| F-LGT-20 | Contrôle par les jeux (LED SDK) | Autoriser les jeux à piloter l'éclairage, avec priorité du SDK. | API `/integration_manager/settings/led_sdk_enabled` (GET live) ; `#allow-illumination-toggle` ; clés `INTEGRATION_SDK_*` | [V] | P2 |
| F-LGT-21 | Windows Dynamic Lighting (LampArray) | Coexistence avec l'éclairage dynamique de Windows : dialogue d'information, désactivation de réglages. | API `/lighting/lamparray/state` ; clés `WDL_*`, `DEVICE_LIGHTING_WDL*` ; MP §6.2 (`lamparray`) | [V] | P2 |
| F-LGT-22 | Effets personnalisés sauvegardés | Enregistrement, duplication et suppression d'effets utilisateur. | API `/lighting/effect/{save,delete,info,presets,prefabs}`, `/lighting/%(id)s/custom/effect/save` ; MP §4.8 (42 prefabs) | [V] | P1 |
| F-LGT-23 | Modèles RPM (volants) | Motifs de LED de régime moteur. | menu `RPM-PATTERNS` ; clés `RPM_*`, `WHEEL_RPM_LIGHTING*` | [V] | P2 |
| F-LGT-24 | Lumière d'éclairage (Litra) | Panneau de lampe : température et intensité. | menu `ILLUMINATION_LIGHT` ; API `/illumination_light/%(id)s/color_range` ; clés `DEVICE_ILLUMINATION_LIGHT_*` | [V] | P2 |
| F-LGT-25 | Interrupteur maître / maintien de l'éclairage | Abonnement à l'interrupteur maître et signal de maintien (keep-alive) pour certains appareils. | API `/lighting/%(id)s/master_switch_on`, `/lighting/%(id)s/keep_alive`, `/lighting/%(id)s/mode(/wake)` | [V] chemins / [I] usage | P2 |

## 8. Mémoire intégrée (onboard)

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-ONB-01 | Activer le mode mémoire intégrée | Bascule entre le pilotage logiciel (G HUB) et les profils stockés dans la souris. | API `/onboard_profiles/%(id)s/onboard_mode` (GET live `devices.OnboardMode`, SET, SUBSCRIBE) ; `SET_ONBOARD_MODE` | [V] | P0 |
| F-ONB-02 | Gestionnaire des slots | Overlay listant les slots (G502 : 5), leur nom, leur état et l'occupation mémoire (« {STORAGE}% »). | overlay `ONBOARD_OVERLAY` ; API `/onboard_profiles/%(id)s/profiles` (GET live `ProfileDirectory`) ; clés `DEVICE_SETTINGS_ONBOARD_*` (77) | [V] | P0 |
| F-ONB-03 | Sauvegarder un profil dans un slot | Copie d'un profil logiciel (DPI, boutons, éclairage) dans un slot, en remplaçant son contenu. | API `/onboard_profiles/%(id)s/profile` (SET, REMOVE), `/edit_profile` ; `EDIT_ONBOARD_PROFILE`, `SET_ONBOARD_PROFILES` | [V] chemins / [I] charges utiles | P0 |
| F-ONB-04 | Slot actif | Choix du slot actif. Le sélecteur d'en-tête liste les slots en mode intégré. | API `/onboard_profiles/%(id)s/active_profile` (GET live `ProfileSlot`, SET, SUBSCRIBE) | [V] | P0 |
| F-ONB-05 | Activer / désactiver un slot | Exclut un slot du cycle de profils intégrés. | API `/enable_profile`, `/disable_profile` | [V] | P1 |
| F-ONB-06 | Restaurer les valeurs par défaut | Restauration d'un slot ou de tous les slots. | API `/restore_default_profile`, `/restore_defaults` ; `SET_ONBOARD_RESTORE_DEFAULT(S)` | [V] | P1 |
| F-ONB-07 | Défragmenter la mémoire | Tentative de récupération de mémoire, avec progression. | API `/onboard_profiles/%(id)s/defragment` ; `SET_DEFRAGMENT_ONBOARD_MEMORY` ; slice `defragmenting` | [V] | P2 |
| F-ONB-08 | Renommer un profil intégré | Nom non vide, longueur maximale fournie par l'appareil, règle de caractères. | `WHEEL_ONBOARD_PROFILE_EDIT` ; `globalSettings.onboard.maxNameLength` ; capability `disableProfileNaming:false` (G502) ; API `/devices/%(id)s/onboard_name_length` (`NO_SUCH_PATH` sur G502) | [V] | P1 |
| F-ONB-09 | Fonctions indisponibles en mode intégré | Bandeau sur les panneaux non pris en charge en mode intégré. | UI §5 (mémoire intégrée) | [V] | P0 |
| F-ONB-10 | Dialogue d'explication | Dialogue d'information sur la mémoire intégrée, avec mémoire de « ne plus afficher ». | clé de stockage `showOnBoardMemoryDialog` (MP §2.1) | [V] | P1 |
| F-ONB-11 | Effet trop volumineux | Erreur quand l'effet ne tient pas en mémoire. | clé `PROGRESS_EFFECT_ERROR` | [V] | P1 |
| F-ONB-12 | État de sauvegarde | Indicateur d'écriture en cours. | `UPDATE_ONBOARD_SAVING_STATUS` (slice `onBoarding`) | [V] | P0 |

## 9. Audio (casques, haut-parleurs, écouteurs)

Aucun appareil audio chez l'utilisateur : le domaine entier est **P2** pour le moment. Il reste
documenté pour la complétude.

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-AUD-01 | Égaliseur graphique | Presets FLAT, FPS, MOBA, BASS_BOOST, CINEMATIC, COMMUNICATIONS, plus mode simple (basses/aigus) ou avancé à 10 bandes. | menus `EQUALIZER` ; MP §4.2 (`eq_presets.json`) ; clés `EQUALIZER_*`, `DEVICE_EQUALIZER_*` | [V] | P2 |
| F-AUD-02 | Pro EQ / EQ paramétrique | 5 bandes. Paramétrique : gain ±6 dB, Q 0,031–7,969, fréquence 20–20 000 Hz. Inclut un EQ micro. | menus `PRO_EQUALIZER`, `PARAMETRIC_EQ`, `PARAMETRIC_MIC_EQ` ; UI §5 ; MP §4.3 | [V] | P2 |
| F-AUD-03 | EQ embarqué (Centurion) | EQ et réduction de bruit stockés dans le casque. | API `/audio/%(id)s/centurion/onboard_*`, `/audio/%(id)s/onboard`, `/pro_equalizer_eeprom` ; MP §4.4 | [V] | P2 |
| F-AUD-04 | Sidetone | Retour de la voix dans le casque. | API `/audio/%(id)s/sidetone` | [V] | P2 |
| F-AUD-05 | Son surround | DTS / Dolby, test des canaux. | API `/audio/%(id)s/start|stop_surround_sound_test` ; clés `DEVICE_ACOUSTICS_SURROUND*`, `DEVICE_SETTINGS_DTS*`, `DEVICE_SETTINGS_DOLBY*` | [V] | P2 |
| F-AUD-06 | Mixeur / matrice de routage | Mélange des sources (USB, Bluetooth, propriétaire, HDMI). | menu `ROUTING` ; API `/audio/%(id)s/mixing_matrix/state`, `/centurion_mix*`, `/centurion/mixer_mic` ; clés `ROUTING_*` | [V] | P2 |
| F-AUD-07 | Volume, muet, basses | Volume, muet (avec notification), niveau de basses. | API `/audio/%(id)s/{volume,mute,bass_level,mute_notification,volume_notifications}` | [V] | P2 |
| F-AUD-08 | Réduction de bruit matérielle | Réglage de réduction de bruit. | API `/audio/%(id)s/hardware_noise_reduction` | [V] | P2 |
| F-AUD-09 | Tonalités et annonces vocales | Bips du casque et langue des annonces vocales. | API `/audio/%(id)s/headset_tones`, `/notifications/audio_prompt/languages` ; clés `DEVICE_SETTINGS_VOICE*`, `DEVICE_SETTINGS_SOUNDS*` | [V] | P2 |
| F-AUD-10 | Actions tactiles (écouteurs) | Actions sur tapotement. | API `/audio/%(id)s/tap_action_list`, `/tap_user_action` ; clés `TAP_AUDIO_ACTION_*` | [V] | P2 |
| F-AUD-11 | Prise casque (jack) | Panneau de sortie jack et micro associé. | menu `HEADPHONE_JACK` ; clés `DEVICE_HEADPHONE_JACK_*` | [V] | P2 |
| F-AUD-12 | Acoustique (casque / enceintes) | Curseurs d'acoustique, salle, voix, jeu. | menu `ACOUSTICS` ; clés `DEVICE_ACOUSTICS_*` | [V] | P2 |
| F-AUD-13 | Presets UEQ / Pro | Presets d'égalisation unifiés et presets de joueurs professionnels. | clés `UEQ_PRESET_*` ; MP §4.3 | [V] | P2 |

## 10. Webcam (StreamCam)

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-CAM-01 | Panneau webcam | Menu `WEBCAM` (et `WEBCAM_MICROPHONE`), avec sélection automatique pour les appareils de type CAMERA (lien profond). | UI §1.1, §1.5 ; clés `WEBCAM_*` (103) | [V] | P0 |
| F-CAM-02 | Presets caméra | Presets intégrés STREAMING et VIDEO_CALL, plus presets personnalisés : créer, dupliquer, renommer, supprimer, réinitialiser. | MP §4.6 (`camera_presets.json`) ; clés `WEBCAM_{ADD,CREATE,DUPLICATE,RENAME,DELETE}_PRESET*`, `WEBCAM_RESET_TO*`, `PRESET_*_DIALOG_*` | [V] | P0 |
| F-CAM-03 | Recadrage (crop) | Zoom 100–400 (pas 1), panoramique et inclinaison −72000 à +72000 (pas 3600, en unités UVC de 1/3600°). | capability `webcamSupport.crop` (live) ; slot `…:CROP_SETTINGS` ; clés `WEBCAM_CROP*`, `WEBCAM_CAMERA_ZOOM*` | [V] | P0 |
| F-CAM-04 | Exposition | Auto ou manuelle. Table de 10 valeurs (1/2000 à 1/17 s), gain (16 crans de 100 à 1600), HDR 0/1, priorité exposition ou fréquence d'images. | capability `webcamSupport.exposure` (live) ; slot `…:EXPOSURE_SETTINGS` ; clés `WEBCAM_EXPOSURE*`, `WEBCAM_SHUTTER_SPEED*`, `WEBCAM_ISO*`, `WEBCAM_PANEL_HDR*` | [V] | P0 |
| F-CAM-05 | Image | Luminosité, contraste, saturation et netteté de 0 à 255 (défaut 128). Balance des blancs 2000–7500 K, auto ou manuelle (défaut 4000). | capability `webcamSupport.image` (live) ; slot `…:IMAGE_SETTINGS` ; clés `WEBCAM_VIDEO_*`, `WEBCAM_WHITE_BALANCE*`, `WEBCAM_COLOR_SATURATION*` | [V] | P0 |
| F-CAM-06 | Mise au point | 0–255, auto ou manuelle. | capability `webcamSupport.focus` (live) ; slot `…:FOCUS_SETTINGS` ; clé `WEBCAM_CAMERA_FOCUS*` | [V] | P0 |
| F-CAM-07 | Anti-scintillement et stabilisation | Anti-scintillement 50/60 Hz, stabilisation vidéo on/off. | capability `webcamSupport.deep` (live) ; API `/uvc/%(id)s/deep/settings` (GET live `Webcam.DeepSettings`) ; clés `WEBCAM_ANTIFLICKER*`, `WEBCAM_VIDEO_STABILIZATION*` | [V] | P1 |
| F-CAM-08 | Champ de vision | 78° ou 90°. | MP §4.6 (`fov:78|90`) ; clés `WEBCAM_CAMERA_FOV*`, `WEBCAM_PRESET_FOV*` | [V] | P1 |
| F-CAM-09 | Micro de la webcam | Mode mono ou stéréo, volume. La StreamCam ne permet pas de désactiver le micro. | capability `webcamSupport.microphone` (live) ; slot `…:WEBCAM_MICROPHONE_SETTINGS` ; menu `WEBCAM_MICROPHONE` ; clés `WEBCAM_MICROPHONE_*`, `WEBCAM_INPUT_GAIN*` | [V] | P1 |
| F-CAM-10 | Aperçu vidéo en direct | Prévisualisation via le navigateur (`getUserMedia`), avec association des identifiants de périphérique par HMAC salé. | MP §2.3 ; `SET_WEBCAM_MEDIA_DEVICE_INFO` ; `READ_DEVICE_SALT`, `GET_HMAC` | [V] | P1 |
| F-CAM-11 | Orientation (portrait) | Détection de l'orientation de la caméra pour l'aperçu. | capability `webcamSupport.orientation` (live) ; clé `WEBCAM_ORIENTATION_TEXT` | [V] | P1 |
| F-CAM-12 | Mode diffusion / show mode | Notification et réglages de diffusion (`BroadcastMode`). | API `/uvc/%(id)s/global/settings` (GET live `Webcam.BroadcastMode`), `/uvc/showmode/notification` ; `SET_BROADCAST_MODE` ; clés `WEBCAM_SHOW_MODE*`, `WEBCAM_BROADCAST_MODE*` | [V] chemins / [I] sémantique | P1 |
| F-CAM-13 | Filtres vidéo | Presets noir et blanc, cartoon, etc. (card `VIDEO_SETTINGS`). | MP §4.7 (`video_filters.json`) ; slot `…:VIDEO_SETTINGS` | [V] | P2 |
| F-CAM-14 | Paramètres de caméra (card) | Card globale `CAMERA_SETTINGS` (priorité, HDR, FOV, stabilisation, mode audio, PTZ). | MP §4.6 ; slot `…:CAMERA_SETTINGS` (live) | [V] | P0 |
| F-CAM-15 | Synchronisation de configuration | Dialogue de synchronisation de la configuration webcam (portée exacte inconnue). | clés `WEBCAM_SYNC_DIALOG_*`, `WEBCAM_SYNC_CONFIG*` | [?] | P2 |
| F-CAM-16 | Redémarrage UVC / mise à jour webcam | Redémarrage de la caméra après changement, et mise à jour du firmware webcam. | `SET_UVC_REBOOTING_DEVICE_ID` ; MP §6.2 (`webcam_updater`) | [V] action / [I] usage | P2 |
| F-CAM-17 | Permissions caméra et micro (macOS) | Dialogues de permission système. | API `/mac_*_permission_*` ; `LOAD_CAMERA_PRIVACY_DIALOG` | [V] | P2 |
| F-CAM-18 | Réglages pro (teinte, vibrance, compensation) | Réglages avancés de certaines caméras : compensation d'exposition et de température, faible luminosité. | clés `WEBCAM_TINT`, `WEBCAM_VIBRANCE`, `WEBCAM_EXPOSURE_COMPENSATION*`, `WEBCAM_TEMPERATURE_COMPENSATION*`, `WEBCAM_LOW_LIGHT*` | [V] clés / [?] StreamCam | P2 |

## 11. Micros (Blue / Yeti)

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-MIC-01 | Blue VO!CE | Chaîne d'effets vocaux avec presets (Pro, Blue, custom) et contrôles avancés. | menus `MICROPHONE`, `MICROPHONE_BLUEVOICE_2` ; clés `DEVICE_MICROPHONE_SETTINGS_*` (262) ; `SAVE_BLUE_VOICE_SETTINGS` | [V] | P2 |
| F-MIC-02 | Effets (EQ, nettoyage, pitch, ambiance) | Onglets d'effets du micro. | clés `DEVICE_MICROPHONE_SETTINGS_{EQUALIZER,SIGNAL_CLEANUP,PITCH,AMBIENCE}_TAB` ; `VOCAL_*`, `REVERB_*`, `PHASER_*` | [V] | P2 |
| F-MIC-03 | Directivité (polar pattern), mode | Choix du diagramme polaire et du mode micro. | API `/microphone/%(id)s/{mode,polar_pattern}`, `/microphone/*/changed` ; `SET_POLAR_PATTERN` ; clés `POLAR_*` | [V] | P2 |
| F-MIC-04 | Test micro | Test d'enregistrement et de lecture. | API `/microphone/%(id)s/test/*` ; clés `DEVICE_MICROPHONE_TEST_*` | [V] | P2 |
| F-MIC-05 | Gate / gain automatique | Noise gate, contrôle automatique du gain. | clés `DEVICE_NOISE_GATE_*`, `…AUTOMATIC_GAIN_CONTROL` | [V] | P2 |
| F-MIC-06 | Éclairage du micro | Éclairage par état (muet, en cours d'utilisation, inactif). | menu `MICROPHONE_LIGHTING` ; clés `DEVICE_MICROPHONE_LIGHTING_*` ; zones `ZONE_*_STATE` (MP §4.9) | [V] | P2 |
| F-MIC-07 | Vumètres | Données de niveau en temps réel. | `AUDIO_BLUE_VOICE(_2)_METER_*` ; API `/audio/%(id)s/meter/watch` | [V] | P2 |

## 12. Volants, pédaliers et axes HID

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-WHL-01 | Panneau volant | Plage de rotation, sensibilité, amortisseur, limite de couple, ressort de centrage, filtre FFB, calibration du centre. | menu `WHEEL` ; clés `WHEEL_*` (51) ; MP §6.2 (features `8131`–`8140`) | [V] | P2 |
| F-WHL-02 | TRUEFORCE | Autorisation, couple, audio. | clés `WHEEL_TRUEFORCE_*` ; dépôt `trueforce_sdk` | [V] | P2 |
| F-WHL-03 | Pédales et courbes de réponse | Pédales combinées, courbes, axes en bandes. | menu `PEDALS` ; clés `PEDALS_*` ; `SET_BANDED_AXIS`, `SAVE_BANDED_AXIS_TO_NVM` | [V] | P2 |
| F-WHL-04 | Moniteur d'axes | Visualisation en direct des axes. | API `/axis_monitor/%(id)s/packed_monitor`, `/axis_monitor/event` ; `SET_AXIS_MONITORING_*` | [V] | P2 |
| F-WHL-05 | Shifter / frein à main, adaptateur racing | Panneaux dédiés. | menus `SHIFTER_HANDBRAKE`, `RACING_ADAPTER` | [V] | P2 |
| F-WHL-06 | Profils intégrés du volant | Configurations stockées dans le volant. | clés `WHEEL_ONBOARD_*` | [V] | P2 |
| F-WHL-07 | Double embrayage | Réglage du dual clutch. | clés `DUAL_*`, `WHEEL_DUAL_CLUTCH` | [V] | P2 |

## 13. Batterie, veille et alimentation

Le G502 HERO est filaire et n'a pas de batterie : ce domaine est P1 de façon générale, sans
appareil de test chez l'utilisateur.

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-BAT-01 | Niveau et état de batterie | Niveau (plein, bon, faible, critique) ou heures restantes, état de charge. | API `/battery/%(id)s/state` (`NO_SUCH_PATH` sur G502), `/battery/state/changed` ; clés `HOME_TOOLTIP_BATTERY*`, `DEVICE_BATTERY_*` | [V] | P1 |
| F-BAT-02 | Minuterie de veille | Mise en veille après inactivité, en mode simple ou avancé. | API `/battery/%(id)s/sleep_timer` ; `SET_SLEEP_TIMER`, `SET_AUTO_SLEEP_TIMER` ; clés `DEVICE_SETTINGS_SLEEP_*` | [V] | P1 |
| F-BAT-03 | Notifications de batterie faible | Notification système et OSD. | `configuration.lowBatteryNotificationsEnabled` (DM §2.8) ; clés `OSD_BATTERY_LOW/CRITICAL` | [V] | P1 |
| F-BAT-04 | Batteries multiples | État de plusieurs batteries (par exemple écouteurs et boîtier). | API `/multibattery/%(id)s/%(type)s/state` ; clé `OSD_MULTI_BATTERY*` | [V] | P2 |
| F-BAT-05 | PowerPlay (tapis de charge) | Contrôle de charge, appareil appairé, déconnexion. | menu `CONNECT` ; API `/charge_pad/%(id)s/*` ; clés `DEVICE_CHARGEPAD_*`, `OSD_CHARGE_PAD*` | [V] | P2 |
| F-BAT-06 | Mode basse consommation / plafonnement de charge | Modes d'économie et limitation de charge. | `SET_LOW_POWER_MODE`, `SET_CHARGE_CONTROL`, `SET_CHARGE_CAPPING_STATUS` ; clés `DEVICE_SETTINGS_LOW_*`, `DEVICE_SETTINGS_POWER_*` ; menu `LOW_POWER` (composant manquant dans le bundle) | [V] | P2 |
| F-BAT-07 | Synchronisation avec l'état du PC | Suivi de la mise en veille et de l'arrêt du PC (éclairage). | `SET_PC_STATE_SYNC` ; capability `hasPcStateSync` | [V] | P2 |
| F-BAT-08 | Ne pas déranger | État « ne pas déranger » par appareil. | API `/devices/%(id)s/donotdisturb_state` | [V] chemin / [?] UI | P2 |

## 14. Appairage, LIGHTSPEED et récepteurs

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-PAI-01 | Outil d'appairage | Modale : liste des récepteurs, appairer et désappairer (avec confirmation), avertissements de mauvais appareil et de limite de taux. | `#pairing-tool-modal`, `SET_OPEN_PAIRING_TOOL` ; clés `PAIRING_TOOL_*` (86) ; UI §1.9 | [V] | P1 |
| F-PAI-02 | Liste des récepteurs | Récepteurs LIGHTSPEED et Unifying connectés, avec suivi des changements. | API `/receivers/list` (GET live `Info.List`), `/receivers/state/changed` ; slice `receiver` | [V] | P1 |
| F-PAI-03 | Appareils appairables / compatibles | Modèles appairables par récepteur. | API `/devices/pairable` (GET live `Device.List`), `/receivers/compatible_devices` | [V] | P1 |
| F-PAI-04 | Appairer / désappairer | Processus d'appairage avec suivi d'état. | API `/receivers/pair` (SET, REMOVE, SUBSCRIBE) ; `START_PAIRING`, `START_UNPAIRING` | [V] | P1 |
| F-PAI-05 | Hôtes Bluetooth / multi-hôtes | Hôte courant, liste BT et BLE, oubli d'un hôte. | API `/hosts_info/%(id)s/{ble,bluetooth,current,remove}` ; `REMOVE_HOST` ; clés `DEVICE_SETTINGS_BLUETOOTH*`, `DEVICE_SETTINGS_FORGET*` | [V] | P2 |
| F-PAI-06 | Appairage audio / Centurion | Appairage des casques récents. | API `/centurion/%(id)s/{start,stop}_pairing` ; `PAIRING_TOOL_START/STOP_AUDIO_PAIRING` | [V] | P2 |
| F-PAI-07 | État de la connexion LIGHTSPEED | Changement de connexion pour les appareils audio. | API `/audio/%(id)s/lightspeed_connection` ; `LIGHTSPEED_CONNECTION_CHANGED` | [V] | P2 |
| F-PAI-08 | Type de connexion affiché | USB, LIGHTSPEED, Bluetooth, Unifying, sans fil. | clés `CONNECTION_TYPE_*` ; DM §2.5 | [V] | P0 |
| F-PAI-09 | Mise à jour du récepteur | Bouton dans les paramètres et DFU séquentiel (appareil puis récepteur). | `#settings-update-receiver-btn` ; `PROCESS_RECEIVER_DFU_INFO` ; clés `RELEASE_NOTES_SEQUENTIAL_*` | [V] | P2 |

## 15. Mises à jour logicielles et firmware (DFU)

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-UPD-01 | Mise à jour de l'application | Vérifier, télécharger, installer, redémarrer. États du bouton jusqu'à « erreur, réessayer » ou « OS non pris en charge ». | API `/updates/{check_now,download,install,restart_now,status}` ; `#settings-updates-check` ; UI §1.8 ; MP §5.3 | [V] | P2 |
| F-UPD-02 | Canal et vérification périodique | Canal de diffusion, vérification toutes les 86 400 s, téléchargement automatique. | API `/updates/channel` (GET live), `/updates/periodic_check` ; MP §5.1 (`periodic_check.json`) | [V] | P2 |
| F-UPD-03 | Dépôts modulaires | Téléchargement paresseux des dépôts par appareil (images, `metadata.json`, firmware), vérifiés par SHA-256 et RSA, certains chiffrés. | MP §5 ; API `/updates/pipeline(/info)` | [V] | P2 |
| F-UPD-04 | Notes de version | Écran `/release_notes` après mise à jour, marqué comme lu. | route `/release_notes` ; API `/resources/release_notes` ; clés `RELEASE_NOTES_*` | [V] | P2 |
| F-UPD-05 | Mise à jour firmware (DFU) | Disponible ou requise, puis progression, finalisation (expiration 30 s), succès ou erreur. Écran bloquant pendant l'opération. | API `/dfu/{info,start,stop,dismiss,progress}` ; overlay `DFU_RELEASE_NOTES_OVERLAY` ; clés `NOTIFICATION_DFU_*` (~37) ; UI §4 (`.screen-blocker`) | [V] | P2 |
| F-UPD-06 | Bloqueurs DFU | Batterie < 15 %, connecter en USB, redémarrer l'appareil, retirer le Bluetooth, appareil hors de sa base. | clés `NOTIFICATION_DFU_BLOCKER_*`, `RELEASE_NOTES_BLOCKER_*` ; MP §5.2 (`startBlockers`) | [V] | P2 |
| F-UPD-07 | Réparer / réinitialiser la configuration | Réparation de la configuration et reset du pipeline. | API `/updates/repair_configuration`, `/updates/reset` ; `UPDATES_REPAIR_CONFIGURATION` | [V] | P2 |
| F-UPD-08 | Mode débogage | Bloc caché (canal, mot de passe, jeton), activé par shift-clic sur la version. | `#debugMode` ; `SET_DEBUG_MODE` ; UI §1.8 | [V] | P2 |
| F-UPD-09 | Redémarrage du front avant mise à jour | L'agent demande à l'UI de quitter. | `/updates/frontend_restart_incoming` (MP §1.7) | [V] | P2 |

## 16. Scripts Lua

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-LUA-01 | Gestionnaire de scripts | Overlay : script actif, création, édition. Nom obligatoire de 100 caractères au plus, description de 1000 au plus. | overlay `SCRIPTING_OVERLAY` ; clés `SCRIPTING_*` ; UI §5 ; API `/scripts` (GET live `scripting.Scripts`) | [V] | P1 |
| F-LUA-02 | CRUD des scripts | Nouveau, renommer, décrire, dupliquer, supprimer. | API `/script/{new,name,description,duplicate,delete}` | [V] | P1 |
| F-LUA-03 | Éditeur de code | Éditeur natif séparé (Qt) : enregistrer et exécuter, import, export, console de sortie, liens de documentation. | clés `BACKEND_SCRIPTING_LUA_EDITOR_*` (44) ; API `/script/editor/{content,output}` ; UI §1.6 | [V] clés / [I] éditeur Qt | P1 |
| F-LUA-04 | API Lua G-series | `OnEvent`, `PressKey`, `MoveMouse*`, `GetMKeyState`, `PlayMacro`, `OutputLogMessage`… (Lua 5.4). | MP §6.2 (`scripting`) ; dépôt `lua_scripting` (PDF public de l'API) | [V] | P1 |
| F-LUA-05 | Documentation de l'API | Documentation servie par l'agent. | API `/script/documentation` | [V] | P2 |

## 17. Communauté et partage

Tout ce domaine dépend du service cloud « lumen » de Logitech (`ghub.logitech.io`). **P2, hors
périmètre.**

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-COM-01 | Vue Communauté | Panneau au-dessus de l'accueil : recherche, nuage de tags, 5 tris, catégories (profil, effet, audio, souris avancée, preset d'entrée). | UI §1.4 ; API `/community/query(/defaults)` ; clés `COMMUNITY_SEARCH_*` (62) | [V] | P2 |
| F-COM-02 | Télécharger un profil ou un effet | Détail d'un élément puis téléchargement. | overlays `PROFILE_DOWNLOAD_OVERLAY`, `LIGHTING_EFFECT_DOWNLOAD_OVERLAY` ; API `/community/download` | [V] | P2 |
| F-COM-03 | Publier | Partage d'un profil ou d'un effet (≤ 10 tags de 15 caractères au plus), avec progression. | overlays `PROFILE_SHARING_OVERLAY`, `LIGHTING_EFFECT_SHARING_OVERLAY`, `*_PROGRESS_OVERLAY` ; API `/community/publish(/progress)`, `/profile/prepare_for_publish` | [V] | P2 |
| F-COM-04 | Votes, auteurs, mes publications | Votes positifs, page auteur, suppression de mes publications. | API `/community/{upvote,user,user/me,delete}` ; overlay `COMMUNITY_PROFILE_VIEW_OVERLAY` | [V] | P2 |
| F-COM-05 | Parcourir les presets DPI / FKC | Liens « parcourir la communauté » dans plusieurs panneaux. | clés `FKC_BROWSE_COMMUNITY*` ; UI §4 (DPI avancé) | [V] | P2 |

## 18. Intégrations et applets

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-INT-01 | Liste des intégrations | Installer, activer, type de lancement, options de configuration. | API `/api/v1/integrations` (GET live), `/api/v1/integration/{install,enable,launch_type,config_option}` ; overlay `INTEGRATION_OVERLAY` (onglets GENERAL, LED, ACTION) | [V] | P2 |
| F-INT-02 | Applets OBS / Streamlabs | Scènes, sources, mixeur, démarrer ou arrêter le stream et l'enregistrement. | clés `APPLET_OBS_*`, `APPLET_SLOBS_*` ; dépôts `applet_obs`, `applet_slobs` | [V] | P2 |
| F-INT-03 | Applet Discord | Voix, serveur, canal. Jeton via un service AWS de Logitech. | clés `APPLET_DISCORD_*` ; MP §3.3 | [V] | P2 |
| F-INT-04 | Overwolf | Extensions, replays, captures. | API `/overwolf/extensions(/install)` ; clés `APPLET_OW_*`, `INTEGRATION_OVERWOLF_*` | [V] | P2 |
| F-INT-05 | Applets de jeux | Éclairage réactif CS:GO, Dota 2, Assetto Corsa (fichiers de game-state). | clés `APPLET_CS_GO*`, `APPLET_DOTA2_*`, `APPLET_ASSETTO_CORSA*` ; MP §5.1 (617 fichiers CS:GO) | [V] | P2 |
| F-INT-06 | Logi Plugin Service (LPS) | Plugins de la place de marché Loupedeck et Options+, actions de plugins. | MP §2.5 ; slice `lps` ; IPC `CONNECT_LPS` ; modale `lps-plugin-install-modal` | [V] | P2 |
| F-INT-07 | Instances actives | Intégrations en cours d'exécution. | API `/api/v1/integrations/active/instances`, `/states` | [V] | P2 |

## 19. Notifications

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-NOT-01 | Notifications dans l'application | Bandeau qui glisse depuis le bas en 0,35 s. Fermeture automatique après 5000 ms si aucune action n'est attendue ; persistant si `timeout < 0`. Variante « danger ». | `SET_NOTIFICATION` ; UI §4 (`setTimer`) | [V] | P0 |
| F-NOT-02 | Demandes de confirmation | Notification ou dialogue avec confirmer/refuser (« oui »/« non » par défaut) et touche clavier de refus. | `REQUEST_USER_CONFIRMATION` ; clés `NOTIFICATION_DEFAULT_CONFIRM/DENY` | [V] | P0 |
| F-NOT-03 | Toasts | Pile de toasts (`SET_TOAST`, `REMOVE_TOAST`). | UI §4 ; CSS `.toast-notification-container`, `.dls-snackbar` | [V] | P0 |
| F-NOT-04 | Compte à rebours visible | Affichage du temps restant avant fermeture. | `isTimeVisible` (UI §4) | [V] | P1 |
| F-NOT-05 | Notification de progression | Toast avec barre de progression (DFU, export de logs). | `progress` dans `SET_NOTIFICATION` | [V] | P1 |
| F-NOT-06 | Masquage contextuel | Pas de notifications pendant l'onboarding, la visite de l'appareil, ni avant que l'app soit prête. | `shouldHideNotification` (UI §4) | [V] | P1 |
| F-NOT-07 | Notifications système (OS) | Toasts du bureau émis par l'agent et traduits côté UI. | API `/notifications` (SUBSCRIBE) ; MP §1.7 ; `SHOW_SYSTEM_NOTIFICATION` | [V] | P1 |
| F-NOT-08 | Réglages des notifications | Autoriser les notifications du bureau ; préférences par appareil. | API `/notifications/config` (GET live `notifications.Settings`), `/notifications/devices/config` ; `#notification-setting-toggle` | [V] | P1 |
| F-NOT-09 | OSD (affichage à l'écran) | Overlay natif : DPI, batterie, DFU, entrée et sortie audio, cycle d'EQ… Rendu par l'agent ou la barre d'état. | clés `OSD_*` (20, aucune référencée par le renderer) | [I] | P2 |

## 20. Paramètres de l'application

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-SET-01 | Page Paramètres | Onglets Général, Mises à jour, Analytique, À propos, Mon matériel. | route `/settings` ; clés `SETTINGS_*_TAB`, `APPLICATION_SETTINGS_TAB_MY_GEAR` ; `SET_SETTINGS_TAB` | [V] | P0 |
| F-SET-02 | Démarrage avec la session | « Toujours démarrer après la connexion ». | `#toggle-autolaunch` ; `SET_AUTOLAUNCH` ; `configuration.autolaunch` ; MP §1.6 | [V] | P1 |
| F-SET-03 | Sélection du profil persistant | Liste déroulante avec l'option « aucun ». | UI §1.8 | [V] | P0 |
| F-SET-04 | Langue | 20 locales (en-US par défaut). Le changement recharge les chaînes. | `SET_LANGUAGE` ; API `/configuration` (SET), `/resources/localized_packages` ; UI §2 | [V] | P1 |
| F-SET-05 | Revoir le tutoriel | Réinitialise les coach marks. | `#settings-show-tutorial-btn` ; `RESET_COACH_MARKS` | [V] | P2 |
| F-SET-06 | Support | Outil d'appairage, mise à jour du récepteur, lien vers le manuel. | UI §1.8 | [V] | P1 |
| F-SET-07 | Journaux | Démarrer, collecter et arrêter les journaux, avec progression. | `CHECK_LOGGING_STATUS`, `UPDATE_LOGGING_ACTION` ; clés `ERROR_LOGGING_*` | [V] | P1 |
| F-SET-08 | À propos | Version, mentions, liens (EULA, confidentialité). | UI §1.8 ; clés `APPLICATION_SETTINGS_COPYRIGHT`, `…_EULA` | [V] | P1 |
| F-SET-09 | Mon matériel | Accès aux réglages globaux de chaque appareil. | `APPLICATION_SETTINGS_TAB_MY_GEAR` ; `SET_ACTIVE_GLOBAL_DEVICE` | [V] | P1 |
| F-SET-10 | Erreurs d'écriture des réglages | Permissions à corriger (essayer de corriger / ignorer) ; avertissement de chargement depuis une sauvegarde. | API `/settings/error` (SUBSCRIBE) ; clés `APPLICATION_SETTINGS_WRITE_*` ; table `snapshots` (MP §2.6) | [V] | P1 |
| F-SET-11 | Fenêtre sans cadre | Barre de titre personnalisée (réduire, agrandir, fermer). 1024×768 minimum ; position et taille mémorisées. | MP §1.4 ; IPC `MINIMIZE`, `MAXIMIZE`, `CLOSE_WINDOW` ; `window-state.json` | [V] | P0 |
| F-SET-12 | Préférences UI locales | Stockage clé-valeur côté front (menu actif, dialogues vus, affichage actif). | MP §2.1 (`frontend-store.json`) | [V] | P1 |
| F-SET-13 | Configuration globale | Objet de configuration lu, écrit et observé (langue, notifications, boutons inversés, mise en page…). | API `/configuration` (GET live `application.Configuration`, SET, SUBSCRIBE) ; DM §2.8 | [V] | P0 |
| F-SET-14 | Feature flags | Drapeaux de fonctionnalités de l'agent. | API `/feature_flags` (GET live) | [V] | P1 |

## 21. Compte Logitech

Dépend des services `accounts.logi.com`, `id.logi.com` et `svcs-aps.logitech.com`. **P2, hors
périmètre.**

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-ACC-01 | Connexion / déconnexion SSO | Connexion par navigateur (PKCE), gérée par le processus d'assistance SSO. | overlay `ACCOUNT` ; IPC `ACCOUNT_LOGIN/LOGOUT` ; API `/accounts/*` ; MP §1.1, §3.3 | [V] | P2 |
| F-ACC-02 | Création du profil communautaire | Nom d'utilisateur obligatoire, avatar (≤ 10 Mo, png, jpeg, gif ou bmp). | clés `PROFILE_SETUP_*` ; UI §5 | [V] | P2 |
| F-ACC-03 | Inscription marketing | Opt-in aux e-mails. | `ACCOUNT_SUBSCRIBE_TO_MARKETING_EMAILS`, `SET_PERSONALIZED_SUBSCRIPTION` | [V] | P2 |
| F-ACC-04 | Stockage chiffré du compte | Magasin `account` chiffré, clé dans le gestionnaire d'identifiants (keytar). | MP §2.1, §2.2 | [V] | P2 |

## 22. Onboarding, visites guidées et coach marks

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-ONG-01 | Écran de démarrage (splash) | Affiché tant que l'application n'est pas prête. | route `/splash` ; UI §1.1 | [V] | P0 |
| F-ONG-02 | Onboarding du premier lancement | Diapositives d'introduction (8 écrans) et choix de connexion. | route `/onboarding` ; clés `ONBOARDING_SCREEN_*` ; `SET_ONBOARDING_SHOWN` | [V] | P1 |
| F-ONG-03 | Opt-in e-mail | Étape d'inscription e-mail (pilote la route de démarrage). | `SET_EMAIL_OPT_IN_SHOWN`, `showEmailOptin` (UI §1.1) | [V] | P2 |
| F-ONG-04 | Présentation d'un nouvel appareil | Diaporama par appareil, avec bouton passer. | overlay `DEVICE_SPLASH_OVERLAY` ; clés `DEVICE_ONBOARDING_SLIDE_*` (139) | [V] | P2 |
| F-ONG-05 | Visites de fonctionnalités | Visites FKC et interrupteurs dynamiques. | route `/feature-onboarding` | [V] | P2 |
| F-ONG-06 | Coach marks | Bulles contextuelles ; état « vu » persisté (`seenCoachMarks`). | `SHOW_COACH_MARK`, `SET_COACH_MARK_SEEN` ; clés `COACH_MARKS_*`, `CONTEXTUAL_*` ; DM §2.8 | [V] | P1 |
| F-ONG-07 | Animations de transition d'onboarding | Animations d'intro et d'apparition du texte. | CSS `intro-*`, `text-show` | [V] | P2 |

## 23. Rapports de plantage et analytique

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-CRA-01 | Écran de plantage | Dialogue avec identifiant de référence copiable, boutons redémarrer et commentaire. | `#crash-handler-dialog` ; clés `CRASH_*` | [V] | P1 (version locale sans Sentry) |
| F-CRA-02 | Sentry (main et renderer) | Envoi des erreurs, conditionné par le statut de crash reporting. | MP §1.2, §1.8, §3.1 ; API `/crash_reporting/status` (GET live) | [V] | P2 |
| F-CRA-03 | Rapport d'erreur manuel | Dialogue d'envoi avec contexte et pièces jointes. | API `/crash_reporting/manual_event` ; clés `ERROR_LOGGING_REPORT*`, `…_ATTACHMENT*` | [V] | P2 |
| F-CRA-04 | Analytique (« scarif ») | Partage des données d'usage et journal d'erreurs. | onglet Analytique ; API `/scarif/{event,status}` ; MP §3.3, §6.2 | [V] | P2 |
| F-CRA-05 | Invite de notation | Overlay « notez votre expérience ». | overlay `ANALYTICS_USER_PROMPT_OVERLAY` ; clés `ANALYTICS_PROMPT_*` | [V] | P2 |
| F-CRA-06 | Lien de commentaires | Formulaire web de commentaires. | MP §3.2 (`logitechg.com/ghub_feedback`) | [V] | P2 |
| F-CRA-07 | Journal du renderer | Fichiers de log rotatifs (10 Mo). | IPC `LOG_TO_FILE` (MP §1.8) | [V] | P1 |

## 24. Liens profonds (deeplinks)

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-DLK-01 | Schéma `lghubapp://` | Enregistrement du protocole. Le lien est capté au lancement ou par une seconde instance. | MP §1.2, §1.3 ; IPC `DEEPLINK` | [V] | P2 (schéma propre à définir) |
| F-DLK-02 | Lien vers un appareil | `…/device/<deviceUnitId>` sélectionne l'appareil s'il est `ACTIVE` et ouvre `/device`. Pour une caméra, ouvre le menu WEBCAM. | UI §1.1 (`onDeepLinkReceived`) | [V] | P2 |
| F-DLK-03 | Instance unique | Une deuxième instance ramène la fenêtre au premier plan et lui transmet le lien. | MP §1.3 | [V] | P1 |

## 25. Zone de notification (tray) et cycle de vie

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-TRY-01 | Application de zone de notification | Processus de tray natif séparé (WinUI 3), lancé à l'ouverture de session avec `--minimized`. | MP §1.1, §1.6 | [V] | P1 |
| F-TRY-02 | Menu du tray | Connexions, audio, batterie, « plus », lancer, quitter. | clés `TRAY_MENU_*` (backend) ; routes `/system_tray/*` (MP §1.1) | [V] clés / [I] rendu | P1 |
| F-TRY-03 | Fermer ou quitter | Fermer la fenêtre quitte l'UI ; l'agent et le tray restent actifs. « Quitter » tue tout (`--killall`). | MP §1.6 | [V] | P1 |
| F-TRY-04 | Relance automatique de l'agent | L'UI reconnecte le WebSocket (1, 2, 4, 8 s, puis toutes les 16 s) et relance l'agent s'il est absent depuis plus de 60 s. | MP §1.7 | [V] | P0 |
| F-TRY-05 | Veille et reprise du système | En veille : WebSocket suspendu. À la reprise : reconnexion et rechargement complet du renderer. | MP §1.2 (`powerMonitor`) | [V] | P1 |

## 26. Transverse : localisation, accessibilité, chaînes

| ID | Fonctionnalité | Description | Preuves | État | Prio |
|---|---|---|---|---|---|
| F-X-01 | Chaînes servies par l'agent | Paquets de chaînes localisées, plus les paquets par appareil, avec placeholders `{UPPER_SNAKE}` et `{BRAND}`. | UI §2 ; API `/resources/localized_packages` | [V] | P1 |
| F-X-02 | Accessibilité | Libellés ARIA, navigation au clavier (Échap ferme les overlays, Entrée sur les icônes). | clés `ARIA_*` (40) ; UI §4 | [V] | P1 |
| F-X-03 | Échelle d'affichage | Variable `--multiplier` selon la densité de l'écran (DPI). | UI §3.6 | [V] | P1 |
| F-X-04 | Navigation latérale globale | Tiroir : Accueil, Jeux et applications, Communauté, Ressources (liens externes), Paramètres. | UI §1.2 | [V] | P0 (sans Communauté ni Ressources Logitech) |

---

## 27. Synthèse par priorité

Décompte automatique des lignes ci-dessus. Pour les lignes à double priorité (F-PRO-05, F-LGT-07,
F-ASG-09, F-CRA-01, F-DLK-01, F-X-04), c'est la première priorité citée qui est comptée.

| Domaine | P0 | P1 | P2 | Total |
|---|---|---|---|---|
| 1. Accueil et appareils | 4 | 5 | 5 | 14 |
| 2. Page appareil (structure commune) | 4 | 5 | 1 | 10 |
| 3. Profils et applications | 8 | 6 | 7 | 21 |
| 4. Assignations | 9 | 7 | 9 | 25 |
| 5. Macros | 9 | 7 | 2 | 18 |
| 6. Sensibilité (DPI), taux de rapport et réglage de surface | 7 | 3 | 7 | 17 |
| 7. LIGHTSYNC (éclairage) | 4 | 11 | 10 | 25 |
| 8. Mémoire intégrée (onboard) | 6 | 5 | 1 | 12 |
| 9. Audio (casques, haut-parleurs, écouteurs) | 0 | 0 | 13 | 13 |
| 10. Webcam (StreamCam) | 7 | 6 | 5 | 18 |
| 11. Micros (Blue / Yeti) | 0 | 0 | 7 | 7 |
| 12. Volants, pédaliers et axes HID | 0 | 0 | 7 | 7 |
| 13. Batterie, veille et alimentation | 0 | 3 | 5 | 8 |
| 14. Appairage, LIGHTSPEED et récepteurs | 1 | 4 | 4 | 9 |
| 15. Mises à jour logicielles et firmware (DFU) | 0 | 0 | 9 | 9 |
| 16. Scripts Lua | 0 | 4 | 1 | 5 |
| 17. Communauté et partage | 0 | 0 | 5 | 5 |
| 18. Intégrations et applets | 0 | 0 | 7 | 7 |
| 19. Notifications | 3 | 5 | 1 | 9 |
| 20. Paramètres de l'application | 4 | 9 | 1 | 14 |
| 21. Compte Logitech | 0 | 0 | 4 | 4 |
| 22. Onboarding, visites guidées et coach marks | 1 | 2 | 4 | 7 |
| 23. Rapports de plantage et analytique | 0 | 2 | 5 | 7 |
| 24. Liens profonds (deeplinks) | 0 | 1 | 2 | 3 |
| 25. Zone de notification (tray) et cycle de vie | 1 | 4 | 0 | 5 |
| 26. Transverse : localisation, accessibilité, chaînes | 1 | 3 | 0 | 4 |
| **Total** | **69** | **92** | **122** | **283** |

---

## 28. Fonctionnalités dépendant des services cloud Logitech

Une application indépendante ne les reproduira pas telles quelles **[V]** (hôtes en MP §3).
L'alternative proposée est indiquée pour chacune.

| Service Logitech | Fonctionnalités concernées | Hôtes observés | Alternative Open G HUB |
|---|---|---|---|
| Compte et SSO | F-ACC-01…04, F-ONG-03 | `accounts.logi.com`, `id.logi.com`, `svcs-aps.logitech.com` | Aucune : pas de compte, profil local uniquement. |
| Communauté « lumen » | F-COM-01…05, partage d'effets et de presets DPI | `ghub.logitech.io` | Export et import de fichiers JSON (profil, macro, effet) à partager librement. |
| Pipeline de mises à jour et dépôts | F-UPD-01…09, F-PRO-06 (jaquettes), images d'appareils, `metadata.json` | `pipeline.logitech.io`, `updates.ghub.logitechg.com`, `2pipeline.s3.amazonaws.com` | Mises à jour via les releases du projet. Silhouettes vectorielles originales et positions de boutons propres. Lecture facultative d'une installation G HUB locale. |
| Firmware (DFU) | F-UPD-05, F-UPD-06, F-PAI-09 | dépôts `<modèle>_dfu` | Hors périmètre : renvoyer vers l'outil officiel. Aucun binaire Logitech redistribué. |
| Analytique et télémétrie | F-CRA-02…06 | `datapipeline.logitech.io`, `sentry.io`, `logitechg.com/ghub_feedback` | Aucune télémétrie. Journaux locaux et rapport de bogue manuel (GitHub). |
| Recommandation d'appareils | F-HOM-13 | `device-recommendation.logitech.com` | Supprimé. |
| Applets cloud | F-INT-03 (jeton Discord), F-INT-04 (Overwolf), F-INT-06 (LPS) | AWS API Gateway, `go.overwolf.com` | Supprimés au départ. Intégrations locales envisageables plus tard (obs-websocket, par exemple). |
| Crash chunks firmware | (diagnostic) | `chunks.memfault.com` | Supprimé. |
| Catalogue de jeux | F-PRO-05, F-PRO-21 | fichier `applications.json` livré | Détection propre des bibliothèques Steam, Epic et GOG à partir de leurs manifestes publics, sans réutiliser le fichier Logitech. |

## 29. Domaines non analysés ou incertains

| Domaine | Ce qui manque | Impact |
|---|---|---|
| Moteur de bascule automatique | Algorithme exact de l'agent : priorité entre plusieurs jeux ouverts, premier plan ou simple démarrage, délai, `SELECT_CLOSEST_APPLICATION`. Seuls des indices existent (WMI, `userPaths`). | P0 : comportement à spécifier nous-mêmes, puis à comparer en live. |
| Charges utiles des écritures | Les verbes et chemins sont connus, mais les formes exactes des SET sont souvent [I] : `/assignment`, `/card`, `/profile`, `/application`, `/onboard_profiles/*/profile`, `/lighting/*/state`. Aucune écriture n'a été capturée (captures en lecture seule). | P0 : capturer des SET réels avant de figer `ogh-protocol`. |
| Encodage HID++ des profils intégrés (0x8100 / 0x8101) | Format binaire des slots, taille mémoire du G502, macros embarquables. | P0 pour F-ONB-03 : s'appuyer sur la documentation publique HID++ et libratbag. |
| Sémantique des fonctionnalités persistantes | Fusion profil actif / verrous par domaine. | P1. |
| Profils unifiés / activités | `NO_SUCH_PATH` sur cette installation. Fonctionnalité future ou désactivée. | P2. |
| Éditeur Lua natif | Fenêtre Qt hors bundle Electron : non inspectée. | P1 : à concevoir. |
| OSD et tray | Rendus natifs : seules les clés de chaînes sont vues. | P1/P2. |
| Catalogue d'appareils | 43 fragments sur 51 sont chiffrés. Seuls 7 fichiers lisibles (70 modèles) ont été inventoriés. | Limité aux appareils lisibles et aux captures live. |
| Webcam : synchronisation et réglages pro | `WEBCAM_SYNC_*`, teinte et vibrance : pertinence pour la StreamCam inconnue. | P2. |
| Bunny hop, menu `LOW_POWER` | `LOW_POWER` n'a pas de composant dans le bundle ; BHOP n'a pas été testé sur le G502. | P2. |
| Interaction screen sampler | Éditeur de régions (react-draggable) non tracé en détail. | P2. |
| Volants, micros, casques | Pas de matériel, pas de capture live : inventaire construit à partir des chaînes et des chemins uniquement. | P2. |
| Codes d'erreur `NOT_CONNECTED`, `TIMEOUT`, `RUNTIME_ERROR` | Listés dans l'énumération des résultats, jamais observés en live. | P0 pour la robustesse : voir `user-flows.md` §16. |
| Règle Unicode des noms intégrés | Le littéral `/[\u0000 -ᾦ]+/` est ambigu (intention probable : limiter aux caractères que le firmware sait encoder). | P1 : définir notre propre règle (ASCII imprimable conseillé). |
