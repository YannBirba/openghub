//! Localisation-key detection.

/// Heuristic: does `s` look like a G HUB localisation key (e.g.
/// `PROFILE_NAME_DEFAULT`, `APPLICATION_NAME_DESKTOP`, `EQUALIZER_FPS`,
/// `BACK`) rather than user text or a key label (`F10`, `MB4`)?
///
/// Rule: only `A–Z`, `0–9`, `_`; starts with a letter; and either contains
/// an underscore or a run of at least three letters. The UI should still
/// check membership in the string table: this only decides whether trying a
/// lookup makes sense.
pub fn is_localization_key(s: &str) -> bool {
    let bytes = s.as_bytes();
    let Some(first) = bytes.first() else {
        return false;
    };
    if !first.is_ascii_uppercase()
        || !bytes
            .iter()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_')
    {
        return false;
    }
    if s.contains('_') {
        return !s.ends_with('_');
    }
    let mut run = 0;
    for b in bytes {
        run = if b.is_ascii_uppercase() { run + 1 } else { 0 };
        if run >= 3 {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::is_localization_key;

    #[test]
    fn keys_and_non_keys() {
        for k in [
            "PROFILE_NAME_DEFAULT",
            "APPLICATION_NAME_DESKTOP",
            "EQUALIZER_FPS",
            "DEFAULT_CARD_NAME_MOUSE_SETTINGS",
            "BACK",
            "STREAMING",
        ] {
            assert!(is_localization_key(k), "{k}");
        }
        for t in [
            "",
            "F10",
            "MB4",
            "Counter-Strike 2",
            "Undo",
            "fr-FR",
            "CTRL + C",
            "A_",
            "_X",
        ] {
            assert!(!is_localization_key(t), "{t}");
        }
    }
}
