//! The key bindings a game saved on disk (F-PRO-21).
//!
//! Most games keep their bindings in a text file of their engine. Open G HUB
//! reads it, so the game commands follow the player's own keys and work for
//! games that no catalogue lists:
//!
//! - Source 2 (Counter-Strike 2, Dota 2, Deadlock): `bindings` block of
//!   `userdata/<user>/<appid>/{local,remote}/cfg/*user_keys*.vcfg`
//!   (KeyValues);
//! - Source (Team Fortress 2, Left 4 Dead 2, Garry's Mod…): the `bind` lines
//!   of `<game>/<mod>/cfg/config.cfg`;
//! - Unreal Engine 4/5: the `ActionMappings` of `Saved/Config/Windows*/Input.ini`
//!   (only written once the player changed a key; under Proton it is in the
//!   game's own `compatdata` prefix).
//!
//! Mouse buttons and the wheel are left out: a command card sends a key.

use std::path::{Path, PathBuf};

/// One binding: the game's command (`+jump`, `slot3`, `Jump`…) and the key,
/// as a name of [`ogh_hid::names::key_name`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Bind {
    pub command: String,
    pub key: String,
    /// Engine that saved it (selects the labels).
    pub engine: Engine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Engine {
    Source,
    Unreal,
}

/// Source key name (`SPACE`, `CTRL`, `KP_END`…) as an HID key name.
fn source_key(k: &str) -> Option<String> {
    let k = k.to_ascii_uppercase();
    let named = match k.as_str() {
        "SPACE" => "Space",
        "CTRL" => "LCtrl",
        "RCTRL" => "RCtrl",
        "SHIFT" => "LShift",
        "RSHIFT" => "RShift",
        "ALT" => "LAlt",
        "RALT" => "AltGr",
        "TAB" => "Tab",
        "ESCAPE" => "Esc",
        "ENTER" => "Enter",
        "BACKSPACE" => "Backspace",
        "CAPSLOCK" => "CapsLock",
        "SEMICOLON" => ";",
        "INS" => "Insert",
        "DEL" => "Delete",
        "HOME" => "Home",
        "END" => "End",
        "PGUP" => "PageUp",
        "PGDN" => "PageDown",
        "UPARROW" => "Up",
        "DOWNARROW" => "Down",
        "LEFTARROW" => "Left",
        "RIGHTARROW" => "Right",
        "PAUSE" => "Pause",
        "KP_INS" => "Num0",
        "KP_END" => "Num1",
        "KP_DOWNARROW" => "Num2",
        "KP_PGDN" => "Num3",
        "KP_LEFTARROW" => "Num4",
        "KP_5" => "Num5",
        "KP_RIGHTARROW" => "Num6",
        "KP_HOME" => "Num7",
        "KP_UPARROW" => "Num8",
        "KP_PGUP" => "Num9",
        "KP_DEL" => "Num.",
        "KP_SLASH" => "Num/",
        "KP_MULTIPLY" => "Num*",
        "KP_MINUS" => "Num-",
        "KP_PLUS" => "Num+",
        "KP_ENTER" => "NumEnter",
        _ => "",
    };
    if !named.is_empty() {
        return Some(named.to_owned());
    }
    let one = k.len() == 1 && "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789`-=[]\\',./".contains(&k[..]);
    let f = k.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=24).contains(&n));
    (one || f).then_some(k)
}

/// Unreal key name (`SpaceBar`, `LeftShift`, `One`…) as an HID key name.
fn unreal_key(k: &str) -> Option<String> {
    const DIGITS: [&str; 10] = ["Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine"];
    if let Some(d) = DIGITS.iter().position(|d| *d == k) {
        return Some(d.to_string());
    }
    let named = match k {
        "SpaceBar" => "Space",
        "LeftShift" => "LShift",
        "RightShift" => "RShift",
        "LeftControl" => "LCtrl",
        "RightControl" => "RCtrl",
        "LeftAlt" => "LAlt",
        "RightAlt" => "AltGr",
        "Tab" => "Tab",
        "Escape" => "Esc",
        "Enter" => "Enter",
        "BackSpace" => "Backspace",
        "CapsLock" => "CapsLock",
        "Tilde" => "`",
        "Hyphen" => "-",
        "Equals" => "=",
        "LeftBracket" => "[",
        "RightBracket" => "]",
        "Backslash" => "\\",
        "Semicolon" => ";",
        "Apostrophe" => "'",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "Insert" => "Insert",
        "Delete" => "Delete",
        "Home" => "Home",
        "End" => "End",
        "PageUp" => "PageUp",
        "PageDown" => "PageDown",
        "Up" => "Up",
        "Down" => "Down",
        "Left" => "Left",
        "Right" => "Right",
        _ => "",
    };
    if !named.is_empty() {
        return Some(named.to_owned());
    }
    let letter = k.len() == 1 && k.chars().all(|c| c.is_ascii_uppercase());
    let f = k.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=24).contains(&n));
    (letter || f).then(|| k.to_owned())
}

