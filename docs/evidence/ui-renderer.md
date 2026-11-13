# G HUB 2025.3 (build 489832) renderer UI: behavioural and structural description

Scope: the Electron renderer bundle (`asar/app.min.js`, 5.3 MB, single line; `asar/app.min.css`, 674 KB), `asar/index.html`, `asar/main.js` and `asar/preload.bundle.js`. Where it helps, I cross-checked against the installed depot strings (`/mnt/c/ProgramData/LGHUB/depots/489832/core/data/strings/common/en-US.yaml`) and the live websocket capture already in `live/msgs*.json`.

This file describes behaviour and structure only. No proprietary code or assets are reproduced beyond short identifying literals: string keys, class names and constants.

**Legend**
- **VERIFIED**: read directly from the bundle, CSS, main.js or captured traffic. A search anchor is given.
- **INFERRED**: deduced from names, structure or context, without tracing the full code path.

**Offsets.** Offsets are approximate. Values marked `b:` are `grep -b` byte offsets. Unmarked values are Python character offsets, which differ from byte offsets by fewer than 1,200 because the file has 1,201 non-ASCII bytes, the first at byte 222559. Always prefer the quoted anchor string for lookups.

**Supporting artefacts produced** (all in the scratchpad):
- `scripts/strings_an.py`, `scripts/css_an.py`, `scripts/reducers.py`: the analysis scripts.
- `strings/en-US.yaml` and `strings/en.json`: a copy of the English string table (3,919 keys), kept for analysis only. **Do not redistribute it.** It is Logitech copyrighted text.
- `reports/ui_string_keys_by_area.txt`: every key grouped by feature area, with a referenced/unreferenced flag.
- `action_types.txt`: 678 action-type names. `reducers.txt`: the action types handled by each reducer slice.
- `css_report.txt`: the full CSS token statistics.

---

## 0. App shell and tech stack

| Item | Finding | Status |
|---|---|---|
| Window | `minWidth:1024,minHeight:768,frame:!1,show:!1,backgroundColor:"#000",titleBarStyle:"hidden",title:"LGHUB"`, default 1024×768 (main.js). The window is frameless; the custom chrome sends the IPC messages `MINIMIZE`, `MAXIMIZE` (toggles unmaximize) and `CLOSE_WINDOW`. | VERIFIED |
| index.html | `<html data-theme="GHUB">` contains `#root` (the app) and `#modal` (the portal target for modals). CSP: `object-src 'none';font-src 'self'`. | VERIFIED |
| Framework | React 18 (license header), redux plus redux-saga, react-router v5 (`computedMatch`, `withRouter(` at b:1446794). Router history is created by `const jJ=fe()` (a history object with `.entries`, `.goBack()`, `.push`). It is a memory history: `jJ.entries` is used at b:3904698. | VERIFIED (memory history INFERRED from `.entries`) |
| Immutable state | Reducers use `e.merge(...)`, `e.setIn([...])` and `(0,Qr.Map)()` (Immutable.js maps plus seamless-immutable `asMutable`). | VERIFIED |
| Localization | A `react-localization`-style object: `rte.STRINGS=new ite.default({default:{}})` with `formatString` (b:1994861). | VERIFIED |
| Design system | Internal "DLS" component library, accessed as `ene.*` (counts): `Icon` 233, `Button` 133, `Tooltip` 89, `TextField` 44, `Select` 43, `Dialog` 40, `Checkbox` 24, `Slider` 16, `Switch` 15, `RadioButton` 9, `ProgressIndicator` 5, `TabBar` 4, `TabbedViews` 2, `Docker` 1, `Image` 1. CSS classes are prefixed `dls-` (3,013 rule uses) and `gdls-` (335). The library also bundles some MDC (Material) CSS (`mdc-ripple…`). | VERIFIED |
| Other libraries present | `ReactModal__Overlay` / `ReactModal__Content` / `ReactModal__Body--open` (react-modal); `react-draggable` (18 hits); `rc-slider` (CSS keyframes `rcSliderTooltipZoomDownIn`); react-transition-group (`CSSTransition`, `TransitionGroup`); `react-tooltip` (class `.react-tooltip`); emoji-mart (`.emoji-mart-*`, used for the macro "TEXT & EMOJIS" step); Sentry (21 hits). **react-color is not present**: the colour picker is custom (`.color-picker`, `.hue-picker`, `.spectrum`, `.spectrum-pointer`). There is no Monaco or CodeMirror: the Lua editor is a separate native window (see §1.6). | VERIFIED |
| Runtime UI tech | Canvas 2D is used for previews (11× `getContext("2d")`), with 34× `requestAnimationFrame` and no WebGL. HTML5 drag and drop is used (61 `onDragStart`, 12 `dataTransfer`) alongside react-draggable. | VERIFIED |

---

## 1. Navigation and screens

### 1.1 Routes (react-router)

**VERIFIED.** Anchor: `HJ={home:"/home"` (b:1862025).

```
HJ = { home:"/home", user:"/user", splash:"/splash", settings:"/settings",
       onboarding:"/onboarding", featureOnboarding:"/feature-onboarding",
       releaseNotes:"/release_notes", device:"/device", overlay:"/overlay" }
```

**Route table.** **VERIFIED.** Anchor: `Cot=[{path:HJ.splash` (~5274838). Each route is rendered as `<Re path component>` inside a switch-like container (`eHe`).

| Path | Component (minified) | Screen |
|---|---|---|
| `/splash` | `aYe` | Splash / loading. `z1.SPLASH="splash-screen"`. |
| `/release_notes` | `pYe` | Release notes. Shown after an update until `releaseNotesSeen`, then routes to `location.state[0].next` or `/settings` (`routeToNextPage`). |
| `/onboarding` | `eZe` | First-run onboarding / email opt-in. |
| `/feature-onboarding` | `MYe` | Feature tours. Takes the param `{feature: FKC_FEATURE_OVERLAY \| DYNAMIC_SWITCHES_FEATURE_OVERLAY}`. |
| `/settings` | `hKe` | App settings page. |
| `/home` | `iYe` | Home (device list or carousel). |
| `/device` | `q5e` → `H5e` | Device configuration page. Redirects to `/home` if there is no active device and no overlay, or if the device state is `NOT_CONNECTED`. |
| `/overlay` | `Sot` → `Eot` | Full-screen overlay host (see §1.3). |
| `/user` | (no route entry) | Defined in `HJ` but not in `Cot`. Probably legacy (INFERRED). |

**Boot routing logic.** **VERIFIED**, in `Iot`, which immediately follows `Cot`:
1. If `!applicationReady`, go to `/splash`.
2. Else if `!showEmailOptin`, go to `/onboarding` with `{next:"/home"}`.
3. Else if `!releaseNotesSeen`, go to `/release_notes` with `{next:"/home"}`.
4. Else go to `/home`.

**Navigation helpers.** **VERIFIED** (b:1862361):
- `KJ(path)`: is the current pathname equal to `path`.
- `WJ()`: goBack, unless already on home.
- `zJ(path, state)`: push.

**Deep links.** **VERIFIED.** `globalThis.getInitialDeepLinkUri` and `onDeepLinkReceived` are matched against `/device\/([^/]+)/`. The captured group is matched to `deviceUnitId`. The device is selected only if its state is ACTIVE and it has a device image. Navigation then goes to `/device`. For a CAMERA device type, the menu is set to WEBCAM.

**Route transition.** **VERIFIED** (CSS):
- `home-route-trans` CSSTransition: enter is opacity 0→1 over `.35s ease-out`, and `#header` and `.carousel-container` scale 0.8→1. Exit is opacity 1→0 over `.2s ease-out`.

### 1.2 Global side navigation ("new navigation")

**VERIFIED.** Anchor: `NEW_NAVIGATON_HOME` (~4029323). It is a `ene.Docker` drawer (`classes:"ghub-side-dock"`, `closeOnBlur`) containing a tree nav with `id:"appSideNav"` and `className:"ghub-side-navigation"`. It is toggled by `#sideNavToggleButton` (hamburger), which is shown only when no overlay is open and community view is closed. The Escape key closes it.

| Item value | Label key (English value) | Action |
|---|---|---|
| `home` | `NEW_NAVIGATON_HOME` ("Home") | Route `/home`. |
| `gamesandapps` | `APPLICATION_OVERLAY_APPLICATIONS_TITLE` ("Games & Applications") | Opens the overlay `APPLICATIONS_OVERLAY`. |
| `community` | `NEW_NAVIGATION_COMMUNITY` ("Community") | Goes to `/home` and sets `communityVisible=true` (the community view is a panel over home). |
| `resources` | `NEW_NAVIGATION_RESOURCES` ("Resources") | Opens children: `logitechg` ("Logitech G", external URL) and `support` ("Support", external URL), both via `openExternal`. |
| `settings` | `NEW_NAVIGATION_SETTINGS` ("Settings") | Route `/settings`. |

Extra items: `xme=[]` and `Ome={}` are empty extension points. **VERIFIED**

### 1.3 Overlays (stacked full-screen panels on `/overlay`)

**VERIFIED.** Overlay ids are listed at anchor `wm="ACCOUNT",Lm="DEVICE_SETTINGS"` (b:~1538027). The renderer switch is at anchor `case"APP_SETTINGS":i=(0,l.jsx)(fKe` (~5272664).

- `SET_ACTIVE_OVERLAY` (`ua`) pushes an overlay onto a stack (`RJ(appState)` gives the list).
- The container class is `overlay above|below`. The animation is `overlay-animation-from-above` or `overlay-animation-from-below`, `.35s` each, depending on `overlayStackHasGrown`.
- `.overlay-scrim` sits at z-index 1001. `.overlay` sits at 1016.
- Back is performed by `NAVIGATE_BACK_AND_UPDATE_DEVICE` / `hideActiveOverlay`.

