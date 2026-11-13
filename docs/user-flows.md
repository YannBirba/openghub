# Parcours utilisateurs : G HUB 2025.3 → Open G HUB

> Ce document décrit, étape par étape, les parcours principaux de G HUB tels qu'ils ont été
> observés, avec pour chacun ses états, ses appels à l'agent et ses erreurs, puis le comportement
> retenu pour Open G HUB.
> Sources : `docs/evidence/ui-renderer.md` (**UI §x**), `docs/evidence/main-process.md` (**MP §x**),
> `docs/api-reference.md` (**API**), `docs/data-model.md` (**DM §x**), `docs/features.md` (**F-xxx**).
> Légende : **[V]** vérifié (artefact ou live), **[I]** inféré, **[?]** inconnu.
>
> **Réserve importante [V]** : les captures live ont été faites en **lecture seule**. Pour chaque
> écriture, le chemin et le verbe sont vérifiés (table d'appels du bundle), mais la **forme de la
> charge utile** est déduite du modèle de données ; elle est notée [I] tant qu'aucun SET réel n'a
> été capturé.

## 0. Conventions

**Enveloppe WebSocket [V]** (ARCH §1, MP §7) : connexion à `ws://localhost:9010`, sous-protocole `json`.
- Requête : `{msg_id:"<compteur>", verb, path, payload?}`.
- Réponse : `{msgId, verb, path, result:{code}, payload}`.
- Verbes : `GET`, `SET`, `REMOVE`, `SUBSCRIBE`, `UNSUBSCRIBE`. L'agent pousse ses notifications
  avec le verbe `BROADCAST`.
- Codes de résultat : `SUCCESS`, `NO_SUCH_PATH`, `INVALID_ARG`, `NOT_FOUND`, `NOT_SUPPORTED`,
  `NOT_IMPLEMENTED`, `NOT_CONNECTED`, `TIMEOUT`, `RUNTIME_ERROR`, etc.
- `isBlocking:true` sur une requête affiche l'écran bloquant (`.screen-blocker`) jusqu'à la
  réponse (UI §4).

**Notation des étapes.** « UI » désigne l'interface (le renderer), « Agent » le service. `%(id)s`
est l'identifiant de session de l'appareil (`devNNNNNNNN`). Les actions Redux sont citées en
`MAJUSCULES` quand elles servent de preuve.

**Correspondance action → chemin.** Le bundle associe chaque saga à son chemin d'API (UI §6.2).
Quand une action ne fait que suggérer le chemin, la correspondance est notée [I].

---

## 1. UF-01 : premier lancement et onboarding

**Préconditions** : installation neuve (`configuration.onboardingShown=false` et coach marks
jamais vus) ; agent démarré.

```mermaid
stateDiagram-v2
    [*] --> Splash : lancement
    Splash --> Onboarding : app prête ET opt-in e-mail jamais montré
    Splash --> ReleaseNotes : app prête ET notes de version non lues
    Splash --> Home : app prête
    Onboarding --> Home : terminer / passer
    ReleaseNotes --> Home : continuer
```

| # | Étape | Effet / état | Appels API | Preuve |
|---|---|---|---|---|
| 1 | L'application se lance. La fenêtre sans cadre s'ouvre en 1024×768 (ou à la dernière géométrie connue). | Route `/splash`. | — | [V] UI §1.1, MP §1.4 |
| 2 | L'UI ouvre le WebSocket et envoie le lot de requêtes initial (liste `jte`). | Chargement des chaînes et des données de base. | `GET /resources/localized_packages {packages:["core/data/strings/common"]}` ; `GET /configuration` ; `SUBSCRIBE /devices/state/changed`, `/receivers/state/changed`, `/input/mstate/changed`, `/profiles/update`, `/settings/error`, `/dfu/progress`, `/updates/status`… | [V] UI §2, §6.2 |
| 3 | `applicationReady` devient vrai. | Routage de démarrage (fonction `Iot`). | — | [V] UI §1.1 |
| 4 | Si l'opt-in e-mail n'a jamais été montré : route `/onboarding` avec `{next:"/home"}`. | Diapositives d'introduction (8 écrans), connexion facultative. | `SET /configuration` (onboarding vu) [I] ; `SET_ONBOARDING_SHOWN`, `SET_EMAIL_OPT_IN_SHOWN` | [V] actions / [I] chemin |
| 5 | Sinon, si les notes de version ne sont pas lues : route `/release_notes`. | Notes de version, puis la page suivante. | `GET /resources/release_notes` ; `SET /resources/release_notes` (marquer comme lues) [I] | [V] UI §1.1 |
| 6 | Route `/home`. Les coach marks apparaissent sur les zones clés. | Bulles successives ; « vu » persisté. | `SET /configuration {seenCoachMarks}` [I] | [V] `SET_COACH_MARK_SEEN`, DM §2.8 |

**État résultant** : `onboardingShown=true` et notes de version marquées lues. L'accueil affiche
les appareils, ou l'état vide.

**Erreurs** :
- Agent injoignable pendant le splash : l'UI reste sur `/splash` et la reconnexion démarre
  (UF-02). [V]
- Notifications masquées pendant l'onboarding, sauf celles de classe `danger`. [V] UI §4

**Open G HUB [I]** : pas d'opt-in e-mail ni de connexion. Trois écrans d'introduction au plus
(appareils, profils, bascule automatique), puis l'accueil. Notes de version locales lues depuis le
binaire. Le splash est une animation `Presence` avec un fondu de 200 ms.

---

## 2. UF-02 : connexion à l'agent, perte et reconnexion

**Préconditions** : UI lancée.

```mermaid
stateDiagram-v2
    [*] --> Connexion
    Connexion --> Connecté : WS ouvert + requêtes initiales OK
    Connecté --> Déconnecté : fermeture WS / erreur
    Déconnecté --> Reconnexion : backoff 1,2,4,8 s puis 16 s
    Reconnexion --> Connecté : succès → resynchronisation complète
    Reconnexion --> RelanceAgent : agent absent > 60 s
    RelanceAgent --> Reconnexion
    Connecté --> Suspendu : veille OS
    Suspendu --> Connexion : reprise → rechargement renderer
```

| # | Étape | Effet / état | Appels / mécanisme | Preuve |
|---|---|---|---|---|
| 1 | Ouverture du WebSocket du renderer (port 9010 codé en dur, reconnexion automatique). | `BACKEND_CONNECTION_CHANGE {connected:true}`. | `ws://localhost:9010` | [V] MP §1.7, UI §6.1 |
| 2 | Le processus principal ouvre son propre WebSocket. | Abonnement aux notifications système et au redémarrage pour mise à jour ; lecture des feature flags et du statut de crash reporting. | `SUBSCRIBE /notifications`, `/updates/frontend_restart_incoming` ; `GET /feature_flags`, `/crash_reporting/status`, `/updates/pipeline/info`, `/updates/channel` | [V] MP §1.7 |
| 3 | Perte de connexion (agent tué, plantage). | L'UI reçoit `BACKEND_CONNECTION_CHANGE {connected:false}` et affiche une notification critique : l'application va redémarrer. | clé `APPLICATION_ERROR_WEBSOCKET_CONNECTION_NOTIFICATION` | [V] UI §1.9 |
| 4 | Le processus principal retente : 1, 2, 4, 8 s, puis toutes les 16 s. | — | — | [V] MP §1.7 |
| 5 | Agent absent depuis plus de 60 s, sans `backend_restart_disabled` : le main relance `lghub_agent.exe` détaché. | — | `find-process` puis `spawn` | [V] MP §1.7 |
| 6 | Reconnexion. | Comportement exact de resynchronisation du renderer non tracé ; probablement un nouveau lot de requêtes initiales. | — | [?] |
| 7 | Mise en veille de l'OS : WS « suspendu » ; à la reprise : reconnexion et `webContents.reload()`. | Rechargement complet de l'UI. | `powerMonitor` | [V] MP §1.2 |
| 8 | Événement Sentry « backend déconnecté », limité à un envoi par jour. | — | clé de stockage `backendConnectionEventSentToday` | [V] MP §2.1 |

**État résultant** : connexion rétablie, l'état Redux se recharge depuis l'agent. [I]

**Open G HUB [I]** :
- **Écran de reconnexion** dédié : un voile sur la vue courante (pas un changement de route), avec
  spinner, compte à rebours de la prochaine tentative, bouton « réessayer maintenant » et, en mode
  `--agent-only`, bouton « relancer l'agent ». Les contrôles d'édition sont désactivés : aucune
  écriture n'est mise en file d'attente.
- Après reconnexion : nouveau `GET` de `/devices/list`, `/profiles`, `/profile/active` et
  `/configuration`, puis nouvel abonnement à tous les `SUBSCRIBE`. Les brouillons locaux (macro
  en cours d'édition) sont conservés.
- En mode intégré au processus (agent dans un thread), la perte ne peut venir que d'un panic :
  l'agent est relancé automatiquement et l'événement est journalisé localement, sans Sentry.

---

## 3. UF-03 : connexion d'un appareil (hotplug)

**Préconditions** : agent connecté ; l'appareil est branché ou se réveille.

```mermaid
stateDiagram-v2
    [*] --> ABSENT
    ABSENT --> PRESENT : branché / détecté
    PRESENT --> PENDING
    PENDING --> LOADING_RESOURCES : dépôt / images manquants
    LOADING_RESOURCES --> INITIALIZING
    PENDING --> INITIALIZING
    INITIALIZING --> ACTIVE
    INITIALIZING --> REQUIRES_UPDATE : firmware obligatoire
    PRESENT --> BLOCKED : pilote bloqué
    ACTIVE --> NOT_CONNECTED : veille / hors tension (sans fil)
    NOT_CONNECTED --> ACTIVE : réveil
    ACTIVE --> ABSENT : débranché
```

L'ordre exact des transitions intermédiaires est **[I]** ; la liste des états est **[V]** (UI §1.4).

| # | Étape | Effet / état | Appels API | Preuve |
|---|---|---|---|---|
| 1 | L'agent détecte l'appareil (HID ou UVC). | Diffusion d'un changement d'état. | `BROADCAST /devices/state/changed` | [V] |
| 2 | L'UI met à jour la liste et la carte affiche le libellé de l'état. | Carte « en connexion », « initialisation », etc. | `GET /devices/list` (`Info.List`) [V] ; `GET /devices/resources` [V] | [V] UI §1.4 |
| 3 | Nouveau modèle : l'UI redemande les chaînes avec le paquet de l'appareil. | Libellés propres à l'appareil disponibles. | `GET /resources/localized_packages` (avec `device.getStringPackage()`) | [V] UI §2 |
| 4 | Première connexion : diaporama de présentation, si `presentSplashScreen` est vrai (faux pour le G502 HERO et la StreamCam). | Overlay `DEVICE_SPLASH_OVERLAY`. | — | [V] capability live |
| 5 | Le firmware est requis (`REQUIRES_UPDATE`) : notification DFU obligatoire. | Bloque l'usage jusqu'à la mise à jour. | `GET /dfu/info`, `SUBSCRIBE /dfu/progress` | [V] |
| 6 | `ACTIVE` : carte cliquable ; profil actif appliqué à l'appareil par l'agent. | — | `GET /profile/active` | [V] / [I] application |
| 7 | Débranchement : la carte disparaît (`ABSENT`) ou passe en `NOT_CONNECTED` avec une infobulle invitant à réveiller l'appareil. | Si la page de cet appareil était ouverte, retour à l'accueil (UF-16). | `BROADCAST /devices/state/changed` | [V] |

**Erreurs** : `BLOCKED`, pilote bloqué (lien de déblocage → `SET /devices/%(id)s/blocker/resolve`) [V] ;
ressources introuvables (dépôt absent, hors ligne) : l'état reste bloqué sur
`LOADING_RESOURCES` [I].

**Open G HUB [I]** : mêmes états, exposés dans `ogh-protocol`. `LOADING_RESOURCES` correspond au
chargement de la silhouette vectorielle et du plan de boutons (ressources embarquées). Aucun
téléchargement. Une nouvelle carte entre avec `Presence` (fondu et montée de 8 px) ; une carte
retirée sort en fondu. Les cartes s'animent en `Stagger` au premier affichage.

---

## 4. UF-04 : sélection d'un appareil → panneau d'outils

**Préconditions** : l'appareil est `ACTIVE`.

| # | Étape | Effet / état | Appels API | Preuve |
|---|---|---|---|---|
| 1 | Clic (ou Entrée) sur la carte. | `SET_ACTIVE_DEVICE` ; route `/device`. | — | [V] |
| 2 | Le menu d'outils se construit à partir des capacités (fonction `VQ`). | G502 : DPI, Assignations, LIGHTSYNC (et BHOP si pris en charge). StreamCam : Webcam, Micro. | — | [V] UI §1.5 |
| 3 | Restauration du dernier menu ouvert pour ce modèle (`activeDeviceMenu-<model>`), sinon le premier. | Panneau affiché à côté du canvas. | stockage front | [V] |
| 4 | Chargement des données du panneau. | Souris : capacités DPI et taux de rapport ; mode intégré ; état de l'éclairage. Caméra : réglages UVC. | `GET /mouse/%(id)s/info`, `GET /onboard_profiles/%(id)s/onboard_mode`, `GET /lighting/%(id)s/state`, `GET /cards`, `GET /profiles` ; caméra : `GET /uvc/%(id)s/deep/settings`, `/uvc/%(id)s/global/settings` | [V] chemins live / [I] séquence exacte |
| 5 | Changement d'outil via l'icône. | `SET_ACTIVE_DEVICE_MENU` ; nom de page analytique `device-config-<menu>`. | — | [V] |
| 6 | Retour (bouton, Échap ou bouton « précédent » de la souris). | Retour à `/home`. | IPC `BACK` | [V] MP §1.4 |

**Erreurs** : appareil absent ou `NOT_CONNECTED` → redirection vers `/home` [V] (UI §1.1). Un
chemin `NO_SUCH_PATH` signale une fonctionnalité absente : le contrôle correspondant n'est pas
affiché [I].

**Open G HUB [I]** : la carte sélectionnée se transforme en canvas de l'appareil (transition
partagée en `spring`, réponse 380 ms, amortissement 0,8). Le panneau entre par la droite avec
`Presence`. Le menu actif est mémorisé par modèle dans `ogh-store`.

---

## 5. UF-05 : assigner une commande à un bouton (et G-Shift)

**Préconditions** : appareil `ACTIVE` ; un profil sélectionné dans l'en-tête (profil actif ou
profil en cours d'édition) ; panneau Assignations ouvert.

| # | Étape | Effet / état | Appels API | Preuve |
|---|---|---|---|---|
| 1 | Choix d'un onglet (COMMANDS, KEYS, ACTIONS, MACROS, SYSTEM) et recherche éventuelle. | Liste de cards filtrée. | `GET /cards` (filtré) ; `SET_SEARCH_FILTER` | [V] |
| 2 | Début du glisser sur une card. | `SET_DRAG_CARD` ; curseur « grab ». Les pastilles compatibles sont mises en évidence. | — | [V] UI §4, §3.7 |
| 3 | Survol d'une pastille de slot. | `SET_ACTIVE_DEVICE_DRAGOVER_SLOT_MARKER` : état « cible de dépôt ». | — | [V] |
| 4 | Dépôt. | Écriture de l'assignation `{slotId, cardId}` dans le profil. | `SET /assignment` [V chemin] (`{profileId, slotId, cardId}` [I]) ; ou `SET /card` puis `/assignment` pour une card nouvelle | [V] / [I] |
| 5 | L'agent confirme et diffuse. | Libellé de la pastille mis à jour. L'appareil est reprogrammé (remappage HID++ `1B04`) ou l'émulation logicielle prend le relais. | `BROADCAST /profiles/update`, `/cards/updated` | [V] chemins / [I] mécanisme |
| 6 | **G-Shift** : bascule de la vue sur la couche G-Shift. | Les pastilles affichent les slots `…_shifted`. | — | [V] slots ; [I] contrôle (`DEVICE_ASSIGNMENTS_TOGGLE*`) |
| 7 | Assigner la card G-Shift (TT=09) à un bouton. | Si G-Shift est déjà assigné ailleurs : confirmation, puis l'ancien emplacement est désactivé. | `SET /assignment` ; `GET/SET /gshift` | [V] UI §5 |
| 8 | Désassigner : menu de la pastille → retirer. | Slot vide. Pour le **clic principal**, un avertissement avec retour arrière s'affiche. | `REMOVE_ASSIGNMENT` → `SET /assignment` [I] | [V] UI §4 |

**Alternative [I]** : clic sur la pastille (sélection), puis clic sur la card. `SET_ACTIVE_DEVICE_SELECTED_SLOT_MARKER`
existe [V] ; l'usage exact n'est pas tracé.

**État résultant** : `profile.assignments[]` contient `{slotId, cardId}`. Le bouton physique
exécute la nouvelle action quand le profil est actif.

**Erreurs** :
- Card non assignable à la molette : dépôt refusé, avec infobulle d'explication. [V]
- Clavier FKC au maximum de déclencheurs : message de limite. [V]
- Mode intégré actif : l'édition vise le slot intégré (`/onboard_profiles/%(id)s/edit_profile`). [I]
- Échec `INVALID_ARG` ou `RUNTIME_ERROR` : voir UF-16.

**Open G HUB [I]** : glisser-déposer GPUI (`on_drag` / `on_drop`). Une pastille cible grossit en
`spring` (échelle 1,0 → 1,15, réponse 220 ms, amortissement 0,6). Le dépôt fait une mise à jour
optimiste avec retour arrière en cas d'erreur, plus une notification d'annulation pendant 5 s.
L'écriture passe par la même API `SET /assignment`.

---

## 6. UF-06 : créer ou éditer une macro

**Préconditions** : une application sélectionnée (les macros sont rattachées à une application) ;
panneau Assignations, onglet MACROS, ou onglet MACROS du gestionnaire d'applications.

| # | Étape | Effet / état | Appels API | Preuve |
|---|---|---|---|---|
| 1 | « Créer une nouvelle macro ». | Overlay `MACRO_EDITOR` ; `EDIT_MACRO`. | — | [V] |
| 2 | Saisie du nom, puis choix du type : sans répétition, répéter tant que maintenu, bascule, séquence. | Une séquence affiche trois pistes (appui, maintien, relâchement). | — | [V] UI §1.7 |
| 3a | Enregistrer des frappes. | Indicateur d'enregistrement clignotant. Les événements s'ajoutent à la piste. | `SET /input_tracker/options`, `SET /input_tracker/start`, `SUBSCRIBE /input_tracker/events` puis `SET /input_tracker/stop`, `UNSUBSCRIBE /input_tracker/events` | [V] |
| 3b | Ajouter une étape : texte (≤ 150 caractères), délai, lancement d'application, commande système… | Nouvelle étape dans la piste. | — | [V] |
| 4 | Options : délai standard (50 ms) ou délais enregistrés ; affichage appui/relâchement ; couleur. | — | `USE_DEFAULT_DELAY`, `SET_DEFAULT_DELAY` | [V] |
| 5 | Enregistrer. | Validation par l'agent. | `GET /macros/validate` → `MACRO_VALIDATION_STATUS` | [V] |
| 6 | Validation réussie : la card `MACRO_PLAYBACK` est créée ou mise à jour. | Macro visible dans l'onglet MACROS. | `SET /card` [V chemin / I charge utile] ; `BROADCAST /cards/updated` | [V] / [I] |
| 7 | Glisser la macro sur un bouton (UF-05). | — | `SET /assignment` | [V] |

**Erreurs** :
- Codes de validation : relâchement avant appui, appui sans relâchement (clavier ou souris),
  affichés par étape. L'utilisateur corrige, ou l'enregistrement est refusé ([I] pour le
  caractère bloquant). [V] codes
- Quitter avec des changements non enregistrés : dialogue « enregistrer les changements ? ». [V]
- Passage du mode avancé au mode simple : avertissement de perte. [V]
- Appareil débranché pendant l'enregistrement : [?]. Open G HUB arrête l'enregistrement et garde
  les événements déjà capturés.

**Open G HUB [I]** : éditeur dans une `Sheet` ou un overlay plein panneau. Pistes en
`VirtualList`. Enregistrement via `ogh-input` (crochet clavier et souris), délais horodatés, puis
validation locale (`ogh-model`) avec les mêmes codes, exposée en `GET /macros/validate`.

---

## 7. UF-07 : régler la sensibilité (DPI) et le taux de rapport

**Préconditions** : souris `ACTIVE` (G502 HERO) ; panneau DPI ouvert.

| # | Étape | Effet / état | Appels API | Preuve |
|---|---|---|---|---|
| 1 | Ouverture du panneau. | Lecture des bornes (G502 : 100–25600, pas 50) et de la table courante. | `GET /mouse/%(id)s/info` ; card `MOUSE_SETTINGS` du slot `g502hero_mouse_settings` | [V] live |
| 2 | Clic sur la piste. | Ajout d'un niveau à la valeur cliquée, arrondie au pas. Au-delà de 5 niveaux, avertissement (`TOGGLE_DPI_LIMIT_ERROR`). | — | [V] UI §4, §5 |
| 3 | Glisser un marqueur. | Valeur bornée à [min, max] et arrondie au pas ; niveaux triés par ordre croissant. | — | [V] tri / [I] arrondi |
| 4 | Glisser un marqueur hors de la piste. | Suppression du niveau. Nombre minimal de niveaux non tracé : [?]. Open G HUB impose au moins 1. | — | [V] |
| 5 | Clic sur un marqueur. | Le niveau devient actif. | — | [V] |
| 6 | Définir le niveau par défaut (forme distincte) et le niveau DPI Shift (« utiliser le niveau courant »). | Sans bouton DPI Shift assigné, un avertissement s'affiche. | — | [V] |
| 7 | Saisie numérique. | Champ de 5 chiffres au plus, chiffres seulement, validé à la perte du focus ou rétabli. | — | [V] UI §4 |
| 8 | Taux de rapport : liste déroulante (1000, 500, 250, 125). | — | `SET_MOUSE_REPORT_RATE` | [V] |
| 9 | Écriture. | Mise à jour de la card `MOUSE_SETTINGS` (`dpiTable{levels, defaultDpi, shiftDpi, activeDpi}`, `reportRate`) ; l'agent applique (HID++ `2201`, `8060`). | `SET_MOUSE_DPI_TABLE` → `SET /card` [I] ; `GET/SUBSCRIBE /mouse/%(id)s/dpi_shift` [V] | [V] / [I] |
| 10 | Verrou de sensibilité (fonctionnalité persistante). | Le DPI reste celui-ci quel que soit le profil. | `SET /profiles/persistent_features` | [V] clés `PERSISTENT_SENSITIVITY_*` |

**Erreurs** : valeur hors bornes (bornée côté UI) ; taux désactivé en Bluetooth ou en mode
Endurance ; mode intégré : l'écriture vise le slot (UF-12) ; `NO_SUCH_PATH` sur
`/wireless/%(id)s/report_rate` pour le G502 (pas de contrôle sans fil). [V]

**Open G HUB [I]** : curseur multi-poignées propre (le `Slider` de gpui-kit ne gère que 1 ou
2 poignées ; voir `ui-components.md`). Marqueurs en `spring` (réponse 260 ms, amortissement
0,75). Envoi limité à un toutes les 50 ms pendant le glisser, puis écriture définitive au
relâchement (équivalent de `noEventsTillMouseUp`).

---

## 8. UF-08 : modifier l'éclairage (effet, couleur, vitesse, synchronisation)

**Préconditions** : appareil RVB `ACTIVE` ; panneau LIGHTSYNC ouvert.

| # | Étape | Effet / état | Appels API | Preuve |
|---|---|---|---|---|
| 1 | Ouverture du panneau. | Zones de l'appareil (G502 : primaire et logo) et état courant. | `GET /lighting/%(id)s/state` (`lighting_support.Slots`) ; capability `lightingSupport.zones` | [V] live |
| 2 | Sélection d'une zone (sur le canvas ou dans la liste). | Effets proposés selon `supportedEffects` de la zone (G502 : OFF, FIXED, CYCLE, BREATHING). | — | [V] |
| 3 | Choix de l'effet. | Paramètres affichés : couleur (FIXED, BREATHING), période 1000–20000 ms (CYCLE, BREATHING), luminosité 1–100 %. | — | [V] UI §5 |
| 4 | Couleur : sélecteur et palettes. | Aperçu immédiat sur le canvas et, pendant le réglage, sur l'appareil [I]. | `GET /lighting/palette/{gsignature,vibrant,pastel,mono,custom}` ; `SET /lighting/palette/custom` (ajout à la palette) | [V] |
| 5 | Vitesse : curseur inversé (la droite est plus rapide). | — | — | [V] `isInverted` |
| 6 | Écriture. | Card `FIRMWARE_LIGHTING_SETTINGS` au slot `g502hero_lighting_setting_firmware`. | `SET /card` + `SET /assignment` [I] ; ou `SET /lighting/%(id)s/state` [V chemin, I usage] | [V] / [I] |
| 7 | Synchronisation LIGHTSYNC : effet du profil (`syncLightingCard`) appliqué à tous les appareils compatibles. Indicateur de synchronisation en overlay. | — | `SET_LIGHTING_SYNC_OVERLAY` ; card `SYNC_LIGHTING_SETTINGS` | [V] |
| 8 | Luminosité globale de l'appareil. | — | `SET /lighting/%(id)s/brightness` | [V] |

**Erreurs** :
- Effet non pris en charge par la zone : il n'est pas proposé. [V]
- Jeux autorisés à piloter l'éclairage (LED SDK) : l'effet du profil peut être écrasé. [I]
- Windows Dynamic Lighting actif : réglages désactivés, avec dialogue d'explication. [V]
- Mode intégré : effet écrit dans le slot ; un effet trop volumineux donne une erreur. [V]

**Open G HUB [I]** : aperçu animé sur la silhouette (respiration et cycle calculés en GPUI à la
même fréquence que l'appareil). `ColorPicker` de gpui-kit plus une zone saturation/valeur maison,
et palettes en `Swatch`. Écriture limitée à 20 Hz pendant le glisser, définitive au relâchement.

---

## 9. UF-09 : créer un profil pour un jeu

**Préconditions** : agent connecté.

| # | Étape | Effet / état | Appels API | Preuve |
|---|---|---|---|---|
| 1 | Ouvrir « Jeux et applications » (navigation latérale, ou « gérer les profils » dans l'en-tête). | Overlay `APPLICATIONS_OVERLAY`, onglet « Toutes ». | `GET /applications` | [V] |
| 2a | « Scanner maintenant ». | Bouton en état « scan en cours… ». Les jeux détectés apparaissent. | `SET /applications/scan` ; `BROADCAST /applications` | [V] |
| 2b | « Ajouter un jeu ou une application » → choix de l'exécutable dans le dialogue du système. | Application personnalisée créée (`isCustom:true`, `userPaths:[exe]`, nom tiré de l'exécutable). | IPC `OPEN_DIALOG` ; `SET_CUSTOM_APPLICATION` → `SET /application` [V chemin / I charge utile] | [V] / [I] |
| 3 | Sélection de l'application → onglet PROFILES. | Le profil par défaut existe : son `id` est celui de l'application. | `GET /profiles` | [V] DM §2.2 |
| 4 | « Ajouter un profil ». | Overlay `PROFILE_CREATION_OVERLAY`, nom par défaut (`PROFILE_NAME_NEW`), 64 caractères au plus. | `ADD_PROFILE` → `SET /profile` [I] | [V] |
| 5 | Menu contextuel du profil : renommer, copier, définir par défaut, rendre persistant, script Lua, désactiver, supprimer. | — | `EDIT_PROFILE` / `DELETE_PROFILE` → `SET` / `REMOVE /profile` | [V] |
| 6 | Sélection du profil dans l'en-tête, puis édition (UF-05, UF-07, UF-08). | Les modifications visent ce profil. | — | [V] |
| 7 | Réglages de l'application (onglet SETTINGS) : chemins surveillés, désactivation. | — | `SET /application`, `SET /application/disable` | [V] |

**État résultant** : application avec `userPaths`, au moins un profil `activeForApplication`.

**Erreurs** :
- Nom vide : [?] (G HUB valide à la perte du focus ou sur Entrée). Open G HUB refuse un nom vide.
- Nom de plus de 64 caractères : saisie bloquée. [V]
- Suppression d'une application : confirmation, car ses profils et macros deviennent
  inaccessibles. [V]
- Exécutable déjà associé à une autre application : [?]. Open G HUB l'interdit et propose
  d'ouvrir l'application existante.

**Open G HUB [I]** : le scan s'appuie sur les manifestes Steam (`libraryfolders.vdf`,
`appmanifest_*.acf`), Epic (`*.item`) et GOG (registre). Le catalogue Logitech n'est pas utilisé.

---

## 10. UF-10 : bascule automatique quand le jeu démarre

**Préconditions** : application non désactivée, avec au moins un chemin surveillé ; **aucun
profil persistant** ; appareil en mode logiciel, pas intégré.

```mermaid
sequenceDiagram
    participant OS
    participant Agent
    participant UI
    participant Device
    OS->>Agent: création de processus (WMI) / premier plan
    Agent->>Agent: correspondance exe ↔ userPaths → application
    Agent->>Agent: profil activeForApplication
    Agent->>Device: applique assignations, DPI, éclairage
    Agent-->>UI: BROADCAST /profile/active {id}
    UI->>UI: en-tête mis à jour + notification « profil actif »
    OS->>Agent: fin du processus
    Agent->>Device: retour au profil Bureau
    Agent-->>UI: BROADCAST /profile/active
```

| # | Étape | Preuve |
|---|---|---|
| 1 | Détection du processus : requête WMI `__InstanceCreationEvent … Win32_Process` (interrogation toutes les 10 s). | [V] chaîne de l'agent / [I] usage exact |
| 2 | Correspondance avec `userPaths`, mise à jour de `processId` et de `lastRunTime` de l'application. | [V] champs / [I] logique |
| 3 | Activation du profil `activeForApplication` et diffusion de `/profile/active`. | [V] chemin / [I] déclencheur |
| 4 | Notification d'activation (avec confirmation éventuelle). | [V] clés `PROFILE_ACTIVATED_*` |
| 5 | À la fin du processus (ou à la perte du premier plan [?]), retour au profil de l'application Bureau. | [I] |

**Erreurs et cas limites** : plusieurs jeux surveillés en même temps → [?] (le dernier lancé ou
celui au premier plan) ; application désactivée → pas de bascule [V] ; profil persistant défini →
pas de bascule [V] ; mode intégré → l'appareil garde son slot [I].

**Open G HUB [I]** : `ogh-input` suit **la fenêtre au premier plan** (`SetWinEventHook
EVENT_SYSTEM_FOREGROUND`), avec repli par interrogation toutes les 1 s. Règle documentée : le
dernier jeu passé au premier plan l'emporte ; le profil reste actif 2 s après la perte du premier
plan, pour éviter les bascules dues aux alt-tab.

---

## 11. UF-11 : profil persistant et fonctionnalités verrouillées

**Préconditions** : au moins un profil.

| # | Étape | Effet / état | Appels API | Preuve |
|---|---|---|---|---|
| 1a | Paramètres → Général → Profil persistant → choix d'un profil. | Profil appliqué partout ; bascule automatique désactivée. | `SET /profile/persistent {id}` | [V] |
| 1b | Ou menu contextuel du profil → « rendre persistant ». | Idem. | `SET_PERSISTENT_PROFILE` | [V] |
| 2 | L'en-tête affiche un badge de verrou sur le sélecteur. | — | clés `PROFILE_SELECTOR_PERSISTENT`, `PROFILE_SELECTOR_LOCKED` | [V] |
| 3 | Retrait : choisir « aucun ». | Bascule automatique rétablie. | `REMOVE /profile/persistent` | [V] |
| 4 | Verrou par fonctionnalité : cadenas dans un panneau (DPI, éclairage, assignations…). | La fonctionnalité verrouillée garde sa configuration pour tous les profils. | `SET` / `REMOVE /profiles/persistent_features` ; `VALIDATE_PERSISTENT_FEATURES` | [V] |

**Erreurs** : suppression du profil persistant → retour à « aucun » [I].

---

## 12. UF-12 : mémoire intégrée

**Préconditions** : souris avec `supportsOnboardMode` (G502 HERO, 5 slots).

| # | Étape | Effet / état | Appels API | Preuve |
|---|---|---|---|---|
| 1 | Réglages de l'appareil (icône engrenage) → bascule « mode mémoire intégrée ». | Dialogue d'explication, sauf si « ne plus afficher » a été coché. | `SET /onboard_profiles/%(id)s/onboard_mode` ; `SUBSCRIBE` idem | [V] |
| 2 | Mode actif : le sélecteur de l'en-tête liste les slots ; les panneaux non pris en charge affichent « non disponible en mode intégré ». | — | `GET /onboard_profiles/%(id)s/profiles` (`ProfileDirectory`) | [V] |
| 3 | Ouvrir le gestionnaire de mémoire intégrée. | Overlay `ONBOARD_OVERLAY` : slots, noms, état, pourcentage utilisé. | — | [V] |
| 4 | Slot X → « remplacer par un profil » → choix d'un profil logiciel. | Écriture du slot (DPI, boutons, éclairage, G-Shift) ; indicateur de sauvegarde. | `SET /onboard_profiles/%(id)s/profile` [V chemin / I charge utile] ; `UPDATE_ONBOARD_SAVING_STATUS` | [V] / [I] |
| 5 | Activer le slot. | — | `SET /onboard_profiles/%(id)s/active_profile` | [V] |
| 6 | Renommer, activer ou désactiver, restaurer le slot ou tous les slots. | — | `SET …/edit_profile`, `…/enable_profile`, `…/disable_profile`, `…/restore_default_profile`, `…/restore_defaults` | [V] |
| 7 | Désactiver le mode intégré. | Retour au pilotage logiciel et au profil actif. | `SET …/onboard_mode` | [V] |

**Erreurs** : effet trop volumineux ; mémoire pleine → défragmentation proposée [V] ; nom vide ou
caractères refusés [V] ; débranchement pendant l'écriture → [?]. Open G HUB vérifie l'écriture
par relecture et signale l'erreur avec une action « réessayer ».

**Open G HUB [I]** : implémentation HID++ `8100` / `8101` d'après la documentation publique
(libratbag). Slots affichés en `List` avec une jauge `Progress` d'occupation.

---

## 13. UF-13 : webcam (StreamCam)

**Préconditions** : StreamCam `ACTIVE` ; caméra non utilisée en exclusivité par une autre
application.

| # | Étape | Effet / état | Appels API | Preuve |
|---|---|---|---|---|
| 1 | Sélection de la StreamCam : menu WEBCAM (lien profond possible). | Aperçu vidéo (`getUserMedia`, identifiant associé par HMAC). | `GET /uvc/%(id)s/deep/settings`, `GET /uvc/%(id)s/global/settings` ; IPC `READ_DEVICE_SALT`, `GET_HMAC` | [V] |
| 2 | Choix d'un preset (STREAMING, VIDEO_CALL ou personnalisé). | Application des cards de preset aux slots de l'instance. | `SET /assignment` (slots `CAMERA.streamcam.<n>.<unit>:*_SETTINGS`) [I] | [V] slots |
| 3 | Recadrage : zoom 100–400 ; panoramique et inclinaison ±72000 (pas 3600). | Aperçu mis à jour. Panoramique et inclinaison inactifs au zoom minimal (`hasPanAndTiltOnMinZoom:false`). | `SET /card` (`CROP_SETTINGS`) [I] | [V] plages |
| 4 | Exposition auto ou manuelle (10 crans), gain (16 crans), HDR, priorité. | — | card `EXPOSURE_SETTINGS` [I] | [V] plages |
| 5 | Image : luminosité, contraste, saturation, netteté (0–255) ; balance des blancs 2000–7500 auto ou manuelle ; mise au point 0–255 auto ou manuelle. | — | cards `IMAGE_SETTINGS`, `FOCUS_SETTINGS` [I] | [V] plages |
| 6 | Anti-scintillement 50/60 Hz, stabilisation, champ de vision 78/90°, micro mono ou stéréo. | — | `/uvc/%(id)s/deep/settings` ; card `WEBCAM_MICROPHONE_SETTINGS` | [V] |
| 7 | Créer un preset personnalisé (nom), le renommer, le dupliquer, le supprimer (confirmation) ou le réinitialiser. | — | `SET /card`, `REMOVE` [I] | [V] clés |

**Erreurs** : caméra utilisée ailleurs (`webcam_in_use`, `WEBCAM_ERROR_*`) → aperçu indisponible,
réglages toujours modifiables [I] ; redémarrage UVC (`SET_UVC_REBOOTING_DEVICE_ID`) → état « en
redémarrage » [V] ; contrôle hors plage → borné à la plage déclarée [I].

**Open G HUB [I]** : contrôle UVC natif (Media Foundation `IAMCameraControl` / `IAMVideoProcAmp`
sous Windows, V4L2 sous Linux) dans `ogh-hid` ou un futur `ogh-uvc`. Aperçu par capture native
rendue dans une texture GPUI ; si l'aperçu est impossible, l'UI affiche « aperçu indisponible »
et les réglages restent actifs.

---

## 14. UF-14 : paramètres de l'application

| # | Étape | Appels API | Preuve |
|---|---|---|---|
| 1 | Navigation latérale → Paramètres (`/settings`), onglet mémorisé. | `SET_SETTINGS_TAB` | [V] |
| 2 | Extinction de l'éclairage après inactivité. | `SET /lighting/turn_off_for_inactivity` | [V] |
| 3 | Autoriser les jeux à piloter l'éclairage. | `SET /integration_manager/settings/led_sdk_enabled` | [V] |
| 4 | Démarrer avec la session. | `SET_AUTOLAUNCH` → `SET /configuration {autolaunch}` [I] | [V] action |
| 5 | Notifications du bureau ; recommandations. | `SET /notifications/config` ; `SET_RECOMMENDATION_STATUS` | [V] |
| 6 | Profil persistant (UF-11). | `/profile/persistent` | [V] |
| 7 | Langue : écriture de la configuration, puis rechargement des chaînes, des notes de version et des infos DFU. | `SET /configuration {…, language}` → `GET /resources/localized_packages`, `/resources/release_notes`, `/dfu/info` | [V] UI §2 |
| 8 | Revoir le tutoriel. | `RESET_COACH_MARKS` | [V] |
| 9 | Journaux : démarrer, collecter, arrêter. | `CHECK_LOGGING_STATUS`, `UPDATE_LOGGING_ACTION` | [V] |
| 10 | Erreur d'écriture des réglages : dialogue « corriger les permissions » (essayer de corriger / ignorer). | `BROADCAST /settings/error` | [V] |

**Open G HUB [I]** : page `Settings` de gpui-kit avec les groupes Général, Notifications,
Profils, Langue, Journaux et À propos. Pas d'onglets Mises à jour ni Analytique (voir
`features.md` §28). Sauvegarde instantanée, plus une notification de confirmation discrète.

