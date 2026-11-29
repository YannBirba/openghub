//! Updates of Open G HUB itself (F-UPD-01, F-UPD-02, F-UPD-09).
//!
//! G HUB downloads from Logitech's servers. Open G HUB uses the releases of
//! its own repository (GitHub API, `releases`), as `docs/features.md` plans.
//! The flow follows G HUB's settings button: check → `UPDATE_AVAILABLE` →
//! download (`DOWNLOADING`, then `UNPACKING` while the file is verified) →
//! `READY_TO_INSTALL` → install. A release must carry a `SHA256SUMS` file
//! listing the package: a package whose digest is missing or differs is
//! refused.
//!
//! * Windows: the package is `OpenGHUB-setup.exe`. It stops Open G HUB,
//!   installs it for the user and starts it again (`crates/ogh-setup`).
//! * Linux: the package is `OpenGHUB-linux-x86_64.tar.gz`, whose
//!   `install-linux.sh` installs it under `~/.local/lib/open-g-hub`. Only
//!   such per-user installs update themselves; a system package (RPM)
//!   belongs to the package manager (`NOT_SUPPORTED`).
//! * macOS: the package is `OpenGHUB-macos-arm64.tar.gz` (Apple silicon) or
//!   `OpenGHUB-macos-x86_64.tar.gz` (Intel),
//!   whose `install-macos.sh` installs it under `~/Applications/OpenGHUB`;
//!   only such installs update themselves.
//!
//! Before installing, the agent sends `/updates/frontend_restart_incoming`
//! (F-UPD-09): the UI closes and is started again once the new version runs.
//!
//! F-UPD-02: channel `stable` (releases) or `beta` (pre-releases too), and a
//! check every 86 400 s (`periodic_check`, on by default), as G HUB.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Releases of the project (GitHub API).
pub(crate) const DEFAULT_FEED: &str = "https://api.github.com/repos/YannBirba/openghub/releases?per_page=30";
/// F-UPD-02: G HUB's periodic check interval.
pub(crate) const CHECK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(86_400);
/// Largest package accepted.
const MAX_PACKAGE: u64 = 512 * 1024 * 1024;
/// File of the release listing the packages' SHA-256 digests.
pub(crate) const SUMS: &str = "SHA256SUMS";

/// `updates.Status`: G HUB's members, plus what Open G HUB's settings show.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateStatus {
    /// `NO_UPDATES`, `CHECKING`, `UPDATE_AVAILABLE`, `DOWNLOADING`,
    /// `UNPACKING`, `READY_TO_INSTALL`, `INSTALLING`, `ERROR`, `NOT_SUPPORTED`.
    pub state: String,
    pub error_code: i64,
    pub error_message: String,
    pub retry_countdown: i64,
    /// Running version.
    pub current_version: String,
    /// Version found (empty when none).
    pub version: String,
    /// Its release notes (Markdown).
    pub notes: String,
    /// Download progress, 0–1.
    pub progress: f32,
}

impl Default for UpdateStatus {
    fn default() -> Self {
        Self {
            state: "NO_UPDATES".into(),
            error_code: 0,
            error_message: String::new(),
            retry_countdown: 0,
            current_version: env!("CARGO_PKG_VERSION").into(),
            version: String::new(),
            notes: String::new(),
            progress: 0.0,
        }
    }
}

/// One release of the feed.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Release {
    pub version: String,
    pub notes: String,
    pub prerelease: bool,
    /// Assets: file name → download URL.
    pub assets: Vec<(String, String)>,
}

/// What the agent knows of the update in progress.
#[derive(Debug, Default)]
pub(crate) struct Updates {
    pub status: UpdateStatus,
    pub release: Option<Release>,
    /// Verified package, ready to install.
    pub package: Option<PathBuf>,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    url: String,
}

