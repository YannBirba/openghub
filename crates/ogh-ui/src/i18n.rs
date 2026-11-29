//! Minimal localisation layer.
//!
//! Strings come from the flat `KEY → text` JSON tables in `assets/locales`
//! (G HUB's string tables, rebranded "Open G HUB"). Only `en-US` (the
//! fallback) is embedded; the active language is read from disk on demand, so
//! one table is parsed at startup and the others never touch memory.
//! Lookup order: current language → Open G HUB extras → `en-US` → the key
//! itself (so data values that are plain names pass through unchanged).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, RwLock};

use gpui_kit::SharedString;

const EN_US: &str = include_str!("../../../assets/locales/en-US.json");

/// Languages offered in the settings screen: (code, native name), one per
/// catalogue in `assets/locales`.
pub const LANGUAGES: &[(&str, &str)] = &[
    ("en-US", "English"),
    ("fr-FR", "Français"),
    ("de-DE", "Deutsch"),
    ("es-ES", "Español"),
    ("it-IT", "Italiano"),
    ("pt-BR", "Português (Brasil)"),
    ("nl-NL", "Nederlands"),
    ("da-DK", "Dansk"),
    ("nb-NO", "Norsk bokmål"),
    ("sv-SE", "Svenska"),
    ("fi-FI", "Suomi"),
    ("pl-PL", "Polski"),
    ("cs-CZ", "Čeština"),
    ("hu-HU", "Magyar"),
    ("tr-TR", "Türkçe"),
    ("ru-RU", "Русский"),
    ("ja-JP", "日本語"),
    ("ko-KR", "한국어"),
    ("zh-CN", "简体中文"),
    ("zh-TW", "繁體中文"),
];

