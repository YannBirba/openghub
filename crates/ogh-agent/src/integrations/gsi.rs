//! F-INT-05: Counter-Strike 2 / CS:GO Game State Integration (Valve's
//! public mechanism): the game POSTs its state as JSON to the `uri` of
//! every `gamestate_integration_*.cfg` file of its `cfg` folder. G HUB's
//! applet (`applet_csgo\CS_GO_Arx_Applet.exe`) installs such a file (617
//! files of its manifest are in the CS:GO folder, docs/evidence); Open G
//! HUB writes its own ([`cfg_file`]) and listens with a small HTTP server
//! on `127.0.0.1` only, while the integration is enabled and installed.
//!
//! Read fields: `player.activity` (`playing`, `menu`, `textinput`),
//! `player.team` (`T`, `CT`), `player.state.{health, flashed}`, the active
//! weapon's `ammo_clip` / `ammo_clip_max` (`player.weapons.weapon_N.state
//! == "active"`), `round.{phase, bomb, win_team}`, `auth.token` (checked:
//! another program cannot drive the lighting).
//!
//! HYPOTHESES (not public, not implemented): Dota 2 posts the same way
//! (`game/dota/cfg/gamestate_integration/`, G HUB's applet
//! `Dota2ArxApplet.exe`, options `colors/{dire, radiant, cooldown}`,
//! `misc/{show_health, smooth_health…}`); Assetto Corsa's applet
//! (`AssettoCorsaArxApplet.exe`) reads the game's shared memory, whose
//! layout is not documented by the publisher.

use std::borrow::Cow;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Weak;
use std::time::Duration;

use serde::de::{Deserializer, IgnoredAny, MapAccess, Visitor};
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// Default port of the local server (next to the agent's 9110).
pub(crate) const DEFAULT_PORT: u16 = 9120;
/// Name of the file written in the game's `cfg` folder.
pub(crate) const CFG_NAME: &str = "gamestate_integration_openghub.cfg";
/// Seconds between two posts while nothing changes (`heartbeat`).
pub(crate) const HEARTBEAT_S: u32 = 5;
/// Largest body read (CS2 posts a few KiB with the fields asked).
const MAX_BODY: usize = 256 * 1024;
/// Largest request head.
const MAX_HEAD: usize = 8 * 1024;
/// A connection without a request for this long is closed.
const IDLE: Duration = Duration::from_secs(30);

/// A team.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Team {
    #[default]
    None,
    T,
    Ct,
}

impl Team {
    fn of(s: &str) -> Self {
        match s {
            "T" => Self::T,
            "CT" => Self::Ct,
            _ => Self::None,
        }
    }
}

/// State of the round's bomb.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Bomb {
    #[default]
    None,
    Planted,
    Exploded,
    Defused,
}

