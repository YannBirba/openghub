//! Installed games detection (F-PRO-04, `SET /applications/scan`).
//!
//! The launchers' own records are read, nothing is executed:
//! * Steam (Windows, Linux): `steamapps/libraryfolders.vdf` lists the
//!   libraries, each `steamapps/appmanifest_<id>.acf` names a game and its
//!   folder under `steamapps/common`;
//! * Epic Games (Windows): `%ProgramData%\Epic\EpicGamesLauncher\Data\
//!   Manifests\*.item` (JSON: `DisplayName`, `InstallLocation`, `AppName`);
//! * GOG Galaxy (Windows): `HKLM\SOFTWARE\WOW6432Node\GOG.com\Games\<id>`
//!   (`gameName`, `path`).
//!
//! When G HUB is installed, its game catalog (`applications.json` of its
//! core depot, read-only) gives the game its G HUB id and name: a game
//! detected here then matches the profiles imported from G HUB. The catalog
//! is parsed into the few fields needed and dropped after the scan.
//!
//! Games are matched to their applications by folder: the foreground
//! process is a game when its executable is under that folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ogh_model::Application;
use serde::Deserialize;

/// Launcher that reported a game, with the game's id there.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LauncherId {
    /// Steam app id.
    Steam(String),
    /// Epic Games `AppName`.
    Epic(String),
    /// GOG product id.
    Gog(String),
    /// Lutris game slug (Linux).
    Lutris(String),
}

/// A game found on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Launcher and id there.
    pub launcher: LauncherId,
    /// Name the launcher gives.
    pub name: String,
    /// Installation folder.
    pub folder: String,
}

/// Where to look (the platform's places, or a test's).
#[derive(Debug, Clone, Default)]
pub struct ScanRoots {
    /// Steam installation folders (each holds `steamapps`).
    pub steam: Vec<PathBuf>,
    /// Epic Games manifests folder.
    pub epic_manifests: Option<PathBuf>,
    /// Read GOG Galaxy's registry entries (Windows).
    pub gog_registry: bool,
    /// G HUB's game catalog (`applications.json`).
    pub catalog: Option<PathBuf>,
    /// Heroic Games Launcher configuration folders (Linux: its Epic and
    /// GOG installs, `legendaryConfig/legendary/installed.json` and
    /// `gog_store/installed.json`).
    pub heroic: Vec<PathBuf>,
    /// Lutris game databases (`pga.db`).
    pub lutris: Vec<PathBuf>,
}

impl ScanRoots {
    /// The launchers' usual places on this system.
    pub fn platform() -> Self {
        let mut steam = Vec::new();
        #[cfg(windows)]
        {
            if let Some(p) = imp::reg_string(imp::Hive::CurrentUser, r"Software\Valve\Steam", "SteamPath") {
                steam.push(PathBuf::from(p));
            }
            steam.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));
        }
        #[cfg(not(windows))]
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            steam.push(home.join(".local/share/Steam"));
            steam.push(home.join(".steam/steam"));
            steam.push(home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"));
        }
        let program_data = std::env::var_os("ProgramData").map(PathBuf::from);
        // Filled on Linux only (Heroic and Lutris are read there).
        #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
        let (mut heroic, mut lutris) = (Vec::new(), Vec::new());
        #[cfg(target_os = "linux")]
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            heroic.push(home.join(".config/heroic"));
            heroic.push(home.join(".var/app/com.heroicgameslauncher.hgl/config/heroic"));
            lutris.push(home.join(".local/share/lutris/pga.db"));
            lutris.push(home.join(".var/app/net.lutris.Lutris/data/lutris/pga.db"));
        }
        Self {
            steam,
            epic_manifests: program_data
                .as_ref()
                .map(|p| p.join(r"Epic\EpicGamesLauncher\Data\Manifests")),
            gog_registry: cfg!(windows),
            catalog: program_data.and_then(|p| ghub_catalog(&p.join(r"LGHUB\depots"))),
            heroic,
            lutris,
        }
    }
}

