# G HUB 2025.3 (build 489832): Electron main process, storage, data files, depots and agent overview

Scope: behavioural description for a clean-room Rust reimplementation. No proprietary code is reproduced
beyond short identifying string literals and minimal snippets used as evidence.

Legend:
- **VERIFIED**: read directly in code or data (string literal or snippet quoted).
- **INFERRED**: deduced from names, context or partial evidence. Treat as a hypothesis.

Sources:
- `asar/main.js` (rspack bundle; the app module is webpack id `5718`, byte offsets ~310692-452600).
  Working dump with line breaks: `scratchpad/work/_app.txt`.
- `asar/preload.bundle.js`, `asar/app.min.js` (renderer, used only to confirm how the main-process APIs are used).
- `C:\Program Files\LGHUB\` (`version` file = `31.3.0`, which is the Electron version; `lghub.exe` embeds `Electron/31.3.0`, `Chrome/126.0.6478.183`).
- `C:\ProgramData\LGHUB\`, `%APPDATA%\lghub\`, and a scratch copy of `settings.db`.
- Helper scripts: `scratchpad/scripts/region.py`, `jschema.py`, `trunc.py`.

---

## 1. Main process lifecycle

### 1.1 Process topology (VERIFIED unless marked)

| Process | Role | Evidence |
|---|---|---|
| `lghub.exe` | Electron UI only (renderer + thin main) | `package.json` `"main": "main.js"` |
| `lghub_agent.exe` | Native backend (Qt5Core + websocketpp + HID++ stack), WebSocket server on `localhost:9010` | main.js `new eB("ws://localhost:9010","json",{})` |
| `system_tray\lghub_system_tray.exe` | WinUI3 tray. Autostarted at login with `--minimized`. Spawned by the UI with `--background` | core manifest `launchables`; main.js `t=["--background"]` |
| `lghub_updater.exe` | Windows service `LGHUBUpdaterService` (`--run-as-service`) | `installation.json` `services[]` |
| `lghub_software_manager.exe` | Repair/uninstall/update UI (`--repair`, `--update --log`) | core `manifest.json` |
| `lghub_sso_handler.exe` | SSO/PKCE helper; talks to `accounts.logi.com` / `id.logi.com` | strings; agent route `/accounts/relay_pkce_code` (INFERRED role) |

Tray CLI flags (from `strings` on `lghub_system_tray.exe`): `--background --killall --minimized --notray --page --shutdown`.
The tray connects to the agent at `ws://127.0.0.1:` and uses routes `/system_tray/list`, `/system_tray/list/partial`,
`/system_tray/notification`, `/system_tray/update`, plus `/updates/*`.

### 1.2 Startup sequence (VERIFIED, main.js tail)

```
sf = app.requestSingleInstanceLock();
setAsDefaultProtocolClient("lghubapp")          // iX() returns "lghubapp"
register "second-instance" and "open-url"
if (!sf || argv.includes("--killall")) quit()   // iV(false): no --killall propagation
else Sentry.init({dsn:"https://…@sentry.io/1781306", beforeSend, maxBreadcrumbs:50})
     app.whenReady():
        eR()  dev only: install React devtools extension
        iD()  dns.setDefaultResultOrder("ipv4first")
        ik()  connect main-process WS client to ws://localhost:9010 (subprotocol "json")
        sp()  app setup (see below)
        ed()  open electron-store "frontend-store" and the encrypted "account" store
        i3()  register global IPC handlers
        so()  create the BrowserWindow
        iK(process.argv)  capture any "lghubapp://…" arg as the pending deeplink
        sd()  application menu (macOS only; Windows: Menu.setApplicationMenu(null))
        eU()  spawn native tray with --background (or fall back to an Electron Tray)
```

`sp()` (VERIFIED):
- `app.setAppUserModelId("{6D809377-6AF0-444B-8957-A3773F02200E}\\LGHUB\\lghub.exe")`
- `app.commandLine.appendSwitch("force-color-profile","srgb")`
- In production: `app.setPath("userData", appData + "/lghub")`, which gives `%APPDATA%\lghub`.
- `activate` re-shows the window. `render-process-gone` and `child-process-gone` are only logged.
- `window-all-closed`: on macOS hides the dock. Then `!eG() && app.quit()`, where `eG()` returns the Electron `Tray`.
- `screen` `display-metrics-changed`: if `changedMetrics` contains `"rotation"`, sends `SCREEN_ROTATE` to the renderer.
- `powerMonitor` `suspend`: sets the WS "suspended" flag `iU(true)` and sends `SYSTEM_SUSPEND`.
  `resume`: `iU(false)` reconnects the WS, and `webContents.reload()` does a full renderer reload.

### 1.3 Single instance, second instance, deeplinks (VERIFIED)
- Protocol scheme: **`lghubapp://`**. In dev (`process.defaultApp`) it registers with `process.execPath` plus the script path.
- `second-instance(argv)`:
  - `--killall` in argv: `iV(false)` (destroy tray, close WS, quit).
  - `--background` in argv: ignored. This is how the tray can "ping" an existing instance without showing it.
  - otherwise: show/restore/focus the window (`sa()`), extract the `lghubapp://` arg, and if the window exists send `DEEPLINK` with the URL.
- `open-url` (macOS): same behaviour. If no window exists, the URL is stored as pending.
- Renderer pull: `ipcMain.handle("DEEPLINK")` returns the pending deeplink once, then clears it.
- Deeplink args are **stripped** from `webPreferences.additionalArguments`: `process.argv.filter(e => !e.startsWith("lghubapp"))`.

### 1.4 Window (VERIFIED, function `so`)
```
windowState = electron-window-state({defaultWidth:1024, defaultHeight:768})
new BrowserWindow({ x,y,width,height from state, minWidth:1024, minHeight:768,
  frame:false, show:false, backgroundColor:"#000", titleBarStyle:"hidden", title:"LGHUB",
  webPreferences:{ preload: __dirname+"/preload.bundle.js", additionalArguments:[argv minus deeplinks] } })
```
- `contextIsolation`, `nodeIntegration` and `sandbox` are not set, so Electron 31 defaults apply: isolation on, node off, sandbox on (INFERRED from the defaults). The preload uses `contextBridge`.
- `ready-to-show`: if the size is below 1024x768, resize to 1024x768. Then `windowState.manage(win)` and `win.show()`. The window is **always shown** at creation, and there is no `--minimized` handling in the Electron app.
- If the saved bounds are not fully contained in any display, the window is centered.
- Loads `file://<__dirname>/index.html`. In dev (`--dev`) it loads `http://127.0.0.1:${DEV_PORT}` after `dotenv`.
- Security:
  - `setPermissionRequestHandler` grants a permission only when the requesting URL starts with the app URL.
  - `will-navigate` to a foreign URL calls `preventDefault()` and opens the URL with `shell.openExternal`.
  - `setWindowOpenHandler` allows same-origin URLs and denies others after opening them externally.
- Events forwarded to the renderer: `minimize` sends `MINIMIZE`, `enter-full-screen` sends `MAXIMIZE`, `close` sends `CLOSE_WINDOW`, `focus` sends `FOCUS`, `blur` sends `BLUR`, `devtools-opened` sends `ON_OPEN_DEV_TOOLS` and `devtools-closed` sends `ON_CLOSE_DEV_TOOLS`. `app-command` `browser-backward` sends `BACK` (mouse back button).
- `move` is debounced 300 ms and calls `si(win, screen)`, the active-display tracking described below.
- `close` removes the per-window IPC listeners (`i7`). `closed` calls `win.destroy()`.
- Window-state persistence: electron-window-state writes `%APPDATA%\lghub\window-state.json` with
  `{width,height,x,y,isMaximized,isFullScreen,displayBounds}`. VERIFIED from the file keys.