| Overlay id | Component | Screen (inferred from strings and CSS) |
|---|---|---|
| `ACCOUNT` | `Y5e` | Logitech account / login / profile setup (`COMMUNITY_LOGIN_*`, `PROFILE_SETUP_*`). |
| `ANALYTICS_USER_PROMPT_OVERLAY` | `X5e` | Rating prompt ("Rate your G HUB experience", `ANALYTICS_PROMPT_*`). |
| `"APP_SETTINGS"` | `fKe` | Settings content in overlay form (same as the `/settings` body). |
| `DEVICE_SETTINGS` | `mot` | Per-device global settings ("sprocket": `SETTINGS_SPROCKET_DEVICE` = "{DEVICE} SETTINGS"). |
| `MACRO_EDITOR` | `Mje` | Macro editor (§1.7). |
| `ACTION_EDITOR_OVERLAY` | `URe` | Integration action editor. |
| `APPLICATIONS_OVERLAY` | `a7e` | Games & Applications: profile manager (§1.5). |
| `PROFILE_OVERLAY` | `_7e` | Profile details: rename (max 64 chars), persistence, script. |
| `COMMUNITY_PROFILE_VIEW_OVERLAY` | `zrt` | Community author page. |
| `PROFILE_CREATION_OVERLAY` | `g7e` | Add profile. |
| `PROFILE_SHARING_OVERLAY` | `m7e` | Share profile to community. |
| `LIGHTING_EFFECT_SHARING_OVERLAY` | `S7e` | Share lighting effect. |
| `PROFILE_PROGRESS_OVERLAY` | `b7e` | Profile upload progress. |
| `LIGHTING_EFFECT_PROGRESS_OVERLAY` | `y7e` | Effect upload progress. |
| `PROFILE_DOWNLOAD_OVERLAY` | `N7e` | Community profile detail / download. |
| `LIGHTING_EFFECT_DOWNLOAD_OVERLAY` | `R7e` | Community effect detail / download. |
| `ONBOARD_OVERLAY` | `V7e` | On-board memory manager. |
| `SURFACE_TUNING_OVERLAY` | `n6e` | Mouse surface tuning wizard. |
| `SCRIPTING_OVERLAY` | `$6e` | Lua script manager (name/description form; editor is native). |
| `INTEGRATION_OVERLAY` | `Tke` | Integration (applet) detail, with tabs GENERAL / LED / ACTION (`INTEGRATION_TAB_NAME_*`). |
| `DEVICE_SPLASH_OVERLAY` | `Wrt` | New-device intro slideshow (`.device-slide-show-container`, skip button). |
| `DFU_RELEASE_NOTES_OVERLAY` | `xat` | Firmware update release notes and sequential DFU (device then receiver). |
| `SCREEN_SAMPLER_REGION_EDITOR_OVERLAY` | `Tat` | Screen-sampler region editor (lighting). |
| `EFFECT_EDITOR_OVERLAY` | `Rat` | Keyframe ("ANIMATIONS") lighting effect editor. |
| `APP_LAUNCH_OVERLAY` | `yje` | "Launch application" editor (arguments tag list). |
| `NON_INTERACTIVE_DEVICE_NOTICE_OVERLAY` | `wat` | Notice. Adds class `overlay-non-iteractive`. |
| `SENSOR_CALIBRATION_OVERLAY` | `_ve` | Sensor (DPI) calibration / tuning (`.TuningDialogFullWindow`, z-index 9999). |
| `DEVICE_RECOMMENDATION_OVERLAY` | `Mat` | Device recommendation (marketing). |
| `FKC_FEATURE_OVERLAY`, `DYNAMIC_SWITCHES_FEATURE_OVERLAY` | (route `/feature-onboarding`) | Feature tours. |

Analytics page-name map: `z1={DEVICE_SETTINGS:"device-settings",SPLASH:"splash-screen",COMMUNITY_VIEW:"community-view-screen",DEVICE_SPLASH_OVERLAY:"onboard-overlay",MACRO_EDITOR:"macro-editor",INTEGRATIONS:"integration-overlay",PROFILES:"profile-overlay",SETTINGS:"app-settings-screen",HOME:"home-screen",PROFILE_OVERLAY:"profile-details-overlay"}` (b:1880059). The device page name is `device-config-<menu>` or `fkc-device-config-<menu>`. **VERIFIED**

### 1.4 Home (`/home`)

**VERIFIED** unless marked. Anchor: `className:nne()("GhubHome",`.

**Root and header**
- Root `div.GhubHome` gets the modifier `NoDevice` when no devices are connected, plus `windows` on Windows.
- `header.GhubHomeHeader` holds two toggle buttons (`role:"switch"`): `HOME_LIST_VIEW` ("List View", icon `LIST_VIEW`) and `HOME_CARD_VIEW` ("Tile View", icon `TILE_VIEW`).
- The chosen layout is persisted with `SET_HOME_LAYOUT` (`"list"` vs tile).
- A legacy horizontal carousel also exists in CSS: `.carousel-container` (`max-height:40vh`, `overflow-x:scroll`, items with `margin 0 40px`, `max-height 400px`, left/right arrows). Its selection is persisted per key: `carouselItemSelected_<n>` / `CAROUSEL_ITEM_SELECTED`.

**Empty state.** `NoDevices` with `NO_DEVICES_DETECTED` = "Connect Your {BRAND} Gear". `{BRAND}` is auto-injected by `STRING()`.

**Device card states**, from `wC..BC` constants (b:~1545000):

| State | Label key | English value |
|---|---|---|
| ABSENT | (hidden) | |
| PRESENT | `HOME_DEVICE_PRESENT` | "Connecting..." |
| NOT_CONNECTED | `HOME_DEVICE_NOT_CONNECTED` | "Inactive" (tooltip "Please wake up or power on your device.") |
| PENDING | | "Setting up..." |
| LOADING_RESOURCES | | "Loading resources..." |
| REQUIRES_UPDATE | | "Firmware update required" |
| INITIALIZING | | "Initializing..." |
| ACTIVE | | |
| BLOCKED | `HOME_DEVICE_DRIVER_BLOCKED` | "DRIVER BLOCKED" (link "Unblock driver") |

**Card tooltips.** Active profile; on-board memory mode status; connection type; battery (`Full` / `Good` / `Low` / `Critical`, or "~{MILEAGE} hours remaining"); PowerPlay; volume; rename device; DFU available / required.

**Card styling.** Card CSS uses `--device-card-linear-gradient-start` / `-stop` (12 uses) and `card-animation`.

**Recommendation tile.** `recommendation-card` has a close button and "Discover". It is controlled by the `recommendation` reducer and the setting `SETTINGS_RECOMMENDATIONS`.

**App header** (`.g-app-header`, `position:fixed`, `z-index:1001`, `padding-top:32px`, `--app-header-height:96px`), present on home and device pages:
- back button
- `ProfilesSelect`: profile drop-down with search field (`HOME_SEARCH_PROFILES` "Search profiles..."), footer "Manage Profiles", `max-width:360px`, `background:#111`, `radius 8px`
- `#account-avatar`
- When the device is in on-board mode, the selector lists on-board slots instead, and the special item `Dze` opens `APPLICATIONS_OVERLAY`.

**Community view.** `.community-view-container`, z-index 1003. It is a panel over home with search, tag cloud, sort and filter.
- Sort options: `NE=["MOST_POPULAR","MOST_DOWNLOADED","ALPHABETIC","MOST_RECENT","TRENDING"]`, default `MOST_POPULAR`.
- Categories: `ALL`, `PROFILE`, `LIGHTING_EFFECT`, `AUDIO`, `MOUSE_SETTINGS_ADVANCED`, `INPUT_PRESET`.
- "My uploads" sections come from `bS` (b:~1540500).

### 1.5 Device page (`/device`)

**Layout.** **VERIFIED**
- `#device-view` contains a device canvas: a device image with slot markers and the `.device-canvas-header`.
- A right/left panel `#device-panel` contains the content panel `.panel-wrapper > .panel`, rendered by `y5e` on the `deviceMenu` switch.
- The menu icon bar is `.panel-menu-wrapper` (`role:"navigation"`, aria `ARIA_LABEL_NAVIGATION_MENU` = "Device settings navigation menu").
- Each icon is `.menu-icon-wrapper.<class>`, with `data-tooltip` taken from `KEY_STRING("TOOLTIP_<CLASS>")`, tooltip position right, and keyboard activation.
- Device V2 theme: `.theme-v2`. Zoom state adds `.elevated-surface-1`.
- Canvas features: zoom (`SET_ACTIVE_DEVICE_ZOOM`), slot markers with selected/hovered/drag-over states, legends toggle, full-screen canvas (`isFullScreenCanvas`), and `Gv="RPM-PATTERNS"` lighting.

**Menu availability by device type.** **VERIFIED.** The function is `VQ` (anchor `VQ=function(e,t,n){var i=[];return n.isHeadset()`):
- **Headset**:
  - PARAMETRIC_EQ + PARAMETRIC_MIC_EQ if advanced parametric EQ, otherwise ACOUSTICS.
  - Microphone: MICROPHONE (Blue VO!CE), or MICROPHONE_BLUEVOICE_2 + SAMPLER, or SAMPLER.
  - ASSIGNMENTS, LIGHTING, ROUTING (audio mixing matrix).
- **Earbuds**: EARBUDS, MICROPHONE.
- **Mouse**: DPI or DPI_ADVANCED (`hasDpiV2`), ASSIGNMENTS, LIGHTING, BHOP (bunny hopping).
- **Shifter/handbrake**: ASSIGNMENTS, SHIFTER_HANDBRAKE.
- **Otherwise** (keyboards, mics, cameras, wheels…):
  - MICROPHONE / MICROPHONE_BLUEVOICE_2 and ILLUMINATION_LIGHT
  - SAMPLER
  - MICROPHONE_LIGHTING or LIGHTING
  - HEADPHONE_JACK
  - ASSIGNMENTS (also when FKC is supported)
  - DYNAMIC_SWITCHES
  - DPI / DPI_ADVANCED
  - ACOUSTICS (audio devices without jack that are not mics)
  - keyboard: ADVANCED_GAME_MODE or DISABLED_KEYS (Game Mode)
  - charge pad: CONNECT
  - camera: WEBCAM (+ WEBCAM_MICROPHONE)
  - wheel: WHEEL, PEDALS, SHIFTER_HANDBRAKE (unless separate devices exist), RPM-PATTERNS
  - pedals: PEDALS
  - adapter: RACING_ADAPTER

The active menu is persisted per model in storage: `activeDeviceMenu-<deviceModel>`.

**Menu → panel → tooltip label.** **VERIFIED**: anchor `switch(this.props.deviceMenu){case Rv:`; tooltips via `case"TOOLTIP_…"` in `KEY_STRING`.