/// Strings that G HUB has no key for (Open G HUB specific UI).
/// Each entry: key, en-US, fr-FR.
const EXTRAS: &[(&str, &str, &str)] = &[
    ("OGH_HOME_LAYOUT_CAROUSEL", "Carousel", "Carrousel"),
    ("OGH_GAME_MODE_TOGGLE", "Enable Game Mode", "Activer le mode jeu"),
    ("OGH_EFFECT_OFF", "Off", "Désactivé"),
    ("OGH_ONBOARD_MEMORY", "On-board memory", "Mémoire intégrée"),
    ("OGH_DEVICE_SETTINGS", "Device settings", "Paramètres de l'appareil"),
    ("OGH_ANIMATIONS_HEADER", "Animations", "Animations"),
    ("OGH_ANIMATIONS_TOGGLE", "Enable interface animations", "Activer les animations de l'interface"),
    ("OGH_ANIMATIONS_DESCRIPTION", "When disabled, transitions are instant (reduced motion).", "Désactivées, les transitions sont instantanées (mouvements réduits)."),
    ("OGH_LOW_BATTERY_NOTIFICATIONS", "Low battery notifications", "Notifications de batterie faible"),
    ("OGH_LOCK_NOTIFICATIONS", "Profile lock notifications", "Notifications de verrouillage du profil"),
    ("OGH_SCRIPT_IMPORTED", "{FILE} loaded: save to keep it.", "{FILE} chargé : enregistre pour le garder."),
    ("OGH_SCRIPT_EXPORTED", "Script exported to {PATH}", "Script exporté dans {PATH}"),
    ("OGH_SCRIPT_FILE_ERROR", "File error: {ERROR}", "Erreur de fichier : {ERROR}"),
    ("OGH_LIGHTING_SLEEP", "Turn the lighting off when idle", "Éteindre l'éclairage en cas d'inactivité"),
    ("OGH_LIGHTING_SLEEP_DESCRIPTION", "After 5 minutes without keyboard or mouse input; it comes back at the next input.", "Après 5 minutes sans clavier ni souris ; il revient à la prochaine action."),
    ("OGH_STARTUP_EFFECT_DESCRIPTION", "Kept with the device's settings; Open G HUB does not write it to the device yet.", "Conservé avec les réglages de l'appareil ; Open G HUB ne l'écrit pas encore dans l'appareil."),
    ("OGH_SHUTDOWN_EFFECT_DESCRIPTION", "Shown by Open G HUB when the session ends (log off, shutdown, restart).", "Affiché par Open G HUB à la fin de la session (déconnexion, arrêt, redémarrage)."),
    ("OGH_SHUTDOWN_EFFECT_NOTHING", "Unchanged", "Inchangé"),
    ("OGH_SHUTDOWN_EFFECT_LIGHTS_OFF", "Lights off", "Éteint"),
    ("OGH_SHUTDOWN_EFFECT_COLOR", "Current colour", "Couleur actuelle"),
    ("OGH_HOST_CURRENT", "Host {NUMBER} in use: {CONNECTION}", "Hôte {NUMBER} utilisé : {CONNECTION}"),
    ("OGH_HOST_BLUETOOTH", "Host {NUMBER}: {CONNECTION}", "Hôte {NUMBER} : {CONNECTION}"),
    ("OGH_LIGHTS_OFF_DESCRIPTION", "This device only, without keyboard or mouse input; the lighting comes back at the next input.", "Cet appareil seulement, sans clavier ni souris ; l'éclairage revient à la prochaine action."),
    ("OGH_CAM_PREVIEW_STARTING", "Starting the video…", "Démarrage de la vidéo…"),
    ("OGH_PAIRING_COMPATIBLE", "Compatible:", "Compatibles :"),
    ("OGH_PAIRING_RETRY", "TRY AGAIN", "RÉESSAYER"),
    ("OGH_SETTINGS_WRITE_TITLE", "Settings not saved", "Paramètres non enregistrés"),
    ("OGH_SETTINGS_WRITE_PERMISSIONS", "Settings cannot be saved: the settings file is read-only or its folder cannot be written. Check its permissions, then try again. Changes are kept meanwhile.", "Impossible d'enregistrer les paramètres : le fichier des réglages est en lecture seule ou son dossier n'est pas accessible en écriture. Vérifie ses permissions, puis réessaie. Les modifications sont gardées en attendant."),
    ("OGH_SETTINGS_WRITE_DISK_FULL", "Settings cannot be saved: the disk is full. Free some space, then try again. Changes are kept meanwhile.", "Impossible d'enregistrer les paramètres : le disque est plein. Libère de l'espace, puis réessaie. Les modifications sont gardées en attendant."),
    ("OGH_SETTINGS_WRITE_GENERIC", "Settings cannot be saved because of an unknown error. Changes are kept while the agent runs; the logs (Settings › Logging) tell more.", "Impossible d'enregistrer les paramètres à cause d'une erreur inconnue. Les modifications sont gardées tant que l'agent tourne ; les journaux (Réglages › Journalisation) en disent plus."),
    ("OGH_SETTINGS_WRITE_STILL_FAILING", "Settings still cannot be saved.", "Les paramètres ne peuvent toujours pas être enregistrés."),
    ("OGH_SETTINGS_WRITE_OK", "Settings saved.", "Paramètres enregistrés."),
    ("OGH_SETTINGS_FROM_BACKUP_TITLE", "Settings restored", "Paramètres restaurés"),
    ("OGH_ABOUT_DESCRIPTION", "Open G HUB is an independent, open-source reimplementation of a gaming peripheral manager. It is not affiliated with Logitech.", "Open G HUB est une réimplémentation indépendante et libre d'un gestionnaire de périphériques de jeu. Il n'est pas affilié à Logitech."),
    ("OGH_INTEGRATIONS_NONE", "The agent lists no integration (not connected).", "L'agent ne liste aucune intégration (non connecté)."),
    ("OGH_INTEGRATION_FOLDER", "Game configuration folder", "Dossier de configuration du jeu"),
    ("OGH_INTEGRATION_FOLDER_NOT_FOUND", "Not found in Steam's libraries: choose the game's folder below.", "Introuvable dans les bibliothèques Steam : choisis le dossier du jeu ci-dessous."),
    ("OGH_INTEGRATION_BAD_NUMBER", "{NAME}: number out of range.", "{NAME} : nombre hors limites."),
    ("OGH_ABOUT_LICENSE", "Licensed under Apache-2.0. Icons: Lucide (ISC). UI toolkit: GPUI / gpui-kit (Apache-2.0).", "Sous licence Apache-2.0. Icônes : Lucide (ISC). Boîte à outils : GPUI / gpui-kit (Apache-2.0)."),
    ("OGH_ABOUT_SOURCE", "Source code", "Code source"),
    ("OGH_ABOUT_LICENSE_LINK", "Apache-2.0 license", "Licence Apache-2.0"),
    ("OGH_ABOUT_LUCIDE_LICENSE", "Lucide icons license (ISC)", "Licence des icônes Lucide (ISC)"),
    ("OGH_SIMULATED_BACKEND", "Simulated devices (no hardware connected)", "Appareils simulés (aucun matériel connecté)"),
    ("OGH_NO_NOTIFICATIONS", "You're all caught up.", "Aucune nouvelle notification."),
    ("OGH_CLEAR_ALL", "Clear all", "Tout effacer"),
    ("OGH_APPLICATION_ADDED", "{NAME} added to Games & Applications", "{NAME} ajouté aux jeux et applications"),
    ("OGH_NEW_APPLICATION", "New application {N}", "Nouvelle application {N}"),
    ("OGH_PROFILE_ACTIVATED", "{PROFILE} profile is active", "Le profil {PROFILE} est actif"),
    ("OGH_PROFILE_SWITCH_EDITS_ACTIVE", "Open G HUB always edits the active profile: this page now shows it.", "Open G HUB modifie toujours le profil actif : cette page l'affiche désormais."),
    ("OGH_SELECT_BUTTON", "Select a button on the device to change its assignment.", "Sélectionne un bouton de l'appareil pour modifier son assignation."),
    ("OGH_ASSIGNED_TO", "Assigned to {SLOT}", "Assigné à {SLOT}"),
    ("OGH_DPI_LEVEL", "Level {N}", "Niveau {N}"),
    ("OGH_ADD_LEVEL", "Add level", "Ajouter un niveau"),
    ("OGH_PRESET_NAME_EMPTY", "Enter a name.", "Saisis un nom."),
    ("OGH_PRESET_NAME_TAKEN", "A preset already has this name.", "Un préréglage porte déjà ce nom."),
    ("OGH_SET_DEFAULT", "Set as default", "Définir par défaut"),
    ("OGH_HUE", "Hue", "Teinte"),
    ("OGH_LIGHTING_ZONE", "Zone", "Zone"),
    // F-LGT-09: region editor of the screen sampler.
    ("OGH_SCREEN_SAMPLER_WHOLE_SCREEN", "WHOLE SCREEN", "ÉCRAN ENTIER"),
    ("OGH_REGION_X", "Horizontal position", "Position horizontale"),
    ("OGH_REGION_Y", "Vertical position", "Position verticale"),
    ("OGH_REGION_WIDTH", "Width", "Largeur"),
    ("OGH_REGION_HEIGHT", "Height", "Hauteur"),
    ("OGH_SCREEN_PREVIEW_FAILED", "The screen cannot be read", "L'écran ne peut pas être lu"),
    ("OGH_AUDIO_VISUALIZER_LINUX", "Reads the system sound with PulseAudio's parec (PulseAudio or PipeWire).",
     "Lit le son du système avec parec de PulseAudio (PulseAudio ou PipeWire)."),
    ("OGH_DEVICE_CONNECTED", "{DEVICE} connected", "{DEVICE} connecté"),
    ("OGH_BATTERY_LEVEL", "{DEVICE} battery at {LEVEL}%", "Batterie de {DEVICE} à {LEVEL} %"),
    ("OGH_ONBOARD_SLOT", "Profile {N}", "Profil {N}"),
    ("OGH_ONBOARD_USED", "{STORAGE}% used", "{STORAGE} % utilisé"),
    ("OGH_ONBOARD_DISABLED", "Disabled", "Désactivé"),
    ("OGH_ONBOARD_DPI_UNAVAILABLE", "DPI is not available in on-board memory mode. Turn that mode off to change it.", "Le DPI n'est pas disponible en mode mémoire intégrée. Désactive ce mode pour le régler."),
    ("OGH_ONBOARD_LIGHTING_UNAVAILABLE", "LIGHTSYNC is not available in on-board memory mode. Turn that mode off to change it.", "LIGHTSYNC n'est pas disponible en mode mémoire intégrée. Désactive ce mode pour le régler."),
    ("OGH_SPLASH_STARTING", "Starting…", "Démarrage…"),
    ("OGH_PROFILE_SEARCH", "Search profiles", "Rechercher un profil"),
    ("OGH_CARD_SEARCH", "Search", "Rechercher"),
    ("OGH_CARD_SEARCH_EMPTY", "Nothing matches", "Aucun résultat"),
    ("OGH_ONBOARD_SAVING", "Writing to the device memory…", "Écriture dans la mémoire du dispositif…"),
    ("OGH_UPDATE_INSTALLING", "INSTALLING…", "INSTALLATION…"),
    ("OGH_READOUT_SENSITIVITY", "Sensitivity", "Sensibilité"),
    ("OGH_READOUT_RATE", "Report rate", "Taux de rapport"),
    ("OGH_READOUT_ONBOARD", "Onboard profile", "Profil intégré"),
    ("OGH_FKC_TOUR_GETTING_STARTED", "Choose a key on the keyboard picture, then give it an action from the list: a key, a macro, a media control or a command of the game.", "Choisis une touche sur l'image du clavier, puis donne-lui une action de la liste : une touche, une macro, une commande multimédia ou une commande du jeu."),
    ("OGH_FKC_TOUR_LAYERS", "Each key has a base layer and a G-Shift layer: hold the G-Shift key and every key does its second action.", "Chaque touche a un calque Base et un calque Sélecteur G : maintiens la touche Sélecteur G et chaque touche fait sa seconde action."),
    ("OGH_FKC_TOUR_MODIFIERS", "Add modifiers (Ctrl, Shift, Alt) to an action, and choose when it runs: on press, on release or while the key is held.", "Ajoute des modificateurs (Ctrl, Maj, Alt) à une action, et choisis quand elle se joue : à l'appui, au relâchement ou tant que la touche est maintenue."),
    ("OGH_FKC_TOUR_PRESETS", "Save a whole layout as a preset and bring it back on any profile in one click.", "Enregistre une disposition complète comme préréglage et rappelle-la sur n'importe quel profil en un clic."),
    ("OGH_FEATURE_TOURS", "Guided tours", "Visites guidées"),
    ("OGH_UPDATE_NOT_SUPPORTED", "CHECK AGAIN", "VÉRIFIER À NOUVEAU"),
    ("OGH_UPDATE_UP_TO_DATE", "Open G HUB is up to date", "Open G HUB est à jour"),
    ("OGH_UPDATE_AVAILABLE", "Version {VERSION} is available", "La version {VERSION} est disponible"),
    ("OGH_UPDATE_CHANNEL_STABLE", "Stable", "Stable"),
    ("OGH_UPDATE_CHANNEL_BETA", "Beta (pre-releases)", "Bêta (préversions)"),
    ("OGH_UPDATE_AUTOMATIC_DESCRIPTION", "Looks for a new version every day and downloads it; it is installed when you choose.", "Cherche une nouvelle version chaque jour et la télécharge ; elle s'installe quand tu le décides."),
    ("OGH_ONBOARD_SAVE_HERE", "Save the current profile to the selected slot", "Enregistrer le profil actuel dans le profil sélectionné"),
    ("OGH_DPI_RANGE", "{MIN}–{MAX} DPI, step {STEP}", "{MIN}–{MAX} DPI, pas de {STEP}"),
    ("OGH_MINUTES", "{N} min", "{N} min"),
    ("OGH_NAME_TOO_LONG", "Names are limited to {MAX} characters ({LEN} entered).", "Les noms sont limités à {MAX} caractères ({LEN} saisis)."),
    ("OGH_NAME_TAKEN", "This name is already in use.", "Ce nom est déjà utilisé."),
    ("OGH_PATH_REQUIRED", "Enter the path of the game's executable.", "Indique le chemin de l'exécutable du jeu."),
    ("OGH_PATH_NOT_ABSOLUTE", "Use a full path, e.g. C:\\Games\\game.exe or /usr/bin/game.", "Indique un chemin complet, par ex. C:\\Jeux\\jeu.exe ou /usr/bin/jeu."),
    ("OGH_APP_NAME_PLACEHOLDER", "Optional: taken from the executable", "Facultatif : tiré de l'exécutable"),
    ("OGH_APP_PATH_PLACEHOLDER", "C:\\Games\\MyGame\\game.exe", "C:\\Jeux\\MonJeu\\jeu.exe"),
    ("OGH_PROFILE_COUNT", "{N} profiles", "{N} profils"),
    ("OGH_PROFILE_COUNT_ONE", "1 profile", "1 profil"),
    ("OGH_PROFILE_COPIED_TO", "{PROFILE} copied to {NAME}", "{PROFILE} copié dans {NAME}"),
    ("OGH_NO_APPS_MATCH", "No game or application matches “{QUERY}”.", "Aucun jeu ni application ne correspond à « {QUERY} »."),
    ("OGH_PROFILE_LOCKED", "{PROFILE} is now persistent: automatic switching is paused.", "{PROFILE} est désormais persistant : la bascule automatique est suspendue."),
    ("OGH_PROFILE_UNLOCKED", "Persistent profile released: automatic switching resumes.", "Profil persistant libéré : la bascule automatique reprend."),
    ("OGH_PROFILE_DELETED", "{NAME} deleted", "{NAME} supprimé"),
    ("OGH_PALETTE_SIGNATURE", "Signature", "Signature"),
    ("OGH_PALETTE_VIBRANT", "Vibrant", "Vives"),
    ("OGH_PALETTE_PASTEL", "Pastel", "Pastel"),
    ("OGH_PALETTE_MONO", "Mono", "Mono"),
    ("OGH_PALETTE_CUSTOM", "Custom", "Personnalisée"),
    ("OGH_ANIM_AURORA", "Aurora Drift", "Aurore dérivante"),
    ("OGH_ANIM_EMBER", "Ember Pulse", "Pulsation de braise"),
    ("OGH_ANIM_TIDE", "Tidal Wave", "Marée"),
    ("OGH_ANIM_STARFIELD", "Starfield", "Champ d'étoiles"),
    ("OGH_ANIM_HEARTBEAT", "Heartbeat", "Battement de cœur"),
    ("OGH_ANIM_PRISM", "Prism Spin", "Prisme tournant"),
    ("OGH_ANIM_NEON_RAIN", "Neon Rain", "Pluie de néon"),
    ("OGH_ANIM_CAMPFIRE", "Campfire", "Feu de camp"),
    ("OGH_SAVED_EFFECTS", "Saved effects", "Effets enregistrés"),
    ("OGH_SAVE_EFFECT", "Save current lighting", "Enregistrer l'éclairage actuel"),
    ("OGH_EFFECT_NAME_BASE", "My effect", "Mon effet"),
    ("OGH_ACTION_SCREENSHOT", "Capture screenshot", "Capture d'écran"),
    ("OGH_ACTION_RECORD", "Start/stop recording", "Démarrer/arrêter l'enregistrement"),
    ("OGH_ACTION_MARKER", "Add stream marker", "Ajouter un marqueur de diffusion"),
    ("OGH_ACTION_SCENE", "Next scene", "Scène suivante"),
    ("OGH_ACTION_PUSH_TO_TALK", "Push to talk", "Appuyer pour parler"),
    ("OGH_RESTORE_DEFAULT", "Restore default", "Rétablir par défaut"),
    ("OGH_MSTATE", "M{N}", "M{N}"),
    ("OGH_MSTATE_HEADER", "Memory state", "Mode mémoire"),
    ("OGH_DRAG_HINT", "Drag a command onto a button, or select a button then click a command.", "Glisse une commande sur un bouton, ou sélectionne un bouton puis clique sur une commande."),
    ("OGH_LAYER_EMPTY", "Empty", "Vide"),
    ("OGH_AGENT_DISCONNECTED", "Lost connection to the Open G HUB agent", "Connexion à l'agent Open G HUB perdue"),
    ("OGH_AGENT_READ_ONLY", "Settings stay visible; editing resumes once the agent is back.", "Les réglages restent visibles ; l'édition reprendra au retour de l'agent."),
    ("OGH_AGENT_RECONNECTING", "Reconnecting…", "Reconnexion…"),
    ("OGH_AGENT_RETRY_IN", "Retrying in {N} s", "Nouvel essai dans {N} s"),
    ("OGH_AGENT_RETRY_NOW", "RETRY NOW", "RÉESSAYER"),
    ("OGH_AGENT_RECONNECTED", "Agent reconnected, settings resynchronised", "Agent reconnecté, réglages resynchronisés"),
    ("OGH_LAUNCH_ARGS_TOO_LONG", "At most 10 arguments of 128 characters.", "10 arguments de 128 caractères au plus."),
    ("OGH_LAUNCH_CREATED", "Application shortcut created: drag it onto a button", "Raccourci d'application créé : glisse-le sur un bouton"),
    ("OGH_SCRIPT_LINK", "Use for this profile", "Utiliser pour ce profil"),
    ("OGH_SCRIPT_UNLINK", "Remove from this profile", "Retirer de ce profil"),
    ("OGH_SCRIPT_DELETE_WARNING", "The script is deleted and removed from every profile using it.", "Le script est supprimé et retiré de tous les profils qui l'utilisent."),
    ("OGH_SCRIPT_PICK", "Choose or create a script.", "Choisis ou crée un script."),
    ("OGH_APP_NO_MACROS", "No macro for this application yet.", "Aucune macro pour cette application."),
    ("OGH_APP_DESKTOP_SETTINGS", "The desktop profiles apply when no game or application is active: the desktop cannot be disabled or forgotten.", "Les profils du Bureau s'appliquent quand aucun jeu ni aucune application n'est actif : le Bureau ne peut être ni désactivé ni oublié."),
    ("OGH_APP_PATH", "Executable", "Exécutable"),
    ("OGH_SCAN_NOTHING_NEW", "Scan complete: no new games found", "Analyse terminée : aucun nouveau jeu trouvé"),
    ("OGH_CAM_MIC_UNAVAILABLE", "The system offers no microphone for this camera: check that its audio profile is not \"Off\" in the sound settings.", "Le système ne propose pas de micro pour cette caméra : vérifie que son profil audio n'est pas sur « Désactivé » dans les paramètres du son."),
    ("OGH_SCAN_FOUND", "Scan complete: {N} games added", "Analyse terminée : {N} jeux ajoutés"),
    ("OGH_SUPPORT_TITLE", "Support", "Assistance"),
    ("OGH_SUPPORT_TEXT", "A report gathers the logs, your devices and the last refused changes in one archive to send with a problem.", "Un rapport réunit les journaux, tes appareils et les dernières modifications refusées dans une archive à joindre à un signalement."),
    ("OGH_SUPPORT_REPORT", "Create a report", "Créer un rapport"),
    ("OGH_SUPPORT_ISSUE", "Report a problem", "Signaler un problème"),
    ("OGH_SUPPORT_DONE", "Report saved: {PATH}", "Rapport enregistré : {PATH}"),
    ("OGH_AGENT_WRITE_FAILED", "The agent refused the change ({CODE}){WHAT}. Settings reloaded.", "L'agent a refusé la modification ({CODE}){WHAT}. Réglages rechargés."),
    ("OGH_DISCARD", "DISCARD", "ABANDONNER"),
    ("OGH_MACRO_NAME_REQUIRED", "Name this macro before saving.", "Nomme cette macro avant de l'enregistrer."),
    ("OGH_MACRO_EMPTY", "Add at least one action: record keystrokes or pick a step below.", "Ajoute au moins une action : enregistre des frappes ou choisis une étape."),
    ("OGH_MACRO_SAVED", "Macro {NAME} saved", "Macro {NAME} enregistrée"),
    ("OGH_MACRO_ASSIGNED", "Macro {NAME} assigned to {SLOT}", "Macro {NAME} assignée à {SLOT}"),
    ("OGH_MACRO_UNKNOWN_KEY", "Key {KEY} is not supported in macros yet.", "La touche {KEY} n'est pas encore prise en charge dans les macros."),
    ("OGH_MACRO_UNSUPPORTED_STEP", "{STEP} steps cannot be saved to the device yet.", "Les étapes {STEP} ne peuvent pas encore être enregistrées sur l'appareil."),
    ("OGH_KEY_PLACEHOLDER", "Search a key: F5, Ctrl, A, Page Up…", "Rechercher une touche : F5, Ctrl, A, Page préc…"),
    ("OGH_GHUB_RUNNING", "Logitech G HUB is running: it also programs your devices and overrides Open G HUB's assignments. Quit G HUB (tray icon → Quit) for them to apply.", "Logitech G HUB est lancé : il programme aussi tes appareils et écrase les assignations d'Open G HUB. Quitte G HUB (icône de la zone de notification → Quitter) pour qu'elles s'appliquent."),
    ("OGH_GHUB_IMPORT_TITLE", "Import your G HUB settings?", "Importer tes réglages G HUB ?"),
    ("OGH_GHUB_IMPORT_MESSAGE", "Logitech G HUB is installed on this computer. Open G HUB can import its games, profiles, assignments, macros and lighting. G HUB itself is not modified.", "Logitech G HUB est installé sur cet ordinateur. Open G HUB peut importer ses jeux, profils, assignations, macros et éclairages. G HUB n'est pas modifié."),
    ("OGH_GHUB_IMPORT_ACCEPT", "Import", "Importer"),
    ("OGH_GHUB_IMPORT_LATER", "Not now", "Plus tard"),
    ("OGH_CONFIG_IMPORTED", "Configuration imported: {APPS} games and applications, {PROFILES} profiles", "Configuration importée : {APPS} jeux et applications, {PROFILES} profils"),
    ("OGH_CONFIG_IMPORT_FAILED", "Import failed: {ERROR}", "Échec de l'import : {ERROR}"),
    ("OGH_CONFIG_EXPORTED", "Configuration exported to {PATH}", "Configuration exportée dans {PATH}"),
    ("OGH_CONFIG_EXPORT_FAILED", "Export failed: {ERROR}", "Échec de l'export : {ERROR}"),
    ("OGH_CONFIG_HEADER", "Configuration", "Configuration"),
    ("OGH_CONFIG_DESCRIPTION", "Back up or move your games, profiles, assignments, macros and lighting. The file works on Windows, macOS and Linux.", "Sauvegarde ou transfère tes jeux, profils, assignations, macros et éclairages. Le fichier fonctionne sous Windows, macOS et Linux."),
    ("OGH_CONFIG_EXPORT", "Export…", "Exporter…"),
    ("OGH_CONFIG_IMPORT", "Import a file…", "Importer un fichier…"),
    ("OGH_CONFIG_IMPORT_GHUB", "Import from G HUB", "Importer depuis G HUB"),
    ("OGH_CONFIG_REPLACE_TITLE", "Replace the configuration?", "Remplacer la configuration ?"),
    ("OGH_CONFIG_REPLACE_MESSAGE", "Your current games, profiles, assignments, macros and lighting will be replaced by those of {SOURCE}.", "Tes jeux, profils, assignations, macros et éclairages actuels seront remplacés par ceux de {SOURCE}."),
    ("OGH_MAINTENANCE_HEADER", "Repair", "Réparation"),
    ("OGH_MAINTENANCE_DESCRIPTION", "Repair checks the settings database and fixes the configuration (assignments to deleted items, applications without a profile). Reset copies the settings aside, then starts again from the defaults. G HUB's files are never touched.", "Réparer vérifie la base de réglages et corrige la configuration (assignations vers des éléments supprimés, applications sans profil). Réinitialiser met les réglages de côté, puis repart des valeurs par défaut. Les fichiers de G HUB ne sont jamais modifiés."),
    ("OGH_REPAIR", "Repair", "Réparer"),
    ("OGH_RESET_CONFIG", "Reset…", "Réinitialiser…"),
    ("OGH_REPAIR_TITLE", "Repair the configuration?", "Réparer la configuration ?"),
    ("OGH_REPAIR_MESSAGE", "The settings database is checked; assignments and profiles that point to items that no longer exist are removed.", "La base de réglages est vérifiée ; les assignations et profils qui pointent vers des éléments disparus sont supprimés."),
    ("OGH_RESET_TITLE", "Reset the configuration?", "Réinitialiser la configuration ?"),
    ("OGH_RESET_MESSAGE", "Your games, profiles, assignments, macros and lighting are replaced by the defaults. A copy of the current settings is kept next to the database.", "Tes jeux, profils, assignations, macros et éclairages sont remplacés par les valeurs par défaut. Une copie des réglages actuels est conservée à côté de la base."),
    ("OGH_REPAIR_NOTHING", "Configuration checked: nothing to repair", "Configuration vérifiée : rien à réparer"),
    ("OGH_REPAIR_DONE", "Configuration repaired: {COUNT} fixes", "Configuration réparée : {COUNT} corrections"),
    ("OGH_REPAIR_DAMAGED", "The settings database is damaged: restart Open G HUB to restore its backup.", "La base de réglages est endommagée : redémarre Open G HUB pour restaurer sa sauvegarde."),
    ("OGH_RESET_DONE", "Configuration reset. Previous settings saved to {PATH}", "Configuration réinitialisée. Anciens réglages sauvegardés dans {PATH}"),
    ("OGH_DEBUG_UI_VERSION", "Interface version", "Version de l'interface"),
    ("OGH_DEBUG_AGENT_VERSION", "Agent version", "Version de l'agent"),
    ("OGH_DEBUG_SETTINGS_PATH", "Settings database", "Base de réglages"),
    ("OGH_DEBUG_AGENT_LOG", "Agent log", "Journal de l'agent"),
    ("OGH_DEBUG_UI_LOG", "Interface log", "Journal de l'interface"),
    ("OGH_DEBUG_DEVICES", "Devices (interface / agent)", "Appareils (interface / agent)"),
    ("OGH_DEBUG_UI_MEMORY", "Interface memory", "Mémoire de l'interface"),
    ("OGH_DEBUG_DETAILED_LOGS", "Detailed logs", "Journaux détaillés"),
    ("OGH_INFO_MODEL", "Model", "Modèle"),
    ("OGH_INFO_CONNECTION", "Connection", "Connexion"),
    ("OGH_INFO_FIRMWARE", "Firmware", "Micrologiciel"),
    ("OGH_INFO_SIGNATURE", "Signature", "Signature"),
    ("OGH_ONBOARD_MODE_DESCRIPTION", "The device runs the profiles stored in its memory, without Open G HUB: the active profile's assignments and lighting are not applied.", "Le dispositif utilise les profils de sa mémoire, sans Open G HUB : les assignations et l'éclairage du profil actif ne sont plus appliqués."),
    ("OGH_AUTO", "Automatic", "Automatique"),
    ("OGH_CAM_GAIN", "Gain", "Gain"),
    ("OGH_CAM_BACKLIGHT", "Backlight compensation", "Compensation du contre-jour"),
    ("OGH_CAM_FOCUS", "Focus", "Mise au point"),
    ("OGH_CAM_EXPOSURE", "Exposure", "Exposition"),
    ("OGH_CAM_BROADCAST_MODE", "Broadcast mode", "Mode diffusion"),
    ("OGH_CAM_OTHER", "Setting", "Réglage"),
    ("OGH_NEEDS_ASSISTANCE_UDEV", "Open G HUB cannot reach {DEVICE}: the device access rule is not installed. Run ./install-linux.sh --udev, then unplug and replug the device.", "Open G HUB ne peut pas accéder à {DEVICE} : la règle d'accès aux appareils n'est pas installée. Lance ./install-linux.sh --udev, puis débranche et rebranche l'appareil."),
    ("OGH_FACTORY_RESET_HELP", "Puts the factory profiles back into the onboard memory. Profiles saved to the device are erased; Open G HUB's own profiles are kept.", "Remet les profils d'usine dans la mémoire intégrée. Les profils enregistrés dans le dispositif sont effacés ; les profils d'Open G HUB sont conservés."),
    ("OGH_FACTORY_RESET_BODY", "The profiles stored in {DEVICE}'s memory are replaced by its factory profiles. This cannot be undone.", "Les profils enregistrés dans la mémoire de {DEVICE} sont remplacés par ses profils d'usine. Cette action est définitive."),
    ("OGH_FACTORY_RESET_DONE", "Factory profiles restored", "Profils d'usine restaurés"),
    ("OGH_CANVAS_ZOOM_IN", "Zoom in", "Zoom avant"),
    ("OGH_NAV_BACK", "Back", "Retour"),
    ("OGH_MOVE_UP", "Move up", "Monter"),
    ("OGH_DECREASE", "Decrease", "Diminuer"),
    ("OGH_INCREASE", "Increase", "Augmenter"),
    ("OGH_ADD_TO_PALETTE", "Add to the palette", "Ajouter à la palette"),
    ("OGH_CANVAS_ZOOM_OUT", "Zoom out", "Zoom arrière"),
    ("OGH_CANVAS_SHOW_LEGENDS", "Show legends", "Afficher les légendes"),
    ("OGH_CANVAS_HIDE_LEGENDS", "Hide legends", "Masquer les légendes"),
    ("OGH_CANVAS_FULL", "Full screen", "Plein écran"),
    ("OGH_CANVAS_EXIT_FULL", "Exit full screen", "Quitter le plein écran"),
    ("OGH_KNOWN_DEVICES", "Devices already seen", "Appareils déjà vus"),
    ("OGH_KNOWN_FIRST_SEEN", "First seen {DATE}", "Vu pour la première fois le {DATE}"),
    ("OGH_KNOWN_CONNECTED", "Connected", "Connecté"),
    ("OGH_CAM_PAN", "Pan", "Panoramique"),
    ("OGH_CAM_TILT", "Tilt", "Inclinaison"),
    ("OGH_VIEW_TOP", "Top", "Dessus"),
    ("OGH_VIEW_SIDE", "Side", "Côté"),
    ("OGH_MACRO_UNNAMED", "Macro", "Macro"),
    ("OGH_KEY_MODIFIERS", "Combine with", "Combiner avec"),
    ("OGH_KEY_UNKNOWN", "Unknown key: {KEY}", "Touche inconnue : {KEY}"),
    ("OGH_STEP_KEYSTROKE", "KEYSTROKE", "FRAPPE"),
    ("OGH_STEP_WHEEL", "WHEEL", "MOLETTE"),
    ("OGH_STEP_LIGHTING_EFFECT", "LIGHTING EFFECT", "EFFET D'ÉCLAIRAGE"),
    ("OGH_WHEEL_TICKS", "Notches (1–999)", "Crans (1 à 999)"),
    ("OGH_STEP_COUNT", "{N} actions", "{N} actions"),
    ("OGH_STEP_COUNT_ONE", "1 action", "1 action"),
    ("OGH_NO_MACROS", "No macro for this application yet.", "Aucune macro pour cette application."),
    ("OGH_APPLICATION_REMOVED", "{NAME} removed from Games & Applications", "{NAME} retiré des jeux et applications"),
    ("OGH_RELEASE_NOTES_TITLE", "Open G HUB {VERSION}", "Open G HUB {VERSION}"),
    ("OGH_CURVE_LINEAR", "Linear", "Linéaire"),
    ("OGH_CURVE_INOUTQUAD", "In-out quad", "Entrée-sortie quad."),
    ("OGH_CURVE_OUTINQUAD", "Out-in quad", "Sortie-entrée quad."),
    ("OGH_CURVE_INOUTCUBIC", "In-out cubic", "Entrée-sortie cub."),
    ("OGH_CURVE_OUTCIRC", "Out circ", "Sortie circ."),
    ("OGH_CURVE_INCIRC", "In circ", "Entrée circ."),
    ("OGH_CURVE_OUTINCUBIC", "Out-in cubic", "Sortie-entrée cub."),
    ("OGH_CURVE_INOUTCIRC", "In-out circ", "Entrée-sortie circ."),
    ("OGH_CURVE_OUTINBACK", "Out-in back", "Sortie-entrée élan"),
    ("OGH_CURVE_NONE", "None", "Aucune"),
    ("OGH_KEYFRAME_FRAME", "Frame {INDEX} of {COUNT}", "Image {INDEX} sur {COUNT}"),
    ("OGH_KEYFRAME_LENGTH", "Frame length", "Durée de l'image"),
    ("OGH_KEYFRAME_CURVE", "Transition to the next frame", "Transition vers l'image suivante"),
    ("OGH_KEYFRAME_COLOR", "Frame colour", "Couleur de l'image"),
    ("OGH_KEYFRAME_ADD", "Add a frame", "Ajouter une image"),
    ("OGH_KEYFRAME_DELETE", "Delete the frame", "Supprimer l'image"),
    ("OGH_KEYFRAME_COPY", "Copy the frame", "Copier l'image"),
    ("OGH_KEYFRAME_PASTE", "Paste after this frame", "Coller après cette image"),
    ("OGH_KEYFRAME_MOVE_LEFT", "Move the frame left", "Déplacer l'image à gauche"),
    ("OGH_KEYFRAME_MOVE_RIGHT", "Move the frame right", "Déplacer l'image à droite"),
    ("OGH_KEYFRAME_SUMMARY", "{COUNT} frames · {MS} ms per pass", "{COUNT} images · {MS} ms par tour"),
    ("OGH_KEYFRAME_CREATE", "Create a keyframe animation", "Créer une animation par images clés"),
    ("OGH_CRASH_AGENT", "The Open G HUB service stopped unexpectedly; it was started again.", "Le service Open G HUB s'est arrêté de façon inattendue ; il a été relancé."),
    ("OGH_CRASH_OPEN_LOGS", "Open logs", "Ouvrir les journaux"),
    ("OGH_CRASH_LOGS_NOT_OPENED", "The logs folder could not be opened.", "Le dossier des journaux n'a pas pu être ouvert."),
    ("OGH_LED_SDK_NOTE", "Open G HUB does not take lighting from games yet; the setting is kept.", "Open G HUB ne reçoit pas encore l'éclairage des jeux ; le réglage est conservé."),
];

