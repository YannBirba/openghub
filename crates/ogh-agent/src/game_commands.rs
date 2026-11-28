//! Game commands (F-PRO-21).
//!
//! G HUB ships its commands in `applications.json`; Open G HUB does not
//! reuse that file. A detected game gets one read-only keystroke card per
//! command (`category` set, so the UI lists it under COMMANDS):
//!
//! 1. the bindings the game saved on disk ([`crate::game_binds`]): the
//!    player's own keys, for any game of a supported engine;
//! 2. else the default keys of Open G HUB's catalogue
//!    (`data/game_commands.json`, written by hand, built into the agent),
//!    which also names the commands of the games it lists.

use std::collections::HashMap;

use ogh_model::{Application, ApplicationCommand, Card, CategoryColor};
use serde::Deserialize;
use serde_json::json;

use crate::db::Cache;
use crate::game_binds::{Bind, Engine};

const CATALOG: &str = include_str!("../data/game_commands.json");

#[derive(Deserialize)]
struct Catalog {
    games: Vec<Game>,
}

#[derive(Deserialize)]
struct Game {
    /// Short name, for the catalogue's readers.
    #[allow(dead_code)]
    key: String,
    names: Vec<String>,
    #[serde(default)]
    steam: Vec<String>,
    #[serde(default)]
    categories: Vec<Category>,
    commands: Vec<Command>,
}

#[derive(Deserialize, Clone)]
struct Category {
    tag: String,
    en: String,
    fr: String,
    hex: String,
}

#[derive(Deserialize)]
struct Command {
    /// The engine's command (`slot3`, `+jump`…).
    bind: String,
    en: String,
    fr: String,
    category: String,
    key: String,
    #[serde(default)]
    modifiers: Vec<String>,
}

/// Categories of commands read from a game that the catalogue does not list.
const DEFAULT_CATEGORIES: [(&str, &str, &str, &str); 6] = [
    ("weapons", "Weapons", "Armes", "#e8a33d"),
    ("movement", "Movement", "Déplacements", "#3d9be8"),
    ("actions", "Actions", "Actions", "#5fc46a"),
    ("communication", "Communication", "Communication", "#b06be8"),
    ("interface", "Interface", "Interface", "#9aa3ad"),
    ("other", "Other", "Autres", "#c8c8c8"),
];

fn catalog() -> Catalog {
    serde_json::from_str(CATALOG).expect("data/game_commands.json")
}

/// HID usage (keyboard page) of a key name of [`ogh_hid::names::key_name`].
fn usage(name: &str) -> Option<u32> {
    (1..=0xE7u8).find(|&u| ogh_hid::names::key_name(u).eq_ignore_ascii_case(name)).map(u32::from)
}

fn simplified(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Steam id of an application found by the Steam scan (its poster URL is
/// `…/steam/apps/<id>/…`).
pub(crate) fn steam_id(app: &Application) -> Option<String> {
    let rest = &app.poster_url[app.poster_url.find("/steam/apps/")? + "/steam/apps/".len()..];
    let id: String = rest.chars().take_while(char::is_ascii_digit).collect();
    (!id.is_empty()).then_some(id)
}

/// The catalogue game of `app`: by name, else by its Steam id.
fn game_of<'a>(games: &'a [Game], app: &Application) -> Option<&'a Game> {
    let name = simplified(&app.name);
    let steam = steam_id(app);
    games.iter().find(|g| {
        g.names.iter().any(|n| simplified(n) == name) || steam.as_ref().is_some_and(|id| g.steam.contains(id))
    })
}

/// Stable card id of a command of an application.
fn card_id(app: &str, command: &str) -> String {
    let fnv = |seed: u64| {
        let mut h = seed;
        for b in format!("openghub/commands/{app}/{command}").bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
        h
    };
    uuid::Uuid::from_u64_pair(fnv(0xCBF2_9CE4_8422_2325), fnv(0x6C62_272E_07BB_0142)).to_string()
}

fn label<'a>(lang: &str, en: &'a str, fr: &'a str) -> &'a str {
    if lang.starts_with("fr") { fr } else { en }
}

/// One command to turn into a card.
struct Planned {
    bind: String,
    name: String,
    tag: String,
    key: String,
    modifiers: Vec<String>,
}

