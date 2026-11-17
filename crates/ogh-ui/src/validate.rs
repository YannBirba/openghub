//! Pure validation rules shared by the editors (profile names, applications,
//! macros). Mirrors G HUB's limits (`docs/evidence/ui-renderer.md` §5) and
//! returns typed errors so the views can localise the message.

/// Profile names: 64 characters at most (`maxChars:64`), counted in chars.
pub const PROFILE_NAME_MAX: usize = 64;
/// Application display names share the generic name-input limit.
pub const APP_NAME_MAX: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameError {
    Empty,
    TooLong { len: usize, max: usize },
    Duplicate,
}

impl NameError {
    pub fn message(self) -> gpui_kit::SharedString {
        use crate::i18n::{t, t_args};
        match self {
            Self::Empty => t("COMMUNITY_SHARING_PUBLISH_PROFILE_NAME_REQUIRED_NOTIFICATION"),
            Self::TooLong { len, max } => t_args(
                "OGH_NAME_TOO_LONG",
                &[("LEN", &len.to_string()), ("MAX", &max.to_string())],
            ),
            Self::Duplicate => t("OGH_NAME_TAKEN"),
        }
    }
}

/// Validates a profile name against its siblings (same application). The
/// comparison is case-insensitive; `current` is the name being replaced, so
/// renaming a profile to itself is allowed. Returns the trimmed name.
pub fn profile_name<'a>(
    raw: &str,
    siblings: impl IntoIterator<Item = &'a str>,
    current: Option<&str>,
) -> Result<String, NameError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    let len = name.chars().count();
    if len > PROFILE_NAME_MAX {
        return Err(NameError::TooLong { len, max: PROFILE_NAME_MAX });
    }
    let lower = name.to_lowercase();
    let same_as_current = current.is_some_and(|c| c.trim().to_lowercase() == lower);
    if !same_as_current && siblings.into_iter().any(|s| s.trim().to_lowercase() == lower) {
        return Err(NameError::Duplicate);
    }
    Ok(name.to_string())
}

/// Truncates `name` to `max` chars (on a char boundary).
pub fn truncate_chars(name: &str, max: usize) -> String {
    name.chars().take(max).collect()
}

/// Makes `base` unique among `taken` by appending " 2", " 3"… while staying
/// within `max` characters.
/// Case-insensitive match of a search `query` against a name (F-HOM-08).
/// An empty query matches everything.
pub fn matches_query(name: &str, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    q.is_empty() || name.to_lowercase().contains(&q)
}

pub fn unique_name<'a>(base: &str, taken: impl IntoIterator<Item = &'a str> + Clone, max: usize) -> String {
    let exists = |candidate: &str| {
        let lower = candidate.to_lowercase();
        taken.clone().into_iter().any(|t| t.to_lowercase() == lower)
    };
    let base = truncate_chars(base.trim(), max);
    if !exists(&base) {
        return base;
    }
    (2..)
        .map(|n| {
            let suffix = format!(" {n}");
            let room = max.saturating_sub(suffix.chars().count());
            format!("{}{suffix}", truncate_chars(&base, room))
        })
        .find(|c| !exists(c))
        .unwrap_or(base)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathError {
    Empty,
    NotAbsolute,
    AlreadyAdded,
}

impl PathError {
    pub fn message(self) -> gpui_kit::SharedString {
        use crate::i18n::t;
        match self {
            Self::Empty => t("OGH_PATH_REQUIRED"),
            Self::NotAbsolute => t("OGH_PATH_NOT_ABSOLUTE"),
            Self::AlreadyAdded => t("APPLICATION_OVERLAY_ADD_APPS_ALREADY_ADDED_TOOLTIP"),
        }
    }
}

/// Errors of the "add application" form, one per field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewApplicationErrors {
    pub name: Option<NameError>,
    pub path: Option<PathError>,
}

impl NewApplicationErrors {
    pub fn is_empty(&self) -> bool {
        self.name.is_none() && self.path.is_none()
    }
}

/// A validated application: display name and executable path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewApplication {
    pub name: String,
    pub path: String,
}