type Table = HashMap<String, String>;

struct Catalog {
    code: String,
    current: Arc<Table>,
    english: Arc<Table>,
    extras_en: HashMap<&'static str, &'static str>,
    extras_fr: HashMap<&'static str, &'static str>,
}

impl Catalog {
    /// Open G HUB specific text of `key`: French for `fr-*`, English for
    /// every other language (no other translation exists).
    fn extra(&self, key: &str) -> Option<&'static str> {
        let fr = if self.code.starts_with("fr") { self.extras_fr.get(key) } else { None };
        fr.or_else(|| self.extras_en.get(key)).copied()
    }
}

/// Parses a locale table. Texts written all in capitals (G HUB's buttons,
/// titles and section labels) are put in sentence case once, here, so no
/// render pays for it ([`ui_case`]; identifiers with `_` are left alone).
fn parse(json: &str) -> Table {
    let mut table = serde_json::from_str::<Table>(json).unwrap_or_default();
    for v in table.values_mut() {
        if !v.contains('_') && !v.chars().any(char::is_lowercase) {
            let cased = ui_case(v);
            if cased.as_ref() != v.as_str() {
                *v = cased.to_string();
            }
        }
    }
    table
}

/// Candidate locale folders: `OGH_LOCALES_DIR`, `locales/` next to the
/// executable (installed layout), then the source tree (development).
fn locales_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::var_os("OGH_LOCALES_DIR") {
        dirs.push(PathBuf::from(dir));
    }
    if let Some(exe_dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)) {
        dirs.push(exe_dir.join("locales"));
        // System packages (RPM, deb): /usr/bin + /usr/share/open-g-hub.
        dirs.push(exe_dir.join("../share/open-g-hub/locales"));
    }
    dirs.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/locales")));
    dirs
}