/// Releases of a GitHub `releases` answer (drafts left out). With a token
/// (private repository), assets are fetched from their API URL.
pub(crate) fn parse_feed(json: &str, api_assets: bool) -> Result<Vec<Release>, String> {
    let list: Vec<GhRelease> = serde_json::from_str(json).map_err(|e| format!("unreadable release list: {e}"))?;
    Ok(list
        .into_iter()
        .filter(|r| !r.draft)
        .map(|r| Release {
            version: r.tag_name.trim_start_matches('v').to_owned(),
            notes: r.body.unwrap_or_default(),
            prerelease: r.prerelease,
            assets: r
                .assets
                .into_iter()
                .map(|a| {
                    let url = if api_assets && !a.url.is_empty() { a.url } else { a.browser_download_url };
                    (a.name, url)
                })
                .collect(),
        })
        .collect())
}

/// Version as comparable parts: `1.2.3` < `1.2.10`; a pre-release
/// (`1.3.0-beta.2`) comes before its release.
fn version_key(v: &str) -> (Vec<u64>, bool, Vec<u64>) {
    let (main, pre) = v.split_once('-').map_or((v, None), |(m, p)| (m, Some(p)));
    let nums = |s: &str| s.split('.').map(|p| p.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0)).collect();
    (nums(main), pre.is_none(), pre.map(nums).unwrap_or_default())
}

/// `true` when `candidate` is newer than `current`.
pub(crate) fn is_newer(candidate: &str, current: &str) -> bool {
    version_key(candidate) > version_key(current)
}

/// The newest release of `channel` newer than `current`.
pub(crate) fn pick(releases: &[Release], current: &str, channel: &str) -> Option<Release> {
    releases
        .iter()
        .filter(|r| channel == "beta" || !r.prerelease)
        .filter(|r| is_newer(&r.version, current))
        .max_by(|a, b| version_key(&a.version).cmp(&version_key(&b.version)))
        .cloned()
}

/// The package of this platform in a release.
pub(crate) fn package_name() -> Option<&'static str> {
    if cfg!(windows) {
        Some("OpenGHUB-setup.exe")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("OpenGHUB-linux-x86_64.tar.gz")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("OpenGHUB-macos-arm64.tar.gz")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some("OpenGHUB-macos-x86_64.tar.gz")
    } else {
        None
    }
}

/// The digest of `name` in a `SHA256SUMS` file (`<hex>  <name>` lines,
/// `*name` for binary mode).
pub(crate) fn digest_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (hex, file) = l.trim().split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name && hex.len() == 64).then(|| hex.to_ascii_lowercase())
    })
}

/// How this installation updates itself.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum InstallKind {
    /// Windows: run the downloaded installer.
    WindowsSetup,
    /// Per-user install in this folder (Linux `~/.local/lib/open-g-hub`,
    /// macOS `~/Applications/OpenGHUB`), updated by its install script.
    UserFolder(PathBuf),
    /// Not this way (reason for the UI).
    Unsupported(String),
}

/// The install kind of an agent running from `exe` (pure, for tests).
pub(crate) fn install_kind_of(exe: &Path, home: Option<&Path>) -> InstallKind {
    if cfg!(windows) {
        return InstallKind::WindowsSetup;
    }
    let dir = exe.parent().unwrap_or(Path::new(""));
    if cfg!(target_os = "macos") {
        return match home {
            Some(h) if dir == h.join("Applications/OpenGHUB") => InstallKind::UserFolder(dir.to_owned()),
            _ => InstallKind::Unsupported("not installed by install-macos.sh".into()),
        };
    }
    if !cfg!(target_os = "linux") {
        return InstallKind::Unsupported("no Open G HUB package for this system yet".into());
    }
    match home {
        Some(h) if dir == h.join(".local/lib/open-g-hub") => InstallKind::UserFolder(dir.to_owned()),
        _ if dir.starts_with("/usr") => {
            InstallKind::Unsupported("installed by the system package manager: update it there".into())
        }
        _ => InstallKind::Unsupported("development build: not installed by install-linux.sh".into()),
    }
}