/// `<depots>/<n>/core/LGHUB/data/applications.json`, if any.
fn ghub_catalog(depots: &Path) -> Option<PathBuf> {
    std::fs::read_dir(depots)
        .ok()?
        .flatten()
        .map(|d| d.path().join("core/LGHUB/data/applications.json"))
        .find(|p| p.is_file())
}

// ------------------------------------------------------------ parsers

/// `"key" "value"` pairs of a Valve KeyValues text (one per line; nesting
/// is ignored, `\\` unescaped).
fn vdf_pairs(text: &str) -> impl Iterator<Item = (&str, String)> {
    text.lines().filter_map(|line| {
        let mut parts = line.split('"').skip(1).step_by(2);
        let key = parts.next()?;
        let value = parts.next()?;
        Some((key, value.replace(r"\\", r"\")))
    })
}

/// Library folders of `libraryfolders.vdf`.
pub fn steam_libraries(vdf: &str) -> Vec<PathBuf> {
    vdf_pairs(vdf).filter(|(k, _)| k.eq_ignore_ascii_case("path")).map(|(_, v)| PathBuf::from(v)).collect()
}

/// `(app id, name, install dir)` of an `appmanifest_<id>.acf`.
pub fn steam_manifest(acf: &str) -> Option<(String, String, String)> {
    let (mut id, mut name, mut dir) = (None, None, None);
    for (k, v) in vdf_pairs(acf) {
        match k {
            "appid" if id.is_none() => id = Some(v),
            "name" if name.is_none() => name = Some(v),
            "installdir" if dir.is_none() => dir = Some(v),
            _ => {}
        }
    }
    Some((id?, name?, dir?))
}

/// Steam entries that are not games (redistributables, Proton, runtimes).
fn steam_tool(id: &str, name: &str) -> bool {
    id == "228980"
        || name.starts_with("Proton")
        || name.starts_with("Steam Linux Runtime")
        || name.starts_with("Steamworks")
}

/// An Epic Games `.item` manifest (UTF-8, often with a BOM). Only games:
/// the engine, its plugins and editors are other categories.
pub fn epic_manifest(json: &str) -> Option<Found> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Item {
        display_name: String,
        install_location: String,
        app_name: String,
        #[serde(default)]
        app_categories: Option<Vec<String>>,
    }
    let i: Item = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    let game = i.app_categories.as_ref().is_none_or(|c| c.iter().any(|c| c == "games"));
    (game && !i.install_location.is_empty()).then_some(Found {
        launcher: LauncherId::Epic(i.app_name),
        name: i.display_name,
        folder: i.install_location,
    })
}

/// G HUB catalog: `(application id, name)` by launcher id.
pub fn catalog_index(json: &str) -> HashMap<LauncherId, (String, String)> {
    #[derive(Deserialize, Default)]
    #[serde(default, rename_all = "camelCase")]
    struct Steam {
        app_id: String,
    }
    #[derive(Deserialize, Default)]
    #[serde(default, rename_all = "camelCase")]
    struct Epic {
        app_name: String,
    }
    #[derive(Deserialize, Default)]
    #[serde(default, rename_all = "camelCase")]
    struct Gog {
        product_id: String,
    }
    #[derive(Deserialize, Default)]
    #[serde(default, rename_all = "camelCase")]
    struct Detection {
        steam: Option<Steam>,
        epic_games: Option<Epic>,
        gog_galaxy: Option<Gog>,
    }
    #[derive(Deserialize, Default)]
    #[serde(default, rename_all = "camelCase")]
    struct App {
        application_id: String,
        name: String,
        detection: Vec<Detection>,
    }
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Catalog {
        applications: Vec<App>,
    }
    let catalog: Catalog = serde_json::from_str(json).unwrap_or_default();
    let mut index = HashMap::new();
    for app in catalog.applications {
        for d in app.detection {
            let id = match d {
                Detection { steam: Some(s), .. } => LauncherId::Steam(s.app_id),
                Detection { epic_games: Some(e), .. } => LauncherId::Epic(e.app_name),
                Detection { gog_galaxy: Some(g), .. } => LauncherId::Gog(g.product_id),
                _ => continue,
            };
            index.insert(id, (app.application_id.clone(), app.name.clone()));
        }
    }
    index
}

// ------------------------------------------------------------ scan

/// Every game the launchers know, in `roots` (blocking file and registry
/// reads; unreadable places are skipped).
pub fn scan(roots: &ScanRoots) -> Vec<Found> {
    let mut found = Vec::new();
    // Libraries as `libraryfolders.vdf` writes them first (proper case,
    // native separators; the registry's SteamPath is lower case with `/`),
    // then the installation folder itself.
    let mut libraries: Vec<PathBuf> = Vec::new();
    for root in &roots.steam {
        let steamapps = root.join("steamapps");
        if !steamapps.is_dir() {
            continue;
        }
        if let Ok(vdf) = std::fs::read_to_string(steamapps.join("libraryfolders.vdf")) {
            libraries.extend(steam_libraries(&vdf));
        }
        libraries.push(root.clone());
    }
    let mut seen_libraries = Vec::new();
    for lib in libraries {
        let key = normalize(&lib.to_string_lossy());
        if seen_libraries.contains(&key) {
            continue;
        }
        seen_libraries.push(key);
        let Ok(dir) = std::fs::read_dir(lib.join("steamapps")) else { continue };
        for entry in dir.flatten() {
            let path = entry.path();
            let is_manifest = path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("appmanifest_") && n.ends_with(".acf"));
            if !is_manifest {
                continue;
            }
            let Some((id, name, installdir)) = std::fs::read_to_string(&path).ok().as_deref().and_then(steam_manifest)
            else {
                continue;
            };
            if steam_tool(&id, &name) {
                continue;
            }
            let folder = lib.join("steamapps").join("common").join(installdir);
            found.push(Found { launcher: LauncherId::Steam(id), name, folder: native(&folder.to_string_lossy()) });
        }
    }
    if let Some(dir) = roots.epic_manifests.as_ref().and_then(|d| std::fs::read_dir(d).ok()) {
        for entry in dir.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "item") {
                if let Some(f) = std::fs::read_to_string(&path).ok().as_deref().and_then(epic_manifest) {
                    found.push(f);
                }
            }
        }
    }
    if roots.gog_registry {
        found.extend(gog_games());
    }
    for dir in &roots.heroic {
        if let Ok(j) = std::fs::read_to_string(dir.join("legendaryConfig/legendary/installed.json")) {
            found.extend(heroic_epic(&j));
        }
        if let Ok(j) = std::fs::read_to_string(dir.join("gog_store/installed.json")) {
            found.extend(heroic_gog(&j));
        }
    }
    for db in &roots.lutris {
        if db.is_file() {
            found.extend(lutris_games(db));
        }
    }
    found.sort_by_key(|a| a.name.to_lowercase());
    found.dedup_by(|a, b| a.launcher == b.launcher);
    found
}