---

## 15. UF-15 : fermer, réduire, quitter, veille

| # | Étape | Comportement G HUB | Preuve |
|---|---|---|---|
| 1 | Bouton « fermer » de la barre de titre. | Ferme la fenêtre et quitte le processus UI ; l'agent et le tray natif restent actifs. | [V] MP §1.6 |
| 2 | Tray → « lancer ». | Relance l'UI, qui retrouve sa géométrie. | [V] / [I] |
| 3 | Tray → « quitter ». | `--killall` : UI, tray et agent sont arrêtés. | [V] |
| 4 | Seconde instance. | La fenêtre existante est ramenée au premier plan ; un lien profond éventuel lui est transmis. | [V] MP §1.3 |
| 5 | Veille et reprise de l'OS. | WebSocket suspendu, puis reconnexion et rechargement de l'UI. | [V] MP §1.2 |

**Open G HUB [I]** : agent dans le même processus, donc « fermer » réduit dans la zone de
notification (icône de tray multiplateforme). « Quitter » arrête l'agent : les remappages
logiciels cessent ; les réglages en mémoire intégrée restent dans l'appareil.

---

## 16. UF-16 : erreurs, délais et déconnexions

### 16.1 Codes de résultat

| Code | Observé ? | Cas typiques | Gestion G HUB | Politique Open G HUB [I] |
|---|---|---|---|---|
| `SUCCESS` | [V] | — | — | — |
| `INVALID_ARG` | [V] live : charge utile mal formée (texte « Wrong payload format »), `GET /applications/all`, `/cards`, `/dfu/info`, `/lighting/effect/info`, `/resources/localized_packages` sans charge utile | Bogue du client ou paramètre manquant. | [?] (journalisé ; pas de message utilisateur identifié) | Erreur de programmation : journal `error`, notification « danger » générique (« action impossible »), pas de nouvelle tentative, retour arrière de la mise à jour optimiste. |
| `NO_SUCH_PATH` | [V] live : capacités absentes sur le G502 (`/battery/%(id)s/state`, `/mouse/%(id)s/angle_snapping`, `/wireless/%(id)s/report_rate`, `/input/%(id)s/mstate`, `/lighting/%(id)s/sleep`, `…/firmware/shutdown`, `…/custom/effects`, `/mouse/%(id)s/dpi_corrections`, `…/mode_status`, `/devices/%(id)s/onboard_name_length`) et `/unified_profiles/*` | Fonctionnalité non prise en charge par l'appareil ou par la version. | Contrôles masqués en amont d'après les capacités [I]. | Contrôles masqués d'après `capabilities`. Un `NO_SUCH_PATH` inattendu est journalisé en `debug` et le contrôle passe à « non disponible ». |
| `NOT_FOUND` | non | Profil, card ou application supprimés entre-temps. | [?] | Nouvelle lecture de la collection ; notification « élément introuvable ». |
| `NOT_SUPPORTED` / `NOT_IMPLEMENTED` | non | Effet ou réglage refusé par le firmware. | [?] | Contrôle désactivé, infobulle explicative. |
| `NOT_CONNECTED` | non (énuméré dans ARCH §1) | Écriture vers un appareil débranché ou en veille. | `/device` renvoie vers l'accueil si l'état est `NOT_CONNECTED` [V]. | Bandeau « appareil déconnecté » ; brouillon conservé ; retour à l'accueil au bout de 3 s si l'appareil ne revient pas. |
| `TIMEOUT` | non | Appareil lent (écriture en mémoire intégrée, DFU). | DFU : finalisation avec 30 s d'expiration [V] ; calibration : 60 s [V]. | Délai par défaut de 5 s par requête, 30 s pour les opérations longues (mémoire intégrée, défragmentation). Notification avec « réessayer ». |
| `RUNTIME_ERROR` | non | Exception côté agent. | [?] | Notification « danger » avec identifiant de corrélation, plus journal local. |