/// The install kind of this agent.
pub(crate) fn install_kind() -> InstallKind {
    let exe = std::env::current_exe().ok().map(|p| std::fs::canonicalize(&p).unwrap_or(p));
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match exe {
        Some(e) => install_kind_of(&e, home.as_deref()),
        None => InstallKind::Unsupported("program path unknown".into()),
    }
}

/// HTTP agent with the project's user agent and, for a private
/// repository, its token.
fn get(url: &str, token: Option<&str>, accept: &str) -> Result<ureq::http::Response<ureq::Body>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(600)))
        .build()
        .into();
    let mut req = agent.get(url).header("User-Agent", "open-g-hub-updater").header("Accept", accept);
    if let Some(t) = token.filter(|t| !t.is_empty()) {
        req = req.header("Authorization", &format!("Bearer {t}"));
    }
    req.call().map_err(|e| match e {
        ureq::Error::StatusCode(404) => "release feed not found (private repository without a token?)".to_owned(),
        e => e.to_string(),
    })
}

/// Reads a URL (`file://` too, for tests) as text.
pub(crate) fn fetch_text(url: &str, token: Option<&str>) -> Result<String, String> {
    if let Some(p) = url.strip_prefix("file://") {
        return std::fs::read_to_string(p).map_err(|e| e.to_string());
    }
    let accept = if url.contains("/releases/assets/") { "application/octet-stream" } else { "application/vnd.github+json" };
    get(url, token, accept)?.into_body().with_config().limit(16 * 1024 * 1024).read_to_string().map_err(|e| e.to_string())
}

/// Downloads `url` into `dest`, reporting progress (0–1); returns the
/// SHA-256 of what was written (lower-case hex).
pub(crate) fn download(url: &str, token: Option<&str>, dest: &Path, progress: &dyn Fn(f32)) -> Result<String, String> {
    use sha2::Digest;
    use std::io::{Read, Write};
    let (mut reader, total): (Box<dyn Read>, Option<u64>) = if let Some(p) = url.strip_prefix("file://") {
        let f = std::fs::File::open(p).map_err(|e| e.to_string())?;
        let len = f.metadata().ok().map(|m| m.len());
        (Box::new(f), len)
    } else {
        let resp = get(url, token, "application/octet-stream")?;
        let len = resp.body().content_length();
        (Box::new(resp.into_body().into_with_config().limit(MAX_PACKAGE).reader()), len)
    };
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let part = dest.with_extension("part");
    let mut out = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut hash = sha2::Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        done += n as u64;
        if done > MAX_PACKAGE {
            return Err("package too large".into());
        }
        hash.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        if let Some(t) = total.filter(|t| *t > 0) {
            progress((done as f32 / t as f32).min(1.0));
        }
    }
    out.sync_all().map_err(|e| e.to_string())?;
    drop(out);
    std::fs::rename(&part, dest).map_err(|e| e.to_string())?;
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Folder of downloaded packages.
pub(crate) fn download_dir() -> PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
    };
    base.unwrap_or_else(std::env::temp_dir).join("OpenGHUB").join("updates")
}

