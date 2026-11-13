# Composants d'interface : G HUB (observé) → Open G HUB (GPUI + gpui-kit 0.9.1)

> Ce document couvre le modèle de navigation, les régions d'écran, le catalogue de composants, les
> design tokens observés dans G HUB face à la proposition **originale** d'Open G HUB, la
> correspondance avec gpui-kit et les règles de validation numériques.
> Sources : `docs/evidence/ui-renderer.md` (**UI §x**), `docs/evidence/main-process.md` (**MP §x**),
> statistiques CSS (`css_report.txt`), captures live. Les noms de composants gpui-kit ont été
> vérifiés dans les sources des crates `gpui-kit 0.9.1`, `gpui-component 0.9.1` et
> `gpui-base 0.9.1` présentes dans le registre Cargo local.
> Légende : **[V]** vérifié, **[I]** inféré ou proposition de conception, **[?]** inconnu.
>
> **Principe** : reprendre la **structure** et l'ergonomie de G HUB, mais avec une identité
> visuelle **originale**. Aucune police, icône, image ni couleur de marque de Logitech n'est
> réutilisée. Les valeurs G HUB citées servent de repère, pas de modèle à copier.

---

## 1. Modèle de navigation

### 1.1 Routes

| Route G HUB [V] | Écran | Open G HUB : variante de `Route` [I] | Remarque |
|---|---|---|---|
| `/splash` | Chargement | `Route::Splash` | Tant que l'agent n'a pas répondu au lot initial. |
| `/onboarding` | Premier lancement | `Route::Onboarding` | Sans opt-in e-mail ni compte. |
| `/release_notes` | Notes de version | `Route::ReleaseNotes` | Notes locales. |
| `/feature-onboarding` | Visites FKC et interrupteurs dynamiques | — | Supprimé : matériel absent. |
| `/home` | Accueil | `Route::Home` | Avec le panneau Communauté → supprimé. |
| `/device` | Page appareil | `Route::Device { device_id }` | Retour à l'accueil si l'appareil est absent ou `NOT_CONNECTED`. |
| `/settings` | Paramètres | `Route::Settings { tab }` | |
| `/overlay` | Hôte des overlays | pile d'overlays (§1.2) | Pas une route : une pile superposée à la route courante. |
| `/user` | (défini, mais sans entrée de route) | — | Hérité. |

**Routage de démarrage [V]** (UI §1.1) : splash → onboarding (si l'opt-in n'a jamais été montré) →
notes de version (si non lues) → accueil.

**Historique [V]** : historique en mémoire (react-router v5, `memory history`) ; « retour »
dépile, sauf sur l'accueil. Le bouton « précédent » de la souris envoie `BACK` (MP §1.4).
**Open G HUB [I]** : `Vec<Route>` dans un `Entity<Navigator>`, où « retour » dépile. Le bouton
souris 4 et `Alt+←` déclenchent « retour ».

### 1.2 Pile d'overlays

**G HUB [V]** (UI §1.3) : `SET_ACTIVE_OVERLAY` empile ; un voile (scrim) est à z 1001 et
l'overlay à 1016. L'animation part du haut ou du bas en 0,35 s selon que la pile s'agrandit ou se
réduit. Échap ou retour ferme l'overlay du dessus.

**Open G HUB [I]** : `NavStack` / `NavStackState` de **gpui-base** ([V] : `push`, `pop`,
`pop_to_root`, `replace`, avec `NavMotion` et un réglage de `Transition`) monté au-dessus de la
route, avec un voile (`Presence` sur l'opacité 0 → 0,6).

| Overlay G HUB [V] | Rôle | Open G HUB [I] | Composant |
|---|---|---|---|
| `APPLICATIONS_OVERLAY` | Jeux et applications | conservé (P0) | page `NavStack` plein écran avec `Sidebar` (applications) et `Tabs` |
| `PROFILE_OVERLAY` / `PROFILE_CREATION_OVERLAY` | Détails et création de profil | conservé | `Dialog` (création), `Sheet` côté droit (détails) |
| `MACRO_EDITOR` | Éditeur de macros | conservé (P0) | page `NavStack` |
| `APP_LAUNCH_OVERLAY` | Lancer une application | conservé (P1) | `Dialog` |
| `DEVICE_SETTINGS` | Réglages globaux de l'appareil | conservé (P0) | `Sheet` droite |
| `ONBOARD_OVERLAY` | Mémoire intégrée | conservé (P0) | page `NavStack` |
| `SCRIPTING_OVERLAY` | Scripts Lua | conservé (P1) | page `NavStack` avec `Editor` |
| `APP_SETTINGS` | Paramètres en overlay | fusionné avec `Route::Settings` | — |
| `EFFECT_EDITOR_OVERLAY` | Images clés d'éclairage | P2 | — |
| `SCREEN_SAMPLER_REGION_EDITOR_OVERLAY` | Régions du screen sampler | P2 | — |
| `SURFACE_TUNING_OVERLAY`, `SENSOR_CALIBRATION_OVERLAY` | Calibration | P2 | — |
| `DEVICE_SPLASH_OVERLAY` | Présentation d'un nouvel appareil | P2 | — |
| `DFU_RELEASE_NOTES_OVERLAY` | Firmware | supprimé (cloud) | — |
| `ACCOUNT`, `COMMUNITY_*`, `PROFILE_SHARING/DOWNLOAD/PROGRESS`, `LIGHTING_EFFECT_*` | Compte et communauté | supprimés (cloud) | — |
| `ANALYTICS_USER_PROMPT_OVERLAY`, `DEVICE_RECOMMENDATION_OVERLAY` | Notation, marketing | supprimés | — |
| `INTEGRATION_OVERLAY`, `ACTION_EDITOR_OVERLAY` | Intégrations | P2 | — |
| `NON_INTERACTIVE_DEVICE_NOTICE_OVERLAY` | Notice | P2 | `Alert` dans la page appareil |

### 1.3 Navigation latérale globale

**G HUB [V]** (UI §1.2) : tiroir (`Docker`, z 1400) ouvert par un bouton hamburger et fermé par
Échap ou un clic à l'extérieur. Entrées : Accueil, Jeux et applications, Communauté, Ressources
(liens externes), Paramètres.

**Open G HUB [I]** : `Sidebar` repliable et permanente (64 px repliée, 220 px dépliée). Entrées :
Accueil, Jeux et applications, Paramètres, plus un lien « À propos / aide » vers le dépôt du
projet. Repli en `spring` sur la largeur.

### 1.4 Clavier et accessibilité [V] → [I]

| G HUB [V] | Open G HUB [I] |
|---|---|
| Échap ferme l'overlay du dessus et le tiroir (`addEventEscaper`). | Action `Dismiss` liée à `Escape` dans le contexte de l'overlay. |
| Entrée active les icônes du menu d'outils. | Focus clavier sur tous les contrôles ; `Tab` / `Shift+Tab` ; anneau de focus de 2 px. |
| 40 clés `ARIA_*` (libellés). | API d'accessibilité de GPUI (gpui-base fournit `a11y_disabled` et l'accessibilité macOS) [V] ; libellés propres. |