fn push(out: &mut Vec<Bind>, command: &str, key: Option<String>, engine: Engine) {
    let command = command.trim();
    let Some(key) = key else { return };
    // One card per command: the first key bound to it.
    if !command.is_empty() && !command.eq_ignore_ascii_case("<unbound>") && !out.iter().any(|b| b.command == command) {
        out.push(Bind { command: command.to_owned(), key, engine });
    }
}

/// The quoted strings of a line (KeyValues / console syntax).
fn quoted(line: &str) -> Vec<&str> {
    line.split('"').skip(1).step_by(2).collect()
}

/// `"bindings" { "W" "+forward" … }` of a Source 2 `.vcfg`.
pub(crate) fn source2_vcfg(text: &str) -> Vec<Bind> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut in_bindings = None;
    let mut last_key = String::new();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('{') {
            depth += 1;
            if last_key.eq_ignore_ascii_case("bindings") {
                in_bindings = Some(depth);
            }
            continue;
        }
        if t.starts_with('}') {
            if in_bindings == Some(depth) {
                in_bindings = None;
            }
            depth = depth.saturating_sub(1);
            continue;
        }
        let q = quoted(t);
        if in_bindings.is_some() && q.len() >= 2 {
            push(&mut out, q[1], source_key(q[0]), Engine::Source);
        }
        last_key = q.first().map(|s| s.to_string()).unwrap_or_default();
    }
    out
}

/// `bind "w" "+forward"` lines of a Source `config.cfg`.
pub(crate) fn source_cfg(text: &str) -> Vec<Bind> {
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if !t.to_ascii_lowercase().starts_with("bind ") {
            continue;
        }
        let q = quoted(t);
        if q.len() >= 2 {
            push(&mut out, q[1], source_key(q[0]), Engine::Source);
        }
    }
    out
}

/// `ActionMappings=(ActionName="Jump",…,Key=SpaceBar)` lines of an Unreal
/// `Input.ini` (`+ActionMappings`, the `[/Script/Engine.InputSettings]`
/// form, too). Mappings with Shift / Ctrl / Alt held are left out.
pub(crate) fn unreal_input_ini(text: &str) -> Vec<Bind> {
    let field = |s: &str, name: &str| -> Option<String> {
        let at = s.find(&format!("{name}="))? + name.len() + 1;
        let rest = &s[at..];
        let v = rest.split([',', ')']).next()?.trim_matches('"');
        Some(v.to_owned())
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim().trim_start_matches(['+', '-', '.']);
        if !t.starts_with("ActionMappings=") {
            continue;
        }
        if ["bShift=True", "bCtrl=True", "bAlt=True", "bCmd=True"].iter().any(|m| t.contains(m)) {
            continue;
        }
        if let (Some(action), Some(key)) = (field(t, "ActionName"), field(t, "Key")) {
            push(&mut out, &action, unreal_key(&key), Engine::Unreal);
        }
    }
    out
}

fn read(p: &Path) -> Option<String> {
    std::fs::read(p).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

fn newest(files: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    by_age(files).into_iter().next()
}

/// Existing files, newest first; on equal times the smaller name first
/// (`…_slot0` before `…_slot1`).
fn by_age(files: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut v: Vec<(std::time::SystemTime, PathBuf)> =
        files.into_iter().filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p))).collect();
    v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    v.into_iter().map(|(_, p)| p).collect()
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

/// The bindings saved by the game installed in `folder` (Steam id
/// `steam_id` when known), `steam_roots` being where Steam keeps `userdata`.
pub(crate) fn discover(folder: &Path, steam_id: Option<&str>, steam_roots: &[PathBuf]) -> Vec<Bind> {
    // Source 2: Steam's per-user folder of the game.
    if let Some(id) = steam_id {
        // CS2 writes four key slots at once; slots 1–3 are nearly empty
        // (13 bytes): the newest file with bindings wins.
        let vcfgs = by_age(steam_roots.iter().flat_map(|root| {
            entries(&root.join("userdata")).into_iter().flat_map(move |user| {
                ["local", "remote"].into_iter().flat_map(move |side| {
                    entries(&user.join(id).join(side).join("cfg")).into_iter().filter(|p| {
                        let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                        n.contains("user_keys") && n.ends_with(".vcfg")
                    })
                })
            })
        }));
        if let Some(b) = vcfgs.iter().filter_map(|p| read(p)).map(|t| source2_vcfg(&t)).find(|b| !b.is_empty()) {
            return b;
        }
    }
    // Source: <game>/<mod>/cfg/config.cfg.
    let cfg = newest(entries(folder).into_iter().map(|m| m.join("cfg").join("config.cfg")));
    if let Some(b) = cfg.and_then(|p| read(&p)).map(|t| source_cfg(&t)).filter(|b| !b.is_empty()) {
        return b;
    }
    // Unreal under Proton: the game's prefix next to its library.
    if let (Some(id), Some(library)) = (steam_id, folder.parent().and_then(Path::parent)) {
        let local = library.join("compatdata").join(id).join("pfx/drive_c/users/steamuser/AppData/Local");
        let ini = newest(entries(&local).into_iter().flat_map(|game| {
            entries(&game.join("Saved").join("Config"))
                .into_iter()
                .filter(|d| d.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("Windows")))
                .map(|d| d.join("Input.ini"))
        }));
        if let Some(b) = ini.and_then(|p| read(&p)).map(|t| unreal_input_ini(&t)).filter(|b| !b.is_empty()) {
            return b;
        }
    }
    Vec::new()
}