### 1.5 Active display tracking (VERIFIED, `si`)
- Computes `screen.getDisplayMatching(win.getBounds())` into `{activeDisplayId, scaleFactor, width, height}`.
- If `frontend-store.activeDisplaySizeKey` is unset, it writes that value. If the display id differs from the stored one, it sends `ON_SET_ACTIVE_DISPLAY` with the new info to the renderer. Main never overwrites an existing value; the renderer persists changes through `SET_STORE`. The renderer probably uses this to rescale the screen-sampler editor (INFERRED).

### 1.6 Tray, close vs quit, autolaunch
- VERIFIED: `eU()` spawns `%PROGRAMFILES%\LGHUB\system_tray\lghub_system_tray.exe --background`, detached with a hidden window. It does this only if `os.release() > "10.0.17134"` and the file exists. On macOS it runs `/usr/bin/open /Applications/lghub.app --args --background`.
- VERIFIED: fallback (no native tray, or `--dev`). This creates an Electron `Tray` with tooltip `"LGHUB"` and menu `Launch G HUB`, `Quit` (plus `Dev Tool` in dev). Double-click launches the UI. In this mode it also spawns `lghub_agent.exe` itself (`iq()`).
- **Close behaviour**:
  - VERIFIED: on Windows with the native tray, no Electron Tray exists, so `window-all-closed` calls `app.quit()`. Closing the window **quits the Electron process**. The agent and the native tray keep running.
  - Close-to-tray is therefore implemented by the separate native tray, which relaunches `lghub.exe` on demand (INFERRED).
  - With the Electron fallback tray, the app stays resident.
- VERIFIED, the `CLOSE_WINDOW` IPC handler: closes devtools if open, closes the LPS socket, removes the LPS listeners, then calls `win.close()`.
- VERIFIED, quit path `iV(propagate=true)`: destroys the tray, terminates the 9010 WS, then if `propagate` spawns `<tray or agent exe> --killall`, then calls `app.quit()`. The tray menu `Quit` calls `iV(!isDev)`. `RELAUNCH` calls `app.relaunch()` and then `iV(arg)`.
- **Autolaunch**:
  - VERIFIED: main.js never calls `setLoginItemSettings`.
  - VERIFIED: the core depot manifest declares a launchable `{service:"LGHUB", command: system_tray.exe --minimized, asConsoleUser:true, conditionalMask:"ANY_INSTALL_UPDATE_RESTART"}`.
  - INFERRED: the updater service (or installer-created Run entry) starts the tray at login with `--minimized`. The settings key `autostart` lives in the agent's `settings.db`.
- `--minimized` and `--background` are **tray** arguments. The Electron main only checks `--background` (ignored in `second-instance`), `--killall`, `--dev`, `--devtools` (preload).

### 1.7 Agent connection from the main process (VERIFIED)
- WS client to `ws://localhost:9010` with subprotocol `json`, using the `ws` package (`eB = r("8762")`).
- Messages are JSON `{path, verb, payload?}`. Verbs used: `GET`, `SUBSCRIBE`, `BROADCAST`.
- On open the client sends:

| path | verb | purpose |
|---|---|---|
| `/notifications` | SUBSCRIBE (only if `Notification.isSupported()` and the Electron tray exists) | OS toast notifications |
| `/updates/frontend_restart_incoming` | SUBSCRIBE | backend tells UI to quit for an update |
| `/feature_flags` | GET | `payload.features.backend_restart_disabled` disables agent auto-restart |
| `/crash_reporting/status` | GET | `payload.enabled` gates Sentry `beforeSend` |
| `/updates/pipeline/info` | GET | `{version, branch}` used as Sentry release/branch. Non-"staging" branch enables devtools shortcuts |
| `/updates/channel` | GET | `payload.name` becomes Sentry tag `channel` |
| `/community/lumen/environment` | GET | requested, response not handled in main |

- Message handling:
  - A `/notifications` item `{messageKey, data, timeout}` triggers a `GET /resources/localized_string {key: messageKey}`. The translated text then has `{var}` placeholders filled from `data` and is shown as `Notification{title:"G HUB", silent:true}`, auto-closing after `timeout.seconds`.
  - Keys `OSD_CHARGE_PAD_BATTERY_LOW` and `OSD_CHARGE_PAD_BATTERY_CRITICAL`: clicking sends `{path:"/devices/charge_pad/charging/enable", verb:"BROADCAST"}`.
  - `/updates/frontend_restart_incoming`: `app.quit()`. On macOS with a translated text it shows a notification first.
- Reconnect (`iF` on close, unless intentionally closed or suspended):
  - The first 4 retries use exponential delays (1, 2, 4, 8 s, doubling).
  - After that it retries every 16 s. Each time, if `!backend_restart_disabled` and more than 60 s have passed since the last check, it runs `find-process("name","lghub_agent")`. If nothing is found it spawns `%PROGRAMFILES%\LGHUB\lghub_agent.exe` (macOS: `/Applications/lghub.app/Contents/MacOS/lghub_agent.app/...`) detached.
- **The renderer gets the port by hard-coding it**, not through main. VERIFIED in app.min.js: `Ax={url:"ws://localhost",port:"9010",protocol:"json",…}` and `"".concat(this.url,":").concat(this.port)`, with a reconnecting WebSocket (`reconnectDecay`). Each request carries `msg_id` (an incrementing counter as a string). The response field `result.code` is `"SUCCESS"` or an error.
- The second `"ws://localhost:"` literal in main.js belongs to **LPS** (section 2.5).

### 1.8 IPC channels (main-side behaviour, VERIFIED)
`on` = fire-and-forget (`ipcRenderer.send`), `handle` = request/response (`invoke`).