/// Heroic's Epic installs (legendary's `installed.json`: an object keyed by
/// app name, with `title` and `install_path`); DLCs left out.
pub fn heroic_epic(json: &str) -> Vec<Found> {
    #[derive(Deserialize)]
    struct Game {
        #[serde(default)]
        title: String,
        #[serde(default)]
        install_path: String,
        #[serde(default)]
        is_dlc: bool,
    }
    let Ok(games) = serde_json::from_str::<HashMap<String, Game>>(json) else { return Vec::new() };
    games
        .into_iter()
        .filter(|(_, g)| !g.is_dlc && !g.install_path.is_empty())
        .map(|(id, g)| Found {
            launcher: LauncherId::Epic(id.clone()),
            name: if g.title.is_empty() { id } else { g.title },
            folder: g.install_path,
        })
        .collect()
}

/// Heroic's GOG installs (`{"installed": [{appName, install_path, is_dlc}]}`):
/// the file has no title, the game folder's name stands for it.
pub fn heroic_gog(json: &str) -> Vec<Found> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Game {
        app_name: String,
        #[serde(default, rename = "install_path")]
        install_path: String,
        #[serde(default, rename = "is_dlc")]
        is_dlc: bool,
    }
    #[derive(Deserialize)]
    struct Installed {
        #[serde(default)]
        installed: Vec<Game>,
    }
    let Ok(list) = serde_json::from_str::<Installed>(json) else { return Vec::new() };
    list.installed
        .into_iter()
        .filter(|g| !g.is_dlc && !g.install_path.is_empty())
        .map(|g| {
            let name = Path::new(&g.install_path).file_name().map_or_else(|| g.app_name.clone(), |n| n.to_string_lossy().into_owned());
            Found { launcher: LauncherId::Gog(g.app_name), name, folder: g.install_path }
        })
        .collect()
}