---

## 2. Régions d'écran

### 2.1 Fenêtre

**G HUB [V]** : sans cadre ; 1024×768 au minimum et par défaut ; fond `#000` ; titre « LGHUB » ;
actions réduire, agrandir et fermer envoyées par IPC (MP §1.4).
**Open G HUB [I]** : `TitleBar` de gpui-kit (barre personnalisée et déplaçable), mêmes minima,
géométrie mémorisée dans `ogh-store`.

### 2.2 Accueil

```
┌────────────────────────────────────────────────────────────────────────┐
│ TitleBar  ☰  ·  [Profil actif ▾ (recherche)]          ·   ─ □ ✕      │  en-tête fixe
├────────────────────────────────────────────────────────────────────────┤  (G HUB : 96 px,
│                    [ Liste | Tuiles ]                                  │   padding-top 32 px)
│   ┌──────────┐  ┌──────────┐  ┌──────────┐                            │
│   │  G502    │  │ StreamCam│  │  …       │   cartes d'appareils       │
│   │  HERO    │  │          │  │          │   (état, connexion,        │
│   │ ● ACTIVE │  │ ● ACTIVE │  │ Inactif  │    infobulles)             │
│   └──────────┘  └──────────┘  └──────────┘                            │
│                                                                        │
│   (état vide : illustration + invitation à brancher un appareil)       │
└────────────────────────────────────────────────────────────────────────┘
```
- **G HUB [V]** : `.GhubHome` (modificateur `NoDevice`) ; en-tête avec bascule liste/tuiles ;
  carrousel ancien (`max-height:40vh`) ; sélecteur de profils (`max-width:360px`, fond `#111`,
  rayon 8 px) ; avatar du compte.
- **Open G HUB [I]** : grille responsive (min. 220 px par carte, gouttière 16 px), cartes en
  `Stagger` (30 ms d'écart), sélecteur de profil en `Select` avec recherche, pas d'avatar.

### 2.3 Page appareil

```
┌────────────────────────────────────────────────────────────────────────┐
│ TitleBar  ←  G502 HERO   ·   [Profil : Bureau ▾] 🔒              ⚙     │
├──┬───────────────────────────────────────────┬─────────────────────────┤
│▣ │                                           │  PANNEAU (onglet actif) │
│◎ │        CANVAS APPAREIL                    │  ┌──────────────────┐   │
│✦ │   (silhouette + pastilles de slots,       │  │ onglets / liste  │   │
│⚙ │    zones d'éclairage, zoom, légendes)     │  │ de cards,        │   │
│  │                                           │  │ curseurs…        │   │
│  │    ●g4        ●g5                         │  └──────────────────┘   │
│  │         ●g3                               │                         │
│rail│                                         │  (redimensionnable)     │
└──┴───────────────────────────────────────────┴─────────────────────────┘
```
- **G HUB [V]** : `#device-view` (canvas avec `.device-canvas-header` à z 1000) ; `#device-panel`
  avec `.panel-wrapper > .panel` ; menu `.panel-menu-wrapper` (`role:navigation`), infobulles à
  droite. Le côté exact du rail (gauche ou droite) n'est pas établi [?]. Thème appareil v2
  (`.theme-v2`). Zoom (`elevated-surface-1`).
- **Open G HUB [I]** : **rail d'outils à gauche** (56 px, `Sidebar` compacte d'icônes avec
  `Tooltip` à droite), **canvas au centre** (`canvas()` GPUI) et **panneau à droite** (`Resizable`,
  360 px par défaut, entre 320 et 520 px). Le rail et le panneau ont des `Presence` séparées : le
  contenu du panneau glisse de 12 px en fondu au changement d'outil.

### 2.4 Overlays

```
┌───────────────────────── voile 60 % ───────────────────────────────────┐
│ ┌─ en-tête d'overlay (← titre · actions) ─────────────────────────────┐│
│ │                                                                      ││
│ │   contenu (listes, onglets, formulaires)                             ││
│ │                                                                      ││
│ └─ barre d'actions bas (Annuler · Enregistrer) ───────────────────────┘│
└────────────────────────────────────────────────────────────────────────┘
```
G HUB [V] : `.overlay-header` à z 1012 et `.overlay-bottom-button-holder` à z 1002.

### 2.5 Paramètres

G HUB [V] : en-tête avec retour et titre ; onglets Général, Mises à jour, Analytique, À propos,
Mon matériel ; sections empilées (UI §1.8).
Open G HUB [I] : composant `Settings` de gpui-kit (pages et groupes), avec une colonne de
navigation à gauche.

---

## 3. Catalogue de composants