| Menu const | Panel comp | Tooltip / header (English) |
|---|---|---|
| LIGHTING | `D3e` (v2) / `b1e` | "LIGHTSYNC" |
| ASSIGNMENTS | `_Se` (FKC) / `FJe` | "Assignments" |
| DISABLED_KEYS / ADVANCED_GAME_MODE | `VJe` / `HSe` | "Game Mode" |
| DYNAMIC_SWITCHES | `l0e` | |
| BHOP | `QUe` | |
| DPI | `KJe` | "Sensitivity (DPI)" |
| DPI_ADVANCED | `Eve` | (Advanced DPI canvas) |
| ACOUSTICS | `bJe` | "Headphones" / "Speakers" |
| EQUALIZER / PRO_EQUALIZER | `zJe` / `C1e` | "Equalizer" |
| PARAMETRIC_EQ / PARAMETRIC_MIC_EQ | `LEe` / `M9e` or `A1e` | |
| ROUTING | `w1e` | |
| CONNECT | `UJe` | "Connection" |
| WEBCAM / WEBCAM_MICROPHONE | `B4e` / `a5e` | "Webcam" / "Microphone" |
| ILLUMINATION_LIGHT | `ZJe` | "Light" |
| WHEEL / PEDALS / RPM-PATTERNS | `_5e`, `E5e`, `d4e` (v2) | |
| MICROPHONE / MICROPHONE_BLUEVOICE_2 | `y1e` / `MJe` | |
| SAMPLER | `N9e` / `S9e` | |
| HEADPHONE_JACK | `YJe` | |
| MICROPHONE_LIGHTING | `T1e` | "Lighting" |
| RACING_ADAPTER | `d0e` | |
| SHIFTER_HANDBRAKE | `q1e` | |
| `"LOW_POWER"` | (missing; logs "ContentLowPower component is missing!") | |

**Sub-tabs** (strings, VERIFIED):
- Assignments: `COMMANDS | KEYS | ACTIONS | MACROS | SYSTEM` (+ `AUDIO`, `PRESETS`, `EFFECTS`, `AUDIO SAMPLES`, `LIGHTING` for audio and other devices). The SYSTEM submenus are Audio, Media, Mouse, Editing, G HUB and Launch Application.
- Lighting: `PRESETS | FREESTYLE | ANIMATIONS` (`DEVICE_LIGHTING_TAB_LABEL_*`).
- Microphone: `BLUE VO!CE | EFFECTS | INPUT`.

**Device settings ("sprocket") overlay.** It gathers per-device global settings. The action types in `device`/saga confirm each setting:
- on-board memory mode toggle ("ON-BOARD MEMORY MODE")
- report rate, wireless report rate
- battery
- sleep timer
- angle snapping
- lights-off timer
- startup and shutdown effects
- DPI always-on
- Fn inversion
- factory reset (`DEVICE_SETTINGS_DIALOG_FACTORY_RESET_TITLE`)
- device rename (`SET_DEVICE_GIVEN_NAME`; the max length is device-provided: `GET_DEVICE_GIVEN_NAME_MAX_LENGTH`)
- Bluetooth host management
- PowerPlay charge control

### 1.6 Games & Applications / profiles (`APPLICATIONS_OVERLAY`)

**VERIFIED** (strings plus overlay ids).

**Application list tabs.** `APPLICATION_OVERLAY_TAB_ALL_GAMES_APPS` "All", `…ACTIVE…` "Active", `…DISABLE…` "Disabled" and `…UNINSTALL…` "Uninstalled", each with an explanatory tooltip.
- Search: `APPLICATION_OVERLAY_TAB_SEARCH`.
- Scan: `SCAN NOW` / `SCANNING…` (`RESCAN_FOR_APPLICATIONS`, API `/applications/scan`).
- `ADD GAME OR APPLICATION`.

**Per-application tabs.** `PROFILES | MACROS | INTEGRATIONS | SETTINGS` (`APPLICATION_OVERLAY_TAB_*`, sub-menu stored in `SET_APPLICATION_VIEW_ACTIVE_SUB_MENU`).

**Profile context menu.** `Rename, Copy, Share, Make Default, Make Persistent, Create LUA Script, Disable/Enable, Delete` (`USER_PROFILE_CONTEXT_MENU_*`). Duplicate naming uses `APPLICATION_OVERLAY_PROFILE_DUPLICATE_COPY_NAME` = "{PROFILE} copy". The default new name is `PROFILE_NAME_NEW` "New Profile". The default profile name key is `PROFILE_NAME_DEFAULT` "Default".

**Persistent profile.**
- Setting: `APPLICATION_SETTINGS_PERSISTENT_PROFILE_*`. When set, it overrides automatic switching.
- Per-feature lock icons: `PERSISTENT_*_ON/OFF` tooltips, `VALIDATE_PERSISTENT_FEATURES`.

**Profile activation.** A notification reads "{APPLICATION_NAME} {PROFILE_NAME} is now active." with a confirm-switch prompt.

**Lua scripting** (`SCRIPTING_OVERLAY` plus native editor):
- The UI provides "ACTIVE LUA SCRIPT", "CREATE A NEW LUA SCRIPT" and "EDIT SCRIPT".
- While editing, it shows "Close LUA window to save script".
- The editor's own strings are `BACKEND_SCRIPTING_LUA_EDITOR_*` (Save & Run, Import, Export, Scripting API, Lua Online Reference, Console), i.e. they live in the backend/native editor. INFERRED: the Qt editor is in `core_qt_win`.
- API paths: `/script/editor/content`, `/script/editor/output`, and the actions `GET_SCRIPT_NEW`, `SET_SCRIPT_NAME`, `SET_SCRIPT_DESCRIPTION`, `SET_SCRIPT_DUPLICATE`, `SET_SCRIPT_DELETE`.

### 1.7 Macro editor (`MACRO_EDITOR` overlay)

**VERIFIED** (strings and the macro model at anchor `defaultDelay:50,useDefaultDelay:!0`).
- **Type selection.** NO REPEAT, REPEAT WHILE HOLDING, TOGGLE, SEQUENCE, each with help text. A SEQUENCE has three lanes: ON PRESS, WHILE HOLDING and ON RELEASE (`pressActions`, `holdActions`, `releaseActions`, plus `toggleActions` and `simpleActions`).
- **Add steps.** RECORD KEYSTROKES (input tracker: `/input_tracker/start|stop|events|options`), TEXT & EMOJIS, ACTION (integration), LAUNCH APPLICATION, SYSTEM, DELAY, PRESET, EFFECT, SAMPLE.
- **Options.** "USE STANDARD DELAYS" (default delay 50 ms, recorded delays otherwise), SHOW KEY DOWN/KEY UP, MACRO COLOR (SELECT / NO COLOR), and ADVANCED MODE / BACK TO SIMPLE MODE (warns about losing changes).
- **Delay display.** `abbreviateNumber` shows ms, then s at ≥1000, min at ≥60,000 and hours at ≥3,600,000, with one decimal place.
- **Validation** (backend): see §5.

### 1.8 Settings (`/settings`)

**VERIFIED.** Anchor `hKe=function`; layout tokens at ~3,940,000–4,030,000.
- Header: back button plus title `NEW_NAVIGATION_SETTINGS`.
- Tabs: `SETTINGS_GENERAL_TAB` "General", `SETTINGS_UPDATES_TAB` "Updates", `SETTINGS_ANALYTICS_TAB` "Analytics", `SETTINGS_ABOUT_TAB` "About", plus "MY GEAR" (`APPLICATION_SETTINGS_TAB_MY_GEAR`: "Click on your gear to view or change global settings"). The tab is stored with `SET_SETTINGS_TAB`.

**General** sections, in order:
1. **General Settings**
   - `#lighting-sleep-toggle` "Turn off lighting after user inactivity"
   - `#allow-illumination-toggle` "Allow games and applications to control illumination" (disabled with a tooltip when Windows Dynamic Lighting controls it)
   - `#toggle-autolaunch` "Always start after logging in"
2. **Notifications**: `#notification-setting-toggle` "Allow desktop notifications"; `#device_recommendation-setting-toggle` "Recommendations".
3. **Persistent Profile**: a Select, with "NONE" and help text.
4. **Language**: a Select over 19 locales.
5. **G HUB Onboarding**: `#settings-show-tutorial-btn` "SHOW TUTORIAL AGAIN" (resets coach marks).
6. **Support**: `#settings-pairing-tool-btn` "Device Pairing Tool", `#settings-update-receiver-btn`, and the G HUB Manual link.

**Updates**
- Hidden debug block: `#debugMode`, with channel / password / access-token text fields.
- `#automatic-updates-setting-toggle`.
- `#settings-updates-check` button, whose label cycles through the states: NOT READY YET → CHECK FOR UPDATE → CHECKING… → DOWNLOAD UPDATE → DOWNLOADING… → PROCESSING FILES… → INSTALL UPDATE, with "UPDATE ERROR, CLICK TO RETRY" and "UNSUPPORTED OS" as error states.
- "Current Software version": `#settings-updates-app-version` opens `/release_notes`; shift-click toggles debug.
- Logging section: start, collect logs, stop, with a `ProgressIndicator`.

**Analytics**: `#analytics-toggle` "Share my usage data", `#analytics-error-log-toggle`, and a send-feedback link.

**About**: logo, "{BRAND} G HUB", version, copyright "© 2004 - {YEAR}", and links for EULA, manage email and privacy policy. "Send Error Report" opens a dialog with a context textarea and an attachment table (file name, location).

### 1.9 Other screens and flows (VERIFIED from strings and action types)

- **Pairing tool** (`#pairing-tool-modal`, `SET_OPEN_PAIRING_TOOL`): receivers list, pair and unpair (with confirm "Unpair device?"), audio pairing, DFU-required warnings, wrong-device warnings and report-rate-limit warnings.
- **Firmware update (DFU) notifications**: available / required / progress / finalizing / success / error / blocker states (`NOTIFICATION_DFU_*`, ~37 keys). Blockers include: low battery (<15%), connect USB, power cycle, remove Bluetooth, undocked. The progress toast uses `progress` and `timeout:3e4`.
- **Onboarding**: first-run slides (`.onboarding-slides-container`, z-index 1016), email opt-in, profile setup (username required, avatar).
- **Coach marks**: tutorial bubbles (`COACH_MARKS_*`, `SHOW_COACH_MARK`, `RESET_COACH_MARKS`).
- **Crash screen**: dialog `#crash-handler-dialog` "Something went wrong...🙁", "Please press the RESTART button…", Sentry reference id with copy-to-clipboard, buttons RESTART (`window.location.reload()`) and SEND FEEDBACK.
- **Backend disconnect**: `APPLICATION_ERROR_WEBSOCKET_CONNECTION_NOTIFICATION` "The application encountered a critical problem. It will restart shortly."
- **Settings write errors**: "Permissions need updating…" with TRY FIX / DISMISS. Also "Your G HUB settings were loaded from a backup file…".
- **Integrations / applets**: the list (`/api/v1/integrations`) has install, enable, launch type and config options. Overwolf extensions and LPS plugins (Logi Plugin Service; marketplace install modal `lps-plugin-install-modal`) are also covered. Applet string areas: `APPLET_OBS_*`, `APPLET_SLOBS_*`, `APPLET_DISCORD_*`, `APPLET_OW_*` (103 keys; most are rendered by backend applets, and only 11 are referenced in the renderer).

---

## 2. Localization