/// Starts the installation of `package`, detached from the agent (which the
/// installer stops). `ui` restarts the UI afterwards (F-UPD-09).
pub(crate) fn start_install(kind: &InstallKind, package: &Path, ui: bool) -> Result<(), String> {
    match kind {
        InstallKind::Unsupported(why) => Err(why.clone()),
        InstallKind::WindowsSetup => {
            // Not silent: the installer starts Open G HUB again at the end.
            std::process::Command::new(package).spawn().map(|_| ()).map_err(|e| e.to_string())
        }
        InstallKind::UserFolder(lib) => {
            let work = package.with_extension("d");
            let _ = std::fs::remove_dir_all(&work);
            std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
            let ok = std::process::Command::new("tar")
                .arg("-xzf")
                .arg(package)
                .arg("-C")
                .arg(&work)
                .status()
                .map_err(|e| format!("tar: {e}"))?
                .success();
            let (folder, name) = if cfg!(target_os = "macos") {
                ("OpenGHUB-macos", "install-macos.sh")
            } else {
                ("OpenGHUB-linux", "install-linux.sh")
            };
            let script = work.join(folder).join(name);
            if !ok || !script.is_file() {
                return Err(format!("the package has no {name}"));
            }
            // install-linux.sh stops this agent; the new one (and the UI, if
            // it was open) start once it has finished.
            let relaunch = format!(
                "\"$1\" >/dev/null 2>&1 || exit 1; sleep 1; \"$2/ogh-agent\" >/dev/null 2>&1 & {}",
                if ui { "sleep 2; \"$2/ogh-ui\" >/dev/null 2>&1 &" } else { "" }
            );
            let mut cmd = std::process::Command::new("sh");
            cmd.arg("-c").arg(relaunch).arg("sh").arg(&script).arg(lib);
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                cmd.process_group(0);
            }
            cmd.stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
    }
}

/// `true` when an Open G HUB window of this user runs (Linux: `/proc`).
pub(crate) fn ui_running() -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        let uid = std::fs::metadata("/proc/self").map(|m| m.uid()).ok();
        return std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|e| {
            std::fs::read_to_string(e.path().join("comm")).is_ok_and(|c| c.trim() == "ogh-ui")
                && std::fs::metadata(e.path()).map(|m| m.uid()).ok() == uid
        });
    }
    #[allow(unreachable_code)]
    false
}

// ── agent side ──────────────────────────────────────────────────────────

use crate::agent::Inner;
use crate::error::{ApiError, ApiResult};
use ogh_protocol::{AnyPayload, TypeUrl};

/// Setting keys: G HUB's `updates.Channel` and `updates.PeriodicCheck`,
/// served by `crate::compat` (`/updates/channel`, `/updates/periodic_check`).
pub(crate) const CHANNEL: &str = "updates/channel";
pub(crate) const PERIODIC: &str = "updates/periodic_check";

/// F-UPD-02: default `updates.PeriodicCheck`.
pub(crate) fn periodic_default() -> serde_json::Value {
    serde_json::json!({"checkPeriodically": true, "intervalInSeconds": CHECK_INTERVAL.as_secs(),
        "nextCheckDueDate": "", "downloadAutomatically": true, "nextCheckDueTimestamp": "0"})
}
/// Access token for a private repository (`OGH_UPDATE_TOKEN` otherwise).
pub(crate) const TOKEN: &str = "updates_token";
/// Broadcast paths.
pub(crate) const PATH_STATUS: &str = "/updates/status";
pub(crate) const PATH_RESTART: &str = "/updates/frontend_restart_incoming";

fn status_url() -> TypeUrl {
    TypeUrl::logi("updates", "Status")
}



impl Inner {
    fn update_status(&self) -> UpdateStatus {
        crate::db::lock(&self.updates).status.clone()
    }

    /// Changes the status and broadcasts it.
    fn set_update_status(&self, f: impl FnOnce(&mut UpdateStatus)) {
        let s = {
            let mut u = crate::db::lock(&self.updates);
            f(&mut u.status);
            u.status.clone()
        };
        self.publish(PATH_STATUS, status_url(), &s);
    }

    fn update_error(&self, message: String) {
        tracing::warn!("update: {message}");
        self.set_update_status(|s| {
            s.state = "ERROR".into();
            s.error_code = 1;
            s.error_message = message;
            s.progress = 0.0;
        });
    }

    fn update_token(&self) -> Option<String> {
        self.db
            .read(|c| c.setting::<String>(TOKEN))
            .filter(|t| !t.is_empty())
            .or_else(|| std::env::var("OGH_UPDATE_TOKEN").ok().filter(|t| !t.is_empty()))
    }