| Composant | Comportement G HUB | Preuve | État | Open G HUB |
|---|---|---|---|---|
| **Carte d'appareil** | Image, nom, état (9 états), dégradé de fond, animation d'entrée, infobulles (profil, connexion, batterie). | UI §1.4 ; CSS `--device-card-linear-gradient-*`, `card-animation` | [V] | Carte propre : silhouette vectorielle, pastille d'état colorée, entrée en `Presence` et `Stagger`. |
| **Card d'assignation** | Élément glissable de la liste (commande, touche, macro…), avec catégorie colorée. | `SET_DRAG_CARD` ; CSS `cursor:grab` | [V] | Ligne de `List` glissable (`on_drag`), avec icône, libellé et `Tag` de catégorie. |
| **Pastille de slot** | Marqueur positionné sur l'image, avec états survol, sélectionné et cible de dépôt, et une légende. | `SET_ACTIVE_DEVICE_{SELECTED,HOVERED,DRAGOVER}_SLOT_MARKER` ; `metadata.json` | [V] | Élément peint sur le canvas, ressort d'échelle au survol, halo à la cible de dépôt, « respiration » au repos (désactivée si les animations sont réduites). |
| **Boutons** | DLS `Button` (133 usages) ; padding `0 1.25rem` (11 px dans GHUB) ; variantes primaire et secondaire. | UI §0, §3.3 | [V] | `Button` (primaire, secondaire, fantôme, danger), `ButtonGroup`, `DropdownButton`. |
| **Bascules (Switch)** | `Switch` (15) : réglages on/off identifiés `#…-toggle`. | UI §1.8 | [V] | `Switch`. |
| **Cases à cocher / radios** | `Checkbox` (24), `RadioButton` (9). | UI §0 | [V] | `Checkbox`, `Radio` / `RadioGroup`. |
| **Boutons bascule** | Liste/tuiles (`role:switch`). | UI §1.4 | [V] | `ToggleGroup` (gpui-base) ou `Toggle`. |
| **Curseur générique** | `Slider` (16) et curseur de panneau : min/max, pas ou diviseur, unité, inversé, centré, flottant, précision. Champ numérique associé (5 caractères au plus, validé à la perte du focus). Option « événements au relâchement seulement ». Bulle de valeur animée. | UI §4 ; CSS `rcSliderTooltipZoomDownIn` | [V] | `Slider` (`SliderState::min/max/step`, échelle linéaire ou logarithmique) avec `NumberInput` à côté. Inversion par transformation de valeur. |
| **Curseur DPI multi-poignées** | Jusqu'à 5 marqueurs colorés ; forme spéciale pour les niveaux par défaut et shift ; clic sur la piste pour ajouter, glisser hors de la piste pour supprimer. | UI §4 (`LZe`, `maxNumValues:5`) | [V] | **Composant maison** : le `Slider` de gpui-kit ne gère qu'une valeur ou un intervalle à 2 poignées [V, `SliderValue`]. Peint sur un `canvas()` avec drag GPUI, marqueurs en `spring`. |
| **Champ texte** | `TextField` (44), padding `.6875rem 1rem`. | UI §3.3 | [V] | `Input` (`InputState`), `Textarea`. |
| **Champ numérique** | Chiffres seulement, longueur max, validé à la perte du focus. | UI §4 | [V] | `NumberInput`. |
| **Liste déroulante** | `Select` (43) avec recherche, pied de liste et image ; menu à z 1008. | UI §4 | [V] | `Select` (avec recherche) ou `Combobox`. |
| **Sélecteur de profil** | `Select` avec champ de recherche, entrée « gérer les profils » et entrées spéciales en mode intégré. | UI §1.4 | [V] | `Select` avec recherche et un pied d'action (bouton). |
| **Onglets** | `TabBar` (4), `TabbedViews` (2) : onglets d'assignation, d'éclairage, de micro, de paramètres. | UI §0, §1.5 | [V] | `Tabs` / `TabBar` (gpui-component `tab`). |
| **Dialogue** | `Dialog` (40) : titre, contenu, séparateur, boutons primaire et secondaire, sans fermeture sur le fond ni par Échap si demandé. Rayon 0,75 rem, ombre d'élévation 24. Rendu dans le portail `#modal`. | UI §4 | [V] | `Dialog` ; `AlertDialog` pour les confirmations destructives. |
| **Confirmation en ligne** | Notification avec confirmer/refuser (« oui »/« non » par défaut) et touche de refus. | UI §4 | [V] | `AlertDialog` pour les actions destructives ; `Notification` avec actions pour les choix légers. |
| **Notification** | Glisse depuis le bas en 0,35 s ; se ferme après **5000 ms** si elle n'a ni action ni progression ; persistante si `timeout < 0` ; compte à rebours possible ; style « danger ». Masquée pendant l'onboarding. | UI §4 | [V] | `Notification` : fermeture automatique par défaut à **5 s** [V source, `Duration::from_secs(5)`], entrée en 400 ms, sortie en 200 ms. Type `error` pour « danger ». |
| **Toast / snackbar** | `SET_TOAST` ; conteneur à z 1016 ; snackbar DLS à 1400. | UI §4 | [V] | `Toast` (gpui-base, mouvement de type « sonner ») [V]. |
| **Infobulle** | DLS `Tooltip` (89) : fond **blanc**, texte sombre (thème GHUB) ; position bas ou droite ; attributs `data-tooltip`. | UI §3.1, §4 | [V] | `Tooltip` (fond sombre élevé, texte clair : choix original), délai d'apparition de 400 ms. |
| **Carte au survol** | Infobulles riches des cartes d'appareils (batterie, connexion). | UI §1.4 | [V] | `HoverCard`. |
| **Menu contextuel** | Menu de profil : renommer, copier, partager, par défaut, persistant, Lua, désactiver, supprimer. | UI §1.6 | [V] | `ContextMenu` / `PopupMenu`. |
| **Sélecteur de couleur** | Zone saturation/valeur, teinte verticale ou horizontale, nuancier, palettes, pinceau et sélection. Apparition et disparition en 0,25 s. | UI §4 ; CSS `picker-appearance-animation` | [V] | `ColorPicker` de gpui-kit (curseurs HSLA et saisie hexadécimale) [V], complété par une **zone SV maison** et une rangée de pastilles de palette. Dans un `Popover`. |
| **Glisser-déposer** | HTML5 (61 `onDragStart`) : cards → slots, profils, images d'animation ; react-draggable pour les régions. | UI §0, §4 | [V] | Primitives GPUI `on_drag` / `on_drop` / `drag_over` [I] ; aperçu de glisser personnalisé. |
| **Saisie d'étiquettes** | 10 étiquettes au plus, 15 caractères chacune (128 pour les arguments de lancement). | UI §4 | [V] | `Input` avec liste de `Tag` (composition maison). |
| **Accordéon** | Échantillonneur audio (`SET_SAMPLER_ACCORDION_STATE`). | UI §6.1 | [V] | `Accordion` / `Collapsible`. |
| **Panneaux redimensionnables** | Curseur `ew-resize` (2 règles CSS) : timeline ou panneaux ajustables. | `css_report` (cursor) | [I] | `Resizable` (panneau de droite de la page appareil). |
| **Tiroir de navigation** | `Docker` (z 1400), fermé par un clic extérieur. | UI §1.2 | [V] | `Sidebar` repliable (permanente). |
| **Écran bloquant** | `.screen-blocker` (z 1401) pendant les requêtes bloquantes et le DFU. | UI §4 | [V] | Voile modal transparent qui capte les clics, avec `Spinner` après 300 ms. |
| **Progression / chargement** | `ProgressIndicator` circulaire ou linéaire indéterminé (1,5 s) ; spinner (`rotate 1s`) ; points de suspension animés (0,9 s) ; « scan en cours… ». | UI §4 ; CSS keyframes | [V] | `Progress`, `Spinner`, `Skeleton` (chargement de listes), `Shimmer`. |
| **Coach mark** | Bulle contextuelle avec « suivant » et « fermer » ; état « vu » persisté. | UI §4 | [V] | `Popover` ancré avec un bouton « compris ». |
| **Carrousel** | Ancien carrousel d'appareils avec flèches. | UI §1.4 | [V] | Non retenu (grille). `Carousel` existe si besoin. |
| **Sélecteur d'emojis** | emoji-mart dans l'étape texte des macros. | UI §0 | [V] | P1 : sélecteur simple maison, ou saisie du système. |
| **Timeline d'animation** | Images clés glissables, copier-coller, zoom. | UI §6.1 (`SET_CURRENT_FRAME`, `SET_CURRENT_ZOOM_LEVEL`) | [V] | P2. |
| **Barre de défilement** | 4 px, 8 px au survol ; curseur blanc à 60 % (70 % au survol). | UI §3.1 | [V] | `Scrollbar` (gpui-base) : 6 px, 10 px au survol, couleur `border.strong`. |
| **Éditeur de code** | Absent du renderer : éditeur Qt natif séparé. | UI §0, §1.6 | [V] | `Editor` (gpui-component `input/editor`) avec coloration (`highlighter`) [V module]. |
| **Tableau** | DPI avancé : une ligne par niveau, avec menu de ligne. | UI §4 | [V] | `Table` (P2). |