**Loading mechanism.** **VERIFIED**
1. At start-up, `jte` (the initial request list, anchor `jte=[{verb:Sx,priority:!0,path:KK,action:Yp,payload:{packages:[WK]}}`) sends **GET `/resources/localized_packages`** with payload `{packages:["core/data/strings/common"]}`.
2. The response dispatches `ON_GET_STRINGS`. `rte.setLanguage(payload)` then iterates `payload.packages[].strings` and calls `STRINGS.setContent({default: strings})`.
3. The bundle ships **no** English values: `new ite.default({default:{}})` starts empty.
4. Device-specific packages (`device.getStringPackage()`) are appended and re-requested via `GET_STRINGS` when devices change.
5. On a language change (`SET_LANGUAGE`), the UI SETs `/configuration` `{…configuration, language}`, then re-requests strings, `/resources/release_notes` and `/dfu/info`.
6. Live capture: sending a malformed payload returns `INVALID_ARG "Wrong payload format!"` (msgs2.json, msgId 39).

**Local fallback IPC.** **VERIFIED** (main.js, anchor `ipcMain.handle(eI.GET_LOCAL_STRINGS`). `preload` exposes `getLocalStrings(lang, packages=[])` → `ipcRenderer.invoke("GET_LOCAL_STRINGS", …)`.
- main.js reads `<__dirname>/../../../../strings/<pkg>/<lang>.yaml` for `["common", …packages]`.
- It uses a trivial line parser: it skips lines whose first non-blank character is `#`, splits on the first `:` and strips surrounding quotes.
- It is guarded by `eP()`. INFERRED: an installer / no-backend condition; the `INSTALLER_*` and `UNINSTALLER_*` keys are consumed there.

**On-disk format.** **VERIFIED**: `depots/489832/core/data/strings/common/<locale>.yaml`. It is a flat `KEY: value` YAML with `#` comments describing context. There are 3,919 keys in en-US.

**Formatting helpers** (globals). **VERIFIED**, at b:1994861:
- `STRING(key, {PARAMS})` calls `formatString`. `{BRAND}` is auto-filled with the brand name (`jY()`).
- `UPPERCASE` / `LOWERCASE` / `LOCALE_STRING` are locale-aware via `LOCALE()`.
- `KEY_STRING(id)` maps backend identifiers to string keys: zones (`ZONE_PRIMARY` → `DEVICE_LIGHTING_ZONE_NAME_PRIMARY` …), macro validation codes (`KEY_UP_BEFORE_DOWN` → `MACRO_EDITOR_ERROR_KEY_UP_BEFORE_DOWN` …) and `TOOLTIP_*` menu labels.
- Placeholders use `{UPPER_SNAKE}`.

**Languages.** **VERIFIED**: en-US (default), cs-CZ, da-DK, de-DE, es-ES, fi-FI, fr-FR, hu-HU, it-IT, ja-JP, ko-KR, nb-NO, nl-NL, pl-PL, pt-BR, ru-RU, sv-SE, tr-TR, zh-CN, zh-TW.

**Key inventory by area.** **VERIFIED**: format is total keys / keys referenced literally in app.min.js. The full list is in `reports/ui_string_keys_by_area.txt`. Some keys are composed dynamically, for example `"TOOLTIP_".concat(...)` or `ADVANCED_DPI_CANVAS_ADVANCED_LOD_VALUE_`+n, so the "referenced" counts are a lower bound.

| Area | Keys | Area | Keys |
|---|---|---|---|
| DEVICE_MICROPHONE | 297/99 | DEVICE_SETTINGS | 275/215 |
| FKC (full-keyboard customization) | 189/185 | DEVICE_ONBOARDING | 160/13 |
| INSTALLER | 158/9 | DEVICE_LIGHTING | 156/148 |
| APPLICATION_OVERLAY | 110/38 | WEBCAM | 103/89 |
| APPLET | 103/11 | PAIRING | 86/59 |
| MACRO | 86/68 | DEVICE_ASSIGNMENTS | 72/59 |
| HOME | 67/58 | APPLICATION_SETTINGS | 64/51 |
| ASSIGNMENT | 64/64 | ADVANCED_DPI | 64/55 |
| DEVICE_SAMPLER | 64/31 | COMMUNITY_SEARCH | 62/1 |
| DEVICE_ACOUSTICS | 61/31 | RELEASE (notes) | 57/33 |
| NOTIFICATION | 51/29 | WHEEL | 51/47 |
| BACKEND | 50/19 | CONTEXTUAL | 48/48 |
| INTEGRATION | 47/36 | ARIA | 40/37 |
| COMMUNITY_SHARING | 39/39 | SENSOR (tuning) | 39/38 |
| COACH | 37/27 | PERSISTENT | 35/35 |
| ONBOARDING | 31/30 | ERROR (logging) | 27/16 |
| DEVICE_EQUALIZER | 26/26 | PRESET | 26/26 |
| SETTINGS | 24/22 | PROFILE | 23/16 |
| SCRIPTING | 19/17 | DPI + DEVICE_DPI | 26/23 |
| TRAY (system tray, backend) | 14/0 | OSD (on-screen display, backend) | 20/0 |

**Representative English values** (for faithful UX copy; do not ship the verbatim file):
- **Navigation**: Home · Games & Applications · Community · Resources · Logitech G · Support · Settings.
- **Device panel headers**: Assignments · LIGHTSYNC · Sensitivity (DPI) · Equalizer · Headphones · Speakers · Game Mode · Connection · Webcam · Light · Earbuds · Controls.
- **DPI**:
  - "DPI SPEEDS", "REPORT RATE (PER SECOND)"
  - "To delete a DPI speed, drag it off the slider."
  - "To change the current speed to the DPI Shift speed, click this:"
  - "You can only have a maximum of {DPI_LEVELS_COUNT} speeds."
  - "DPI Shift needs to be assigned to a button on your mouse…"
- **Lighting**:
  - EFFECT/EFFECTS, SPEED, RATE (ms), BRIGHTNESS (%), SATURATION (%), OVERLAP (%), STAR COUNT, TRANSITION, CYCLE (direction), SKY/STARS, ECHO COLOR, BACKGROUND COLOR
  - "New Animation", "New Freestyle"
  - Screen sampler: TOP LEFT … CENTER, REFRESH RATE, COLOR BOOST, SMOOTHING
  - Audio visualizer: COLOR MODE FIXED/GRADIENT/REACTIVE, CLIPPING ZONE …
- **Profiles**: "Name this profile", "New Profile", "{PROFILE} copy", "Are you sure you want to delete this profile?"
- **Generic buttons**: YES / NO / OK / CANCEL / CONFIRM / SAVE / DELETE / DONE / DISMISS.

---

## 3. Visual design tokens (`app.min.css`)

All values are VERIFIED counts from `scripts/css_an.py` (the full output is in `css_report.txt`).

### 3.1 Theme mechanism

- The theme is selected with `html[data-theme=…]`. Themes `dark` and `light` are defined in the DLS. G HUB ships `data-theme="GHUB"`, which overlays a few variables on the DLS defaults; the `:root` defaults are dark.
- `--dls-theme-*` variables feed `--dls-color-*` through `var(--dls-theme-x, fallback)`.
- **Effective G HUB palette** (from `:root` fallbacks, `[data-theme=dark]` and the GHUB overrides):

| Token | Value | Use |
|---|---|---|
| `--dls-color-primary-main` | `#1196ff` (rgb 17,150,255). Legacy primary `#00a9e0` is used 74× in hard-coded rules; `--dark-primary-600` is `#1268cb`. | Accent, active, links. |
| primary light / lighter / lightest / disabled | `#1196ffb3` / `#1196ff26` / `#1196ff1a` / `#1196ff66` | Hover and selection fills. |
| secondary | `#9e5dff` (light `…b3`, disabled `…66`) | |
| tertiary | `#ff5e01` | Warnings / G-shift. |
| error | `#f54155` (dark), `#ff4564` (light); legacy hard-coded `#ff003e` 13× | |
| surface | `#212225` (dark) / `#fff` (light) | Cards, panels. |
| background | `#000` (`:root`) / `#101113` (dark) / `#f0f0f0` (light); window background `#000` | |
| surface-medium / disabled | `#aaa` / `#6b6b6b` | |
| outline / outline-high | `#ffffff1a` / `#ffffff4d` | Dividers. |
| on-surface (high-l / medium / disabled) | `#ffffffe6` / `#ffffff99` / `#6a6a6a` (GHUB override) | Text. |
| on-primary | `#fff` | |
| body text | `body{color:#a7a7a8}` and `var(--dls-color-onsurface-medium)` | |
| state overlays (opacity) | hover 0.1, on-mono hover 0.06, focus 0.1, press 0.15, drag 0.15, select 0.15 (dark), selection-control 0.5 | Ripple and hover layers over `rgba(var(--dls-color-state-overlay-mono-bg-rgb),…)`; GHUB sets mono-bg to 255,255,255. |
| `--dark-tertiary-500/700` | `#656870` / `#2a2b30` | Borders / secondary surfaces. |
| success | `#00c693` (13×) | Inferred: success / connected. |
| warning | `#ffbf00` (9×) | Inferred. |

- **Most frequent hard-coded colours**: `#fff` 356, `#000` 101, `#00a9e0` 74, `#888` 52, `#afb1b4` 49, `#393939` 46, `#181818` 28, `#aaa` 24, `#212225` 16, `#00c693` 13, `#ff003e` 13, `#ff5e01` 12, `#ffffffb3` 12, `#a7a7a8` 11, `#333` 11.
- **Common rgba values**: `rgba(0,0,0,.2)` 27, `.12` 26, `.14` 24 (these three form the elevation shadow triplet), `.5` 15.
- **Scrollbar** (`[data-theme=GHUB]`): 4 px, growing to 8 px on hover. Thumb `hsla(0,0%,100%,.6)` (`.7` on hover), radius 4 px, track `hsla(0,0%,100%,.1)`.
- **Tooltip** (GHUB): white background (`.dls-tooltip-inner{background:#fff}`) with matching arrows.

### 3.2 Typography

- `@font-face` declarations. The OTF files are proprietary Brown fonts; **substitute** a geometric sans of your choice.
  - `BrownPro-Regular` (400), `BrownPro-Bold` (700), `BrownPro-Light` (100), `BrownPro-Thin` (100)
  - `BrownPro` at 100/400/700 (aliases)
  - `BrownLogitechPan` at 100/400/700, used for CJK / pan-language text