fn load_table(code: &str, english: &Arc<Table>) -> Arc<Table> {
    match code {
        "en-US" => english.clone(),
        other => {
            let file = format!("{other}.json");
            locales_dirs()
                .iter()
                .find_map(|dir| std::fs::read_to_string(dir.join(&file)).ok())
                .map(|json| {
                    let mut table = parse(&json);
                    if other.starts_with("fr") {
                        polish_fr(&mut table);
                    }
                    Arc::new(table)
                })
                .unwrap_or_else(|| {
                    tracing::warn!("locale {other} not found, falling back to en-US");
                    english.clone()
                })
        }
    }
}

/// French texts rewritten once at load: one word for the hardware
/// (« appareil », as the rest of the interface, not « dispositif ») and a
/// few long sentences said plainly.
const FR_REWRITES: &[(&str, &str)] = &[
    (
        "APPLICATION_OVERLAY_PROFILES_DESCRIPTION",
        "Le dernier profil activé ou modifié devient le profil utilisé. Sélectionne un profil pour régler ses appareils.",
    ),
    (
        "APPLICATION_SETTINGS_PERSISTENT_PROFILE_HELP",
        "Ce profil s'applique à tous les jeux et applications jusqu'à ce que tu en actives un autre.",
    ),
    (
        "DEVICE_DPI_PANEL_INTRODUCTION",
        "Les DPI règlent la vitesse du pointeur. Les boutons DPI de la souris passent d'une valeur à l'autre.",
    ),
    // The DPI commands, named as on the mouse (« résolution » reads as the
    // screen's).
    ("ASSIGNMENT_NAME_DPI_SHIFT", "DPI temporaire"),
    ("ASSIGNMENT_NAME_DPI_UP", "DPI +"),
    ("ASSIGNMENT_NAME_DPI_DOWN", "DPI −"),
    ("ASSIGNMENT_NAME_DPI_CYCLE", "Cycle DPI"),
    ("DEVICE_LIGHTING_SYNC_LIGHTING_INFO_TEXT", "Choisis les appareils qui suivent cet éclairage."),
    (
        "WEBCAM_BROADCAST_MODE_CONFIG_TEXT",
        "Laisse le contrôle de la caméra à d'autres logiciels : Open G HUB n'y touche plus.",
    ),
    ("APPLICATION_OVERLAY_APPLICATION_STATUS_TEXT_DESKTOP", "Réglages utilisés quand aucun jeu ni aucune application n'est actif."),
    ("APPLICATION_OVERLAY_SETTINGS_STATUS_DEFUALT", "Réglages utilisés quand aucun jeu ni aucune application n'est actif."),
];