### 16.2 Perte de l'agent
Voir UF-02. Points clés **[V]** : notification critique, relance de l'agent par le processus
principal après 60 s, reconnexion par paliers. Open G HUB : écran de reconnexion non bloquant
pour la lecture, édition désactivée, resynchronisation complète au retour.

### 16.3 Appareil déconnecté pendant l'édition
- **G HUB [V]** : la route `/device` redirige vers `/home` dès que l'appareil actif disparaît ou
  passe à `NOT_CONNECTED`. Les overlays sont fermés par `NAVIGATE_BACK_AND_UPDATE_DEVICE` [I].
- **Données [I]** : assignations, DPI et éclairage sont stockés dans le **profil**, côté agent ;
  une écriture déjà acquittée n'est pas perdue. L'appareil sera reprogrammé à sa reconnexion.
- **Open G HUB [I]** :
  1. Bandeau d'avertissement sur la page de l'appareil, panneaux en lecture seule.
  2. Les éditeurs indépendants de l'appareil (éditeur de macro, gestionnaire de profils) restent
     ouverts et utilisables.
  3. Retour automatique à l'accueil après 3 s, annulable.
  4. Une écriture en vol qui échoue (`NOT_CONNECTED`) déclenche le retour arrière de la mise à
     jour optimiste et une notification.
  5. À la reconnexion, l'agent réapplique le profil actif à l'appareil.