- The assets folder has 7 `.otf` files.
- Variables: `--dls-font-family-variant1: BrownPro-Bold` (headings, 31 uses) and `--dls-font-family-variant2: BrownPro-Regular` (body, 23 uses). Code text uses `Fira code, Fira Mono, monospace` and `Consolas, Monaco…`.
- **font-size** top values: 12px ×186, 14px ×74, 16px ×56, 1rem ×29, 24px ×22, .875rem ×15, 18px ×12, 10px ×12, 11px ×10, 13px ×6, 20px ×4, 48px ×3, 34px ×3, 30px ×3, 60px ×3. The scale is effectively 10/11/12/13/14/16/18/20/24/30/34/48/60, with a responsive `--multiplier` (`calc(16px*var(--multiplier,1))`).
- **font-weight**: 700 ×157, 400 ×129, 500 ×32, 100 ×26, 300 ×18.
- **line-height**: 1.33 ×53, 16px ×29, 1.5rem ×24, 20px ×20, 24px ×19, 1 ×14.
- **letter-spacing**: 1px ×88, .5px ×31, .8px ×14, 1.5px ×8. Labels are frequently UPPERCASE with 1px tracking.

### 3.3 Spacing, radii, elevation

- **padding**: 0 ×118, 8px ×29, 10px ×28, 20px ×21, 4px ×21, .5rem ×18, 16px ×18, 12px ×16, 5px ×16, 1rem ×13, 24px ×9, 32px ×9.
- **margin**: 0 ×192, 8px ×111, auto ×90, 16px ×72, 10px ×65, 20px ×45, 12px ×43, 4px ×40, 32px ×40, 24px ×34.
- **gap**: 10px ×17, 1ch ×15, 8px ×14, 16px ×14, 1em ×11, 12px ×11, 4px ×8.
- **Scale summary**: a 4-px grid of 4/8/12/16/20/24/32 plus legacy 5/10/30/50. There is also a `--gap` variable (181 uses, set per component), with a flexbox-grid gutter of `--gutter-width` / `--half-gutter-width .5rem`.
- **Component paddings**: `--dls-button-padding: 0 1.25rem` (GHUB 11px), `--dls-textfield-padding: .6875rem 1rem`.
- **border-radius**: 50% ×68 (round icons and markers), 4px ×34, `var(--dls-border-radius)` = 0.5rem ×27, 8px ×21, 2px ×20, 12px ×19, `--dls-dialog-border-radius` = 0.75rem.
- **Borders**: `1px solid transparent` ×23, `2px solid #fff` ×13, `1px solid hsla(0,0%,100%,.4/.1/.22)`, focus `2px solid #00a9e0`.
- **Shadows** (Material elevations):
  - Dialog: `0 24px 38px 3px rgba(0,0,0,.14), 0 9px 46px 8px rgba(0,0,0,.12), 0 11px 15px -7px rgba(0,0,0,.2)` (×14).
  - Menu: `0 8px 10px 1px …, 0 3px 14px 2px …, 0 5px 5px -3px …`.

### 3.4 Motion

- **transition** top values: `all .25s ease` ×28, `all .25s` ×9, `all .1s ease` ×7, `opacity .25s ease` ×6, `all .3s ease` ×5, `opacity .2s ease-out` ×5, `all .2s` ×5, `all .5s ease` ×4, `all .15s ease` ×4, `transform .25s ease` ×3. Material-style transitions use 90/120/180/225 ms with `cubic-bezier(.4,0,.2,1)`, `(0,0,.2,1)` and `(.4,0,.6,1)`.
- **Durations overall**: .25s ×74, 90ms ×23, .2s ×22, .15s ×21, .12s ×16, .35s ×16, 1s ×15, .5s ×14.
- **Easing**: linear ×124, `cubic-bezier(0,0,.2,1)` ×22, ease-out ×22, `(.4,0,.6,1)` ×14, `(.4,0,.2,1)` ×13.
- **54 keyframes**. The notable ones:
  - `fade-in .25s`, `appear .4s/.9s`
  - `overlay-animation-from-above` / `from-below` `.35s` (overlay push)
  - `notification-animation-from-below .35s` (toasts)
  - `picker-appearance-animation .25s` / `hiding` (colour picker)
  - `rotate 1s linear infinite`, `rotate-spinner`, `spin` (spinners)
  - `indeterminate_first/second 1.5s` (linear progress)
  - `ellipsis .9s steps(4)` ("…" loading text)
  - `loading-animation 2s`, `discovery-loading-animation`
  - `pulsate-selection-line 3s ease-in-out infinite alternate`
  - `blinker 1s` (recording)
  - lighting previews: `breathing-animation`, `color-cycle-animation`, `color-decomp-animation-0..2`, `cycleColor`
  - search: `search-animation-from-top/to-top`
  - onboarding intro: `intro-*`, `text-show`
- **Lighting keyframe-editor easing presets** (JS, VERIFIED): `kb={NONE:"step-start",LINEAR:"linear",INOUTQUAD:"cubic-bezier(0.45, 0, 0.55, 1)",OUTINQUAD:"cubic-bezier(.5,1,.5,0)",INOUTCUBIC:"cubic-bezier(0.65, 0, 0.35, 1)",OUTCIRC:"cubic-bezier(0, 0.55, 0.45, 1)",INCIRC:"cubic-bezier(0.55, 0, 1, 0.45)",OUTINCUBIC:"cubic-bezier(.3,1,.7,0)",INOUTCIRC:"cubic-bezier(0.85, 0, 0.15, 1)",OUTINBACK:"cubic-bezier(.25,1.3,.75,-0.3)"}`.

### 3.5 z-index layers (VERIFIED: selectors per value)

| z | Selectors (examples) |
|---|---|
| 1–11 | local stacking (canvas arrows, labels, slideshow) |
| 1000 | `#header`, `.device-canvas-header`, `.connection-status`, slider tooltip, scrollbar |
| 1001 | `.g-app-header`, `.overlay-scrim`, effect-editor panels |
| 1002 | `.device-canvas-overlay`, `.lighting-sync-overlay`, `.overlay-bottom-button-holder` |
| 1003 | `.community-view-container`, slot content, pairing spinners |
| 1008 | `.dls-select_menu`, popover tooltips |
| 1012 | `.overlay-header` |
| 1016 | `.overlay`, `.onboarding-slides-container`, `.toast-notification-container` |
| 1024 | `.gdls-app-portal`, colour picker, `.selection-overlay` |
| 1025 | `#menu` |
| 1099–1100 | `.screen-blocker.no-block`, `.modal-container`, `.dropdown.open` |
| 1300 | `.dls-dialog`, `.dls-menu`, `.dls-surface`, `.react-tooltip` |
| 1400 | `.dls-snackbar`, `.dls-docker` (side nav drawer) |
| 1401 | `.notification`, `.screen-blocker` |
| 1500 | `.dls-tooltip-container` |
| 9999 | `.TuningDialogFullWindow` (sensor calibration) |

### 3.6 Responsive breakpoints

- **body `--break-point-name` ladder**: xus, us, xxs, xs, sm, md, lg, xl, xxl, ul. The `min-width` breakpoints are 0, 360, 740, 1024, 1280, 1440, 1600, 1920, 2560 and 3840 px.
- **Other media queries**: `max-height:800px` / `760px` (compact panels), `max-width:1024/1200px`, and DPI-resolution buckets (0–119, 120–159, 160–212, 213–239, 240–319 dpi) that set `--multiplier`.
- **Minimum window**: 1024×768.

### 3.7 Cursors

- pointer ×186 and default ×45.
- grab / grabbing are used for draggable slot cards and DPI markers.
- Custom cursors: a no-drop image cursor and an SVG cursor with hotspot 0 32 (brush tool in freestyle lighting).

---

## 4. Components and behaviours