/// See [`FR_REWRITES`].
fn polish_fr(table: &mut Table) {
    const TERMS: &[(&str, &str)] = &[
        ("le dispositif", "l'appareil"),
        ("Le dispositif", "L'appareil"),
        ("du dispositif", "de l'appareil"),
        ("Du dispositif", "De l'appareil"),
        ("au dispositif", "à l'appareil"),
        ("ce dispositif", "cet appareil"),
        ("Ce dispositif", "Cet appareil"),
        ("nouveau dispositif", "nouvel appareil"),
        // One unit across the screen: DPI, as the readouts and the devices.
        ("vitesse en PPP", "valeur DPI"),
        ("vitesses en PPP", "valeurs DPI"),
        ("Vitesses en PPP", "Valeurs DPI"),
        ("Les PPP", "Les DPI"),
        ("les PPP", "les DPI"),
        ("PPP", "DPI"),
        ("dispositifs", "appareils"),
        ("Dispositifs", "Appareils"),
        ("dispositif", "appareil"),
        ("Dispositif", "Appareil"),
    ];
    for v in table.values_mut() {
        if v.contains("ispositif") || v.contains("PPP") {
            for (from, to) in TERMS {
                if v.contains(from) {
                    *v = v.replace(from, to);
                }
            }
        }
    }
    for (key, text) in FR_REWRITES {
        if table.contains_key(*key) {
            table.insert((*key).to_string(), (*text).to_string());
        }
    }
}

