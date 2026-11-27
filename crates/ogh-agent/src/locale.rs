//! Language of the agent's own text (tray menu): the `language` setting
//! shared with the UI, else the OS display language. Strings come from the
//! same G HUB catalogues as the UI (`locales/<code>.json` next to the
//! executable, `assets/locales` in a checkout).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// A loaded catalogue (`KEY → text`).
pub type Table = HashMap<String, String>;

/// Candidate locale folders: `OGH_LOCALES_DIR`, `locales/` next to the
/// executable, then the repository's `assets/locales`.
fn locales_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::var_os("OGH_LOCALES_DIR") {
        dirs.push(PathBuf::from(dir));
    }
    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
    {
        dirs.push(exe_dir.join("locales"));
        // System packages (RPM, deb): /usr/bin + /usr/share/open-g-hub.
        dirs.push(exe_dir.join("../share/open-g-hub/locales"));
    }
    dirs.push(PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/locales"
    )));
    dirs
}

/// Catalogue of `code` (empty when no file is found).
fn load(code: &str) -> Table {
    let file = format!("{code}.json");
    locales_dirs()
        .iter()
        .find_map(|dir| std::fs::read_to_string(dir.join(&file)).ok())
        .and_then(|json| serde_json::from_str::<Table>(&json).ok())
        .unwrap_or_default()
}

/// Catalogue of `code` (mapped by [`catalogue_code`]), loaded once per
/// language.
pub fn table(code: &str) -> Arc<Table> {
    let code = catalogue_code(code);
    let code = code.as_str();
    static CACHE: Mutex<Option<(String, Arc<Table>)>> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((c, t)) = cache.as_ref() {
        if c == code {
            return t.clone();
        }
    }
    let t = Arc::new(load(code));
    *cache = Some((code.to_owned(), t.clone()));
    t
}

/// `key` in `table`, else `fallback` (English).
pub fn tr(table: &Table, key: &str, fallback: &str) -> String {
    table
        .get(key)
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| fallback.to_owned())
}

/// Language of a locale string (`fr_FR.UTF-8`, `fr-FR`): `fr-FR`; `None`
/// for an empty or `C` / `POSIX` locale.
pub fn normalize(raw: &str) -> Option<String> {
    let base = raw.split('.').next().unwrap_or_default().replace('_', "-");
    if base.is_empty() || base == "C" || base == "POSIX" {
        return None;
    }
    Some(base)
}

/// Codes of the catalogues shipped in `assets/locales` (same list as the UI).
pub const CATALOGUES: &[&str] = &[
    "cs-CZ", "da-DK", "de-DE", "en-US", "es-ES", "fi-FI", "fr-FR", "hu-HU", "it-IT", "ja-JP",
    "ko-KR", "nb-NO", "nl-NL", "pl-PL", "pt-BR", "ru-RU", "sv-SE", "tr-TR", "zh-CN", "zh-TW",
];

/// Catalogue for a language code (`fr-CA` → `fr-FR`, `nn-NO` → `nb-NO`,
/// `zh-HK` → `zh-TW`), English when none fits. Same rules as the UI.
pub fn catalogue_code(raw: &str) -> String {
    let Some(base) = normalize(raw.split('@').next().unwrap_or_default()) else {
        return "en-US".into();
    };
    if let Some(code) = CATALOGUES.iter().find(|c| c.eq_ignore_ascii_case(&base)) {
        return (*code).to_owned();
    }
    let mut parts = base.split('-').map(str::to_ascii_lowercase);
    let prefix = match parts.next().unwrap_or_default().as_str() {
        "no" | "nn" => "nb".to_owned(),
        "zh" => {
            let traditional = parts.any(|p| matches!(p.as_str(), "hant" | "tw" | "hk" | "mo"));
            return if traditional { "zh-TW" } else { "zh-CN" }.into();
        }
        other => other.to_owned(),
    };
    CATALOGUES
        .iter()
        .find(|c| !prefix.is_empty() && c.starts_with(&format!("{prefix}-")))
        .map_or_else(|| "en-US".into(), |c| (*c).to_owned())
}

/// The OS display language as a catalogue code (`fr-FR`), English when
/// unknown.
pub fn system_language() -> String {
    let raw = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|var| std::env::var(var).ok())
        .find_map(|v| normalize(&v))
        .or_else(os_ui_language)
        .unwrap_or_default();
    catalogue_code(&raw)
}

/// First preferred display language of the Windows user.
#[cfg(windows)]
fn os_ui_language() -> Option<String> {
    use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let mut count = 0u32;
    let mut len = 0u32;
    // SAFETY: size query, then a buffer of the reported length (UTF-16,
    // double-NUL-terminated list).
    unsafe {
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, std::ptr::null_mut(), &mut len) == 0
            || len == 0
        {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_locale_strings() {
        assert_eq!(normalize("fr_FR.UTF-8").as_deref(), Some("fr-FR"));
        assert_eq!(normalize("de-DE").as_deref(), Some("de-DE"));
        assert_eq!(normalize("C"), None);
        assert_eq!(normalize(""), None);
    }

    #[test]
    fn maps_os_locales_to_catalogues() {
        for (raw, code) in [
            ("nb_NO.UTF-8", "nb-NO"),
            ("no_NO", "nb-NO"),
            ("nn-NO", "nb-NO"),
            ("sv_SE", "sv-SE"),
            ("zh_TW", "zh-TW"),
            ("zh-Hant-HK", "zh-TW"),
            ("zh_SG.UTF-8", "zh-CN"),
            ("fr-CA", "fr-FR"),
            ("cs_CZ.UTF-8", "cs-CZ"),
            ("tr_TR@x", "tr-TR"),
            ("xx-YY", "en-US"),
            ("C", "en-US"),
            ("", "en-US"),
        ] {
            assert_eq!(catalogue_code(raw), code, "{raw}");
        }
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/locales"));
        for code in CATALOGUES {
            assert_eq!(catalogue_code(code), *code);
            assert!(dir.join(format!("{code}.json")).is_file(), "{code}.json missing");
        }
    }

    #[test]
    fn new_languages_have_tray_strings() {
        for code in ["sv-SE", "nb-NO", "fi-FI", "da-DK", "cs-CZ", "hu-HU", "tr-TR"] {
            let t = table(code);
            assert_ne!(tr(&t, "TRAY_MENU_QUIT", "Quit"), "Quit", "{code}");
        }
    }

    #[test]
    fn french_tray_strings_exist() {
        let fr = table("fr-FR");
        assert_eq!(tr(&fr, "TRAY_MENU_QUIT", "Quit"), "Quitter");
        assert_eq!(tr(&fr, "NO_SUCH_KEY", "Fallback"), "Fallback");
    }
}