/// Installed Lutris games (`games` table of `pga.db`, opened read-only);
/// its Steam games are left to the Steam libraries, games without a folder
/// are skipped.
pub fn lutris_games(db: &Path) -> Vec<Found> {
    let read = || -> rusqlite::Result<Vec<Found>> {
        let conn = rusqlite::Connection::open_with_flags(
            db,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        let mut stmt = conn.prepare(
            "SELECT slug, name, directory FROM games \
             WHERE installed = 1 AND COALESCE(runner, '') <> 'steam' AND COALESCE(directory, '') <> ''",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Found { launcher: LauncherId::Lutris(r.get(0)?), name: r.get(1)?, folder: r.get(2)? })
        })?;
        rows.collect()
    };
    read().unwrap_or_else(|e| {
        tracing::debug!(db = %db.display(), "Lutris games not read: {e}");
        Vec::new()
    })
}

#[cfg(windows)]
fn gog_games() -> Vec<Found> {
    let base = r"SOFTWARE\WOW6432Node\GOG.com\Games";
    imp::reg_subkeys(imp::Hive::LocalMachine, base)
        .into_iter()
        .filter_map(|id| {
            let key = format!(r"{base}\{id}");
            let name = imp::reg_string(imp::Hive::LocalMachine, &key, "gameName")?;
            let folder = imp::reg_string(imp::Hive::LocalMachine, &key, "path")?;
            Some(Found { launcher: LauncherId::Gog(id), name, folder })
        })
        .collect()
}

#[cfg(not(windows))]
fn gog_games() -> Vec<Found> {
    Vec::new()
}

/// A path with this system's separators.
fn native(p: &str) -> String {
    if cfg!(windows) { p.replace('/', "\\") } else { p.to_owned() }
}

/// Lower case, `/` separators, no trailing separator.
fn normalize(p: &str) -> String {
    p.replace('\\', "/").trim_end_matches('/').to_lowercase()
}

/// Outcome of [`merge`].
#[derive(Debug, Default, PartialEq)]
pub struct Merged {
    /// Applications created (they need a default profile).
    pub added: Vec<Application>,
    /// Existing applications now known installed (or given their folder).
    pub updated: Vec<Application>,
}

/// Steam's portrait library art of a Steam game (600×900, the poster
/// format), fetched and cached by the UI when no local poster matches.
pub fn steam_poster(launcher: &LauncherId) -> Option<String> {
    match launcher {
        LauncherId::Steam(id) if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) => {
            Some(format!("https://shared.steamstatic.com/store_item_assets/steam/apps/{id}/library_600x900.jpg"))
        }
        _ => None,
    }
}

/// Adds the games found to `apps`: an existing application (same G HUB id,
/// same folder or same name) is marked installed and gets the folder when
/// it had none; any other game becomes a new application, with G HUB's id
/// and name when the catalog knows it. `new_id` gives fresh ids.
pub fn merge(
    apps: &[Application],
    found: &[Found],
    catalog: &HashMap<LauncherId, (String, String)>,
    mut new_id: impl FnMut() -> String,
) -> Merged {
    let mut out = Merged::default();
    let mut known: Vec<Application> = apps.to_vec();
    for f in found {
        let (id, name) = catalog.get(&f.launcher).cloned().unwrap_or_default();
        let name = if name.is_empty() { f.name.clone() } else { name };
        let folder = normalize(&f.folder);
        let existing = known.iter_mut().find(|a| {
            (!id.is_empty() && a.application_id == id)
                || (!a.application_folder.is_empty() && normalize(&a.application_folder) == folder)
                || a.name.eq_ignore_ascii_case(&name)
        });
        match existing {
            Some(a) => {
                let mut changed = false;
                if !a.is_installed {
                    a.is_installed = true;
                    changed = true;
                }
                if a.application_folder.is_empty() && a.user_paths.is_empty() && a.application_path.is_empty() {
                    a.application_folder.clone_from(&f.folder);
                    changed = true;
                }
                if a.poster_url.is_empty() && a.poster_path.is_empty() {
                    if let Some(url) = steam_poster(&f.launcher) {
                        a.poster_url = url;
                        changed = true;
                    }
                }
                if changed {
                    out.updated.retain(|u| u.application_id != a.application_id);
                    out.updated.push(a.clone());
                }
            }
            None => {
                let id = if id.is_empty() { new_id() } else { id };
                let app = Application {
                    application_id: id.clone(),
                    database_id: id,
                    name,
                    application_folder: f.folder.clone(),
                    is_installed: true,
                    poster_url: steam_poster(&f.launcher).unwrap_or_default(),
                    ..Default::default()
                };
                known.push(app.clone());
                out.added.push(app);
            }
        }
    }
    out
}