/// What the lighting shows of a post (copied, nothing allocated).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct CsState {
    /// In a match (not in the menus).
    pub playing: bool,
    /// Typing in the chat.
    pub chat: bool,
    pub team: Team,
    /// 0–100.
    pub health: u8,
    /// 0–255 (blinded by a flashbang).
    pub flashed: u8,
    /// `(ammo_clip, ammo_clip_max)` of the active weapon, if it has one.
    pub ammo: Option<(u16, u16)>,
    pub bomb: Bomb,
    /// Winner of the round, while it is over.
    pub winner: Team,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Post<'a> {
    #[serde(borrow)]
    player: Option<Player<'a>>,
    #[serde(borrow)]
    round: Option<Round<'a>>,
    #[serde(borrow)]
    auth: Option<Auth<'a>>,
    map: Option<IgnoredAny>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Auth<'a> {
    #[serde(borrow)]
    token: Cow<'a, str>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Player<'a> {
    #[serde(borrow)]
    activity: Cow<'a, str>,
    #[serde(borrow)]
    team: Cow<'a, str>,
    state: Option<PlayerState>,
    weapons: ActiveWeapon,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct PlayerState {
    health: u32,
    flashed: u32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Round<'a> {
    #[serde(borrow)]
    phase: Cow<'a, str>,
    #[serde(borrow)]
    bomb: Cow<'a, str>,
    #[serde(borrow)]
    win_team: Cow<'a, str>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Weapon<'a> {
    #[serde(borrow)]
    state: Cow<'a, str>,
    ammo_clip: Option<u32>,
    ammo_clip_max: Option<u32>,
}

/// The active weapon's clip, found while reading `weapons` (no map kept).
#[derive(Default)]
struct ActiveWeapon(Option<(u16, u16)>);

impl<'de> Deserialize<'de> for ActiveWeapon {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = ActiveWeapon;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a map of weapons")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<ActiveWeapon, A::Error> {
                let mut out = None;
                while let Some((_, w)) = map.next_entry::<IgnoredAny, Weapon<'de>>()? {
                    if w.state == "active" {
                        if let (Some(c), Some(m)) = (w.ammo_clip, w.ammo_clip_max) {
                            out = Some((clamp16(c), clamp16(m)));
                        }
                    }
                }
                Ok(ActiveWeapon(out))
            }
        }
        d.deserialize_map(V)
    }
}

fn clamp16(v: u32) -> u16 {
    u16::try_from(v).unwrap_or(u16::MAX)
}

/// Why a post is refused.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// Not JSON of the expected shape.
    Malformed,
    /// `auth.token` is not ours.
    Token,
}

/// The state of post `body`, checked against `token`.
pub(crate) fn parse(body: &[u8], token: &str) -> Result<CsState, Refused> {
    let post: Post = serde_json::from_slice(body).map_err(|_| Refused::Malformed)?;
    if post.auth.as_ref().map(|a| a.token.as_ref()) != Some(token) {
        return Err(Refused::Token);
    }
    let mut s = CsState::default();
    if let Some(p) = &post.player {
        // HYPOTHESIS: a post without the map is the main menu.
        s.playing = post.map.is_some() && p.activity != "menu";
        s.chat = p.activity == "textinput";
        s.team = Team::of(&p.team);
        if let Some(st) = &p.state {
            s.health = st.health.min(100) as u8;
            s.flashed = st.flashed.min(255) as u8;
        }
        s.ammo = p.weapons.0;
    }
    if let Some(r) = &post.round {
        s.bomb = match r.bomb.as_ref() {
            "planted" => Bomb::Planted,
            "exploded" => Bomb::Exploded,
            "defused" => Bomb::Defused,
            _ => Bomb::None,
        };
        if r.phase == "over" {
            s.winner = Team::of(&r.win_team);
        }
    }
    Ok(s)
}

/// The `gamestate_integration_*.cfg` file posting to `port` with `token`.
pub(crate) fn cfg_file(port: u16, token: &str) -> String {
    format!(
        "\"Open G HUB\"\n{{\n \"uri\" \"http://127.0.0.1:{port}/\"\n \"timeout\" \"1.1\"\n \"buffer\" \"0.1\"\n \"throttle\" \"0.1\"\n \"heartbeat\" \"{HEARTBEAT_S}.0\"\n \"auth\"\n {{\n  \"token\" \"{token}\"\n }}\n \"data\"\n {{\n  \"provider\" \"1\"\n  \"map\" \"1\"\n  \"round\" \"1\"\n  \"player_id\" \"1\"\n  \"player_state\" \"1\"\n  \"player_weapons\" \"1\"\n }}\n}}\n"
    )
}

// ------------------------------------------------------------------ Steam

/// Steam's app folder of CS2 (and of CS:GO before it).
const CS_DIR: &str = "Counter-Strike Global Offensive";

/// Library folders listed in Steam's `libraryfolders.vdf` (`"path" "…"`
/// lines; `\\` unescaped).
pub(crate) fn library_paths(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|l| {
            let mut quoted = l.split('"').skip(1).step_by(2);
            (quoted.next()? == "path").then(|| PathBuf::from(quoted.next().unwrap_or_default().replace("\\\\", "\\")))
        })
        .filter(|p| !p.as_os_str().is_empty())
        .collect()
}