static CATALOG: LazyLock<RwLock<Catalog>> = LazyLock::new(|| {
    let english = Arc::new(parse(EN_US));
    RwLock::new(Catalog {
        code: "en-US".into(),
        current: english.clone(),
        english,
        extras_en: EXTRAS.iter().map(|(k, en, _)| (*k, *en)).collect(),
        extras_fr: EXTRAS.iter().map(|(k, _, fr)| (*k, *fr)).collect(),
    })
});

/// Picks a supported language code from a POSIX locale such as `fr_FR.UTF-8`.
pub fn system_language() -> String {
    let env = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|var| std::env::var(var).ok())
        .find(|v| !v.is_empty() && v != "C" && v != "POSIX");
    // Windows has no LANG: its display language comes from the OS.
    let raw = env.or_else(os_ui_language).unwrap_or_default();
    match_language(&raw)
}

/// Best supported language for a locale string (`fr_FR.UTF-8`, `fr-FR`,
/// `fr-CA`, `fr`): exact match, else same base language, else English.
/// Norwegian (`no`, `nn`) maps to bokmål; Chinese picks Traditional for the
/// `Hant` script or the TW / HK / MO regions, Simplified otherwise.
pub fn match_language(raw: &str) -> String {
    let base = raw.split(['.', '@']).next().unwrap_or_default().replace('_', "-");
    if let Some((code, _)) = LANGUAGES.iter().find(|(code, _)| code.eq_ignore_ascii_case(&base)) {
        return (*code).to_string();
    }
    let mut parts = base.split('-').map(str::to_ascii_lowercase);
    let prefix = parts.next().unwrap_or_default();
    if prefix.is_empty() {
        return "en-US".into();
    }
    let prefix = match prefix.as_str() {
        "no" | "nn" => "nb".to_string(),
        "zh" => {
            let traditional = parts.any(|p| matches!(p.as_str(), "hant" | "tw" | "hk" | "mo"));
            return if traditional { "zh-TW" } else { "zh-CN" }.into();
        }
        _ => prefix,
    };
    LANGUAGES
        .iter()
        .find(|(code, _)| code.starts_with(&format!("{prefix}-")))
        .map(|(code, _)| (*code).to_string())
        .unwrap_or_else(|| "en-US".into())
}