| Channel | Kind | Behaviour |
|---|---|---|
| SAVE_DIALOG | on | `{defaultPath, filters, content}`: `dialog.showSaveDialog`, then `fs.writeFileSync(path, content)` |
| OPEN_DIALOG | handle | returns `dialog.showOpenDialog(opts)` |
| READ_FILE | handle | open dialog, then returns the first file as a UTF-8 string, or `null` |
| MINIMIZE | on | `win.minimize()`. Main also sends MINIMIZE back to the renderer on the minimize event |
| MAXIMIZE | on | toggles maximize/unmaximize |
| CLOSE_WINDOW | on | close devtools, close LPS, `win.close()` |
| SET_WINDOW_TITLE | on | `win.setTitle(str)` |
| SET_TRAY_TOOLTIP | on | `tray.setToolTip(str)`. Electron fallback tray only |
| RELAUNCH | on | `app.relaunch(); iV(arg)` |
| SCREEN_ROTATE | main to renderer | display rotation changed |
| SCREEN_CAPTURE | handle | `desktopCapturer.getSources(opts)`. Preload always passes `{types:["screen"]}`. Used by the renderer's `screenSampler` editor for screen thumbnails |
| SET_STORE | on | `frontendStore.set(key, value)` (ignores empty key or undefined value) |
| GET_STORAGE | handle | returns the full `frontend-store` object (`k.store`) or `null` |
| GET_ACCOUNT_STORAGE | handle | returns the full decrypted `account` store object or `null` |
| CLEAR_ACCOUNT_STORAGE | handle | `accountStore.clear()` |
| BACK / FOCUS / BLUR | main to renderer | mouse back button, window focus/blur. FOCUS is also renderer to main (`win.focus()`) |
| SET_BACKEND_CONNECTION_STATUS | on | when `{connected:true}` arrives, main just removes its own listener. Effectively a no-op hook |
| OPEN_DEV_TOOLS / CLOSE_DEV_TOOLS | on | open/close devtools. `IS_DEV_TOOLS_OPENED` is a handle returning a bool |
| ON_OPEN_DEV_TOOLS / ON_CLOSE_DEV_TOOLS | main to renderer | devtools state events |
| OPEN_FOLDER | on | `shell.showItemInFolder(path)` |
| OPEN_EXTERNAL | on | `shell.openExternal(url)` |
| SYSTEM_SUSPEND | main to renderer | OS suspend |
| GET_LOCAL_STRINGS | handle | **dev only**: reads `../../../../strings/<lang>/{common,…}.yaml` as naive `key: value` maps |
| DEVICE_RECOMMENDATION | handle | `(url, {hostId, appVersion})`: `fetch(url)` with headers `logi-host-id`, `logi-app-version`, returns JSON or `{recommendation:false}` on error |
| LOG_TO_FILE | on | `(level, msg, data)` appended to `%TEMP%\com.logi.ghub.frontend.logs\<ISO>-app-renderer-<ts>.log` as `"<iso> [LEVEL] msg\n data\n"`. Rotates at 10 MB |
| ACCOUNT_LOGIN / ACCOUNT_LOGOUT | handle | `shell.openExternal(url)` (browser-based web SSO) |
| GET_OS_INFO | handle | `{osRelease: os.release(), osPlatform: os.platform()}` |
| DEEPLINK | handle and main to renderer | pull the pending deeplink once, or push on second instance |
| READ_DEVICE_SALT | handle | reads Chromium `Preferences` at `session.getStoragePath()`, caches `electron.media.device_id_salt`, returns a bool (salt available) |
| GET_HMAC | handle | `(ids[])`: `{id: hex(HMAC-SHA256(key="file://", msg=id+salt))}` or `null` |
| ON_SET_ACTIVE_DISPLAY | main to renderer | see 1.5 |
| CONNECT_LPS | on | opens the Logi Plugin Service WS (section 2.5) |
| LPS_MESSAGE_REQUEST | on | forwards JSON to LPS if connected |
| LPS_MESSAGE_RESPONSE | main to renderer | validated LPS message `{name:string, id:number, …}` |
| BEFORE_QUIT | (preload enum only) | **no handler in main.js**. Dead or legacy |

Devtools (VERIFIED): in `--dev`, or when `/updates/pipeline/info` reports a branch that does not match `/staging/`, `browser-window-focus` registers global shortcuts `CmdOrCtrl+Shift+I` (toggle devtools) and `CmdOrCtrl+R` (reload). They are unregistered on blur. The production branch is `staging/2025_3`, so they are disabled in this build.

Sentry (VERIFIED): `beforeSend` returns `null` unless `id` is true. `id` starts at **true** and is overwritten by `/crash_reporting/status.enabled`. Events get `release=pipeline.version`, `tags.branch`, `tags.channel`, and `environment = /staging/.test(branch) ? "Production" : "Development"`.

---

## 2. Storage

### 2.1 electron-store instances (VERIFIED)
- `new Store({name:"frontend-store"})`, stored as `%APPDATA%\lghub\frontend-store.json` in plain JSON. **No schema is passed.** The ajv draft-07 meta-schema in the bundle is only electron-store's dependency (modules `6102` and `1152`).
- `new Store({name:"account", encryptionKey:<uuid>})`, stored as `%APPDATA%\lghub\account.json`.
  - electron-store v6 encryption: a 16-byte IV, then `:`, then AES-256-CBC ciphertext, with the key derived by PBKDF2 (INFERRED from library behaviour). The observed file is 177 bytes with `:` at offset 16.
- frontend-store keys seen (renderer and live file): `activeDisplaySizeKey {activeDisplayId, scaleFactor, width, height}`, `showOnBoardMemoryDialog`, `showWdlDialog`, `showDeviceAnimationKey`, `activeDeviceMenu-<modelId>`, `deviceImage-<id>`, `deviceName-<id>`, `deviceModel-<id>`, `backendConnectionEventSentToday {date,count}`.
- The renderer reducer `SET_STORED_VALUE` mirrors writes to `electronStore.setStore(key, value)`. At boot, `SET_STORAGE` loads both `getStorage()` and `getAccountStorage()` into Redux.
- VERIFIED: **nothing in main.js writes the account store**. It is only read and cleared. INFERRED: a legacy store from older account flows, since account state now lives in the agent (`/accounts/*`).

### 2.2 keytar (credential storage, VERIFIED)
- Service `"com.logi.ghub"`, account `"shared"`. `getPassword`; if missing, generates `uuid v4` and `setPassword`. The value is the electron-store `encryptionKey` for `account`. On Windows this is a Credential Manager generic credential.

### 2.3 HMAC and device salt (VERIFIED code, purpose INFERRED with strong evidence)
- Chromium hashes `MediaDeviceInfo.deviceId` per origin using the per-profile `device_id_salt`. G HUB reproduces that hash in main: `HMAC_SHA256(key = "file://" origin, data = rawDeviceId + salt)`, lower-case hex.
- Renderer use (app.min.js): calls `readDeviceSalt()` on boot after `navigator.mediaDevices.enumerateDevices()`. Then `getHmac(devices.map(d => d.getDevicePath()))`, and dispatches `{currentDevice, hashedMediaDeviceInfo}`. This maps backend camera/mic device paths (from the agent) to browser `getUserMedia` device ids, so the UI can open the correct webcam preview.
- A Rust/Tauri rebuild with a different webview must reimplement the equivalent mapping for its engine (WebView2 uses the same Chromium scheme).

### 2.4 Other local files used by main
- `%APPDATA%\lghub\window-state.json` (1.4).
- `%TEMP%\com.logi.ghub.frontend.logs\*.log` (renderer logs).
- `%APPDATA%\lghub\sentry\` (Sentry offline queue, from `app.getPath("userData") + "sentry"`).
- `%APPDATA%\lghub\Preferences`, Chromium profile; only `electron.media.device_id_salt` (32 chars) is read.

### 2.5 LPS = Logi Plugin Service (VERIFIED)
- A separate Logitech service (also used by Logi Options+ and Loupedeck), not part of G HUB. It is installed as depot `logi_plugin_service`. Agent namespaces `logi.protocol.loupedeck` and route strings also reference it.
- Port discovery (in order):
  1. `%USERPROFILE%\AppData\Local\Logi\LogiPluginService\Temp\GetServiceState.json` → `.webSocketPort`
  2. `…\Temp\WebSocketPort.txt` (integer)
  3. default **56777**. macOS: `~/Library/Application Support/Logi/LogiPluginService/Temp/`.
- URL `ws://localhost:<port>/configui3`. On open it sends `{name:"GetServiceState", id:1, parameters:{clientType:"logighub"}}`.
- Messages are JSON `{name, id, …}`. Main forwards only objects with a string `name` and a numeric `id`.
- Reconnect: 4 retries with delays 2, 4, 8, 16 s (`timeOut` 2000 ms times a doubling factor).
- Renderer message names: requests `GetServiceState`, `GetPlugins`, `GetPluginActions`, `InstallPluginsFromMarketplace`, `InstallPluginFromMarketplaceRequest`. Events `PluginLoaded`, `PluginUnloaded`, `DownloadProgress`, `DownloadFinished`, `PluginInstallationStarted|Progress|Finished`, `LoupedeckUrlProcessingFinished`, `ParsePluginPackageFileRequest`, `PluginPreferenceChanged`.