fn plan(game: Option<&Game>, binds: &[Bind], lang: &str) -> Vec<Planned> {
    let known = |b: &str| game.and_then(|g| g.commands.iter().find(|c| c.bind.eq_ignore_ascii_case(b)));
    if binds.is_empty() {
        return game.map_or_else(Vec::new, |g| {
            g.commands
                .iter()
                // No default key: only names the command when the game saved one.
                .filter(|c| !c.key.is_empty())
                .map(|c| Planned {
                    bind: c.bind.clone(),
                    name: label(lang, &c.en, &c.fr).to_owned(),
                    tag: c.category.clone(),
                    key: c.key.clone(),
                    modifiers: c.modifiers.clone(),
                })
                .collect()
        });
    }
    binds
        .iter()
        .map(|b| {
            let (name, tag) = if let Some(c) = known(&b.command) {
                (label(lang, &c.en, &c.fr).to_owned(), c.category.clone())
            } else if let Some((en, fr, tag)) =
                (b.engine == Engine::Source).then(|| crate::game_binds::source_label(&b.command)).flatten()
            {
                (label(lang, en, fr).to_owned(), tag.to_owned())
            } else if b.engine == Engine::Unreal {
                (crate::game_binds::words(&b.command), "other".to_owned())
            } else {
                (b.command.clone(), "other".to_owned())
            };
            Planned { bind: b.command.clone(), name, tag, key: b.key.clone(), modifiers: Vec::new() }
        })
        .collect()
}

/// Gives every game in `c` its command cards, its `commands` and the
/// colours of its categories (a colour the user changed is kept).
/// `binds` holds the bindings read from disk, by application id. Returns
/// the cards written (unchanged ones are left alone); cards of commands
/// that went away are removed.
pub(crate) fn seed(c: &mut Cache, lang: &str, binds: &HashMap<String, Vec<Bind>>) -> Vec<Card> {
    let games = catalog().games;
    let mut written = Vec::new();
    let apps: Vec<Application> = c.apps.clone();
    for mut app in apps {
        if app.is_desktop() {
            continue;
        }
        let game = game_of(&games, &app);
        let planned = plan(game, binds.get(app.id()).map_or(&[][..], Vec::as_slice), lang);
        if planned.is_empty() {
            continue;
        }
        let mut categories: Vec<Category> = game.map(|g| g.categories.clone()).unwrap_or_default();
        for (tag, en, fr, hex) in DEFAULT_CATEGORIES {
            if !categories.iter().any(|k| k.tag == tag) {
                categories.push(Category { tag: tag.into(), en: en.into(), fr: fr.into(), hex: hex.into() });
            }
        }
        let category = |tag: &str| {
            categories.iter().find(|k| k.tag == tag).map_or(tag.to_owned(), |k| label(lang, &k.en, &k.fr).to_owned())
        };
        let mut commands = Vec::new();
        let mut used = Vec::new();
        for p in &planned {
            let Some(code) = usage(&p.key) else {
                tracing::warn!(app = app.name, command = p.bind, "unknown key {:?}", p.key);
                continue;
            };
            let modifiers: Vec<u32> = p.modifiers.iter().filter_map(|m| usage(m)).collect();
            let id = card_id(app.id(), &p.bind.to_ascii_lowercase());
            if commands.iter().any(|k: &ApplicationCommand| k.card_id == id) {
                continue;
            }
            let card: Card = serde_json::from_value(json!({
                "id": id,
                "name": p.name,
                "attribute": "MACRO_PLAYBACK",
                "category": category(&p.tag),
                "readOnly": true,
                "applicationId": app.id(),
                "macro": {"type": "KEYSTROKE", "actionName": p.key,
                    "keystroke": {"code": code, "modifiers": modifiers, "displayCharacter": p.key}},
            }))
            .expect("command card");
            if !used.contains(&p.tag) {
                used.push(p.tag.clone());
            }
            commands.push(ApplicationCommand { name: p.name.clone(), category: card.category.clone(), card_id: id });
            if c.card(&card.id) != Some(&card) {
                c.upsert_card(card.clone());
                written.push(card);
            }
        }
        for old in &app.commands {
            if !commands.iter().any(|k| k.card_id == old.card_id) {
                c.remove_card(&old.card_id);
            }
        }
        let mut colors = app.category_colors.clone();
        for k in categories.iter().filter(|k| used.contains(&k.tag)) {
            let tag = label(lang, &k.en, &k.fr);
            if !colors.iter().any(|x| x.tag == tag) {
                colors.push(CategoryColor { tag: tag.to_owned(), hex: k.hex.clone() });
            }
        }
        if app.commands != commands || app.category_colors != colors {
            app.commands = commands;
            app.category_colors = colors;
            c.upsert_app(app);
        }
    }
    written
}