---

## 4. États vides, de chargement et d'erreur

| Contexte | G HUB [V] | Open G HUB [I] |
|---|---|---|
| Aucun appareil | Racine `NoDevices`, clé `NO_DEVICES_DETECTED` | `Empty` : illustration originale, texte d'aide (USB, réveil), lien vers la documentation. |
| Appareil en préparation | Libellé d'état sur la carte (connexion, initialisation…), points de suspension animés | Carte en `Skeleton` avec le libellé d'état. |
| Agent indisponible | Splash, puis notification critique | Voile de reconnexion (UF-02) avec `Spinner`, compte à rebours et « réessayer ». |
| Liste de macros vide | clé `FKC_NO_MACROS*` | `Empty` avec un bouton « créer une macro ». |
| Slot de mémoire intégrée vide | clé « slot vide » | Ligne « vide » grisée avec action « remplacer ». |
| Pas de script Lua | « aucun » | `Empty` avec « nouveau script ». |
| Aucun appareil pour la macro | clé `MACRO_EDITOR_DEVICE*` | Message dans l'éditeur. |
| Scan en cours | Bouton « scan en cours… » | `Button` en état chargement (spinner). |
| Erreur d'action | Notification `danger` | `Notification::error`, et retour arrière de la mise à jour optimiste. |
| Plantage UI | Dialogue de plantage, identifiant copiable, « redémarrer » | Panneau d'erreur `Alert` avec un identifiant de journal local et « recharger la vue ». |
| Fonction indisponible (mode intégré, capacité absente) | Bandeau d'indisponibilité en mode intégré | `Alert` en ligne + contrôles désactivés avec `Tooltip` d'explication. |

---

## 5. Design tokens : G HUB observé vs Open G HUB (proposition originale)

Les valeurs G HUB viennent de `css_report.txt` et d'UI §3, avec leurs nombres d'occurrences.
Celles d'Open G HUB sont une **proposition de conception [I]**, à implémenter comme thème
gpui-component (`ThemeColor`) et constantes Rust (`ogh-ui::tokens`). Les noms exacts des champs
de thème restent à confirmer [?].

### 5.1 Couleurs