/// First preferred display language of the Windows user (`fr-FR`).
#[cfg(windows)]
fn os_ui_language() -> Option<String> {
    use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let mut count = 0u32;
    let mut len = 0u32;
    // SAFETY: size query, then a buffer of the reported length (UTF-16,
    // double-NUL-terminated list).
    unsafe {
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, std::ptr::null_mut(), &mut len) == 0 || len == 0 {
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, buf.as_mut_ptr(), &mut len) == 0 {
            return None;
        }
        let first: Vec<u16> = buf.iter().copied().take_while(|c| *c != 0).collect();
        (!first.is_empty()).then(|| String::from_utf16_lossy(&first))
    }
}

#[cfg(not(windows))]
fn os_ui_language() -> Option<String> {
    None
}

/// Switches the active language. Unknown languages fall back to English.
pub fn set_language(code: &str) {
    let english = match CATALOG.read() {
        Ok(cat) => cat.english.clone(),
        Err(_) => return,
    };
    let table = load_table(code, &english);
    if let Ok(mut cat) = CATALOG.write() {
        cat.code = code.to_string();
        cat.current = table;
    }
}

/// Translates `key`, injecting `{BRAND}` like G HUB's `STRING()` helper.
/// Open G HUB has no vendor brand, so the placeholder collapses away.
pub fn t(key: &str) -> SharedString {
    let raw = lookup(key);
    if raw.contains("{BRAND}") {
        let text = raw.replace("{BRAND}", "");
        return text.split_whitespace().collect::<Vec<_>>().join(" ").into();
    }
    raw
}

/// `true` when `key` has an English text (catalogue or Open G HUB extra).
pub fn has(key: &str) -> bool {
    CATALOG
        .read()
        .is_ok_and(|cat| cat.english.contains_key(key) || cat.extras_en.contains_key(key))
}

fn lookup(key: &str) -> SharedString {
    let Ok(cat) = CATALOG.read() else {
        return SharedString::from(key.to_string());
    };
    if let Some(v) = cat.current.get(key) {
        return v.clone().into();
    }
    if let Some(v) = cat.extra(key) {
        return SharedString::from(v.to_string());
    }
    if let Some(v) = cat.english.get(key) {
        return v.clone().into();
    }
    SharedString::from(key.to_string())
}