/// The `cfg` folder of the game installed under `game` (the folder
/// `Counter-Strike Global Offensive`, or a folder chosen by the user):
/// CS2's `game/csgo/cfg`, else CS:GO's `csgo/cfg`, else `game` itself when
/// it is a `cfg` folder.
pub(crate) fn cfg_dir_in(game: &Path) -> Option<PathBuf> {
    [game.join("game").join("csgo").join("cfg"), game.join("csgo").join("cfg")]
        .into_iter()
        .find(|p| p.is_dir())
        .or_else(|| (game.file_name().is_some_and(|n| n == "cfg") && game.is_dir()).then(|| game.to_path_buf()))
}

/// The game's `cfg` folder in the Steam installs `roots`.
pub(crate) fn find_cfg_dir(roots: &[PathBuf]) -> Option<PathBuf> {
    for root in roots {
        let mut libraries = vec![root.clone()];
        if let Ok(vdf) = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
            libraries.extend(library_paths(&vdf));
        }
        for lib in libraries {
            if let Some(dir) = cfg_dir_in(&lib.join("steamapps").join("common").join(CS_DIR)) {
                return Some(dir);
            }
        }
    }
    None
}

/// Where Steam is installed on this machine (existing folders).
pub(crate) fn steam_roots() -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(windows)]
    if let Some(p) = registry_steam_path() {
        out.push(p);
    }
    #[cfg(windows)]
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(p) = std::env::var_os(var) {
            out.push(PathBuf::from(p).join("Steam"));
        }
    }
    #[cfg(not(windows))]
    if let Some(home) = dirs::home_dir() {
        for rel in [".steam/steam", ".local/share/Steam", ".var/app/com.valvesoftware.Steam/.local/share/Steam", "snap/steam/common/.local/share/Steam"] {
            out.push(home.join(rel));
        }
    }
    out.retain(|p| p.is_dir());
    out.dedup();
    out
}

/// `HKCU\Software\Valve\Steam\SteamPath`.
#[cfg(windows)]
fn registry_steam_path() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (key, value) = (wide("Software\\Valve\\Steam"), wide("SteamPath"));
    let mut buf = [0u16; 520];
    let mut len = (buf.len() * 2) as u32;
    // SAFETY: valid NUL-terminated strings; `buf` holds `len` bytes.
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut len)
    };
    if r != 0 {
        return None;
    }
    let n = (len as usize / 2).saturating_sub(1).min(buf.len());
    Some(PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])))
}

// ----------------------------------------------------------------- server

/// Receives the posts of the game.
pub(crate) trait Sink: Send + Sync + 'static {
    /// A post was accepted.
    fn state(&self, s: CsState);
}

/// The running server.
pub(crate) struct Server {
    pub port: u16,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Listens on `127.0.0.1:port` and hands the accepted posts to `sink`.
pub(crate) async fn start<S: Sink>(port: u16, token: String, sink: Weak<S>) -> std::io::Result<Server> {
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let port = listener.local_addr()?.port();
    tracing::info!(port, "game state server listening");
    let token: std::sync::Arc<str> = token.into();
    let task = tokio::spawn(async move {
        loop {
            let tcp = match listener.accept().await {
                Ok((tcp, _)) => tcp,
                Err(e) => {
                    // Out of descriptors (EMFILE) and the like: back off
                    // instead of spinning on the failing accept.
                    tracing::debug!("game state accept failed: {e}");
                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                    continue;
                }
            };
            let (token, sink) = (token.clone(), sink.clone());
            tokio::spawn(async move {
                if let Err(e) = connection(tcp, &token, &sink).await {
                    tracing::debug!("game state connection ended: {e}");
                }
            });
        }
    });
    Ok(Server { port, task })
}

/// End of the head of a request in `buf`.
fn head_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4)
}