/// Reads the bindings of every installed game (blocking file reads).
pub(crate) fn read_binds(apps: &[Application], steam_roots: &[std::path::PathBuf]) -> HashMap<String, Vec<Bind>> {
    apps.iter()
        .filter(|a| !a.is_desktop() && !a.application_folder.is_empty())
        .filter_map(|a| {
            let b = crate::game_binds::discover(
                std::path::Path::new(&a.application_folder),
                steam_id(a).as_deref(),
                steam_roots,
            );
            (!b.is_empty()).then(|| (a.id().to_owned(), b))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The built-in catalogue parses and every key resolves.
    #[test]
    fn the_catalogue_is_valid() {
        let games = catalog().games;
        assert!(!games.is_empty());
        for g in &games {
            for cmd in &g.commands {
                assert!(cmd.key.is_empty() || usage(&cmd.key).is_some(), "{} {}: {}", g.key, cmd.bind, cmd.key);
                assert!(g.categories.iter().any(|k| k.tag == cmd.category), "{} {}", g.key, cmd.bind);
            }
        }
        assert_eq!(usage("3"), Some(0x20));
        assert_eq!(usage("Space"), Some(0x2C));
        assert_eq!(usage("LCtrl"), Some(0xE0));
    }

    /// CS2 found by the Steam scan gets its commands, once; a colour the
    /// user changed survives a new seed.
    #[test]
    fn a_detected_game_gets_its_commands() {
        let mut c = Cache::default();
        c.upsert_app(Application {
            application_id: "cs".into(),
            name: "Counter-Strike 2".into(),
            poster_url: "https://shared.steamstatic.com/store_item_assets/steam/apps/730/library_600x900.jpg".into(),
            ..Default::default()
        });
        c.upsert_app(Application { application_id: "other".into(), name: "Other".into(), ..Default::default() });
        let cards = seed(&mut c, "fr", &HashMap::new());
        let knife = cards.iter().find(|k| k.name == "Couteau").expect("knife");
        assert_eq!((knife.category.as_str(), knife.application_id.as_str(), knife.read_only), ("Armes", "cs", true));
        let ks = knife.macro_.as_ref().and_then(|m| m.keystroke.as_ref()).unwrap();
        assert_eq!(ks.code, 0x20);
        let app = c.app("cs").unwrap();
        assert_eq!(app.commands.len(), cards.len());
        assert!(app.category_colors.iter().any(|k| k.tag == "Armes"));
        assert!(c.app("other").unwrap().commands.is_empty());

        c.apps[0].set_category_color("Armes", Some("#000000"));
        assert!(seed(&mut c, "fr", &HashMap::new()).is_empty(), "nothing changed");
        assert_eq!(c.app("cs").unwrap().category_color("Armes"), Some("#000000"));

        // By Steam id alone (another name).
        c.apps[0].name = "CS".into();
        assert!(seed(&mut c, "fr", &HashMap::new()).is_empty());
        assert_eq!(c.app("cs").unwrap().commands.len(), cards.len());

        // The player's own keys: knife moved to 4, named by the catalogue;
        // a command the catalogue lacks gets the engine's label; commands
        // no longer bound go away.
        let bind = |command: &str, key: &str| Bind { command: command.into(), key: key.into(), engine: Engine::Source };
        let read = HashMap::from([("cs".to_owned(), vec![bind("slot3", "4"), bind("+attack2", "X")])]);
        let cards2 = seed(&mut c, "fr", &read);
        let knife2 = cards2.iter().find(|k| k.name == "Couteau").expect("knife");
        assert_eq!(knife2.id, knife.id, "same card");
        assert_eq!(knife2.macro_.as_ref().and_then(|m| m.keystroke.as_ref()).unwrap().code, 0x21);
        assert!(cards2.iter().any(|k| k.name == "Tir secondaire" && k.category == "Armes"));
        assert_eq!(c.app("cs").unwrap().commands.len(), 2);
        assert_eq!(c.cards.len(), 2, "the other cards were removed");

        // A game no catalogue lists, Unreal bindings.
        c.upsert_app(Application { application_id: "ue".into(), name: "Some Game".into(), ..Default::default() });
        let ue = HashMap::from([("ue".to_owned(), vec![Bind { command: "OpenMap".into(), key: "M".into(), engine: Engine::Unreal }])]);
        let cards3 = seed(&mut c, "en", &ue);
        let map = cards3.iter().find(|k| k.application_id == "ue").unwrap();
        assert_eq!((map.name.as_str(), map.category.as_str()), ("Open Map", "Other"));
        assert_eq!(steam_id(c.app("cs").unwrap()).as_deref(), Some("730"));
    }
}