### 2.6 Agent-side persistence (VERIFIED, see also section 6)
`%LOCALAPPDATA%\LGHUB\settings.db` is SQLite with WAL:
```
CREATE TABLE IF NOT EXISTS data(_id INTEGER PRIMARY KEY, _date_created datetime default current_timestamp, file BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS snapshots(_id INTEGER PRIMARY KEY, _date_created datetime default current_timestamp, uuid TEXT NOT NULL, label TEXT NOT NULL, file BLOB NOT NULL);
PRAGMA journal_mode=wal
SELECT file FROM data ORDER BY ROWID DESC LIMIT 1
INSERT OR REPLACE INTO data(_id, FILE) VALUES(1, ?)
INSERT INTO snapshots(uuid, label, file) VALUES(?, ?, ?)
```
- The whole settings tree is a **single JSON document in row `_id=1`** (about 462 KB here).
- Top-level keys (41): `/uvc/<id>/deep/settings`, `analytics`, `analytics_supported_settings`, `applications`, `autostart`, `brand`, `cards`, `crash_reporting`, `devices/known`, `devices/<slot>/individuality`, `device_recommendation_enabled`, `home_layout`, `installed_integrations`, `language`, `lighting_custom_palette`, `lighting_sleep`, `notifications_enabled`, `onboarding_shown`, `persistent`, `persistent_features`, `profiles`, `release_notes_build_id`, `settings_transferred`, `webcam_in_use`, and others.
- `snapshots` is empty here (backup/restore feature).

---

## 3. Network endpoints

### 3.1 Contacted by the Electron main process (VERIFIED)
| Endpoint | When |
|---|---|
| `ws://localhost:9010` (subprotocol `json`) | always (agent) |
| `ws://localhost:<56777 or discovered>/configui3` | on `CONNECT_LPS` |
| `https://1acfc2df38074a0f9dcec78020cd4653@sentry.io/1781306` | Sentry (main-process DSN), gated by crash-reporting status |
| URL supplied by the renderer through `DEVICE_RECOMMENDATION` | renderer builds `https://device-recommendation.logitech.com/api/hasRecommendationsOrNot?modelIds=<ids>&activeLanguage=<lang>&activeTheme=DARK_MODE&client=ghub`, with headers `logi-host-id`, `logi-app-version` |
| any URL via `OPEN_EXTERNAL`, `ACCOUNT_LOGIN`, `ACCOUNT_LOGOUT` | opened in the system browser, not fetched |

Main.js contains no other `fetch` or `https.request` with hardcoded URLs. The remaining URLs are library internals: ajv schema ids, Sentry's `https://f.a.k/e` crashReporter dummy.

### 3.2 Renderer (for completeness, VERIFIED strings in app.min.js)
- Sentry renderer DSN `https://4782fe34…@o311478.ingest.sentry.io/5409930`.
- `https://logitechg.com/ghub_feedback?email=%s&clientId=%s&version=%s&surveytopic=%s`.
- `support.logi.com` articles, `download01.logi.com` (G560 updater).

### 3.3 Agent / updater / SSO (VERIFIED strings, roles INFERRED)
- Depots, updates and keys: `https://pipeline.logitech.io`, `https://updates.ghub.logitechg.com`, `https://2pipeline.s3.amazonaws.com`. Staging hosts: `stg-pipeline.np.logitech.io`, `ghub-stg.logitech.io`.
- Analytics ("scarif"): `https://datapipeline.logitech.io` (staging `stg-datapipeline.np.logitech.io`).
- Account and SSO: `https://accounts.logi.com`, `https://id.logi.com`, `sandbox.*`, `https://svcs-aps.logitech.com` (staging `stg-aps.np.logitech.io`), `https://util.logitech.io/brand`.
- Community/profiles ("lumen"): `https://ghub.logitech.io`, `lumen-dev.np.logitech.io`.
- Device crash chunks: `https://chunks.memfault.com/api/v0/chunks/` (HID++ feature `0x0103 Memfault`).
- Discord integration: `https://ymj1tb3arf.execute-api.us-east-1.amazonaws.com/prod/create_discord_access_token`.
- Also `go.overwolf.com/logitechg`, `obsproject.com`, `streamlabs.com`.
- Cloud API paths seen: `/v1/action/execute`, `/v1/actions/get`, `/v1/devices/get`, `/v1/user_info/get`, `/api/blobs`, `/api/entities`, `/api/query`, `/api/download`, `/api/account`.

---

## 4. `C:\Program Files\LGHUB\data\*.json` (41 files, 5.5 MB)

The agent loads these by name: `applications.json`, `eq_presets.json`, `pro_eq_presets.json`, `centurion_eq_presets.json`, `camera_presets.json`, `video_filters.json`, `blue_voice_presets.json`, `lighting`. These strings sit next to `settings.db` in the agent string table. `blue_voice_presets.json` is referenced but **absent** in this install. The same `data/` tree also ships inside depot `core`.

Common "card" convention (EQ, camera and video files): `{"cards":[{id:uuid, name, attribute, applicationId:"", profileId:"", readOnly:true, category?:"", <attributePayload>}]}`.
A *card* is G HUB's unit of saved settings; the read-only built-in cards are presets.

### 4.1 `applications.json`: game database (VERIFIED)
- `{"applications":[ … 702 entries ]}`. 654 have `version` (int 1..6). 675 have `commands` (21,238 commands total). 617 have `categoryColors` (1,945).
- Entry:
```json
{"applicationId":"cebe3aba-…","name":"Rainbow Six Siege","version":1,
 "poster_url":"pipeline://core_apps/images/rainbow_six_siege_poster.jpg","poster_title_position":"13",
 "detection":[{"steam":{"appId":"359550"}},{"uplay":{"appId":"635"}},{"epicGames":{"appName":"Carnation"}}],
 "commands":[{"category":"Movement","keystroke":["W"],"name":"Move Forward"}],
 "categoryColors":[{"hex":"#d20f0f","tag":"Movement"}]}
```
- `detection[]` variants (count): `steam.appId` 613, `epicGames.appName` 157, `winRegistry{registryPath:"HKEY_LOCAL_MACHINE/SOFTWARE/…", registryKey, executable}` 88, `gogGalaxy.productId` 33, `uplay.appId` 23, `osxBundle{bundleId,bundlePath}` 3, `glob` (path glob string) 3, `humbleApp.gameName` 2, `riotGames.appName` 2.
- `poster_title_position` is a numeric string (0..100, a vertical percentage; INFERRED).
- `keystroke[]` uses 107 key names: `A`-`Z`, `0`-`9`, `F1`-`F12`, `F23`, `LCTRL LSHIFT LALT LGUI RCTRL RSHIFT RALT`, `SPACEBAR TAB ENTER ESCAPE BACKSPACE CAPSLOCK`, `NUM0`-`NUM9 NUMENTER NUMPLUS NUMMINUS NUMSTAR NUMSLASH NUMPERIOD NUMLOCK`, `UP DOWN LEFT RIGHT HOME END PAGEUP PAGEDOWN INSERT DELETE`, `TILDE MINUS EQUAL LBRACKET RBRACKET BACKSLASH SEMICOLON QUOTE COMMA PERIOD SLASH HASH NON_US_SLASH`, `PRINTSCREEN SCROLLLOCK PAUSE APPKEY MAIL`.
- `pipeline://<depot>/<path>` URIs resolve into `C:\ProgramData\LGHUB\depots\<build>\<depot>\<path>`.