| Rôle | G HUB [V] | Open G HUB [I] | Token |
|---|---|---|---|
| Fond fenêtre | `#000` | `#0A0B0D` | `bg.app` |
| Fond de page | `#101113` (sombre) | `#0F1013` | `bg.canvas` |
| Surface 1 (cartes, panneaux) | `#212225` | `#15171B` | `surface.1` |
| Surface 2 (élevée, menus) | `#181818`, `#2a2b30` | `#1C1F24` | `surface.2` |
| Surface 3 (survol, sélection) | `#393939` | `#252930` | `surface.3` |
| Bordure discrète | `#ffffff1a` | `#FFFFFF12` | `border.subtle` |
| Bordure marquée | `#ffffff4d` | `#FFFFFF2E` | `border.strong` |
| Texte principal | `#ffffffe6` | `#EDEFF2` | `text.primary` |
| Texte secondaire | `#ffffff99`, corps `#a7a7a8` | `#A3A9B4` | `text.secondary` |
| Texte désactivé | `#6a6a6a` | `#5D636D` | `text.disabled` |
| **Accent** | **`#1196ff`** (bleu ; ancien `#00a9e0`) | **`#B6F23D`** (vert « volt », propre au projet) | `accent` |
| Accent survol / atténué | `#1196ffb3` / `#1196ff26` | `#C8F76A` / `#B6F23D26` | `accent.hover` / `accent.muted` |
| Texte sur accent | `#fff` | `#0A0B0D` (contraste élevé sur le vert) | `on.accent` |
| Secondaire | `#9e5dff` | `#4CC3FF` (info) | `info` |
| Couche G-Shift / tertiaire | `#ff5e01` | `#A78BFA` (violet) | `layer.gshift` |
| Succès | `#00c693` | `#3DDC97` | `success` |
| Avertissement | `#ffbf00` | `#FFB547` | `warning` |
| Erreur | `#f54155` (ancien `#ff003e`) | `#FF5A6E` | `danger` |
| Infobulle | fond `#fff`, texte sombre | fond `#252930`, texte `#EDEFF2` | `tooltip.bg/fg` |
| Couleurs de niveaux DPI | `dpiColors` (liste de l'appareil) | `#B6F23D`, `#4CC3FF`, `#A78BFA`, `#FFB547`, `#FF5A6E` | `dpi.1…5` |
| Opacités d'état | survol 0,1 · focus 0,1 · appui 0,15 · glisser 0,15 · sélection 0,15 | survol 0,06 · focus anneau `accent` 2 px · appui 0,12 · sélection `accent.muted` | `state.*` |

Thème clair : G HUB en définit un (DLS `light`) mais ne l'utilise pas [V]. Open G HUB : thème
sombre seulement en v1, thème clair en P2 [I].

### 5.2 Typographie

| Élément | G HUB [V] | Open G HUB [I] |
|---|---|---|
| Police d'interface | Brown Pro (propriétaire) : Bold pour les titres, Regular pour le corps ; BrownLogitechPan pour le CJK | **Inter** (SIL OFL) 400, 500, 600, 700 ; repli CJK sur Noto Sans CJK (OFL) |
| Police monospace | Fira Code / Fira Mono, Consolas | **JetBrains Mono** (OFL) 400 et 500 : valeurs DPI, Hz, ms, code Lua |
| Échelle | 10 · 11 · **12 (186×)** · 13 · **14 (74×)** · **16 (56×)** · 18 · 20 · **24 (22×)** · 30 · 34 · 48 · 60 px | 11 (légende) · 12 · 13 · **14 (corps)** · 16 · 20 · 24 · 32 |
| Graisses | 700 (157×), 400 (129×), 500, 100, 300 | 400 corps · 500 libellés · 600 titres · 700 valeurs mises en avant |
| Hauteurs de ligne | 1,33 (53×), 16 px, 1,5 rem, 20 px, 24 px | 16 / 18 / 20 / 24 / 28 / 32 / 40 px selon la taille |
| Libellés | MAJUSCULES, espacement 1 px (88×) | Casse de phrase par défaut ; MAJUSCULES réservées aux surtitres de 11 px (espacement 0,6 px) |
| Chiffres | — | Chiffres tabulaires (`tnum`) pour toutes les valeurs numériques [I : support des font features GPUI à vérifier] |

### 5.3 Espacements, rayons, élévation

| Élément | G HUB [V] | Open G HUB [I] |
|---|---|---|
| Grille | 4 px (4, 8, 12, 16, 20, 24, 32), plus des valeurs héritées 5, 10, 30, 50 ; variable `--gap` (181×) | **4 px strict** : 2 · 4 · 8 · 12 · 16 · 20 · 24 · 32 · 40 · 48 · 64 (`space.0_5` … `space.16`) |
| Gouttière | `--half-gutter-width .5rem` | 16 px (grille d'accueil), 24 px (marges de page) |
| Rayons | 50 % (68×), 4 px (34×), 8 px (`--dls-border-radius`), 2 px, 12 px, dialogue 12 px | `radius.xs` 4 (tags) · `radius.sm` 6 (champs, boutons) · `radius.md` 10 (cartes, panneaux) · `radius.lg` 14 (dialogues, sheets) · `radius.full` |
| Bordures | `1px solid transparent`, `2px solid #fff`, focus `2px solid #00a9e0` | 1 px `border.subtle` ; focus : anneau 2 px `accent` décalé de 2 px |
| Ombres | Triplet Material : dialogue 24 dp ; menu 8 dp | 3 niveaux : `shadow.sm` (0 1 2 / 40 %), `shadow.md` (0 8 24 / 45 %), `shadow.lg` (0 24 48 / 55 %), combinés à la teinte de surface |

### 5.4 Mouvement

| Usage | G HUB [V] | Open G HUB [I] (gpui-base `motion`) |
|---|---|---|
| Transition standard | `all .25s ease` (28×) ; durée la plus fréquente 0,25 s (74×) | `transition` 200 ms, easing « out » (couleur, opacité) |
| Micro-interactions | 90 / 120 / 180 / 225 ms Material (`cubic-bezier(.4,0,.2,1)`) | `Spring::new(220 ms).with_damping(0.7)` : survol, appui, pastilles |
| Panneaux, cartes, marqueurs DPI | 0,25–0,35 s ease-out | `Spring::new(320 ms).with_damping(0.8)` (« défaut ») |
| Empilement d'overlays | `overlay-animation-from-above/below` 0,35 s | `NavStack` + `Spring::new(420 ms).with_damping(0.9)` ; glissement de 24 px et fondu |
| Changement de route (accueil) | fondu 0,35 s ; en-tête de 0,8 à 1 en échelle | Transition partagée carte → canvas en `spring` 380 ms, amortissement 0,8 |
| Notifications | glissement depuis le bas en 0,35 s | `Notification` (entrée 400 ms, sortie 200 ms) [V source] |
| Listes | — | `Stagger` : 30 ms d'écart, 8 éléments au plus |
| Apparition et disparition | `fade-in .25s`, `appear .4s/.9s` | `Presence` (fondu + montée de 8 px) |
| Chargement | `rotate 1s linear`, indéterminé 1,5 s, points de suspension 0,9 s | `Spinner`, `Progress` indéterminé |
| Aperçus d'éclairage | keyframes `breathing`, `color-cycle`, `decomp` | Animation GPUI à la période réelle de l'effet (1000–20000 ms) |
| Easing d'images clés (éclairage) | 10 presets (`NONE`=step, `LINEAR`, `INOUTQUAD`…) | Mêmes noms d'enum (format de données), courbes recalculées en Rust |
| **Réduction des animations** | aucune prise en compte trouvée [?] | `apply_system_reduce_motion` (gpui-base) [V] : ressorts remplacés par un fondu de 120 ms, `Stagger` désactivé, pas de « respiration », aperçus d'éclairage figés sur la première image. Option manuelle dans Paramètres. |

### 5.5 Couches (z-index)

GPUI n'a pas de z-index CSS : l'ordre de peinture et les éléments `deferred` (avec priorité)
jouent ce rôle. Les couches sont donc définies comme des **priorités ordonnées [I]**.

| Couche | G HUB z [V] | Exemples G HUB | Open G HUB (priorité) |
|---|---|---|---|
| Contenu | 1–11 | canvas, étiquettes | `layer.base` 0 |
| En-têtes collants | 1000–1001 | `#header`, `.g-app-header`, `.device-canvas-header` | `layer.header` 10 |
| Superpositions du canvas | 1002–1003 | `.device-canvas-overlay`, `.lighting-sync-overlay`, Communauté | `layer.canvas_overlay` 20 |
| Menus déroulants | 1008 | `.dls-select_menu` | `layer.popover` 60 |
| Voile et overlays | 1001 (voile), 1012 (en-tête), 1016 (overlay, toasts, onboarding) | `.overlay`, `.overlay-scrim` | `layer.scrim` 40, `layer.overlay` 50 |
| Portails, sélecteur de couleur | 1024–1025 | `.gdls-app-portal`, `#menu` | `layer.popover` 60 |
| Modales | 1099–1100, 1300 | `.modal-container`, `.dls-dialog`, `.dls-menu` | `layer.dialog` 70 |
| Snackbar, tiroir | 1400 | `.dls-snackbar`, `.dls-docker` | `layer.toast` 80 |
| Notification, écran bloquant | 1401 | `.notification`, `.screen-blocker` | `layer.blocker` 100 (au-dessus des toasts) |
| Infobulles | 1500 | `.dls-tooltip-container` | `layer.tooltip` 90 |
| Calibration plein écran | 9999 | `.TuningDialogFullWindow` | (P2) |

### 5.6 Points de rupture

| Élément | G HUB [V] | Open G HUB [I] |
|---|---|---|
| Fenêtre minimale | 1024×768 | 1024×768 (identique) |
| Paliers de largeur | 0 · 360 · 740 · **1024** · **1280** · **1440** · 1600 · **1920** · 2560 · 3840 | `compact` < 1280 · `regular` 1280–1919 · `wide` ≥ 1920 |
| Hauteur compacte | `max-height: 800px / 760px` | hauteur < 820 : en-tête réduit (56 px), canvas plus petit, panneau à défilement |
| Densité d'écran | variable `--multiplier` par tranche de DPI (0–119 … 240–319) | facteur d'échelle natif de GPUI ; aucun multiplicateur manuel |
| Panneau appareil | — | 360 px (`compact`), 400 px (`regular`), 440 px (`wide`) ; redimensionnable de 320 à 520 |

### 5.7 Curseurs

G HUB [V] : `pointer` (186×), `grab` / `grabbing` (cards, marqueurs DPI), `ew-resize`, curseur
« interdit » personnalisé, curseur pinceau SVG (point chaud 0 32).
Open G HUB [I] : curseurs système GPUI (`CursorStyle::PointingHand`, `OpenHand`, `ClosedHand`,
`ResizeLeftRight`, `OperationNotAllowed`) ; pas de curseur image.

---

## 6. Correspondance des composants G HUB → gpui-kit 0.9.1

Colonne « Existe » : présence vérifiée [V] du module dans les sources `gpui-component-0.9.1/src`
ou `gpui-base-0.9.1/src`.

| Composant G HUB | Composant gpui-kit | Existe | Notes d'adaptation |
|---|---|---|---|
| DLS `Button` | `Button`, `ButtonGroup`, `DropdownButton` | [V] | Variantes à thématiser. |
| Bascule liste/tuiles (`role:switch`) | `ToggleGroup` (gpui-base) / `Toggle` | [V] | |
| DLS `Switch` | `Switch` | [V] | |
| DLS `Checkbox` | `Checkbox` | [V] | |
| DLS `RadioButton` | `Radio` (+ `radio_group` gpui-base) | [V] | |
| DLS `Slider`, curseur de panneau | `Slider` + `SliderState` | [V] | Une valeur ou un intervalle de 2 poignées seulement ; inversion et diviseur à faire nous-mêmes. |
| Curseur DPI à 5 poignées | — | — | **Maison** (`canvas` + drag GPUI + `spring`). |
| Champ numérique à côté d'un curseur | `NumberInput` | [V] | Bornes et pas appliqués par notre validateur. |
| Pas numérique (+/−) | — | — | ⚠ `Stepper` de gpui-kit est un **indicateur d'étapes** (assistant), pas un incrément numérique [V] ; utiliser `NumberInput`. |
| DLS `TextField` | `Input` (`InputState`), `Textarea` | [V] | |
| DLS `Select` avec recherche | `Select`, `Combobox` | [V] | |
| Saisie d'étiquettes | `Input` + `Tag` | [V] (briques) | Composition maison. |
| Sélecteur de couleur personnalisé | `ColorPicker` (HSLA et hexadécimal) | [V] | Zone SV et palettes **maison**. |
| DLS `Dialog` | `Dialog` | [V] | |
| Confirmation destructive | `AlertDialog` | [V] | |
| Overlay latéral (réglages de l'appareil, détails de profil) | `Sheet` | [V] | |
| Pile d'overlays | `NavStack` (gpui-base) | [V] | `push`, `pop`, `replace` avec mouvement. |
| Menu déroulant, popover | `Popover` | [V] | |
| Infobulle riche de carte | `HoverCard` | [V] | |
| DLS `Tooltip` / `data-tooltip` | `Tooltip` | [V] | |
| `SET_NOTIFICATION` | `Notification` (+ `NotificationList`) | [V] | 5 s par défaut [V] ; `autohide(false)` quand des actions sont attendues. |
| `SET_TOAST`, snackbar | `Toast` (gpui-base) | [V] | |
| Bandeau en ligne (mode intégré, indisponible) | `Alert` | [V] | |
| DLS `ProgressIndicator` | `Progress`, `Spinner` | [V] | |
| Chargement de liste | `Skeleton`, `Shimmer` | [V] | |
| DLS `TabBar` / `TabbedViews` | `Tabs` (`tab`, `tab_bar`) | [V] | |
| Menu contextuel de profil | `Menu` (`context_menu`, `popup_menu`, `dropdown_menu`) | [V] | |
| Tiroir de navigation (`Docker`) | `Sidebar` (`dock` disponible) | [V] | |
| Panneaux ajustables | `Resizable` | [V] | |
| Zones de défilement | `Scrollable` (module `scroll`, `scrollbar` gpui-base) | [V] | |
| Accordéon de l'échantillonneur | `Accordion`, `Collapsible` | [V] | |
| Navigation latérale en arbre (`appSideNav`) | `Tree` | [V] | Facultatif (la `Sidebar` suffit). |
| Listes de cards, de macros, d'applications | `List`, `VirtualList` | [V] | `VirtualList` pour les 731 cards ou plus. |
| DPI avancé (tableau) | `Table` | [V] | P2. |
| Carrousel d'appareils | `Carousel` | [V] | Non retenu. |
| Badges d'état, catégories | `Badge`, `Tag` | [V] | |
| Raccourcis affichés (macros) | `Kbd` | [V] | Touches enregistrées dans une macro. |
| DLS `Icon` | `Icon` (+ `gpui-kit-assets`) | [V] | Icônes Lucide (ISC), pas d'icônes Logitech. |
| DLS `Image` | `img()` de GPUI | [I] | Silhouettes SVG originales. |
| Page Paramètres | `Settings` (module `setting`) | [V] | Pages, groupes et champs. |
| Éditeur Lua (natif Qt) | `Editor` (`input/editor`) + `highlighter` | [V] | Coloration Lua à configurer [?]. |
| Barre de titre personnalisée | `TitleBar` | [V] | |
| États vides | `Empty` | [V] | |
| Mouvement | `spring`, `transition`, `Presence`, `Stagger`, `reduce_motion` (gpui-base) | [V] | `Spring::new(response).with_damping(ratio)` [V signature]. |

---

## 7. Règles de validation numériques par composant

| Composant / champ | Règle G HUB | Preuve | État | Open G HUB |
|---|---|---|---|---|
| **DPI : nombre de niveaux** | 1 à **5** (panneau classique) ; avertissement au-delà | UI §5 `canAddLevel` | [V] (minimum : [?]) | 1 à 5 ; suppression du dernier niveau interdite. |
| **DPI : plage et pas** | `dpiInfo.range` de l'appareil. G502 HERO : **100–25600, pas 50**. Repli : 50–12000, pas 50 | `/mouse/%(id)s/info` live ; UI §5 | [V] | Bornage puis arrondi au pas (`round((v-min)/step)*step+min`). |
| DPI : ordre | Niveaux triés par ordre croissant ; si le DPI actif est introuvable, le premier niveau est sélectionné | UI §5 | [V] | Identique ; doublons refusés. |
| DPI : défaut et shift | Index dans la table ; la carte de partage utilise par défaut `minDpi 100`, `maxDpi 32000`, index 1 | UI §5 | [V] | Le défaut et le shift doivent désigner une valeur présente ou valide dans la plage. |
| DPI : champ numérique | 5 caractères au plus, chiffres seulement, validé ou rétabli à la perte du focus | UI §4 | [V] | Idem, avec bornage. |
| **Taux de rapport** | Liste de l'appareil (G502 : 1000/500/250/125) ; désactivé en Bluetooth ou Endurance | live ; UI §5 | [V] | `Select` limité à la liste de l'appareil. |
| **Nom de profil** | **≤ 64** caractères, espaces conservés, validé à la perte du focus ou sur Entrée ; copie nommée « {PROFILE} copy » | UI §5 | [V] | 1 à 64 caractères après `trim` ; unique par application (proposition) ; copie suffixée « (copie) ». |
| **Nom de profil intégré** | Non vide après `trim` ; longueur max de l'appareil (`maxNameLength`) ; règle Unicode (regex ambiguë) | UI §5 | [V] / [?] intention | Non vide, ≤ longueur de l'appareil, **ASCII imprimable** (0x20–0x7E) seulement. |
| Nom de preset (DPI, RPM, webcam, EQ) | Non vide ; unique sans tenir compte de la casse ; même règle Unicode | UI §5 | [V] | Non vide, unique sans tenir compte de la casse, ≤ 64. |
| **Nom de script Lua** | Obligatoire ; **≤ 100** (tronqué avec message) ; `trim` à la validation | UI §5 | [V] | Identique. |
| Description de script Lua | **≤ 1000** | UI §5 | [V] | Identique. |
| **Macro : délai standard** | **50 ms** par défaut ; un `defaultDelay > 0` sauvegardé est prioritaire | UI §5 | [V] | 50 ms ; plage proposée 1–60 000 ms. |
| Macro : affichage d'un délai | ms ; s à partir de 1000 ; min à partir de 60 000 ; h à partir de 3 600 000 ; 1 décimale | UI §1.7 | [V] | Identique (formateur dans `ogh-model`). |
| Macro : texte | **≤ 150** caractères | UI §5 | [V] | Identique. |
| Macro : pas de défilement | 3 chiffres au plus | UI §5 | [V] | 1–999. |
| Macro : validation | Codes relâchement avant appui, appui sans relâchement (clavier et souris) | `/macros/validate` | [V] | Validation locale, mêmes codes. |
| Arguments de lancement | ≤ 10 étiquettes × **128** caractères | UI §4 | [V] | Identique. |
| Étiquettes de partage | ≤ 10 × **15** caractères | UI §4 | [V] | (Communauté supprimée.) |
| **Éclairage : période** (CYCLE, BREATHING, zones v2) | **1000–20000 ms**, diviseur 200 (≈ pas de 95 ms), inversé | UI §5 `H1` | [V] | 1000–20000 ms, pas 100 ms, affichage inversé (« vitesse »). |
| Éclairage : luminosité | **1–100 %** | UI §5 | [V] | Identique. |
| Éclairage : saturation | **0–255** affichée en % | UI §5 | [V] | Idem, affichée en %. |
| Éclairage : RIPPLE | 2–200 ms, pas 1 | UI §5 | [V] | P2. |
| Éclairage : STARLIGHT / signature | vitesse 100–10000 ms ; étoiles 5–100 | UI §5 | [V] | P2. |
| Éclairage : ECHO_PRESS | 1000–10000 ms, diviseur 100, inversé | UI §5 | [V] | P2. |
| Éclairage : CUSTOM | luminosité 50–100 %, pas 2 | UI §5 | [V] | P2. |
| Éclairage : SNIPE_PULSE_CP / KITT | taux 32–64 (inversé) ; recouvrement 1–100 % | UI §5 | [V] | P2. |
| Images clés : vitesse | **50–1000 ms, pas 10**, inversée | UI §5 | [V] | P2. |
| LIGHTSYNC intégré : fréquence d'images | **50–100 %, pas 2** → `frameRate = floor(32 / (v/100))` | UI §5 | [V] | P1, identique. |
| Atténuation | presets 75 / 50 / 25 / 0 % | UI §5 | [V] | Identique. |
| Curseur par défaut | 50–1000, diviseur 50 | UI §4 | [V] | Les valeurs sont toujours explicites. |
| **Webcam : zoom** | **100–400**, pas 1, défaut 100 | capability live | [V] | Identique. |
| Webcam : panoramique et inclinaison | **−72000 à +72000**, pas 3600, défaut 0 ; inactifs au zoom minimal | capability live | [V] | Affichés en degrés (÷ 3600 → ±20°). |
| Webcam : luminosité, contraste, saturation, netteté | **0–255**, pas 1, défaut 128 | capability live | [V] | Identique. |
| Webcam : balance des blancs | **2000–7500 K**, pas 1, défaut 4000, auto ou manuelle | capability live | [V] | Pas d'affichage de 50 K (proposition). |
| Webcam : mise au point | **0–255**, défaut 1, auto ou manuelle | capability live | [V] | Identique. |
| Webcam : exposition | 10 crans (1/2000 … 1/17 s), défaut auto | capability live (`valueMap`) | [V] | `Slider` discret indexé sur la table. |
| Webcam : gain | 16 crans (100 … 1600), défaut 100 | capability live | [V] | Idem. |
| Webcam : HDR | 0/1 | capability live | [V] | `Switch`. |
| Webcam : anti-scintillement | {50, 60} Hz, défaut 60 | capability live | [V] | `ToggleGroup`. |
| Webcam : champ de vision | {78, 90}° | MP §4.6 | [V] | `ToggleGroup`. |
| Webcam : micro | mode {1 = mono, 2 = stéréo}, défaut 2 | capability live | [V] | `ToggleGroup`. |
| **EQ paramétrique** | gain **±6 dB** ; Q **0,031–7,969**, pas 0,03125 ; fréquence **20–20 000 Hz** (échantillonnage 48 kHz) | UI §5 | [V] | P2. |
| EQ graphique (presets) | 10 bandes, gains observés de −17 à +7,68 dB | MP §4.2 | [V] | P2. |
| Pro EQ / Centurion | 5 bandes, −2 à +4 | MP §4.3, §4.4 | [V] | P2. |
| Avatar | ≤ 10 Mo ; png, jpeg, gif, bmp | UI §5 | [V] | (Compte supprimé.) |
| Mot de passe | ≥ 8 caractères | UI §5 | [I] | (Compte supprimé.) |
| DFU | batterie ≥ 15 % | UI §5 | [V] | (Hors périmètre.) |
| Calibration du capteur | 60 s d'expiration | UI §5 | [V] | P2. |
| Notification | 5000 ms ; persistante si < 0 ; finalisation DFU 30 000 ms | UI §4 | [V] | `Notification` 5 s ; `autohide(false)` avec actions. |
| Nom d'appareil | longueur max fournie par l'appareil | `GET_DEVICE_GIVEN_NAME_MAX_LENGTH` | [V] | Identique ; 32 par défaut si l'appareil ne fournit rien (proposition). |

---

## 8. Points ouverts

- Côté exact du rail d'outils dans G HUB (gauche ou droite selon le thème v2) : [?]. Open G HUB
  choisit la gauche.
- Nombre minimal de niveaux DPI dans G HUB : [?].
- Prise en charge des font features OpenType (`tnum`) par GPUI : [?], à vérifier.
- Noms exacts des champs de `ThemeColor` dans gpui-component 0.9.1 : [?], à confirmer lors de
  l'implémentation de `ogh-ui::tokens`.
- Coloration syntaxique Lua dans `Editor` (configuration de langage du module `highlighter`) : [?].