### 16.4 Délais et minuteries de référence

| Élément | Valeur | Preuve |
|---|---|---|
| Fermeture automatique d'une notification | 5000 ms (sauf si elle a une action ou une progression) | [V] UI §4 |
| Finalisation DFU | 30 000 ms | [V] UI §1.9 |
| Expiration de la calibration du capteur | 60 s | [V] UI §5 |
| Reconnexion WS (processus principal) | 1, 2, 4, 8 s puis 16 s ; relance de l'agent après 60 s | [V] MP §1.7 |
| Reconnexion LPS | 2, 4, 8, 16 s | [V] MP §2.5 |
| Anti-rebond du déplacement de fenêtre | 300 ms | [V] MP §1.4 |
| Vérification des mises à jour | 86 400 s | [V] MP §5.1 |

### 16.5 Autres erreurs utilisateur
- Écriture des réglages impossible (permissions) : dialogue « corriger / ignorer » ;
  réglages chargés depuis une sauvegarde : avertissement. [V]
- Plantage du renderer : dialogue avec identifiant de référence, « redémarrer » recharge la
  fenêtre. [V]
- Bloqueurs DFU (batterie < 15 %, USB requis…) : la mise à jour ne démarre pas. [V] (hors
  périmètre d'Open G HUB)

---

## 17. Récapitulatif

| ID | Parcours | Fonctionnalités principales | Statut des appels |
|---|---|---|---|
| UF-01 | Premier lancement / onboarding | F-ONG-01, F-ONG-02, F-ONG-06 | lectures [V], écritures [I] |
| UF-02 | Connexion, perte et reconnexion de l'agent | F-TRY-04, F-TRY-05 | [V] |
| UF-03 | Connexion d'un appareil | F-HOM-01, F-HOM-02 | [V] (ordre des états [I]) |
| UF-04 | Sélection d'un appareil → panneau | F-DEV-01…03 | [V] |
| UF-05 | Assignation et G-Shift | F-ASG-01…03, F-ASG-12, F-ASG-14 | chemins [V], charges utiles [I] |
| UF-06 | Macro | F-MAC-01…05, F-MAC-13 | [V] (écriture de la card [I]) |
| UF-07 | DPI et taux de rapport | F-DPI-01…07 | lectures [V], écriture [I] |
| UF-08 | Éclairage | F-LGT-01…05, F-LGT-12 | lectures [V], écriture [I] |
| UF-09 | Profil pour un jeu | F-PRO-01…09 | chemins [V], charges utiles [I] |
| UF-10 | Bascule automatique | F-PRO-11 | [I] (moteur dans l'agent) |
| UF-11 | Profil persistant et verrous | F-PRO-13, F-PRO-14 | [V] |
| UF-12 | Mémoire intégrée | F-ONB-01…06 | chemins [V], charges utiles [I] |
| UF-13 | Webcam | F-CAM-01…09 | plages [V], écritures [I] |
| UF-14 | Paramètres | F-SET-* | [V] |
| UF-15 | Fermer, quitter, veille | F-TRY-01…05 | [V] |
| UF-16 | Erreurs et déconnexions | — | codes partiellement [V] |