#[cfg(windows)]
mod imp {
    //! Registry reads (strings, subkey names).
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
        KEY_READ, RRF_RT_REG_SZ,
    };

    #[derive(Clone, Copy)]
    pub enum Hive {
        CurrentUser,
        LocalMachine,
    }

    fn hive(h: Hive) -> HKEY {
        match h {
            Hive::CurrentUser => HKEY_CURRENT_USER,
            Hive::LocalMachine => HKEY_LOCAL_MACHINE,
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// String value `name` of `key`.
    pub fn reg_string(h: Hive, key: &str, name: &str) -> Option<String> {
        let (k, n) = (wide(key), wide(name));
        let mut buf = vec![0u16; 1024];
        let mut len = u32::try_from(buf.len() * 2).ok()?;
        // SAFETY: valid NUL-terminated names and an output buffer of `len`
        // bytes.
        let r = unsafe {
            RegGetValueW(hive(h), k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut len)
        };
        if r != ERROR_SUCCESS {
            return None;
        }
        let chars = (len as usize / 2).min(buf.len());
        let end = buf[..chars].iter().position(|c| *c == 0).unwrap_or(chars);
        Some(String::from_utf16_lossy(&buf[..end]))
    }

    /// Names of the subkeys of `key`.
    pub fn reg_subkeys(h: Hive, key: &str) -> Vec<String> {
        let k = wide(key);
        let mut handle: HKEY = std::ptr::null_mut();
        // SAFETY: opens a key for reading; closed below.
        if unsafe { RegOpenKeyExW(hive(h), k.as_ptr(), 0, KEY_READ, &mut handle) } != ERROR_SUCCESS {
            return Vec::new();
        }
        let mut out = Vec::new();
        for i in 0.. {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            // SAFETY: enumerates into a buffer of `len` characters.
            let r = unsafe {
                RegEnumKeyExW(
                    handle,
                    i,
                    name.as_mut_ptr(),
                    &mut len,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if r != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&name[..len as usize]));
        }
        // SAFETY: the key opened above.
        unsafe { RegCloseKey(handle) };
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIBS: &str = r#""libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"apps" { "730" "1" }
	}
	"1"
	{
		"path"		"D:\\SteamLibrary"
	}
}"#;

    const ACF: &str = r#""AppState"
{
	"appid"		"730"
	"name"		"Counter-Strike 2"
	"installdir"		"Counter-Strike Global Offensive"
	"UserConfig" { "name" "ignored" }
}"#;

    #[test]
    fn steam_records() {
        assert_eq!(
            steam_libraries(LIBS),
            [PathBuf::from(r"C:\Program Files (x86)\Steam"), PathBuf::from(r"D:\SteamLibrary")]
        );
        assert_eq!(
            steam_manifest(ACF),
            Some(("730".into(), "Counter-Strike 2".into(), "Counter-Strike Global Offensive".into()))
        );
        assert_eq!(steam_manifest("\"AppState\" {}"), None);
        assert!(steam_tool("228980", "Steamworks Common Redistributables"));
        assert!(steam_tool("1", "Proton 9.0"));
        assert!(!steam_tool("730", "Counter-Strike 2"));
    }

    #[test]
    fn epic_records() {
        let f = epic_manifest(r#"{"DisplayName":"Fortnite","InstallLocation":"C:\\Epic\\Fortnite","AppName":"Fortnite","Other":1}"#)
            .unwrap();
        assert_eq!(f.launcher, LauncherId::Epic("Fortnite".into()));
        assert_eq!(f.folder, r"C:\Epic\Fortnite");
        assert_eq!(epic_manifest(r#"{"DisplayName":"x","InstallLocation":"","AppName":"x"}"#), None);
        // BOM; engine plugins are not games.
        let bom = "\u{feff}{\"DisplayName\":\"Fortnite\",\"InstallLocation\":\"E:\\\\F\",\"AppName\":\"Fortnite\",\"AppCategories\":[\"games\",\"applications\"]}";
        assert!(epic_manifest(bom).is_some());
        let plugin = r#"{"DisplayName":"Fab UE Plugin","InstallLocation":"E:\UE","AppName":"Fab","AppCategories":["plugins/engine","plugins"]}"#;
        assert_eq!(epic_manifest(plugin), None);
        assert_eq!(epic_manifest("not json"), None);
    }

    #[test]
    fn catalog_gives_ghub_ids() {
        let c = catalog_index(
            r#"{"applications":[{"applicationId":"cs2-id","name":"Counter-Strike 2","commands":[],
                "detection":[{"steam":{"appId":"730"}},{"winRegistry":{"registryKey":"x"}}]},
                {"applicationId":"fn-id","name":"Fortnite","detection":[{"epicGames":{"appName":"Fortnite"}}]}]}"#,
        );
        assert_eq!(c.get(&LauncherId::Steam("730".into())), Some(&("cs2-id".into(), "Counter-Strike 2".into())));
        assert_eq!(c.get(&LauncherId::Epic("Fortnite".into())).map(|v| v.0.as_str()), Some("fn-id"));
        assert_eq!(c.len(), 2);
        assert!(catalog_index("garbage").is_empty());
    }

    fn app(id: &str, name: &str) -> Application {
        Application { application_id: id.into(), name: name.into(), ..Default::default() }
    }

    /// Known games are marked installed; new ones get G HUB's id when the
    /// catalog knows them, else a fresh one; nothing twice.
    #[test]
    fn merging_found_games() {
        let catalog: HashMap<_, _> =
            [(LauncherId::Steam("730".into()), ("cs2-id".to_string(), "Counter-Strike 2".to_string()))].into();
        let existing = [app("cs2-id", "Counter-Strike 2"), app("x", "Hades")];
        let found = [
            Found { launcher: LauncherId::Steam("730".into()), name: "CS2".into(), folder: r"D:\Steam\cs2".into() },
            Found { launcher: LauncherId::Steam("1145360".into()), name: "HADES".into(), folder: r"D:\Steam\Hades".into() },
            Found { launcher: LauncherId::Epic("abc".into()), name: "New Game".into(), folder: r"C:\Epic\New".into() },
            Found { launcher: LauncherId::Gog("1".into()), name: "New Game".into(), folder: r"C:\GOG\New".into() },
        ];
        let mut n = 0;
        let m = merge(&existing, &found, &catalog, || {
            n += 1;
            format!("new-{n}")
        });
        let updated: Vec<_> = m.updated.iter().map(|a| (a.application_id.as_str(), a.application_folder.as_str())).collect();
        assert_eq!(updated, [("cs2-id", r"D:\Steam\cs2"), ("x", r"D:\Steam\Hades")]);
        assert!(m.updated.iter().all(|a| a.is_installed));
        assert_eq!(
            m.updated[0].poster_url,
            "https://shared.steamstatic.com/store_item_assets/steam/apps/730/library_600x900.jpg",
            "a Steam game without poster gets Steam's library art"
        );
        assert_eq!(m.added.len(), 1, "the same new game from two launchers is added once");
        assert_eq!((m.added[0].application_id.as_str(), m.added[0].name.as_str()), ("new-1", "New Game"));
        assert!(m.added[0].is_installed);
        assert!(m.added[0].poster_url.is_empty(), "no poster URL outside Steam");
        // A second scan changes nothing.
        let mut all = existing.to_vec();
        for u in &m.updated {
            if let Some(a) = all.iter_mut().find(|a| a.application_id == u.application_id) {
                *a = u.clone();
            }
        }
        all.extend(m.added);
        assert_eq!(merge(&all, &found, &catalog, || unreachable!()), Merged::default());
    }

    /// Heroic (Epic and GOG installs) and Lutris, as their files hold them.
    #[test]
    fn heroic_and_lutris_games() {
        let epic = r#"{"Fortnite": {"app_name": "Fortnite", "title": "Fortnite", "install_path": "/g/Fortnite", "is_dlc": false},
                       "DLC1": {"app_name": "DLC1", "title": "Pack", "install_path": "/g/F", "is_dlc": true}}"#;
        let got = heroic_epic(epic);
        assert_eq!(got, [Found { launcher: LauncherId::Epic("Fortnite".into()), name: "Fortnite".into(), folder: "/g/Fortnite".into() }]);
        let gog = r#"{"installed": [{"appName": "1207658924", "install_path": "/g/GOG/Witcher 3", "platform": "windows", "is_dlc": false}]}"#;
        assert_eq!(
            heroic_gog(gog),
            [Found { launcher: LauncherId::Gog("1207658924".into()), name: "Witcher 3".into(), folder: "/g/GOG/Witcher 3".into() }]
        );
        assert!(heroic_gog("not json").is_empty() && heroic_epic("[]").is_empty());

        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("pga.db");
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch(
            "CREATE TABLE games (id INTEGER PRIMARY KEY, name TEXT, slug TEXT, runner TEXT, directory TEXT, installed INTEGER);
             INSERT INTO games (name, slug, runner, directory, installed) VALUES
               ('Diablo II', 'diablo-ii', 'wine', '/g/lutris/diablo-ii', 1),
               ('Portal', 'portal', 'steam', '', 1),
               ('Old', 'old', 'wine', '/g/old', 0);",
        )
        .unwrap();
        drop(c);
        assert_eq!(
            lutris_games(&db),
            [Found { launcher: LauncherId::Lutris("diablo-ii".into()), name: "Diablo II".into(), folder: "/g/lutris/diablo-ii".into() }]
        );
        assert!(lutris_games(&dir.path().join("absent.db")).is_empty());
        // Through scan(): the roots are read.
        let heroic = dir.path().join("heroic");
        std::fs::create_dir_all(heroic.join("gog_store")).unwrap();
        std::fs::write(heroic.join("gog_store/installed.json"), gog).unwrap();
        let roots = ScanRoots { heroic: vec![heroic], lutris: vec![db], ..Default::default() };
        let names: Vec<_> = scan(&roots).into_iter().map(|f| f.name).collect();
        assert_eq!(names, ["Diablo II", "Witcher 3"]);
    }

    /// A Steam library on disk is found through `libraryfolders.vdf`.
    #[test]
    fn scans_a_steam_library_on_disk() {
        let root = tempfile::tempdir().unwrap();
        let lib = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("steamapps")).unwrap();
        std::fs::create_dir_all(lib.path().join("steamapps")).unwrap();
        let vdf = format!("\"libraryfolders\"\n{{\n\"1\"\n{{\n\"path\"\t\t\"{}\"\n}}\n}}", lib.path().display());
        std::fs::write(root.path().join("steamapps/libraryfolders.vdf"), vdf).unwrap();
        std::fs::write(lib.path().join("steamapps/appmanifest_730.acf"), ACF).unwrap();
        std::fs::write(
            lib.path().join("steamapps/appmanifest_228980.acf"),
            "\"appid\" \"228980\"\n\"name\" \"Steamworks Common Redistributables\"\n\"installdir\" \"Steamworks Shared\"",
        )
        .unwrap();
        let found = scan(&ScanRoots { steam: vec![root.path().into()], ..Default::default() });
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].launcher, LauncherId::Steam("730".into()));
        assert!(found[0].folder.ends_with("Counter-Strike Global Offensive"));
    }
}