/// Whether `path` is absolute on any supported OS (`/usr/bin/x`,
/// `~/Games/x`, `C:\Games\x.exe`, `C:/x`, `\\server\share\x.exe`).
pub fn is_absolute_path(path: &str) -> bool {
    let b = path.as_bytes();
    path.starts_with('/')
        || path.starts_with("~/")
        || path.starts_with("\\\\")
        || (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
}

/// File stem of an executable path (`C:\Games\Foo Bar.exe` → `Foo Bar`).
pub fn exe_stem(path: &str) -> String {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let stem = file
        .strip_suffix(".exe")
        .or_else(|| file.strip_suffix(".EXE"))
        .or_else(|| file.strip_suffix(".app"))
        .unwrap_or(file);
    stem.trim().to_string()
}

/// Validates the add-application form. An empty name is derived from the
/// executable, as G HUB does for custom applications.
pub fn new_application<'a>(
    name: &str,
    path: &str,
    existing: impl IntoIterator<Item = (&'a str, Option<&'a str>)> + Clone,
) -> Result<NewApplication, NewApplicationErrors> {
    let mut errors = NewApplicationErrors::default();
    let path = path.trim();
    if path.is_empty() {
        errors.path = Some(PathError::Empty);
    } else if !is_absolute_path(path) {
        errors.path = Some(PathError::NotAbsolute);
    } else if existing
        .clone()
        .into_iter()
        .filter_map(|(_, p)| p)
        .any(|p| p.trim().eq_ignore_ascii_case(path))
    {
        errors.path = Some(PathError::AlreadyAdded);
    }
    let raw_name = if name.trim().is_empty() && errors.path.is_none() {
        exe_stem(path)
    } else {
        name.trim().to_string()
    };
    let len = raw_name.chars().count();
    if raw_name.is_empty() {
        errors.name = Some(NameError::Empty);
    } else if len > APP_NAME_MAX {
        errors.name = Some(NameError::TooLong { len, max: APP_NAME_MAX });
    } else if existing
        .into_iter()
        .any(|(n, _)| n.trim().to_lowercase() == raw_name.to_lowercase())
    {
        errors.name = Some(NameError::Duplicate);
    }
    if errors.is_empty() {
        Ok(NewApplication { name: raw_name, path: path.to_string() })
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_names() {
        let siblings = ["Default", "Sniper"];
        assert_eq!(profile_name("  Raid  ", siblings, None), Ok("Raid".into()));
        assert_eq!(profile_name("   ", siblings, None), Err(NameError::Empty));
        assert_eq!(profile_name("sniper", siblings, None), Err(NameError::Duplicate));
        assert_eq!(profile_name("SNIPER", siblings, Some("Sniper")), Ok("SNIPER".into()));
        let long = "é".repeat(65);
        assert_eq!(
            profile_name(&long, siblings, None),
            Err(NameError::TooLong { len: 65, max: 64 })
        );
        assert!(profile_name(&"é".repeat(64), siblings, None).is_ok());
    }

    #[test]
    fn unique_names_stay_in_limit() {
        let taken = ["New Profile", "New Profile 2"];
        assert_eq!(unique_name("New Profile", taken, 64), "New Profile 3");
        assert_eq!(unique_name("Other", taken, 64), "Other");
        let base = "x".repeat(64);
        let taken = [base.as_str()];
        let u = unique_name(&base, taken, 64);
        assert_eq!(u.chars().count(), 64);
        assert!(u.ends_with(" 2"));
    }

    #[test]
    fn paths() {
        assert!(is_absolute_path("C:\\Games\\a.exe"));
        assert!(is_absolute_path("d:/a.exe"));
        assert!(is_absolute_path("/usr/games/a"));
        assert!(is_absolute_path("~/Games/a"));
        assert!(is_absolute_path("\\\\nas\\games\\a.exe"));
        assert!(!is_absolute_path("a.exe"));
        assert!(!is_absolute_path("Games\\a.exe"));
        assert_eq!(exe_stem("C:\\Games\\Star Courier.exe"), "Star Courier");
        assert_eq!(exe_stem("/Applications/Tool.app"), "Tool");
    }

    #[test]
    fn new_application_rules() {
        let existing = [("Arena Shooter", Some("C:\\Games\\arena.exe")), ("Desktop", None)];
        let ok = new_application("", "C:\\Games\\Star Courier.exe", existing).unwrap();
        assert_eq!(ok.name, "Star Courier");
        let err = new_application("", "", existing).unwrap_err();
        assert_eq!(err.path, Some(PathError::Empty));
        assert_eq!(err.name, Some(NameError::Empty));
        let err = new_application("X", "arena.exe", existing).unwrap_err();
        assert_eq!(err.path, Some(PathError::NotAbsolute));
        let err = new_application("X", "c:\\games\\ARENA.exe", existing).unwrap_err();
        assert_eq!(err.path, Some(PathError::AlreadyAdded));
        let err = new_application("arena shooter", "C:\\b.exe", existing).unwrap_err();
        assert_eq!(err.name, Some(NameError::Duplicate));
        let err = new_application(&"n".repeat(65), "C:\\b.exe", existing).unwrap_err();
        assert_eq!(err.name, Some(NameError::TooLong { len: 65, max: 64 }));
    }

    /// F-HOM-08: profiles are found by name, ignoring case and spacing.
    #[test]
    fn profile_search_is_case_insensitive_and_trims_the_query() {
        assert!(matches_query("Bureau", ""));
        assert!(matches_query("Bureau", "  BUR "));
        assert!(matches_query("Raid copy", "copy"));
        assert!(!matches_query("Bureau", "raid"));
    }
}