| Component | Behaviour (and evidence) | Status |
|---|---|---|
| **Dialogs** | `ene.Dialog` (40 uses) props: `title`, `content`, `isOpen`, `showDivider`, `primaryButtonText/Variant/Props/OnClick`, `secondaryButtonText/OnClick`, `onClose`, `disableBackdropClick`, `disableEscapeKeyDown`. Rendered into `#modal` via portals (11 `createPortal`). Rounded at 0.75rem, with the dialog shadow. Example: the on-board profile rename dialog (anchor `WHEEL_ONBOARD_PROFILE_EDIT`). | VERIFIED |
| **Confirmations (inline notification)** | `SET_NOTIFICATION` payload `{message, onConfirm, confirmText, onDismiss, dismissText, dismissKeyCode, classes, timeout, progress, isTimeVisible, guid}`. Example: the unpaired-receiver prompt (b:1960193) with confirm `PAIRING_TOOL_PAIR` and dismiss `…BUTTON_DISMISS`. Default labels are `NOTIFICATION_DEFAULT_CONFIRM`/`DENY` "YES"/"NO". | VERIFIED |
| **Notification timing** | Auto-dismiss after `timeout ?? 5000` ms, but only if the notification has no `onConfirm`/`onDeny`/`progress`; `timeout<0` makes it sticky. With `isTimeVisible` a countdown is rendered. `classes:"danger"` gives the error style and is shown even during onboarding. It is hidden on `/onboarding`, `/feature-onboarding` and the device splash, and before the app is ready (`shouldHideNotification`). It slides up from below in .35s. | VERIFIED (anchor `"setTimer",value:function(e)`) |
| **Toasts** | `SET_TOAST` / `REMOVE_TOAST` (appState); `.toast-notification-container`, z 1016; `.dls-snackbar` at 1400. | VERIFIED |
| **Confirmation copy** | delete profile ("Are you sure you want to delete this profile?"), delete app ("All profiles and macros will also be unaccessible…"), delete macro / macros, delete action, delete app shortcut, delete lighting effect ("Are you sure you want to delete {EFFECT}?"), stop editing effect ("Would you like to save your changes?"), macro cancel ("Would you like to save your macro changes?"), delete preset ("Delete {NAME}?"), reset preset ("Reset all changes to {NAME}?"), unassign primary click ("Warning! You just unassigned your primary click! Do you want to keep the changes?"), G-Shift reassign, factory reset, unpair device, Bluetooth forget, discard incomplete log, community delete upload. | VERIFIED (strings) |
| **Tooltips** | `ene.Tooltip` (`content`, `placement` / `TooltipPosition.BOTTOM`/`RIGHT`, `disabled`); legacy `data-tooltip` + `data-tooltip-position` attributes (menu icons); `react-tooltip`. GHUB theme tooltip: white background with dark text. | VERIFIED |
| **Sliders** | `ene.Slider` and the custom panel slider (`GRe`/`one`) with props `settings:{minValue,maxValue,stepSize \| stepSizeDivider,unit,isInverted,isDisabled,hideValue,maxFill,convertPercent,useFloat,precision,centeredSlider}`. An editable numeric input sits beside it (`maxChars:5`, `numberOnly`, `commitOnBlur`, `restoreOnBlur`). `stepSizeDivider` means step = (max−min)/divider (INFERRED from name). `isInverted` makes the slider display reversed so that higher means faster for period-type values (INFERRED). The default `settings` are `{minValue:50,maxValue:1000,stepSizeDivider:50}`. `noEventsTillMouseUp` (commit only on release) and a throttle are supported. | VERIFIED (anchor `"defaultProps",{focusable:!1,noEventsTillMouseUp:!1`) |
| **DPI slider** | A multi-handle track (`LZe`, `maxNumValues:5`) with coloured DPI markers (`dpiColors`). The marker shape distinguishes the default level from the DPI Shift level (`xZe` default / `OZe` shift). Dragging a marker off the track deletes it. Clicking the track adds a level, unless 5 levels already exist, in which case it shows the warning "You can only have a maximum of 5 speeds." (`TOGGLE_DPI_LIMIT_ERROR`). Selected = active DPI. A button "set current as shift" is provided. | VERIFIED |
| **Advanced DPI** (`DPI_ADVANCED`) | Table rows per slot (DPI X/Y, LOD, colour). The row menu has Set active / Assign default / Assign DPI shift / Reset. There are presets (create, duplicate, rename, delete, share, browse community), wired/wireless report-rate selects (with a 2 kHz receiver warning) and sensor calibration. | VERIFIED (strings + `DpiCanvasAdvancedTable*`) |
| **Colour picker** | Custom: a `.color-picker .picker` saturation/value area plus a `.hue-picker` (vertical or horizontal), swatches, palettes (G Signature, vibrant, pastel, mono, custom: `/lighting/palette/*`), a keyboard brush/select tool (`BRUSH_MODE`/`SELECT_MODE`) and appear/hide animations of .25s. | VERIFIED |
| **Drag and drop** | Assignments: drag a command or macro card from the list onto a device slot marker (`SET_DRAG_CARD`, `SET_ACTIVE_DEVICE_DRAGOVER_SLOT_MARKER`, HTML5 `dataTransfer`). Also used for profiles (`SET_DRAG_PROFILE`) and lighting frames (`SET_DRAG_FRAME`). react-draggable is used for repositionable elements such as screen-sampler regions and the keyframe timeline (INFERRED). | VERIFIED (actions) |
| **Selects / menus** | `ene.Select` (search field, footer, image anchor; `SelectTypes`, `FILLED`). `.dls-select_menu` sits at z 1008. | VERIFIED |
| **Tag input** | `bje` Tagger: `maxTags:10`, `maxLength:15` per tag (community publish tags); the app-launch arguments variant uses `maxLength:128`. | VERIFIED |
| **Loading states** | `/splash` route; `ene.ProgressIndicator` (circular / linear `indeterminate_*`); `.spinner`, `.border-spinner` (pairing tool); the `ellipsis` keyframe for "…"; per-device status text (Connecting… / Initializing…). Scan button "SCANNING…". Community `discovery-loading-animation` and `QUERY_STATE_LOADING`/`COMPLETE`. | VERIFIED |
| **Empty states** | Home without devices ("Connect Your {BRAND} Gear"); "No devices available" (macro device selection); onboard "SLOT {ITEM}: Empty" / "PROFILE {INDEX}"; Lua "NONE". | VERIFIED |
| **Screen blocker** | `.screen-blocker` (z 1401) blocks input during critical operations, e.g. DFU / `isBlocking:!0` requests; `.no-block` variant at 1099. | VERIFIED (CSS + `isBlocking:!0` at b:~2329253) |
| **Keyboard** | Escape closes overlays and the side nav (`addEventEscaper`, `disableHotkeyEscape`). Menu icons respond to Enter. ARIA labels throughout (`ARIA_*`, 40 keys). | VERIFIED |
| **Coach marks** | Contextual tutorial bubbles (`CONTEXTUAL_*`, `COACH_MARKS_*`), with seen state persisted (`SET_COACH_MARK_SEEN`). | VERIFIED |

---

## 5. Business rules with numeric limits

All rows are VERIFIED unless noted.

| Rule | Value / logic | Evidence |
|---|---|---|
| **DPI levels (classic panel)** | At most **5** levels (`canAddLevel(){return levels.length<5}`; `maxNumValues:5`; `DPI_LEVELS_COUNT:5`). Levels are kept sorted ascending; if `activeDpi` is not found, the first level is selected. | anchor `canAddLevel` (~4184182) |
| DPI range / step | Taken from device capabilities `dpiCapabilities{min,max,steps,maxLevels}` (via `/mouse/<id>/info` `dpiInfo.range`). Adaptor defaults when absent: `min 50, max 12000, steps 50, maxLevels 0`, levels `[400,800,1600,3200]`, default 800, shift 400, active 800, report rate 1000. Live G502 HERO: `{"min":100,"max":25600,"steps":50,"maxLevels":0}`, `defaultDpi 1000`. | anchor `dpiRange:{min:50,max:12e3,steps:50,maxLevels:0}`; live msgs2.json |
| DPI sharing-card defaults | `{advancedEnabled:false,minDpi:100,maxDpi:32000,defaultIndex:1,shiftIndex:1}` | anchor `minDpi:100,maxDpi:32e3` |
| Report rates | Device-provided list. Live G502 HERO: `rates:[1000,500,250,125]`, `wirelessRates:[]`. The selector is disabled in Bluetooth or Endurance mode (`DEVICE_DPI_REPORT_RATE_DISABLED_BY_BLUETOOTH/ENDURANCE`). A warning appears when a receiver limits the wireless rate (2 kHz). | live; anchor `capabilities.reportRates` |
| Profile name | Max **64** chars (`maxChars:64`, `PROFILE_RENAME`), committed on blur or Enter. The generic name-input component also defaults to `maxChars:64`, `trimWhitespace:false`. Copy name: "{PROFILE} copy". | anchor `maxChars:64,inputType` |
| On-board (wheel) profile name | Must be non-empty after trim ("Profile name is required"). It must not match `/[\u0000 -ᾦ]+/`, otherwise "Unicode characters are not allowed." The length limit comes from the device: `globalSettings.onboard.maxNameLength`. Save is enabled only if something changed and is valid. | anchor `rbe=function(e){return!/[\u0000 -ᾦ]+/g.test(e)}` |
| RPM pattern / preset name | Non-empty ("Please enter a valid name."); case-insensitive unique ("Name already taken"); same Unicode rule as above. | anchor `PRESET_ADD_DIALOG_NAME_EXISTS_ERROR` |
| Sensor-correction name | Unique ("This name is already in use…"). | strings |
| Lua script name | Required ("Name is empty"); max **100** chars. Longer input is truncated, with "Name exceeds max allowed length". The name is trimmed on submit. Description max **1000** chars. | anchor `n.length>100` / `t.length>1e3` |
| Macro | Default delay **50 ms** (`defaultDelay:50,useDefaultDelay:!0`); a saved `defaultDelay>0` overrides it. Validation is server-side: `VALIDATE_MACRO` → GET `/macros/validate` → `MACRO_VALIDATION_STATUS`. The result codes map through `KEY_STRING` to warnings: `KEY_UP_BEFORE_DOWN`, `KEY_DOWN_NO_UP`, `MOUSE_BUTTON_DOWN_NO_UP`, `MOUSE_BUTTON_UP_BEFORE_DOWN`; user prompts `USER_CANCELED`, `USER_DELETED`, `USER_DELETED_MULTI`. Scroll-tick step input `maxLength:3`. Text-entry action `maxChars:150`. Number entry is clamped to `numberEntry.minValue`/`maxValue` when `useMinValue`/`useMaxValue` are set. | anchors cited |
| Scroll assignments | Some macros and commands cannot be assigned to Scroll Up/Down (`ASSIGNMENT_LIMITATION_FOR_SCROLL_TOOLTIP`). | strings |
| FKC (keyboard) assignments | The count is limited by `capabilities.inputSupport.maximumTriggerCount`. At the limit the UI shows "Keyboard has reached maximum assignments…". | anchor `maximumTriggerCount` |
| G-Shift | Assigning G-Shift to another slot disables its current location (confirmation). | strings |
| Lighting parameter ranges | `H1(effect, param)`. RATE: RIPPLE/RIPPLE_S **2–200 ms step 1**, otherwise **1000–20000 ms** (divider 200, inverted). BRIGHTNESS: **1–100 %** (divider 100). SATURATION: **0–255** displayed as % (`convertPercent`). STAR_COUNT: **5–100**. SPEED: STARLIGHT and SIGNATURE_ALGORITHMIC_ACTIVE **100–10000 ms**, ECHO_PRESS **1000–10000 ms** (divider 100, inverted). The following apply when the second argument is an effect id: CUSTOM **50–100 % step 2** (brightness), SNIPE_PULSE_CP **32–64 step 1** (rate, inverted), KITT overlap **1–100 %**. | anchor `H1=function(e,t){if(t===Tb)` |
| Lighting zone period (v2 panels) | `periodInMs` **1000–20000 ms**, divider 200, inverted. | anchor `{periodInMs:e})…minValue:1e3,maxValue:2e4` |
| Keyframe animation speed | **50–1000 ms step 10**, inverted. | anchor `keyframeInfo.speed` |
| On-board LIGHTSYNC frame rate | **50–100 %**, step 2, converted as `frameRate=floor(32/(v/100))`. | anchor `light-sync-frame-rate-slider` |
| Dim-brightness presets | 75 %, 50 %, 25 %, 0 %. | `Db=[{label:"75%",brightness:.75},…]` |
| Software effects | OFF, FIXED, BREATHING, CYCLE, COLORWAVE, COLORWAVE_S, COLOR_CYCLE_S, RIPPLE, RIPPLE_S, CUSTOM, KITT, DECOMPOSITION, SNIPE_PULSE_CP, NEURAL_WAVE_CP, SIGNATURE_FRAME_(IN)ACTIVE, SIGNATURE_ALGORITHMIC_(IN)ACTIVE. Advanced: STARLIGHT, ECHO_PRESS, SCREEN_SAMPLER, AUDIO_VISUALIZER (Windows only, `qb=isWindows()?[…,Vb]:[…]`), KEYFRAME. Params key map `Pb` (fixedParams, breathingParams…). Directions: HORIZONTAL, VERTICAL, CENTER_OUT, CENTER_IN, REVERSE_HORIZONTAL, REVERSE_VERTICAL. Cycle modes: CYCLE, REVERSE_CYCLE, BOUNCE, RANDOM. Audio visualiser defaults: bands `LOW_16HZ`…`HIGH_10000HZ` (bass end `LOW_310HZ`); colour modes fixed / reactive / gradient. | anchor `,lb="RIPPLE",ub="RIPPLE_S"` |
| Graphic / parametric EQ | Gain ±6 dB (`GAIN_RANGE 12`, `DB_PER_SCALE 1`); Q 0.031–7.969, step 0.03125; frequency 20–20000 Hz (sampling 48 kHz); graph tick sets `[20,30,50,100,…,2e4]`. | anchor `MAX_GAIN=6` |
| Community | Avatar ≤ **10 MB** (`EE=10485760`); types png/jpeg/gif/bmp (`SE`); password ≥ 8 chars (string `COMMUNITY_LOGIN_INVALID_PASSWORD_TOOLTIP`; INFERRED that it is enforced server-side or by a validator not located); tags ≤10 × 15 chars. Official author `"G TEAM"`. | anchor `EE=10485760,SE=[` |
| DFU | Battery ≥ 15 % required (string). Sequential update: device, then receiver. Do not disconnect. | strings |
| Sensor calibration | Times out after 60 s (string `SENSOR_TUNING_ERROR_TIMEOUT`). | strings |
| On-board memory | Slots per device: "SLOT {ITEM}", "M{ITEM} SLOT". Slot count comes from `globalSettings.onboard.profiles` (device-provided; INFERRED, no constant found). Actions: enable / disable / replace / restore default / "RESTORE ALL PROFILE SLOTS TO DEFAULT" / defragment ("Attempt to recover device memory…"). Storage shown as "{STORAGE}% USED". Effect too large: `PROGRESS_EFFECT_ERROR`. While in on-board mode, features show "Not available in on-board mode". | strings + `SET_DEFRAGMENT_ONBOARD_MEMORY` |
| Notification timeout | 5000 ms default; DFU finalizing 30000 ms. | §4 |