### 4.2 `eq_presets.json` (13 cards, attribute `EQUALIZER`)
```json
{"id":"…","name":"EQUALIZER_FPS","attribute":"EQUALIZER","readOnly":true,
 "equalizer":{"type":"ADVANCED","deviceType":"HEADSET","name":"EQUALIZER_FPS","simple":[0,0],
   "advanced":[0,0,-0.96,-1.44,3.84,4.56,3.12,3.12,1.92,0.48]}}
```
- `advanced` is 10 band gains in dB, as int or float; observed range -17..+7.68. `simple` is 2 ints (bass/treble, all 0). `type` is `SIMPLE|ADVANCED`, `deviceType` is `HEADSET|SPEAKER`.
- Names: `FLAT, FPS, MOBA, BASS_BOOST, CINEMATIC, COMMUNICATIONS` for both headset and speaker, plus `EQUALIZER_SIMPLE_DEFAULT_HIDDEN`.

### 4.3 `pro_eq_presets.json` (8 cards, attribute `PRO_EQUALIZER`)
`proEqualizer:{type:"PRO", deviceType:"HEADSET", name, bands:[5 ints], tag?:"PRO_PRESET"}`. Bands range -2..+4.
Names: `PRO_EQUALIZER_DEFAULT`, `EQUALIZER_FPS`, `EQUALIZER_MOBA`, plus pro-player presets ("TSM Myth", "G2 shox", …).

### 4.4 `centurion_eq_presets.json` (3 cards, attribute `CENTURION_EQUALIZER`)
`centurionEqualizer:{type:"CENTURION", deviceType:"HEADSET", name, gains:[5 ints -2..4]}`. Names FLAT, FPS, MOBA.
"Centurion" is the newer headset protocol. The agent has `Feature0000CenturionRoot`, `CenturionTransport` and `/audio/%s/centurion/onboard_equalizer`.

### 4.5 `card_presets.json`: assignment presets (60 presets in 8 categories)
`{"categories":{"<Cat>":{"presets":[{name, platform?:"ANY|WIN|OSX", macro?|keystroke?}]}}}`.
- Mouse (18): `{"macro":{"type":"MOUSE","mouse":{"action":"BUTTON","hidUsage":1..5}}}`. Other actions: `BUTTON_DOUBLE_CLICK`, `WHEEL_UP|DOWN|LEFT|RIGHT`, `DPI_UP|DOWN|SHIFT|GO_TO_SHIFT|DEFAULT|CYCLE`.
- Device (4): `macro.device.action` is `G_SHIFT|G_SHIFT_DEFAULT|PROFILE_CYCLE|BATTERY_LIFE`.
- Media (7): `macro.media.usage` is `PLAY_PAUSE|STOP|…` (names `MEDIA_PLAY_PAUSE, NEXT_TRACK, VOLUME_UP…`).
- Audio (16): `macro.audio.action` is `MUTE_SPEAKERS|MUTE_MICROPHONE|SIDETONE_*|MICROPHONE_GAIN_*|BASS_*|TREBLE_*|SURROUND_TOGGLE|ADVANCED_EQUALIZER_TOGGLE…`.
- Editing (10) and OS (2): plain `keystroke` arrays, e.g. `["LCTRL","C"]` on WIN or `["LGUI","C"]` on OSX. Lock screen: `["LGUI","L"]` on WIN.
- Lighting (2): `macro.lighting{action:"CYCLE_FIRMWARE_BRIGHTNESS"|"CYCLE_SOFTWARE_BRIGHTNESS", firmwareLightingAction:bool}`.
- GHUB (1): `macro.ghub.action = "CYCLE_GHUB_PROFILE"`.

### 4.6 `camera_presets.json` (2 cards, attribute `CAMERA_SETTINGS`: `STREAMING`, `VIDEO_CALL`)
`cameraSettings:{priority:"EXPOSURE"|"FRAME_RATE", hdr:bool, fov:78|90, stabilization:bool, audioMode:"MONO"|"STEREO", pan|tilt|roll|zoom|exposure|iris|focus:{value:int, mode:"MANUAL"|"AUTO"}}`. Example values: zoom 100, exposure -5 AUTO.

### 4.7 `video_filters.json` (4 cards, attribute `VIDEO_SETTINGS`: `BLACK_AND_WHITE, CARTOON, SICKNESS, ZOMBIE`)
`videoSettings:{antiFlicker:60, brightness|contrast|hue|saturation|sharpness|gamma|color|whiteBalance|gain:{value:int, mode}}`.
Observed ranges: brightness 95..128, contrast 80..200, saturation 0..255, sharpness 0..200, whiteBalance 4280..4290 (AUTO), gain 128. These map onto UVC processing-unit controls (agent namespace `uvc`).

### 4.8 `lighting/effect_prefabs.json` (42 entries) and `effect_presets.json` (`{"list":[]}`)
```json
{"name":"Verticool","id":"d7c65a90-…","type":"KEYFRAME","deviceSupport":["KEYBOARD_RGB_PER_KEY"],"readOnly":true,"infoPath":"verticool.json","default"?:true}
```
- `type` counts: KEYFRAME 21, SCREEN_SAMPLER 6, AUDIO_VISUALIZER 6, and one each of SOLID, COLOR_CYCLE, STARLIGHT, ECHO_PRESS, COMMAND, LEGACY_SDK, QUICK_MACRO_RECORDING, SIGNATURE_ALGORITHMIC_ACTIVE, SIGNATURE_ALGORITHMIC_INACTIVE.
- `deviceSupport` vocabulary: `{MOUSE,KEYBOARD,HEADSET,MICROPHONE}_{RGB,MONO}_{ZONAL,PER_KEY}` (as present), `SPEAKER_RGB_ZONAL`, `GAMEBOARD_RGB_ZONAL`, `MOUSEPAD_RGB_ZONAL`, `ILLUMINATION_LIGHT_RGB_PER_KEY`.
- `infoPath` points to `lighting/effects/<file>.json` (33 prefabs have one).

### 4.9 `lighting/effects/*.json` (32 files)
Three shapes:
1. **keyframeInfo** (20 files):
   `{direction:"CYCLE"|"BOUNCE"|"RANDOM", speed:100..200, keyframeMap:{"0":{curveType:"LINEAR"|"NONE"|"INCIRC"|"OUTINBACK"|absent, length:int, lightingSlots:{infoMap:{<SLOT>:{perKeyMap:{colorCodeMap:{"<keyId>":{hex:"#rrggbb", tag:"background"|""}}}} | {zoneColor…}}}}, "1":…}}`.
   - Frames per effect: 2..27.
   - Per-key slots: `PERKEY_KEYBOARD`, `PERKEY_GKEY`, `PERKEY_INDICATOR`, `PERKEY_BRANDING`, `PERKEY_CONSUMER`, `PERKEY_COSMETIC`, `PERKEY_COSMETIC_2`.
   - Zonal slots: `ZONE_ONE`..`ZONE_FIVE`, `ZONE_PRIMARY`, `ZONE_BRANDING`, `ZONE_TOP`, `ZONE_BOTTOM`, `ZONE_IDLE_STATE`, `ZONE_IN_USE_STATE`, `ZONE_MUTED_STATE`, `ZONE_SOFT_MUTED_STATE`.
   - Key ids in `PERKEY_KEYBOARD` look like **HID keyboard usage IDs** (4..101, 135..139, 224..231 for modifiers; INFERRED). G-keys, indicators and branding use small ordinals.