/// Translates `key` and substitutes `{NAME}` placeholders.
pub fn t_args(key: &str, args: &[(&str, &str)]) -> SharedString {
    let mut text = t(key).to_string();
    for (name, value) in args {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text.into()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{Catalog, EXTRAS, LANGUAGES, Table, match_language, t, t_args};

    /// Windows reports `fr-FR`, POSIX `fr_FR.UTF-8`; regional variants fall
    /// back to the base language, unknown ones to English.
    #[test]
    fn matches_os_locale_strings() {
        assert_eq!(match_language("fr-FR"), "fr-FR");
        assert_eq!(match_language("fr_FR.UTF-8"), "fr-FR");
        assert_eq!(match_language("fr-CA"), "fr-FR");
        assert_eq!(match_language("de"), "de-DE");
        assert_eq!(match_language("pt-PT"), "pt-BR");
        assert_eq!(match_language("xx-YY"), "en-US");
        assert_eq!(match_language(""), "en-US");
        assert_eq!(match_language("nb_NO.UTF-8"), "nb-NO");
        assert_eq!(match_language("no_NO"), "nb-NO");
        assert_eq!(match_language("nn-NO"), "nb-NO");
        assert_eq!(match_language("sv_SE"), "sv-SE");
        assert_eq!(match_language("sv-FI"), "sv-SE");
        assert_eq!(match_language("da_DK.UTF-8"), "da-DK");
        assert_eq!(match_language("fi-FI"), "fi-FI");
        assert_eq!(match_language("cs_CZ.UTF-8"), "cs-CZ");
        assert_eq!(match_language("hu_HU"), "hu-HU");
        assert_eq!(match_language("tr_TR.UTF-8"), "tr-TR");
        assert_eq!(match_language("zh_TW"), "zh-TW");
        assert_eq!(match_language("zh_HK.UTF-8"), "zh-TW");
        assert_eq!(match_language("zh-Hant-TW"), "zh-TW");
        assert_eq!(match_language("zh_CN.UTF-8"), "zh-CN");
        assert_eq!(match_language("zh-Hans-SG"), "zh-CN");
        assert_eq!(match_language("de_DE@euro"), "de-DE");
        // Every offered code maps to itself, in both spellings.
        for (code, _) in LANGUAGES {
            assert_eq!(match_language(code), *code);
            assert_eq!(match_language(&format!("{}.UTF-8", code.replace('-', "_"))), *code);
        }
    }

    /// Each offered language has a catalogue and a native name, and every
    /// catalogue is offered.
    #[test]
    fn languages_match_catalogues() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/locales"));
        for (code, name) in LANGUAGES {
            assert!(!name.trim().is_empty(), "{code} has no name");
            assert!(dir.join(format!("{code}.json")).is_file(), "{code}.json missing");
        }
        let mut files: Vec<String> = std::fs::read_dir(dir)
            .expect("assets/locales")
            .filter_map(|e| e.ok()?.file_name().to_str()?.strip_suffix(".json").map(String::from))
            .collect();
        files.sort();
        let mut codes: Vec<String> = LANGUAGES.iter().map(|(c, _)| (*c).to_string()).collect();
        codes.sort();
        assert_eq!(codes, files);
    }

    /// Open G HUB's own strings only exist in English and French: the other
    /// languages fall back to English.
    #[test]
    fn french_says_appareil() {
        let mut table: Table = [
            ("A".to_string(), "Le dispositif est prêt".to_string()),
            ("B".to_string(), "Réglages du dispositif et de ce dispositif".to_string()),
            ("C".to_string(), "Tes dispositifs".to_string()),
        ]
        .into_iter()
        .collect();
        super::polish_fr(&mut table);
        assert_eq!(table["A"], "L'appareil est prêt");
        assert_eq!(table["B"], "Réglages de l'appareil et de cet appareil");
        assert_eq!(table["C"], "Tes appareils");
    }

    #[test]
    fn extras_fall_back_to_english() {
        let english = Arc::new(Table::new());
        let catalog = |code: &str| Catalog {
            code: code.into(),
            current: english.clone(),
            english: english.clone(),
            extras_en: EXTRAS.iter().map(|(k, en, _)| (*k, *en)).collect(),
            extras_fr: EXTRAS.iter().map(|(k, _, fr)| (*k, *fr)).collect(),
        };
        let (key, en, fr) = EXTRAS[0];
        assert_ne!(en, fr);
        assert_eq!(catalog("fr-FR").extra(key), Some(fr));
        for (code, _) in LANGUAGES.iter().filter(|(c, _)| !c.starts_with("fr")) {
            assert_eq!(catalog(code).extra(key), Some(en), "{code}");
        }
        assert_eq!(catalog("sv-SE").extra("NOT_AN_EXTRA"), None);
    }

    #[test]
    fn falls_back_to_key_and_substitutes() {
        assert_eq!(t("SOME_UNKNOWN_KEY_FOR_TEST").as_ref(), "SOME_UNKNOWN_KEY_FOR_TEST");
        assert_eq!(t_args("OGH_DPI_LEVEL", &[("N", "3")]).as_ref(), "Level 3");
        assert_eq!(t("PROFILE_NAME_DEFAULT").as_ref(), "Default");
        assert_eq!(t("NO_DEVICES_DETECTED").as_ref(), "Connect Your Gear");
    }
}

/// Words kept as written when a label goes to sentence case: acronyms,
/// units and product names.
const KEEP_CASE: &[&str] = &[
    "DPI", "PPP", "USB", "RGB", "LED", "LEDS", "G", "HUB", "LIGHTSYNC", "LIGHTSPEED", "HID++", "EQ", "OSD", "FPS",
    "ID", "OK", "UI", "IA", "AI", "OBS", "PC", "DFU", "FOV", "UVC", "DTS", "HDR", "API", "SDK", "TKL", "FKC", "BHOP",
    "KITT", "VO!CE", "PRO", "XL", "X", "HERO", "Hz", "Lua", "Bluetooth", "Windows", "Logitech", "Linux", "macOS", "Steam",
    "Discord", "Twitch", "Streamlabs", "Blue", "Yeti", "StreamCam", "Litra", "Unifying", "PowerPlay", "Mac",
];

/// Sentence case for interface labels (unslop pass): a label written all in
/// capitals, as most of G HUB's strings are, becomes "First word, rest in
/// lower case"; acronyms, product names, words with digits (`G502`) and
/// `{PLACEHOLDERS}` keep their case. Text that already has lower-case
/// letters is returned unchanged.
pub fn ui_case(s: &str) -> SharedString {
    if s.chars().any(char::is_lowercase) || !s.chars().any(char::is_alphabetic) {
        return SharedString::from(s.to_owned());
    }
    let mut out = String::with_capacity(s.len());
    let mut first = true;
    for (i, word) in s.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let core: String = word.chars().filter(|c| c.is_alphanumeric() || *c == '+' || *c == '!').collect();
        let keep = KEEP_CASE.iter().find(|k| k.eq_ignore_ascii_case(&core));
        let lowered = if word.contains('{') || word.chars().any(|c| c.is_ascii_digit()) {
            word.to_owned()
        } else if let Some(k) = keep {
            word.replacen(core.as_str(), k, 1)
        } else {
            word.to_lowercase()
        };
        if first && lowered.chars().any(char::is_alphabetic) {
            // Capitalise the first letter of the label.
            let mut done = false;
            for c in lowered.chars() {
                if !done && c.is_alphabetic() {
                    out.extend(c.to_uppercase());
                    done = true;
                } else {
                    out.push(c);
                }
            }
            first = false;
        } else {
            out.push_str(&lowered);
        }
    }
    SharedString::from(out)
}

#[cfg(test)]
mod ui_case_tests {
    use super::ui_case;

    #[test]
    fn capitals_become_sentence_case() {
        assert_eq!(ui_case("AJOUTER UN JEU OU UNE APPLICATION").as_ref(), "Ajouter un jeu ou une application");
        assert_eq!(ui_case("VITESSES EN PPP").as_ref(), "Vitesses en PPP");
        assert_eq!(ui_case("SYNCHRONISER LES OPTIONS D'ÉCLAIRAGE").as_ref(), "Synchroniser les options d'éclairage");
        assert_eq!(ui_case("PRÉSENTATION DE {DEVICE}").as_ref(), "Présentation de {DEVICE}");
        assert_eq!(ui_case("G502 HERO").as_ref(), "G502 HERO");
        assert_eq!(ui_case("LIGHTSYNC").as_ref(), "LIGHTSYNC");
        assert_eq!(ui_case("ÉCLAIRAGE").as_ref(), "Éclairage");
        assert_eq!(ui_case("Déjà en minuscules").as_ref(), "Déjà en minuscules");
        assert_eq!(ui_case("1000 HZ").as_ref(), "1000 Hz");
    }
}