/// Label (`en`, `fr`) and category tag of a Source console command.
pub(crate) fn source_label(command: &str) -> Option<(&'static str, &'static str, &'static str)> {
    let c = command.trim().to_ascii_lowercase();
    if let Some(n) = c.strip_prefix("slot").and_then(|n| n.parse::<u8>().ok()) {
        const EN: [&str; 10] = ["Slot 1", "Slot 2", "Slot 3", "Slot 4", "Slot 5", "Slot 6", "Slot 7", "Slot 8", "Slot 9", "Slot 10"];
        const FR: [&str; 10] = [
            "Emplacement 1", "Emplacement 2", "Emplacement 3", "Emplacement 4", "Emplacement 5",
            "Emplacement 6", "Emplacement 7", "Emplacement 8", "Emplacement 9", "Emplacement 10",
        ];
        let i = usize::from(n.clamp(1, 10) - 1);
        return Some((EN[i], FR[i], "weapons"));
    }
    Some(match c.as_str() {
        "+forward" => ("Move forward", "Avancer", "movement"),
        "+back" => ("Move back", "Reculer", "movement"),
        "+moveleft" | "+left" => ("Strafe left", "Pas à gauche", "movement"),
        "+moveright" | "+right" => ("Strafe right", "Pas à droite", "movement"),
        "+jump" => ("Jump", "Sauter", "movement"),
        "+duck" => ("Crouch", "S'accroupir", "movement"),
        "+speed" | "+walk" => ("Walk", "Marcher", "movement"),
        "+sprint" => ("Sprint", "Sprinter", "movement"),
        "+attack" => ("Fire", "Tirer", "weapons"),
        "+attack2" => ("Secondary fire", "Tir secondaire", "weapons"),
        "+reload" => ("Reload", "Recharger", "weapons"),
        "lastinv" => ("Last weapon used", "Dernière arme", "weapons"),
        "invnext" => ("Next weapon", "Arme suivante", "weapons"),
        "invprev" => ("Previous weapon", "Arme précédente", "weapons"),
        "drop" => ("Drop weapon", "Lâcher l'arme", "weapons"),
        "+lookatweapon" => ("Inspect weapon", "Inspecter l'arme", "weapons"),
        "+use" => ("Use", "Utiliser", "actions"),
        "buymenu" => ("Buy menu", "Menu d'achat", "actions"),
        "autobuy" => ("Auto-buy", "Achat automatique", "actions"),
        "rebuy" => ("Rebuy", "Racheter", "actions"),
        "impulse 100" => ("Flashlight", "Lampe torche", "actions"),
        "+spray_menu" | "impulse 201" => ("Graffiti", "Graffiti", "actions"),
        "player_ping" => ("Ping", "Signaler", "communication"),
        "+voicerecord" => ("Voice chat", "Chat vocal", "communication"),
        "messagemode" | "say" => ("Chat (everyone)", "Message à tous", "communication"),
        "messagemode2" | "say_team" => ("Chat (team)", "Message à l'équipe", "communication"),
        "+radialradio" | "radio" => ("Radio", "Radio", "communication"),
        "+showscores" | "+score" => ("Scoreboard", "Tableau des scores", "interface"),
        "toggleconsole" => ("Console", "Console", "interface"),
        "jpeg" | "screenshot" => ("Screenshot", "Capture d'écran", "interface"),
        "cancelselect" => ("Menu", "Menu", "interface"),
        "teammenu" | "changeteam" | "chooseteam" => ("Choose team", "Choisir l'équipe", "interface"),
        "switchhands" => ("Switch hands", "Changer de main", "weapons"),
        "refundall" => ("Refund purchases", "Rembourser les achats", "actions"),
        _ => return None,
    })
}