    /// `stable`, or `beta` (pre-releases too).
    pub(crate) fn update_channel(&self) -> String {
        let name = self.db.read(|c| c.settings.get(CHANNEL).and_then(|v| v["name"].as_str().map(str::to_owned)));
        if name.as_deref() == Some("beta") { "beta".into() } else { "stable".into() }
    }

    /// `updates.PeriodicCheck` member (stored, else the default).
    fn periodic(&self, member: &str) -> serde_json::Value {
        self.db
            .read(|c| c.settings.get(PERIODIC).map(|v| v[member].clone()))
            .filter(|v| !v.is_null())
            .unwrap_or_else(|| periodic_default()[member].clone())
    }

    /// F-UPD-01: looks for a newer release.
    pub(crate) async fn update_check(&self) -> UpdateStatus {
        if matches!(self.update_status().state.as_str(), "DOWNLOADING" | "UNPACKING" | "INSTALLING") {
            return self.update_status();
        }
        self.set_update_status(|s| {
            s.state = "CHECKING".into();
            s.error_code = 0;
            s.error_message.clear();
        });
        let (feed, token, channel) = (self.update_feed.clone(), self.update_token(), self.update_channel());
        let found = tokio::task::spawn_blocking(move || {
            let releases = parse_feed(&fetch_text(&feed, token.as_deref())?, token.is_some())?;
            Ok::<_, String>(pick(&releases, env!("CARGO_PKG_VERSION"), &channel))
        })
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);
        match found {
            Err(e) => self.update_error(e),
            Ok(None) => {
                crate::db::lock(&self.updates).release = None;
                self.set_update_status(|s| {
                    s.state = "NO_UPDATES".into();
                    s.version.clear();
                    s.notes.clear();
                });
            }
            Ok(Some(r)) => {
                let supported = match install_kind() {
                    InstallKind::Unsupported(why) => Err(why),
                    _ if package_name().is_none_or(|p| !r.assets.iter().any(|(n, _)| n == p)) => {
                        Err("this release has no package for this system".into())
                    }
                    _ if !r.assets.iter().any(|(n, _)| n == SUMS) => Err(format!("this release has no {SUMS}")),
                    _ => Ok(()),
                };
                tracing::info!(version = r.version, ?supported, "update available");
                let (version, notes) = (r.version.clone(), r.notes.clone());
                crate::db::lock(&self.updates).release = Some(r);
                self.set_update_status(|s| {
                    s.version = version;
                    s.notes = notes;
                    s.progress = 0.0;
                    match supported {
                        Ok(()) => s.state = "UPDATE_AVAILABLE".into(),
                        Err(why) => {
                            s.state = "NOT_SUPPORTED".into();
                            s.error_message = why;
                        }
                    }
                });
            }
        }
        self.update_status()
    }

    /// F-UPD-01: downloads the package and checks its digest.
    pub(crate) async fn update_download(&self) -> ApiResult<UpdateStatus> {
        let release = crate::db::lock(&self.updates).release.clone();
        let Some(release) = release.filter(|_| self.update_status().state == "UPDATE_AVAILABLE") else {
            return Err(ApiError::invalid_arg("no update to download"));
        };
        let name = package_name().ok_or_else(|| ApiError::invalid_arg("no package for this system"))?;
        let asset = |n: &str| release.assets.iter().find(|(a, _)| a == n).map(|(_, u)| u.clone());
        let (Some(url), Some(sums_url)) = (asset(name), asset(SUMS)) else {
            return Err(ApiError::invalid_arg("package or SHA256SUMS missing"));
        };
        self.set_update_status(|s| {
            s.state = "DOWNLOADING".into();
            s.progress = 0.0;
        });
        let token = self.update_token();
        let dest = download_dir().join(&release.version).join(name);
        // Progress (0–1), then -1 once the file is being verified.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<f32>();
        let job = tokio::task::spawn_blocking(move || {
            let sums = fetch_text(&sums_url, token.as_deref())?;
            let expected = digest_for(&sums, name).ok_or_else(|| format!("{name} is not listed in {SUMS}"))?;
            let last = std::sync::Mutex::new(0.0f32);
            let digest = download(&url, token.as_deref(), &dest, &|p| {
                let mut l = last.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if p - *l >= 0.01 || p >= 1.0 {
                    *l = p;
                    let _ = tx.send(p);
                }
            })?;
            let _ = tx.send(-1.0);
            if digest != expected {
                let _ = std::fs::remove_file(&dest);
                return Err(format!("{name}: SHA-256 differs from {SUMS}, package refused"));
            }
            Ok(dest)
        });
        while let Some(p) = rx.recv().await {
            if p < 0.0 {
                self.set_update_status(|s| s.state = "UNPACKING".into());
            } else {
                self.set_update_status(|s| s.progress = p);
            }
        }
        match job.await.map_err(|e| e.to_string()).and_then(|r| r) {
            Ok(path) => {
                tracing::info!(path = %path.display(), "update downloaded and verified");
                crate::db::lock(&self.updates).package = Some(path);
                self.set_update_status(|s| {
                    s.state = "READY_TO_INSTALL".into();
                    s.progress = 1.0;
                });
            }
            Err(e) => self.update_error(e),
        }
        Ok(self.update_status())
    }

    /// F-UPD-01 / F-UPD-09: tells the UI to close, then hands over to the
    /// installer (which stops this agent).
    pub(crate) async fn update_install(&self) -> ApiResult<UpdateStatus> {
        let package = crate::db::lock(&self.updates).package.clone();
        let Some(package) = package.filter(|_| self.update_status().state == "READY_TO_INSTALL") else {
            return Err(ApiError::invalid_arg("no downloaded update"));
        };
        let kind = install_kind();
        let ui = ui_running();
        self.set_update_status(|s| s.state = "INSTALLING".into());
        self.publish(PATH_RESTART, TypeUrl::logi("updates", "FrontendRestartIncoming"), &serde_json::json!({}));
        // The UI gets the message before the installer stops everything.
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        match tokio::task::spawn_blocking(move || start_install(&kind, &package, ui)).await {
            Ok(Ok(())) => tracing::info!("update: installer started"),
            Ok(Err(e)) => self.update_error(e),
            Err(e) => self.update_error(e.to_string()),
        }
        Ok(self.update_status())
    }

    /// `/updates/*` routes of F-UPD-01/02.
    pub(crate) async fn updates_route(&self, path: &str) -> ApiResult<Option<AnyPayload>> {
        let pack = |v: &UpdateStatus| crate::api::pack(status_url(), v);
        match path {
            "/updates/status" => pack(&self.update_status()),
            "/updates/check_now" => pack(&self.update_check().await),
            "/updates/download" => pack(&self.update_download().await?),
            "/updates/install" | "/updates/restart_now" => pack(&self.update_install().await?),
            _ => Err(ApiError::no_such_path()),
        }
    }
}