2. **audioVisualizerInfo** (6):
   - `{frequencyDefaultRange:{start:"LOW_60HZ", end:"HIGH_6000HZ"}}`, or
   - `{frequencyLayout:[{slots:[{lightingType:"ZONAL"|"PER_KEY"|"INVALID_LIGHTING", zoneType:"ZONE_ONE"…}], range:{start,end}}]}`.
   - Frequency enum: `LOW_60HZ, LOW_170HZ, LOW_310HZ, MID_600HZ, MID_1000HZ, MID_1500HZ … MID_3500HZ, HIGH_4000HZ … HIGH_6000HZ`.
3. **screen_sampler_info** (6), snake_case:
   - `{region_map:{<uuid>:{id, name, top, left, right, bottom, color_function:"AVERAGE_COLOR"}}, lighting_slots:{info_map:{ZONE_ONE:{zone_color:{tag:<regionUuid>}} | PERKEY_*:{per_key_map:{color_code_map:{"<key>":{tag:<regionUuid>}}}}}}}`.
   - `top/left/right/bottom` are fractional **insets** from each screen edge (e.g. TOP_LEFT = `left 0, right 0.8, top 0.2, bottom 0.55`; INFERRED).
   - Region names: LEFT, RIGHT, CENTER, MIDDLE, LOGO, TOP_LEFT, BOTTOM_RIGHT, MID_LEFT, LEFTMOST, and similar.

---

## 5. `C:\ProgramData\LGHUB\`: update and depot model

### 5.1 Files
- `version.json`: `{"version":"2025.3.696161"}`.
- `current.json` (1 MB): the installed build manifest.
  - Top level: `{accessGroup:"", branch:"staging/2025_3", buildId:"489832", version:"2025.3.696161", lockdownName:"", region:"", depots:[580]}`.
  - Depot entry keys: `name, url:"/depots/<uuid>/<name>.depot", localFolder:"C:\\ProgramData\\LGHUB\\depots\\489832\\<name>", files:[relative paths], size, state:"PRESENT"|"ABSENT", required:bool, dependsOn:[names], mac:<64-hex>, signatures:{version, signatures:[{signature:<hex>}]}, cipherSuite:"", key:"", iv:""`.
  - Here: 23 PRESENT, 557 ABSENT, 7 required (`core, release_notes, driver_hid_virtual, driver_logi_lamparray, di_ffb, wheel_sdk, trueforce_sdk`). The total catalogue is about 3.55 GB.
  - 352 depots have human names and 228 are UUID-named (all absent; unreleased or embargoed products, INFERRED).
  - `core.dependsOn = [core_apps, core_assets, core_runtime_win, core_qt_win, core_systray_win]`. Device depots depend on their `_dfu` depot (e.g. `g502_hero` → `g502_hero_dfu`).
  - `url` is relative to the pipeline host (INFERRED `https://pipeline.logitech.io`). `mac` is a SHA-256 that also names the downloaded archive in `cache/` (verified: `cache/2a8e1ceb…` equals the `applet_obs` mac). `cache/` holds 22 files.
- `next.json`: same schema, empty (`buildId:""`, `depots:[]`). This is the staged next build during an update.
- `periodic_check.json`: `{checkPeriodically:true, intervalInSeconds:86400, nextCheckDueDate:"", downloadAutomatically:true, nextCheckDueTimestamp:"<unix>"}`.
- `groups.json`:
  - `{additionalGroups:[], applicationGroups:[{lastModified:unix, uuid}], buildGroups:{"<buildId>":"<groupUuid>"}}`.
  - Maps each historic build id (22 builds, 167956..489832) to an access group. INFERRED: groups pick the key and asset set.
- `keys.json` (structure only):
  - `{accessGroup:"", lastModified, keys:[55 × {name:<uuid>, key:<base64, 16 bytes → AES-128>, version:1, lastModified:<unix>}]}`.
  - VERIFIED: a `key-id` found in encrypted asset headers (`304bdf87-…`) is present among `name`s. Key material was not printed.
- `installation.json` (2.8 MB): what the installer actually put on disk.
  - `product{guid:"{521c89be-637f-4274-a840-baaf7460c2b2}",…}`, `services[]` (LGHUBUpdaterService, and LGHUB tray `--minimized` as console user), `shortcuts[]`, `processControl{identifiers:[lghub_system_tray,lghub,lghub_installer,lghub_agent], lockdownName}`, `uninstaller`.
  - `files[15809 × {path, registerLibrary, sha256:""}]`: 14,788 of these are in `%LOCALAPPDATA%\LGHUB\integrations`, and 617 are inside the CS:GO Steam folder (game-state-integration cfg).
  - `folders[98]`.
  - `extensions{di_ffb, driver_hid_virtual, driver_logi_lamparray, trueforce_sdk, wheel_sdk}`, each `{extension:{name, version, autoInstall, installer{pipelineUri:"pipeline://…exe", arguments}, uninstaller}, state:{state:"EXTENSION_INSTALLED"|"EXTENSION_INSTALL_ERROR", error}}`. Here `virtual_hid` failed: "Installer process returned 1".

### 5.2 `depots/489832/` subfolders (present)
`applet_assetto_corsa, applet_csgo, applet_discord, applet_dota2, applet_obs, applet_overwolf, applet_slobs, core, core_apps, core_assets, core_qt_win, core_runtime_win, core_systray_win, di_ffb, driver_hid_virtual, driver_logi_lamparray, g502_hero, g502_hero_dfu, lua_scripting, release_notes, streamcam, trueforce_sdk, wheel_sdk`.

Full catalogue naming pattern (from `current.json`, 352 named):
- `core*`: app binaries (`core`), game posters (`core_apps`), thumbnails (`core_assets`), Electron runtime (`core_runtime_win`), Qt (`core_qt_win`), WinUI tray (`core_systray_win`).
- `<model>`: per-device assets: images, `metadata.json` (button/zone overlay coordinates), `manifest.json`.
- `<model>_<layout>` for keyboard layout variants (e.g. `g915_tkl_french`, `g213_nordic`).
- `<model>_dfu`: firmware (`dfu.json` + `.dfu` binary + localized release notes). Receiver DFUs are `c53a_dfu`, `c541_dfu`, `c545_dfu`, `c547_dfu`.
- `driver_*`: `driver_audio_apo`, `driver_audio_devices`, `driver_hid_generic|mouse|virtual`, `driver_logi_lamparray`, `driver_usb[_blue]`.
- `applet_*`: game and stream integrations.
- `audio_prompts_<lang>`, `audio_samples`, `audio_test_samples`, `wow_samples`.
- `lua_scripting` (only `G_series_Lua_API.pdf`), `logi_plugin_service`, `release_notes`, `wheel_sdk`, `trueforce_sdk`, `di_ffb`.

Depot content formats (VERIFIED):
- Device `manifest.json`: `{devices:[{modelId:"g502_hero", resources:[{key:"device_image",src:"front_hero.png"},{key:"device_side",…},{key:"image_metadata",src:"metadata.json"}]}], resources:[{key:"manifest",src:"manifest.json"}]}`. One depot can serve several models (g502_hero/riot/lol/ahri/akari/kaisa).
- `metadata.json`: `{images:[{key, origin:{width,height}, assignments:[{slotId:"g502hero_g1_m1", marker:{x,y}, label:{x,y}}], zones:[{id:"ZONE_BRANDING", components:[{renderings:[{type:"rect", rect:{x,y,width,height}}]}]}]}]}`.
- `dfu.json`: `{contents:[{interfaceInfos:[{interfaceId:"046d_c08b", deviceInterfaceType:"DEVIO", updatable:true, force?:true}], version:"127.03.10", binaryFileKey:{key:"dfu_binary", hash:<SHA-256 hex>}}], startBlockers:["BLOCKER_CONNECT_USB"], startWarnings:[], updateRequired:false}`. `interfaceId` is `VID_PID` (046d = Logitech; aae6 is the bootloader PID).
- `streamcam/defaults_override.json`: `{assignments:[{slotId:"CAMERA.streamcam:IMAGE_SETTINGS", card:{id}}…], presets:[…]}`. These are default card assignments per slot.
- `core/manifest.json` → `installer{product, shortcuts, installer{executable:"{depot}/LGHUB/lghub_updater.exe",arguments:["--install"]}, updater{lghub_software_manager.exe --update --log}, uninstaller, userRepair(--repair), processControl, launchables, files[{source, destination:"{install_root}"|"{backend_root}", registerLibrary?}]}`.
  - Placeholders: `{brand} {depot} {install_root} {backend_root} {frontend_root} {updater_root}`.