---

## 6. Redux store

**Root reducer keys.** **VERIFIED**: `H6=(0,zr.combineReducers)({app:…` at ~1968246: `app, appState, account, ws, device, profile, application, integration, script, lighting, backend, community, onBoarding, setting, analytics, surface, deviceModelInfo, storage, receiver, dfuProgress, dpiTuningProgress, defragmenting, recommendation, lps`.

**Action types.** There are 678 named exports (anchor `.d(i,{ACCOUNT_LOGGED_IN:()=>Dc`, b:1400885; full list in `action_types.txt`). 335 are handled by reducers; the other 343 are saga commands that translate to websocket requests. A second export map exists for audio advanced-control constants (`ADVANCED_CONTROL_DATA`, …).

### 6.1 Reducer-handled types per slice (VERIFIED, `reducers.txt`)

- **app** (22): GET_RELEASE_NOTES, UPDATE_RELEASE_NOTES_SEEN, GET_CONFIGURATION, SHOW_SYSTEM_NOTIFICATION, GET_ALLOW_LED_SDK, RESET_COACH_MARKS_DONE, GET/SET_CRASH_REPORT_STATUS, …_MANUAL_EVENT, GET_NOTIFICATION_SETTINGS, GET_SUPPORTED_AUDIO_PROMPT_LANGUAGES, INIT_DEVICES, ON_GET_STRINGS, SET_MAC_CAM/MIC_PERMISSION_STATUS, GET_FEATURE_FLAGS, UPDATE_LOGGING_ACTION, SET_LOGGING_STATUS, SET_BACKEND_CONNECTION_SENTRY_EVENT_SENT, SET_OS_INFO.
- **appState** (132: UI state). Grouped below.
  - *Navigation*: SET_ACTIVE_DEVICE, SET_ACTIVE_DEVICE_MENU, …_MENU_TAB, …_CONFIGURING_ZONES, …_CANVAS, SET_ACTIVE_PROFILE, SET_ACTIVE_OVERLAY, TRANSITION_HOME, SET_CURRENT_PAGE_NAME, SET_SETTINGS_TAB, SET_APP_SETTINGS_ACTIVE_SUB_MENU, SET_APPLICATION_VIEW_ACTIVE_SUB_MENU, CAROUSEL_ITEM_SELECTED, REGISTER_OVERLAY_PROXY.
  - *Community*: SET_COMMUNITY_VIEW / FILTER / SEARCH_FILTER / QUERY_STATE / QUERY_RESPONSE / QUERY_TAG_CLOUD / OPENED_ITEM / OPENED_AUTHOR / PUBLISHING_STATUS / ENTITY_TO_PUBLISH, COMMUNITY_UPVOTE_ITEM.
  - *Macro editor*: EDIT_MACRO, START/STOP_RECORDING_MACRO, START/STOP_EDITING_MACRO_{TEXT,SYSTEM,PRESET,EFFECT,SAMPLE,APPLICATION,ACTION}, USE_DEFAULT_DELAY, SET_DEFAULT_DELAY, SET_ADDING_MACRO_ELEMENT, EDIT_LAUNCH_APPLICATION, EDIT_ACTION.
  - *Canvas / DnD*: SET_ACTIVE_DEVICE_{SELECTED,HOVERED,DRAGOVER}_SLOT_MARKER, SET_ACTIVE_DEVICE_ZOOM, SET_DRAG_CARD, SET_DRAG_PROFILE, SET_DRAG_FRAME, SET_SEARCH_FILTER, SET_ASSIGNMENTS_COLOR_CATEGORY, HIDE/SHOW_SCALABLE_COMPONENTS.
  - *Colour / lighting UI*: SET_SELECTED_COLOR, SET_OPEN_COLOR_PICKER, SET_COLOR_PICKER_ACTIVE_TOOL, SET_ACTIVE_COLOR_SELECTOR, SET_ACTIVE_COLOR_KEYS, SET_ACTIVE_PALETTE, SET_SELECTION_MODE, SET_PENDING_SOFTWARE_LIGHTING_EFFECT, SET_CURRENT_FRAME, SET_COPIED_FRAME, SET_CURRENT_ZOOM_LEVEL, SET_EFFECT_PENDING_DELETION, SOFTWARE_LIGHTING_EFFECT_PLAYING/STOPPED, SET_VIEWER_DATA, SET_ACTIVE_SAMPLE_REGION, SET_LIGHTING_SYNC_OVERLAY.
  - *Dialogs / notifications*: REQUEST_USER_CONFIRMATION, RESET_USER_CONFIRMATION, SET_NOTIFICATION, SET_TOAST, REMOVE_TOAST, SHOW_COACH_MARK, SET_COACH_MARK_SEEN, RESET_CURRENT_COACH_MARKS, TOGGLE_DPI_LIMIT_ERROR, SET_PROFILE_POP_UP_STATE.
  - *Sharing / profiles*: SET_SELECTED_APPLICATION, SELECT_CLOSEST_APPLICATION, SET_PREVIEWING_PROFILE_ID, SET_SHARING_PROFILE_ID, SET_SHARING_LIGHTING_EFFECT_ID/PREVIEW, UPDATE_EFFECT_PUBLISHING_METADATA, SET_VIEWING_INTEGRATION_GUID, SET_EDITED_PROFILE_NAME, SET_USER_SELECTED_PROFILE_ID.
  - *Account*: SET_ACCOUNT_STATE, SET_ACCOUNT_VIEWSTATE, SET_LOGGED_IN_CLICK, SET_EMAIL_OPT_IN_FLOW, SET_PERSONALIZED_SUBSCRIPTION.
  - *Animation*: SET_ANIMATION_FROM/TO/COMPLETE, SKIP_ANIMATION.
  - *Misc*: SET_DEVICE_SPLASH, SET_ONBOARD_OVERLAY, SET_IMAGE_KEY, SET_ACTIVE_GLOBAL_DEVICE, RESCAN_FOR_APPLICATIONS, GET_APPLICATIONS, SET_FIRMWARE_DEVICE, SET_WINDOW_FOCUSED, SET_SYSTEM_STATE, SET_FOCUSED_CONTROL_ID, SET/CLEAR_PREVIOUS_EQ, SET_ACTIVE_SAMPLER_PRESET, SET_SAMPLER_ACCORDION_STATE, SET_RATING, SET_OPEN_PAIRING_TOOL, SET_NON_INTERACTIVE_PROMPTED_SESSION, SET_SEQUENTIAL_DFU_IN_PROGRESS, SET_DEBUG_MODE, UPDATE_APP_STATE, SET_ACTIVATE_PARAMETRIC_MIC_AREA_CANVAS, UPDATE_PARAMETRIC_MIC_STATE_VIEW, SET_SHOULD_SHOW_LOGGING_SECTION, UPDATE_LOGGING_STATE, SET_APP_SESSION_ID, SET_MEDIA_DEVICE_SALT_GENERATION_STATUS, SET_UVC_REBOOTING_DEVICE_ID.