/// F-UPD-02: checks a minute after start, then every `intervalInSeconds`
/// (86 400 by default) while `checkPeriodically` is on; with
/// `downloadAutomatically`, a found update is downloaded (never installed
/// without the user).
pub(crate) fn spawn_periodic(inner: std::sync::Arc<Inner>) {
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        loop {
            if inner.periodic("checkPeriodically").as_bool().unwrap_or(true)
                && inner.update_check().await.state == "UPDATE_AVAILABLE"
                && inner.periodic("downloadAutomatically").as_bool().unwrap_or(true)
            {
                let _ = inner.update_download().await;
            }
            let secs = inner.periodic("intervalInSeconds").as_u64().filter(|s| *s >= 3600).unwrap_or(CHECK_INTERVAL.as_secs());
            tokio::time::sleep(std::time::Duration::from_secs(secs)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare() {
        assert!(is_newer("0.2.1", "0.2.0"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(is_newer("0.3.0", "0.3.0-beta.2"));
        assert!(is_newer("0.3.0-beta.10", "0.3.0-beta.2"));
        assert!(!is_newer("0.3.0-beta.1", "0.3.0"));
    }

    #[test]
    fn feed_and_channel() {
        let json = r#"[
          {"tag_name": "v0.4.0-beta.1", "prerelease": true, "body": "beta", "assets": []},
          {"tag_name": "v0.3.0", "body": "notes", "assets": [
            {"name": "OpenGHUB-linux-x86_64.tar.gz", "browser_download_url": "https://x/l.tgz", "url": "https://api/1"},
            {"name": "SHA256SUMS", "browser_download_url": "https://x/s", "url": "https://api/2"}]},
          {"tag_name": "v0.5.0", "draft": true, "assets": []},
          {"tag_name": "v0.1.0", "assets": []}]"#;
        let r = parse_feed(json, false).unwrap();
        assert_eq!(r.len(), 3, "draft left out");
        let stable = pick(&r, "0.2.0", "stable").unwrap();
        assert_eq!((stable.version.as_str(), stable.notes.as_str()), ("0.3.0", "notes"));
        assert_eq!(stable.assets[0].1, "https://x/l.tgz");
        assert_eq!(pick(&r, "0.2.0", "beta").unwrap().version, "0.4.0-beta.1");
        assert_eq!(pick(&r, "0.3.0", "stable"), None);
        assert_eq!(parse_feed(json, true).unwrap()[1].assets[0].1, "https://api/1", "private: API asset URL");
    }

    #[test]
    fn beta_channel_takes_the_newest() {
        let json = r#"[{"tag_name": "v99.0.0-beta.1", "prerelease": true, "body": "beta", "assets": []},
            {"tag_name": "v98.1.0", "body": "n", "assets": []}, {"tag_name": "v0.0.1", "assets": []}]"#;
        let r = parse_feed(json, false).unwrap();
        assert_eq!(pick(&r, "0.2.0", "beta").map(|r| r.version), Some("99.0.0-beta.1".into()));
    }

    #[test]
    fn digests() {
        let h = "a".repeat(64);
        let sums = format!("{h}  OpenGHUB-linux-x86_64.tar.gz\n{}  *OpenGHUB-setup.exe\n", "B".repeat(64));
        assert_eq!(digest_for(&sums, "OpenGHUB-linux-x86_64.tar.gz"), Some(h));
        assert_eq!(digest_for(&sums, "OpenGHUB-setup.exe"), Some("b".repeat(64)));
        assert_eq!(digest_for(&sums, "other"), None);
        assert_eq!(digest_for("short  OpenGHUB-setup.exe", "OpenGHUB-setup.exe"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn install_kinds() {
        let home = Path::new("/home/u");
        assert_eq!(
            install_kind_of(Path::new("/home/u/.local/lib/open-g-hub/ogh-agent"), Some(home)),
            InstallKind::UserFolder(PathBuf::from("/home/u/.local/lib/open-g-hub"))
        );
        assert!(matches!(install_kind_of(Path::new("/usr/bin/ogh-agent"), Some(home)), InstallKind::Unsupported(_)));
        assert!(matches!(install_kind_of(Path::new("/src/target/release/ogh-agent"), Some(home)), InstallKind::Unsupported(_)));
    }

    #[test]
    fn download_hashes_what_it_writes() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("p.bin");
        std::fs::write(&src, b"abc").unwrap();
        let dest = dir.path().join("out/p.bin");
        let seen = std::sync::Mutex::new(0.0f32);
        let digest = download(&format!("file://{}", src.display()), None, &dest, &|p| *seen.lock().unwrap() = p).unwrap();
        assert_eq!(digest, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(std::fs::read(&dest).unwrap(), b"abc");
        assert_eq!(*seen.lock().unwrap(), 1.0);
    }
}