/// `MoveForward` / `Move_Forward` → `Move Forward`.
pub(crate) fn words(name: &str) -> String {
    let mut out = String::new();
    let mut prev_lower = false;
    for ch in name.chars() {
        if ch == '_' || ch == '-' {
            out.push(' ');
            prev_lower = false;
            continue;
        }
        if ch.is_uppercase() && prev_lower {
            out.push(' ');
        }
        prev_lower = ch.is_lowercase() || ch.is_ascii_digit();
        out.push(ch);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source2_bindings_are_read() {
        let vcfg = r#""config"
{
	"bindings"
	{
		"W"		"+forward"
		"MOUSE1"		"+attack"
		"SPACE"		"+jump"
		"MWHEELDOWN"		"+jump"
		"3"		"slot3"
		"CTRL"		"+duck"
		"`"		"toggleconsole"
	}
	"convars"
	{
		"sensitivity"		"1.25"
	}
}"#;
        let b = source2_vcfg(vcfg);
        let pairs: Vec<_> = b.iter().map(|b| (b.command.as_str(), b.key.as_str())).collect();
        assert_eq!(
            pairs,
            [("+forward", "W"), ("+jump", "Space"), ("slot3", "3"), ("+duck", "LCtrl"), ("toggleconsole", "`")]
        );
    }

    #[test]
    fn source_and_unreal_bindings_are_read() {
        let cfg = "unbindall\nbind \"w\" \"+forward\"\nbind \"mouse1\" \"+attack\"\nbind \"kp_end\" \"slot1\"\nbind \"f\" \"impulse 100\"\n";
        let b = source_cfg(cfg);
        assert_eq!(b.iter().map(|b| b.key.as_str()).collect::<Vec<_>>(), ["W", "Num1", "F"]);
        assert!(source_cfg("bind \"e\" \"<unbound>\"\n").is_empty());
        assert_eq!(source_label("impulse 100").unwrap().0, "Flashlight");

        let ini = "[/Script/Engine.InputSettings]\n\
            ActionMappings=(ActionName=\"Jump\",bShift=False,bCtrl=False,bAlt=False,bCmd=False,Key=SpaceBar)\n\
            +ActionMappings=(ActionName=\"OpenMap\",bShift=False,bCtrl=False,bAlt=False,bCmd=False,Key=M)\n\
            +ActionMappings=(ActionName=\"Fire\",Key=LeftMouseButton)\n\
            +ActionMappings=(ActionName=\"QuickSave\",bShift=True,Key=F5)\n\
            +ActionMappings=(ActionName=\"Weapon_1\",Key=One)\n";
        let b = unreal_input_ini(ini);
        assert_eq!(
            b.iter().map(|b| (b.command.as_str(), b.key.as_str())).collect::<Vec<_>>(),
            [("Jump", "Space"), ("OpenMap", "M"), ("Weapon_1", "1")]
        );
        assert_eq!(words("OpenMap"), "Open Map");
        assert_eq!(words("Weapon_1"), "Weapon 1");
    }

    /// Steam layout: the newest `user_keys` file of the game wins; a Source
    /// game without one falls back to its `config.cfg`.
    #[test]
    fn bindings_are_found_on_disk() {
        let root = tempfile::tempdir().unwrap();
        let steam = root.path().join("Steam");
        let cfg = steam.join("userdata/123/730/local/cfg");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(cfg.join("cs2_user_keys_0_slot0.vcfg"), "\"config\"\n{\n\"bindings\"\n{\n\"4\"\t\"slot3\"\n}\n}\n").unwrap();
        let game = steam.join("steamapps/common/Counter-Strike Global Offensive");
        std::fs::create_dir_all(&game).unwrap();
        // Empty slots written at the same time (as CS2 does) are skipped.
        for n in 1..=3 {
            std::fs::write(cfg.join(format!("cs2_user_keys_0_slot{n}.vcfg")), "\"config\"\n{\n}\n").unwrap();
        }
        let b = discover(&game, Some("730"), std::slice::from_ref(&steam));
        assert_eq!((b[0].command.as_str(), b[0].key.as_str()), ("slot3", "4"));

        let tf = steam.join("steamapps/common/Team Fortress 2");
        std::fs::create_dir_all(tf.join("tf/cfg")).unwrap();
        std::fs::write(tf.join("tf/cfg/config.cfg"), "bind \"e\" \"voicemenu 0 0\"\n").unwrap();
        let b = discover(&tf, Some("440"), std::slice::from_ref(&steam));
        assert_eq!((b[0].command.as_str(), b[0].key.as_str()), ("voicemenu 0 0", "E"));
        assert!(discover(&root.path().join("none"), None, &[]).is_empty());
    }
}