- `core/data/devices.json` and `receivers.json` are indexes: `{"files":["pipeline://core/data/devices/devices_0001.json", …]}`, with 47 device files and 4 receiver files. Plain files hold `{devices:[{modelId, displayName, extendedDisplayName, slotPrefix, type, depot|depotPrefix, dfuDepot?, thumbnail, modes, capabilities}]}`. 77 plain entries were counted. **43 of the 51 shards are encrypted.**
- **Encrypted assets** (VERIFIED container, cipher INFERRED):
  - Layout: magic `21 05 21 20`, then a uint32 LE header length (`0x82`), then a JSON header `{"key-id":"<uuid>","file-sha":"<sha256>"}`, then the ciphertext.
  - Seen in device-DB shards and in images for special editions (e.g. `g502_akari` → UUID-named blobs).
  - The key comes from `keys.json` by `key-id` (AES-128 likely). Agent classes `pipeline::DecryptedStream`, `keymaster`, `keymaster_download_job` and `keymaster_last_modified_job` handle keys fetched from the cloud. INFERRED: this embargoes unreleased product data until launch.

### 5.3 Update model (INFERRED from the above plus the agent and updater classes)
1. The agent (`pipeline::periodic_update_timer`, every `intervalInSeconds`) or the user (`/updates/check_now`) fetches the build info for `branch`/channel/`accessGroup` from the pipeline host, producing `next.json`.
2. Only **required** depots plus depots whose devices were ever seen (`devices/known` in settings) are downloaded (`/updates/download`, `depot_download_job`). Archives go to `cache/<mac>` and are verified by `mac` (SHA-256) and RSA `signatures`. Decryption uses `cipherSuite/key/iv` when present (empty here). Then they are decompressed (`DecompressedStream`) into `depots/<buildId>/<name>/`.
3. `/updates/install`: the updater service (SYSTEM) stops the `processControl.identifiers` processes, copies `core` files to `Program Files`, runs extensions' installers, and writes `installation.json`. `current.json` is then replaced by `next.json` and the launchables are relaunched. Before quitting, the UI is told via `/updates/frontend_restart_incoming`.
4. Device firmware lives in `<model>_dfu` depots and is applied by the agent's DFU subsystem (`/dfu/...`), not by the updater.
5. Depots are downloaded lazily when a new device appears: `/updates/depot/content`, `/updates/depot/reinstall`.

---

## 6. Native agent (`lghub_agent.exe`, 66 MB) from `strings -n 8`

Build path `C:\builds\kragle\lego\…\lghub_agent.pdb`. MSVC x64. 78,813 ASCII strings were extracted (`scratchpad/strings/agent.txt`).

### 6.1 Third-party stack (VERIFIED markers)
- Qt5Core (`QCoreApplication` event loop, Qt5Concurrent).
- **websocketpp + asio**: server (`server@asio@config`) and client configs; `logi::api::websocket::Server::Impl`, `router::endpoint_websocket_proxy`.
- libcurl via **cpr**; OpenSSL; zlib 1.3.1.
- **SQLite 3.45.2** (source id dated 2024-03-12).
- **protobuf**: about 785 hits, `logi/protocol/*.proto` descriptors.
- nlohmann::json, crashpad, sentry-native, memfault, **Lua 5.4.0**.
- DirectX 9/11 screen capture (`ScreenSamplerDX9`, `ScreenSamplerDX11`, `DX_Sampler`).
- SetupAPI/HID APIs (`SetupDiGetClassDevs`, `HidD_GetAttributes`, `RegisterDeviceNotification`). WMI process watch: `SELECT * FROM __InstanceCreationEvent WITHIN 10 WHERE TargetInstance ISA 'Win32_Process'`, used for game detection (INFERRED).

### 6.2 Architecture (C++ namespaces `logi::<ns>`, by RTTI count)
- `protocol` (1790): generated protobuf messages for the WebSocket API. About 70 packages: `logi.protocol.{devices, audio, integrations, community, webcam, updates, macros, installer, software_lighting, microphone, system_tray, scarif, dfu, applications, mouse, input_preset, devices_support, lighting_support, firmware_lighting, unified_profiles, cards, profiles, discord, loupedeck, scripting, notifications, axis, slots, cloud, lighting, wireless, accounts, onboard_profiles, depot_extensions, pairing, keyboard, triggers, siminput, banded_axis, wheel, rpm_indicator, analog_preset, input_tracker, settings, resources, inputs, crash_reporting, surface_tuning, screen_sampler, illumination_light, pedals, overwolf, …}`. The JSON over WS is protobuf-JSON of these messages (INFERRED).
- `router` (1590): request routing. `route_registrar`, `routing_table`, `request`, `future_result`, `message_queue`, `harvesting_queue`, `router_watchdog`, `endpoint_lifecycler`, `remote_router_impl`. 642 distinct route templates, e.g. `/devices/%s/onboard_given_name`, `/onboard_profiles/%s/active_profile`, `/audio/%s/centurion/onboard_equalizer`, `/updates/check_now`, `/accounts/login_websso`, `/script/…`. Route prefix counts (unique): audio 67, api 61, lighting 56, devices 41, mouse 30, updates 26, scarif 21, microphone 18, uvc 15, input 15, profile 12, community 12, script 11, driver_registry 11, applications 11, onboard_profiles 10, battery 10, accounts 10.
- `devices` (1758) and `devio`: the device layer.
  - Buses: `Win32Device` (HID), `GattDevice` and `BluetoothMicrosoftBus` (BLE, "No HID++ characteristic"), `AccessoryBus`, `CombinerBus`, raw USB (`raw_usb_device_impl_win`).
  - Strings "Report is a Hid++ 1.0 notification", "Report is a HID++ 2.0 notification", "not a hidpp collection usage code". Exceptions mirror HID++ 1.0 (`Hpp10*`) and 2.0 (`Hpp20*`) error codes, plus **Centurion** (`Centpp*`: a newer packet layer, `CenturionTransport`, `CenturionPacketLayer`, used by recent headsets).