- **account** (4): GET_ACCOUNT, ACCOUNT_UPDATE, ACCOUNT_LOGIN, ACCOUNT_REFRESH.
- **ws** (0): websocket connection object.
- **device** (102): device list, resources, persistent data, global settings, mode, mouse info, sensor tuning, DPI corrections, battery, polar pattern / mic mode, onboard profiles / effects / EQ, DFU info, configuration profiles, RPM lighting, mixing matrix, headset tones, sidetone, wheel centre, blockers, Windows Dynamic Lighting, given-name max length, webcam media info, …
- **profile** (18): GET_PROFILES, PROFILE_CHANGE, UPDATE_PROFILES, UPDATE_CARDS, GET_CARDS, GET_PERSISTENT_PROFILE, GET/VALIDATE_PERSISTENT_FEATURES, MACRO_VALIDATION_STATUS, CREATE/UPDATE_PROFILE_PUBLISHING_METADATA, GET_UNIFIED_PROFILES_{ACTIVITIES,ACTIVE_ACTIVITIES,PERSISTENT_PROFILE,ASSIGNMENTS,STATUSES}, IPROFILE_DATA_CHANGED/REMOVED.
- **application** (6): GET_APPLICATIONS, SAVE_APPLICATION_INFOS, GET_UPDATES_INFO, GET_UPDATES_CHANNEL, GET_UPDATES_PERIODIC_CHECK, UPDATE_STATUS.
- **integration** (4): GET_INTEGRATIONS, GET_INTEGRATIONS_ACTIVE, GET_INTEGRATIONS_INSTALLED, GET_OVERWOLF_EXTENSIONS.
- **script** (1): GOT_SCRIPTS.
- **lighting** (10): GET_LIGHTING_SLEEP, GET_LIGHTING_EFFECTS, UPDATE_LIGHTING_EFFECT_PRESETS, GET_LIGHTING_EFFECT_INFO, DELETE_SOFTWARE_LIGHTING_EFFECT, GET_LIGHTING_COLOR_PALETTE_{GSIGNATURE,VIBRANT,PASTEL,MONO,CUSTOM}.
- **backend** (1): BACKEND_CONNECTION_CHANGE.
- **community** (6): UPDATE_COMMUNITY_ACCOUNT, UPDATE_COMMUNITY_DEFAULT_QUERIES, UPDATE_COMMUNITY_PROGRESS, COMMUNITY_AVATAR, COMMUNITY_UPDATE_AUTHORS, SET_COMMUNITY_ACCOUNT.
- **onBoarding** (1): UPDATE_ONBOARD_SAVING_STATUS. **setting** (4): GET_GSHIFT, G_SHIFT_CHANGE, SETTINGS_ERROR, DFU_PROGRESS. **analytics** (2): GET/SET_ANALYTICS_STATUS. **surface** (2): START_SURFACE_TUNING, SURFACE_TUNING_EVENT.
- **storage** (2): SET_STORAGE, SET_STORED_VALUE. These persist UI prefs such as `activeDeviceMenu-<model>`, `showLegends-<model>` and `carouselItemSelected_<n>`. INFERRED: backed by electron-store (`GET_STORAGE`/`SET_STORE` IPC in main.js).
- **receiver** (6): PROCESS_RECEIVERS_LIST/CHANGED, PROCESS_RECEIVER_DFU_INFO, GET_COMPATIBLE_DEVICES, PAIRING_STATE_CHANGE, UPDATE_RECEIVER_STATE.
- **dfuProgress** (DFU_PROGRESS), **dpiTuningProgress** (GET_MOUSE_DPI_TUNE_PROGRESS), **defragmenting** (UPDATE_DEFRAGMENTING_STATUS).
- **recommendation** (6): GET_RECOMMENDED_DEVICE_STATUS, SET_SHOW_RECOMMENDATION, SET_CACHE_RECOMMENDATION_DEVICE, SET_RECOMMENDED_INFO, GET_DEVICE_KNOWN_LIST, GET_RECOMMENDATION_TIMESTAMP.
- **lps** (6): RECEIVE_LPS_STATE, RECEIVE_LPS_PLUGIN_ACTIONS, INSTALL_LPS_PLUGIN_FROM_MARKETPLACE(_EVENT), RESET_LPS_PLUGIN_INSTALL_INFO, LPS_PLUGIN_LOADED.

### 6.2 Saga command types by feature (VERIFIED names; mapping to backend paths in `api_paths.txt`)

- **DPI / mouse**: SET_MOUSE_DPI_TABLE, SET_MOUSE_REPORT_RATE, SET_WIRELESS_REPORT_RATE, SET_DPI_ALWAYS_ON, SET_MOUSE_MODE_STATUS, CREATE_MOUSE_SETTINGS_ADVANCED_CARD, ON_START/STOP_SENSOR_TUNING, SET/SAVE/REMOVE/SET_ACTIVE_SURFACE, SET/STOP_SURFACE_TUNING, FETCH_MOUSE_INFOS.
- **Lighting** (56): SAVE/REGISTER/DUPLICATE/REMOVE/PLAY/STOP_SOFTWARE_LIGHTING_EFFECT, SAVE_FIXED_SOFTWARE_LIGHTING_EFFECT, SAVE_PENDING_LIGHTING_EFFECT, PREPARE_LIGHTING_EFFECT_FOR_EDITING, SAVE_SCREEN_SAMPLER_EFFECT, SET_LIGHTING_SLEEP, SET_LIGHTING_COLOR_PALETTE_CUSTOM, SET_ONBOARD_(CUSTOM_)LIGHTING_EFFECT, SET_ONBOARD_LIGHTING_FROM_PROFILE, SET_STARTUP/SHUTDOWN_EFFECT, SET_LOW_BATTERY_EFFECT, lighting viewer CREATE/SET/REMOVE/PLAY, RPM effects, SET_ALLOW_LED_SDK, WAKE_DEVICE_LIGHTING, …
- **Assignments / macros**: SET_ASSIGNMENT, SET_SINGLE_ASSIGNMENT, CREATE/REMOVE_ASSIGNMENT, SET_ASSIGNMENT_BY_PROFILE, SET_CARD, REMOVE_CARD, SET_MACRO, VALIDATE_MACRO, SET_GSHIFT, TOGGLE_RAPID_TRIGGER_STATE, CREATE_*_PRESET_CARD (input / analog / parametric EQ / routing / Logi Voice), SET_UNIFIED_PROFILES_ASSIGNMENTS.
- **Profiles / apps**: ADD_PROFILE, EDIT_PROFILE, DELETE_PROFILE, GET_PROFILE, ON_PROFILE_CHANGE, EDIT_APPLICATION, REMOVE_APPLICATION, SET_CUSTOM_APPLICATION, SET_PERSISTENT_PROFILE, SET/REMOVE_PERSISTENT_FEATURES, SET_UNIFIED_PROFILES_{ACTIVITY,PERSISTENT_PROFILE}, UPDATE_PROFILE_SCRIPT_ID, and the onboard set: EDIT/REMOVE_ONBOARD_PROFILE, SET_ACTIVE_/ENABLE_/DISABLE_ONBOARD_PROFILE, SET_ONBOARD_PROFILES, SET_ONBOARD_RESTORE_DEFAULT(S), SET_ONBOARD_MODE, SET_DEFRAGMENT_ONBOARD_MEMORY.
- **Scripts**: GET_SCRIPTS, GET_SCRIPT_{CONTENT,DOCUMENTATION,NEW,OUTPUT}, SET_SCRIPT_{CONTENT,DELETE,DESCRIPTION,DUPLICATE,NAME}.
- **Community / account**: COMMUNITY_CREATE / DELETE / UPVOTE, PUBLISH_COMMUNITY_ENTITY, DOWNLOAD_COMMUNITY_ENTITY, GET_COMMUNITY_QUERY_RESULT, GET_COMMUNITY_AUTHOR, (REFRESH\|SAVE)_COMMUNITY_ACCOUNT, LOGIN / LOGOUT / CREATE_ACCOUNT, ACCOUNT_SUBSCRIBE_TO_MARKETING_EMAILS.
- **Integrations**: SET_INTEGRATION_{INSTALL_PLUGIN,LAUNCH_STATUS,ENABLED_STATUS}, UPDATE_INTEGRATION_CONFIG_OPTION, SET_OVERWOLF_EXTENSION_INSTALL, GET_LPS_STATE, GET_LPS_PLUGIN_ACTIONS.
- **Updates / DFU**: UPDATES_CHECK_NOW / DOWNLOAD_NOW / INSTALL(_NOW) / RESTART_NOW / RESET / REPAIR_CONFIGURATION, SET_UPDATES_CHANNEL, SET_UPDATES_PERIODIC_CHECK, DO_DFU, SET_RELEASE_NOTES_SEEN, UPDATE_HIDE_DFU_NOTIFICATION.
- **Navigation**: NAVIGATE_AND_UPDATE_DEVICE (→ `/home`, then select the device), NAVIGATE_BACK_AND_UPDATE_DEVICE, NAVIGATE_TO_OVERLAY.
- **Receivers**: START_PAIRING, START_UNPAIRING, SET_PAIRING_DISCONNECT, PAIRING_TOOL_START/STOP_AUDIO_PAIRING, REQUEST_PAIRABLE_DEVICES_MODEL_INFO.
- **App settings**: SET_LANGUAGE, SET_AUTOLAUNCH, SET_HOME_LAYOUT, SET_NOTIFICATION_CONFIG / SETTINGS, SET_SYSTEM_NOTIFICATION, SET_RECOMMENDATION_STATUS, RESET_COACH_MARKS, SEND_ANALYTICS_EVENT, CHECK_LOGGING_STATUS, SET_EMAIL_OPT_IN_SHOWN, SET_ONBOARDING_SHOWN, SET_FKC_/DYNAMIC_SWITCHES_ONBOARDING_SHOWN/COMPLETED.
- **Device settings**: SET_DEVICE_GIVEN_NAME, SET_FACTORY_RESET, SET_SLEEP_TIMER, SET_AUTO_SLEEP_TIMER, SET_LIGHTS_OFF_TIMER, SET_ANGLE_SNAPPING, SET_FN_INVERSION, SET_PC_STATE_SYNC, SET_POWER_SAVING_SETTINGS, SET_LOW_POWER_MODE, SET_CHARGE_CONTROL, SET_CHARGE_CAPPING_STATUS, SET_DEVICE_BRIGHTNESS, SET_DEVICE_MODE, SET_BROADCAST_MODE, REMOVE_HOST, RESTORE_DEFAULTS, SAVE_TO_NON_VOLATILE_MEMORY, SET_PREFERRED_DEVICE_IMAGE, SET_SLOTS_STATE, TRY_TO_RESOLVE_BLOCKER.
- **Input tracker** (macro recording): INPUT_TRACKER_START / STOP / EVENTS / OPTIONS.

**Request plumbing.** **VERIFIED**: `Ax.send(verb, path, payload?, callback?)`, with verbs `Sx` (GET), `bx` (SET), `yx` (REMOVE) and `Tx` (SUBSCRIBE). `isBlocking:!0` raises the screen blocker. Start-up subscriptions are the `jte` list (devices/state/changed, receivers, input/mstate, profiles/update, settings/error, dfu/progress, updates, …).

---

## 7. Notes for the GPUI rebuild (INFERRED recommendations)

- **Navigation.** Model navigation as a small route enum (Splash, Onboarding, ReleaseNotes, FeatureOnboarding{feature}, Home, Device, Settings) plus an overlay stack (`Vec<OverlayId>`) with directional push/pop animation (≈350 ms ease-out). Community is a toggleable panel over Home.
- **Device page.** A device canvas (image plus slot markers with hover, selected and drop-target states) and a vertical icon menu whose items come from capability predicates (§1.5 `VQ`). Persist the last menu per model.
- **Localization.** Load strings from the backend (`/resources/localized_packages`). Keep `{PLACEHOLDER}` formatting and `{BRAND}` injection. Do not embed Logitech's YAML; write your own English strings keyed by feature.
- **Theme.** Dark surfaces (`#000` window, `#101113` background, `#212225` surface), accent `#1196ff` (legacy `#00a9e0`), error `#f54155`, success `#00c693`, warning `#ffbf00`, tertiary `#ff5e01`. 8 px radius for cards and 12 px for dialogs, a 4/8/12/16/24/32 spacing scale, 12/14/16/24 px text with UPPERCASE tracked labels, 250 ms standard transitions.
- **Validation in the client.** Max 5 DPI levels (classic UI) clamped to device min/max/step; profile name ≤64; Lua name ≤100 and description ≤1000; Unicode rule for on-board names; lighting ranges per §5; macro default delay 50 ms with server-side `/macros/validate`.