/// `Content-Length` of a request head.
pub(crate) fn content_length(head: &[u8]) -> Option<usize> {
    let head = std::str::from_utf8(head).ok()?;
    head.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case("content-length").then(|| v.trim().parse().ok())?
    })
}

/// Serves the requests of one connection (the game keeps it alive).
async fn connection<S: Sink>(mut tcp: TcpStream, token: &str, sink: &Weak<S>) -> std::io::Result<()> {
    let mut buf: Vec<u8> = Vec::with_capacity(4096);
    loop {
        // Head.
        let end = loop {
            if let Some(e) = head_end(&buf) {
                break e;
            }
            if buf.len() > MAX_HEAD {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
            if read_more(&mut tcp, &mut buf).await? == 0 {
                return Ok(());
            }
        };
        let is_post = buf.starts_with(b"POST ");
        let len = content_length(&buf[..end]).unwrap_or(0);
        if len > MAX_BODY {
            tcp.write_all(b"HTTP/1.1 413 Payload Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await?;
            return Ok(());
        }
        while buf.len() < end + len {
            if read_more(&mut tcp, &mut buf).await? == 0 {
                return Ok(());
            }
        }
        let status: &[u8] = if !is_post {
            b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\n\r\n"
        } else {
            match parse(&buf[end..end + len], token) {
                Ok(s) => {
                    let Some(sink) = sink.upgrade() else { return Ok(()) };
                    sink.state(s);
                    b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n"
                }
                Err(Refused::Token) => b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n",
                Err(Refused::Malformed) => b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n",
            }
        };
        tcp.write_all(status).await?;
        buf.drain(..end + len);
    }
}

async fn read_more(tcp: &mut TcpStream, buf: &mut Vec<u8>) -> std::io::Result<usize> {
    let mut chunk = [0u8; 4096];
    let n = tokio::time::timeout(IDLE, tcp.read(&mut chunk)).await.map_err(|_| std::io::Error::from(std::io::ErrorKind::TimedOut))??;
    buf.extend_from_slice(&chunk[..n]);
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::{cfg_dir_in, cfg_file, content_length, find_cfg_dir, library_paths, parse, start, Bomb, CsState, Refused, Sink, Team};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const POST: &str = r#"{
        "provider": {"name": "Counter-Strike: Global Offensive", "appid": 730, "version": 13987},
        "map": {"mode": "competitive", "name": "de_dust2", "phase": "live"},
        "round": {"phase": "live", "bomb": "planted"},
        "player": {"steamid": "76561197960265728", "name": "x", "team": "CT", "activity": "playing",
            "state": {"health": 42, "armor": 100, "helmet": true, "flashed": 128, "smoked": 0, "burning": 0, "money": 800},
            "weapons": {
                "weapon_0": {"name": "weapon_knife", "type": "Knife", "state": "holstered"},
                "weapon_1": {"name": "weapon_m4a1", "type": "Rifle", "ammo_clip": 7, "ammo_clip_max": 20, "ammo_reserve": 40, "state": "active"}
            }},
        "auth": {"token": "secret"}
    }"#;

    #[test]
    fn parses_cs_posts() {
        let s = parse(POST.as_bytes(), "secret").unwrap();
        assert_eq!(
            s,
            CsState {
                playing: true,
                chat: false,
                team: Team::Ct,
                health: 42,
                flashed: 128,
                ammo: Some((7, 20)),
                bomb: Bomb::Planted,
                winner: Team::None
            }
        );
        assert_eq!(parse(POST.as_bytes(), "other"), Err(Refused::Token));
        assert_eq!(parse(b"{nope", "secret"), Err(Refused::Malformed));
        let menu = parse(br#"{"player": {"activity": "menu"}, "auth": {"token": "t"}}"#, "t").unwrap();
        assert!(!menu.playing);
        let over = parse(
            br#"{"map": {}, "round": {"phase": "over", "win_team": "T", "bomb": "exploded"}, "player": {"activity": "textinput", "team": "T"}, "auth": {"token": "t"}}"#,
            "t",
        )
        .unwrap();
        assert_eq!((over.winner, over.bomb, over.chat, over.ammo), (Team::T, Bomb::Exploded, true, None));
    }

    #[test]
    fn cfg_and_steam_paths() {
        let cfg = cfg_file(9120, "abc");
        assert!(cfg.contains("\"uri\" \"http://127.0.0.1:9120/\""));
        assert!(cfg.contains("\"token\" \"abc\""));
        assert!(cfg.contains("\"player_weapons\" \"1\""));
        assert_eq!(cfg.matches('{').count(), cfg.matches('}').count());

        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"/mnt/games/SteamLibrary\"\n\t}\n}\n";
        assert_eq!(
            library_paths(vdf),
            [PathBuf::from("C:\\Program Files (x86)\\Steam"), PathBuf::from("/mnt/games/SteamLibrary")]
        );

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Steam");
        let lib = tmp.path().join("Library");
        let game = lib.join("steamapps/common/Counter-Strike Global Offensive");
        std::fs::create_dir_all(game.join("game/csgo/cfg")).unwrap();
        std::fs::create_dir_all(root.join("steamapps")).unwrap();
        assert_eq!(find_cfg_dir(std::slice::from_ref(&root)), None);
        let vdf = format!("\"libraryfolders\"\n{{\n \"1\"\n {{\n  \"path\" \"{}\"\n }}\n}}\n", lib.display().to_string().replace('\\', "\\\\"));
        std::fs::write(root.join("steamapps/libraryfolders.vdf"), vdf).unwrap();
        assert_eq!(find_cfg_dir(&[root]), Some(game.join("game/csgo/cfg")));
        // A folder chosen by the user: the game, or its cfg folder.
        assert_eq!(cfg_dir_in(&game), Some(game.join("game/csgo/cfg")));
        assert_eq!(cfg_dir_in(&game.join("game/csgo/cfg")), Some(game.join("game/csgo/cfg")));
        assert_eq!(cfg_dir_in(tmp.path()), None);
    }

    #[test]
    fn request_heads() {
        assert_eq!(content_length(b"POST / HTTP/1.1\r\nHost: x\r\ncontent-length: 12\r\n\r\n"), Some(12));
        assert_eq!(content_length(b"GET / HTTP/1.1\r\n\r\n"), None);
    }

    #[derive(Default)]
    struct Seen(Mutex<Vec<CsState>>);

    impl Sink for Seen {
        fn state(&self, s: CsState) {
            self.0.lock().unwrap().push(s);
        }
    }

    /// The server on an ephemeral port: keep-alive posts are answered and
    /// handed over, a wrong token is refused.
    #[tokio::test]
    async fn local_server() {
        let seen = Arc::new(Seen::default());
        let server = start(0, "secret".into(), Arc::downgrade(&seen)).await.unwrap();
        let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", server.port)).await.unwrap();
        let req = |body: &str| format!("POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        let bad = POST.replace("\"secret\"", "\"other\"");
        tcp.write_all(format!("{}{}", req(POST), req(&bad)).as_bytes()).await.unwrap();
        let mut got = Vec::new();
        let mut chunk = [0u8; 256];
        while got.windows(4).filter(|w| *w == b"\r\n\r\n").count() < 2 {
            let n = tcp.read(&mut chunk).await.unwrap();
            assert!(n > 0);
            got.extend_from_slice(&chunk[..n]);
        }
        let text = String::from_utf8(got).unwrap();
        assert!(text.starts_with("HTTP/1.1 200 OK"), "{text}");
        assert!(text.contains("HTTP/1.1 403"), "{text}");
        let states = seen.0.lock().unwrap().clone();
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].health, 42);
        let port = server.port;
        drop(server);
        tokio::task::yield_now().await;
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        assert!(tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_err(), "stopped with its handle");
    }
}