- **HID++ 2.0 features implemented** (183 `FeatureCreator<FeatureXXXX…>` classes; partial list):
  - Core: `0000 Root, 0001 FeatureSet, 0003 FirmwareInfo, 0005 DeviceNameType, 0007 FriendlyName, 0008 SwitchAndKeepAlive, 0009 Subdevices, 0011 PropertyAccess, 0020 ConfigChange, 0021 CryptoIdentifier`.
  - DFU: `00c0-00c3 DFUControl, 00d0 DFU`.
  - Power and pairing: `1000/1001/1004 Battery, 1010 ChargingControl, 1500 ForcePairing, 1814 ChangeHost, 1815 HostsInfos, 1D4B WirelessStatus`.
  - Mouse: `2201 AdjustableDPI, 2202 ExtendedAdjustableDPI, 2121 HiResWheel, 2230 AngleSnapping, 2240 SurfaceTuning, 2400 HybridTracking, 2110/2111 SmartShift, 8060 ReportRate, 8061 ExtendedAdjustableReportRate, 8110 MouseButtonSpy, 8111 LatencyMonitoring, 80E0 BunnyHopping`.
  - Keyboard and inputs: `1B04/1B05 SpecialKeys/FullKeyCustomization, 1B08 AnalogKeys, 1BC0 ReportHIDUsages, 40A0-40A3 FnInversion, 4521/4522/4523 DisableKeys/Controls, 8010 Gkey, 8020 Mkeys, 8030 MR, 8051 LogiModifiers, 8090 ModeStatus`.
  - Lighting: `1300 LEDControl, 8040 BrightnessControl, 8070 ColorLEDEffects, 8071 RGBEffects, 8080/8081 PerKeyLighting, 8088 MultiLightbar, 1990 IlluminationLight, 0620 RGBHostmode, 0621 RGBOnboardEffects, 0635 RGBStreaming`.
  - Onboard memory: `8100 OnboardProfiles, 8101 ProfileManagement, 0634 OnboardProfiles` (Centurion).
  - Audio and headset: `8300 Sidetone, 8305 BassTone, 8310 Equalizer, 8320 JackDetection, 83x0 Microphone*, 0200-0201, 020D AdvancedParaEQ, 0601-0618 Headset*, 0636 OnboardEQ, 0900-0908 LogiVoice*`.
  - Wheels: `8120 GamingAttachments, 8123 ForceFeedback, 8127 DualClutch, 812C WheelCenter, 8131-8140 (CenterSpring, AxisMapping, Damping, BrakeForce, PedalStatus, TorqueLimit, ConfigurationProfiles, OperatingRange, TrueForce, FfbFilter), 807A RpmIndicator, 807B RpmLedPattern, 80A3/80A4 AxisResponseCurve, 80B1 BandedAxis, 80D0 CombinedPedals`.
  - Diagnostics: `0103 Memfault`, `1F20 ADCMeasurement`, `1800-1890` test/manufacturing.
- `hidio` (148): generic HID devices (`hid_mouse_device`, `maskable_hid_device`, `hid_axis`, `hid_button`) for non-HID++ inputs and input masking. `driver_registry` handles the virtual HID drivers.
- `uvc` (81): webcam control (`CameraTerminalUnit`, `ProcessingUnit`, `ExtensionUnit`, `VideoPipeUnit`), plus `webcam_updater`.
- `lighting` (258), `lamparray` (Windows Dynamic Lighting / LampArray adapter), `screen_sampler` (DX capture, `sampling_job`, `AVERAGE_COLOR`), and software lighting.
- `macros` (82), `scripting` (Lua 5.4). API: `OnEvent(event,arg)`, `PressKey`, `ReleaseKey`, `PressAndReleaseKey`, `PressMouseButton`, `ReleaseMouseButton`, `PressAndReleaseMouseButton`, `MoveMouseTo`, `MoveMouseToVirtual`, `MoveMouseRelative`, `MoveMouseWheel`, `GetMousePosition`, `IsMouseButtonPressed`, `EnablePrimaryMouseButtonEvents`, `IsModifierPressed`, `IsKeyLockOn`, `GetMKeyState`, `SetMKeyState`, `PlayMacro`, `AbortMacro`, `GetRunningTime`, `OutputLogMessage`, `OutputDebugMessage`, `ClearLog`. `SetBacklightColor` returns "not implemented in G HUB". Scripts live in `%LOCALAPPDATA%\LGHUB\scripts` (INFERRED from folder name).
- `unified_profiles` (121), `profiles`, `cards`, `applications`, `input_tracker`, `siminput`: profile engine and game detection.
- `pipeline` (82) and `downloader`: update/depot system (5.3). `keymaster` handles keys.
- `scarif` (135): analytics/telemetry client (`analytic_event_request`, `ping_request`, `scarif_telemetry_flags`) to `datapipeline.logitech.io` (INFERRED).
- `integrations`, `discord`, `overwolf`, `streamlabs`, `community` (lumen profile sharing), `accounts`, `crash_reporting`, `system_tray`, `ipc`, `local_connection` (local client/server for sibling processes), `reactor` (actor/mailbox concurrency), `settings_storage` (`db_storage`).

### 6.3 Requested markers, summarized
| marker | result |
|---|---|
| hidpp / HID++ | present: HID++ 1.0 and 2.0 parsing, BLE HID++ characteristic, Centurion |
| feature | 4,707 hits. 183 HID++ feature implementations |
| lua | Lua 5.4.0 embedded, G-series API |
| websocket | websocketpp server and client. **Port 9010 is not a string literal** in the agent (only lambda-hash false positives). It is VERIFIED from main.js and renderer as 9010 |
| 9180 | only lambda-hash false positives. No port evidence |
| sqlite / settings.db | SQLite 3.45.2. `settings.db` single-JSON-blob store with WAL and snapshots |
| protobuf / logi.protocol | yes. Roughly 2,800 descriptor strings over about 70 packages |
| onboard | onboard profiles (`8100`, `8101`, `0634`), `/onboard_profiles/%s/{active_profile, enable_profile, disable_profile, edit_profile, defragment}`, onboard EQ and noise reduction |
| dpi | `2201`, `2202`, `DPI_*` actions, `AdjustableDPIInterface` |
| report_rate | `8060` and `8061`, `LightingReportRateController`, `has_report_rate_limited_lighting` |
| lightsync | only action enums `CYCLE_LIGHTSYNC_ON/OFF/ONOFF`, `CYCLE_LIGHTSYNC_AND_ILLUMINATION_*` |

Agent CLI flags seen: `--disable_logging`, `--enable_logging`, `--killall`, `--simulate-power-events`. The named mutex `Global\Lockdown_LGHUB_201708` appears in the tray and agent; it relates to the "lockdown" field (INFERRED).

---

## 7. Implications for the Rust rebuild

1. **Keep the wire contract**: WS server on `127.0.0.1:9010`, subprotocol `json`. Renderer request envelope (VERIFIED): `{msg_id:"<counter as string>", verb, path, payload?}`. The main process omits `msg_id`. Responses carry `{…, result:{code:"SUCCESS"|…}}`. The verb set is VERIFIED in the renderer: `GET, SET, REMOVE, SUBSCRIBE, UNSUBSCRIBE, BROADCAST`, `SUCCESS`. Implementing the main-process startup routes (1.7) lets the original UI boot.
2. The Electron main process is thin. Window chrome, deeplink `lghubapp://`, a store (key/value JSON), a credential-backed secret, a file dialog, a log sink, and HMAC of media-device ids can all be done in Tauri/wry.
3. Persist settings like G HUB does, or more granularly: one JSON doc in SQLite (`data` row 1, plus `snapshots`). Importing an existing `settings.db` is a simple `SELECT file FROM data ORDER BY ROWID DESC LIMIT 1`.
4. The static data in `data/*.json` and the depot `metadata.json`/`dfu.json` formats are documented above. Shipping Logitech's own files is a licensing question; the formats can be consumed from a user's existing install. Encrypted shards and `keys.json` should not be used.
5. The HID++ feature list (6.2) is the device-protocol work list for a backend. Start with `0000/0001/0003/0005`, `1000/1004`, `2201/8060/8061`, `8070/8071/8080/8081`, `8100/8101`, `1B04`, `8010/8020/8030`.
