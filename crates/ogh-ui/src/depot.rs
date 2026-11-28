//! Official device images and posters, read lazily at runtime.
//!
//! Resolution order for every resource (`pipeline://<depot>/<path>`, model
//! images, thumbnails, posters):
//! 1. `OGH_ASSETS_DIR`, else `assets/ghub` next to the executable, else the
//!    source tree's `assets/ghub` — a copy with the depots' own layout
//!    (`<depot>/<path>`, encrypted files left out);
//! 2. the local G HUB installation's depots;
//! 3. nothing: the UI keeps its own vector art.
//!
//! Layout (G HUB 2025.3, verified on Windows):
//! * `<LGHUB>/current.json` → `buildId`; depots in `<LGHUB>/depots/<buildId>/`.
//! * a device depot (`g502_hero/`) has `manifest.json` →
//!   `devices[{modelId, resources[{key: device_image|device_side|image_metadata, src}]}]`
//!   and `metadata.json` → `images[{key, origin{width,height},
//!   assignments[{slotId, marker{x,y}, label{x,y}}], zones[...]}]`;
//! * home thumbnails: `core_assets/thumbnails/<model>.(png|webp)`, also
//!   referenced as `pipeline://core_assets/thumbnails/<file>`;
//! * game posters: `core_apps/images/<slug>_poster.jpg` (G HUB serves them
//!   as `http://127.0.0.1:9180/core_apps/images/<file>`).
//!
//! Some resources are encrypted (header `21 05 21 20`); they are skipped.
//! Images are decoded and downscaled in the background and cached at the
//! requested size only, so home cards never hold full-resolution pixels.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use gpui_kit::RenderImage;
use serde::Deserialize;

/// Magic of G HUB's encrypted depot files.
const ENCRYPTED_MAGIC: [u8; 4] = [0x21, 0x05, 0x21, 0x20];

/// Depot roots in priority order (bundled copy first, then G HUB).
pub fn roots() -> &'static [PathBuf] {
    static ROOTS: OnceLock<Vec<PathBuf>> = OnceLock::new();
    ROOTS.get_or_init(|| {
        let mut out = Vec::new();
        let bundled = std::env::var_os("OGH_ASSETS_DIR")
            .map(PathBuf::from)
            .into_iter()
            .chain(std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).into_iter().flat_map(
                // Next to the binary (Windows, Linux tarball), then the
                // RPM's /usr/share/open-g-hub (binary in /usr/bin).
                |d| [d.join("assets").join("ghub"), d.join("../share/open-g-hub/assets/ghub")],
            ))
            .chain(std::iter::once(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/ghub"))))
            .find(|d| d.is_dir());
        out.extend(bundled);
        out.extend(find_root());
        tracing::debug!(roots = ?out, "image depots");
        out
    })
}

/// First existing, readable (not encrypted) `<root>/<rel>`.
fn find_file(rel: &Path) -> Option<PathBuf> {
    roots().iter().map(|r| r.join(rel)).find(|p| p.is_file() && !is_encrypted(p))
}

fn lghub_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if cfg!(windows) {
        let pd = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| "C:\\ProgramData".into());
        out.push(pd.join("LGHUB"));
    }
    if cfg!(target_os = "linux") {
        // WSL: the Windows installation through the C: mount.
        out.push(PathBuf::from("/mnt/c/ProgramData/LGHUB"));
    }
    if cfg!(target_os = "macos") {
        // HYPOTHESIS: G HUB for macOS keeps its shared data (depots,
        // current.json) under /Users/Shared/LGHUB; not verified here.
        out.push(PathBuf::from("/Users/Shared/LGHUB"));
    }
    out
}

/// `OGH_GHUB_DEPOTS` may point at `depots/` or directly at `depots/<build>`.
fn find_root() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("OGH_GHUB_DEPOTS").map(PathBuf::from) {
        if dir.join("core_assets").is_dir() {
            return Some(dir);
        }
        return latest_build(&dir);
    }
    for lghub in lghub_candidates() {
        let depots = lghub.join("depots");
        if !depots.is_dir() {
            continue;
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Current {
            build_id: String,
        }
        let current = std::fs::read(lghub.join("current.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Current>(&b).ok())
            .map(|c| depots.join(c.build_id))
            .filter(|p| p.is_dir());
        if let Some(found) = current.or_else(|| latest_build(&depots)) {
            tracing::debug!(root = %found.display(), "G HUB depots found");
            return Some(found);
        }
    }
    None
}

fn latest_build(depots: &Path) -> Option<PathBuf> {
    std::fs::read_dir(depots)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().to_str()?.parse::<u64>().ok().map(|n| (n, e.path())))
        .max_by_key(|(n, _)| *n)
        .map(|(_, p)| p)
}

fn is_encrypted(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 4];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .map(|_| head == ENCRYPTED_MAGIC)
        .unwrap_or(true)
}

/// Resolves `pipeline://<depot>/<path>` to a file in the depots.
pub fn resolve_pipeline(url: &str) -> Option<PathBuf> {
    find_file(Path::new(url.strip_prefix("pipeline://")?))
}

// ── device images & metadata ─────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point2 {
    pub x: f32,
    pub y: f32,
}

/// A button on an image: marker on the device, label anchor (both in the
/// image's origin pixels; labels may lie outside the image).
#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub slot_id: String,
    pub marker: Point2,
    pub label: Point2,
}

/// A lighting zone rectangle in origin pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct ZoneRect {
    pub zone: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// One view of a device (front, side).
#[derive(Clone, Debug)]
pub struct View {
    pub path: PathBuf,
    pub width: f32,
    pub height: f32,
    pub markers: Vec<Marker>,
    pub zones: Vec<ZoneRect>,
}

/// Views available for a device model, front first.
#[derive(Clone, Debug, Default)]
pub struct DeviceViews {
    pub views: Vec<View>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Manifest {
    devices: Vec<ManifestDevice>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ManifestDevice {
    model_id: String,
    resources: Vec<Resource>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Resource {
    key: String,
    src: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Metadata {
    images: Vec<MetaImage>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct MetaImage {
    key: String,
    origin: Size,
    assignments: Vec<MetaAssignment>,
    zones: Vec<MetaZone>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Size {
    width: f32,
    height: f32,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct MetaAssignment {
    slot_id: String,
    marker: Xy,
    label: Xy,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Xy {
    x: f32,
    y: f32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct MetaZone {
    id: String,
    components: Vec<serde_json::Value>,
}

fn num(v: &serde_json::Value) -> f32 {
    v.as_f64()
        .map(|f| f as f32)
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0.0)
}

/// G HUB's default device image key (`sN = "device_image"` in the renderer).
pub const DEFAULT_IMAGE_KEY: &str = "device_image";

/// Parses a device depot (pure, for tests): manifest + metadata text.
/// `front_key` is the manifest resource shown as the front view (the
/// preferred image of F-HOM-12, else `device_image`); its metadata is the
/// one under its own key, else `device_image`'s (colour variants share the
/// geometry of the default image).
fn parse_views(
    model: &str,
    dir: &Path,
    manifest: &str,
    front_key: &str,
    read: impl Fn(&str) -> Option<String>,
) -> Option<DeviceViews> {
    let manifest: Manifest = serde_json::from_str(manifest).ok()?;
    let dev = manifest.devices.into_iter().find(|d| d.model_id == model)?;
    let src = |key: &str| dev.resources.iter().find(|r| r.key == key).map(|r| r.src.clone());
    let meta: Metadata = src("image_metadata")
        .and_then(|m| read(&m))
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let front = if src(front_key).is_some() { front_key } else { DEFAULT_IMAGE_KEY };
    let mut views = Vec::new();
    for (key, meta_key) in [(front, DEFAULT_IMAGE_KEY), ("device_side", "device_side")] {
        let Some(file) = src(key) else { continue };
        let path = dir.join(&file);
        let m = meta
            .images
            .iter()
            .find(|i| i.key == key)
            .or_else(|| meta.images.iter().find(|i| i.key == meta_key));
        let (width, height) = m.map(|m| (m.origin.width, m.origin.height)).unwrap_or((0.0, 0.0));
        let markers = m
            .map(|m| {
                m.assignments
                    .iter()
                    .map(|a| Marker {
                        slot_id: a.slot_id.clone(),
                        marker: Point2 { x: a.marker.x, y: a.marker.y },
                        label: Point2 { x: a.label.x, y: a.label.y },
                    })
                    .collect()
            })
            .unwrap_or_default();
        let zones = m
            .map(|m| {
                m.zones
                    .iter()
                    .flat_map(|z| {
                        z.components
                            .iter()
                            .filter_map(|c| c.get("renderings")?.as_array().cloned())
                            .flatten()
                            .filter_map(|r| {
                                let rect = r.get("rect")?;
                                Some(ZoneRect {
                                    zone: z.id.clone(),
                                    x: num(&rect["x"]),
                                    y: num(&rect["y"]),
                                    w: num(&rect["width"]),
                                    h: num(&rect["height"]),
                                })
                            })
                            .collect::<Vec<_>>()
                    })
                    .collect()
            })
            .unwrap_or_default();
        views.push(View { path, width, height, markers, zones });
    }
    Some(DeviceViews { views })
}

/// Index of model id → depot directory, built once from the manifests.
fn model_index() -> &'static HashMap<String, PathBuf> {
    static INDEX: OnceLock<HashMap<String, PathBuf>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut map = HashMap::new();
        for root in roots() {
        let Ok(entries) = std::fs::read_dir(root) else { continue };
        for e in entries.filter_map(Result::ok) {
            let dir = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("core") || name.starts_with("applet") || name.starts_with("driver") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(dir.join("manifest.json")) else { continue };
            if let Ok(m) = serde_json::from_str::<Manifest>(&text) {
                for d in m.devices {
                    map.entry(d.model_id).or_insert_with(|| dir.clone());
                }
            }
        }
        }
        map
    })
}

/// Device views for a model (blocking: call from a background task), the
/// front one being the `front_key` resource when the model has it (else
/// `device_image`). Views whose image is missing or encrypted are dropped.
pub fn device_views(model: &str, front_key: &str) -> Option<DeviceViews> {
    let dir = model_index().get(model)?;
    let manifest = std::fs::read_to_string(dir.join("manifest.json")).ok()?;
    let read = |f: &str| {
        let p = dir.join(f);
        (!is_encrypted(&p)).then(|| std::fs::read_to_string(p).ok()).flatten()
    };
    let usable = |v: &View| v.path.is_file() && !is_encrypted(&v.path) && v.width > 0.0;
    let mut views = parse_views(model, dir, &manifest, front_key, read)?;
    // An unreadable variant falls back to the default front image.
    if front_key != DEFAULT_IMAGE_KEY && views.views.first().is_some_and(|v| !usable(v)) {
        views = parse_views(model, dir, &manifest, DEFAULT_IMAGE_KEY, read)?;
    }
    views.views.retain(usable);
    (!views.views.is_empty()).then_some(views)
}

// ── image variants (F-HOM-12) ─────────────────────────────────────────────

/// One image variant (colour or special edition) of a device model.
/// G HUB lists them in the model's `splash` resource
/// (`splashScreen.colorSelection[{imageKey, thumbKey}]`, keys of manifest
/// resources) and stores the choice as the device's
/// `persistentData.preferredImage` (`SET_PREFERRED_DEVICE_IMAGE`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageVariant {
    pub image_key: String,
    pub thumb_key: String,
    /// Picker thumbnail (`thumb_key`'s file).
    pub thumb: PathBuf,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Splash {
    splash_screen: SplashScreen,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct SplashScreen {
    color_selection: Vec<ColorChoice>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ColorChoice {
    image_key: String,
    thumb_key: String,
}

/// Variants of a model (pure, for tests): the `splash` colour selection;
/// without one, the manifest's `device_image*` resources (default first),
/// each its own thumbnail. Fewer than two variants: nothing to choose.
fn parse_variants(model: &str, dir: &Path, manifest: &str, read: impl Fn(&str) -> Option<String>) -> Vec<ImageVariant> {
    let Ok(manifest) = serde_json::from_str::<Manifest>(manifest) else { return Vec::new() };
    let Some(dev) = manifest.devices.into_iter().find(|d| d.model_id == model) else { return Vec::new() };
    let src = |key: &str| dev.resources.iter().find(|r| r.key == key).map(|r| dir.join(&r.src));
    let splash: Splash = src("splash")
        .and_then(|p| read(&p.to_string_lossy()))
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let mut choices: Vec<(String, String)> = splash
        .splash_screen
        .color_selection
        .into_iter()
        .map(|c| {
            let thumb = if c.thumb_key.is_empty() { c.image_key.clone() } else { c.thumb_key };
            (c.image_key, thumb)
        })
        .collect();
    if choices.is_empty() {
        let mut keys: Vec<&str> = dev
            .resources
            .iter()
            .map(|r| r.key.as_str())
            .filter(|k| k.starts_with(DEFAULT_IMAGE_KEY))
            .collect();
        keys.sort_by_key(|k| (*k != DEFAULT_IMAGE_KEY, *k));
        choices = keys.into_iter().map(|k| (k.to_owned(), k.to_owned())).collect();
    }
    let out: Vec<ImageVariant> = choices
        .into_iter()
        .filter(|(image, _)| src(image).is_some())
        .filter_map(|(image_key, thumb_key)| {
            let thumb = src(&thumb_key).or_else(|| src(&image_key))?;
            Some(ImageVariant { image_key, thumb_key, thumb })
        })
        .collect();
    if out.len() < 2 { Vec::new() } else { out }
}

/// Prefix of a variant that is another model of the same depot (a colour
/// extension such as `streamcam_ext1`): `@<modelId>`.
pub const MODEL_VARIANT_PREFIX: char = '@';

/// The model a preferred image key names (`@streamcam_ext1`), if it is a
/// colour-extension variant.
pub fn variant_model(image_key: &str) -> Option<&str> {
    image_key.strip_prefix(MODEL_VARIANT_PREFIX).filter(|m| !m.is_empty())
}

/// Colour extensions of a model (pure, for tests): the depot's models
/// `<base>` and `<base>_ext<N>`, each by its `device_image`, base first.
/// G HUB tells them apart by the colour it recorded for the serial number;
/// without G HUB nothing on the USB side does (the white and graphite
/// StreamCam share their ids), so the user picks one.
fn parse_model_variants(model: &str, dir: &Path, manifest: &str) -> Vec<ImageVariant> {
    let Ok(manifest) = serde_json::from_str::<Manifest>(manifest) else { return Vec::new() };
    let base = model.split("_ext").next().unwrap_or(model);
    let mut out: Vec<(String, PathBuf)> = manifest
        .devices
        .into_iter()
        .filter(|d| d.model_id == base || d.model_id.strip_prefix(base).is_some_and(|r| r.starts_with("_ext")))
        .filter_map(|d| {
            let src = d.resources.iter().find(|r| r.key == DEFAULT_IMAGE_KEY)?.src.clone();
            Some((d.model_id, dir.join(src)))
        })
        .collect();
    out.sort_by(|a, b| (a.0 != base, &a.0).cmp(&(b.0 != base, &b.0)));
    let out: Vec<ImageVariant> = out
        .into_iter()
        .map(|(m, thumb)| {
            let key = format!("{MODEL_VARIANT_PREFIX}{m}");
            ImageVariant { image_key: key.clone(), thumb_key: key, thumb }
        })
        .collect();
    if out.len() < 2 { Vec::new() } else { out }
}

/// Image variants of a model whose thumbnail can be read (blocking): its
/// own images, else its colour extensions.
pub fn image_variants(model: &str) -> Vec<ImageVariant> {
    let Some(dir) = model_index().get(model) else { return Vec::new() };
    let Ok(manifest) = std::fs::read_to_string(dir.join("manifest.json")) else { return Vec::new() };
    let mut out = parse_variants(model, dir, &manifest, |p| {
        let p = Path::new(p);
        (!is_encrypted(p)).then(|| std::fs::read_to_string(p).ok()).flatten()
    });
    if out.len() < 2 {
        out = parse_model_variants(model, dir, &manifest);
    }
    out.retain(|v| v.thumb.is_file() && !is_encrypted(&v.thumb));
    if out.len() < 2 { Vec::new() } else { out }
}

/// Path of a model's manifest resource (blocking), if readable.
pub fn resource_path(model: &str, key: &str) -> Option<PathBuf> {
    let dir = model_index().get(model)?;
    let manifest: Manifest = serde_json::from_str(&std::fs::read_to_string(dir.join("manifest.json")).ok()?).ok()?;
    let dev = manifest.devices.into_iter().find(|d| d.model_id == model)?;
    let path = dir.join(&dev.resources.into_iter().find(|r| r.key == key)?.src);
    (path.is_file() && !is_encrypted(&path)).then_some(path)
}

/// Home-card thumbnail of a model (`pipeline://` URL from the agent first).
pub fn thumbnail(model: &str, pipeline_url: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = pipeline_url.and_then(resolve_pipeline) {
        return Some(p);
    }
    ["png", "webp"]
        .iter()
        .find_map(|ext| find_file(&Path::new("core_assets/thumbnails").join(format!("{model}.{ext}"))))
}

/// `"7 Days to Die"` → `7_days_to_die` (G HUB poster file stem).
pub fn poster_slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    out.trim_end_matches('_').to_string()
}

/// Poster file for an application: its `posterUrl` (G HUB's local server
/// path) or the slug of its name.
pub fn poster(name: &str, poster_url: Option<&str>) -> Option<PathBuf> {
    let images = Path::new("core_apps/images");
    let from_url = poster_url
        .and_then(|u| u.rsplit('/').next())
        .filter(|f| !f.is_empty())
        .map(|f| images.join(f));
    from_url
        .into_iter()
        .chain(std::iter::once(images.join(format!("{}_poster.jpg", poster_slug(name)))))
        .find_map(|rel| find_file(&rel))
        .or_else(|| poster_url.and_then(remote_poster))
}

/// Poster cache: `%LOCALAPPDATA%\OpenGHUB\posters` on Windows, the XDG
/// cache folder (`~/.cache/OpenGHUB/posters`) elsewhere.
fn poster_cache() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_CACHE_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    Some(base.join("OpenGHUB").join("posters"))
}

/// Cache file of a remote poster: the URL's path, made a file name
/// (`…/apps/730/library_600x900.jpg` → `apps_730_library_600x900.jpg`).
pub fn remote_poster_file(url: &str) -> Option<String> {
    let path = url.strip_prefix("https://")?.split_once('/')?.1;
    let tail: Vec<&str> = path.rsplit('/').take(3).collect();
    let name: String = tail
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("_")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' { c } else { '_' })
        .collect();
    (!name.is_empty() && !name.starts_with('.')).then_some(name)
}

/// A remote (`https://`) poster, downloaded once into the cache. A failed
/// download leaves an empty marker so it is not retried at each render
/// (deleting the cache folder retries).
fn remote_poster(url: &str) -> Option<PathBuf> {
    let file = poster_cache()?.join(remote_poster_file(url)?);
    let miss = file.with_extension("missing");
    if file.is_file() {
        return Some(file);
    }
    if miss.exists() {
        return None;
    }
    let dir = file.parent()?;
    std::fs::create_dir_all(dir).ok()?;
    let fetched = ureq::get(url)
        .call()
        .ok()
        .filter(|r| r.status() == 200)
        .and_then(|r| r.into_body().with_config().limit(8 << 20).read_to_vec().ok())
        .filter(|b| image::guess_format(b).is_ok());
    match fetched {
        Some(bytes) => {
            let tmp = file.with_extension("part");
            std::fs::write(&tmp, &bytes).ok()?;
            std::fs::rename(&tmp, &file).ok()?;
            tracing::debug!(url, "poster downloaded");
            Some(file)
        }
        None => {
            tracing::debug!(url, "poster download failed");
            let _ = std::fs::write(&miss, b"");
            None
        }
    }
}

// ── decoding cache ───────────────────────────────────────────────────────

type ImageKey = (PathBuf, u32);
static IMAGES: LazyLock<Mutex<HashMap<ImageKey, Option<Arc<RenderImage>>>>> = LazyLock::new(Default::default);

/// Cached image at most `max_px` on its longest side, if already decoded.
pub fn cached(path: &Path, max_px: u32) -> Option<Option<Arc<RenderImage>>> {
    IMAGES.lock().ok()?.get(&(path.to_path_buf(), max_px)).cloned()
}

/// Decodes and downscales an image (blocking), caching the result (also a
/// failure, so a broken file is not retried every frame).
pub fn load(path: &Path, max_px: u32) -> Option<Arc<RenderImage>> {
    if let Some(hit) = cached(path, max_px) {
        return hit;
    }
    let result = decode(path, max_px);
    if let Ok(mut m) = IMAGES.lock() {
        m.insert((path.to_path_buf(), max_px), result.clone());
    }
    result
}

/// Decodes and downscales an image (blocking) without caching it: the
/// caller owns the pixels (picker thumbnails, freed when it closes).
pub fn decode(path: &Path, max_px: u32) -> Option<Arc<RenderImage>> {
    if is_encrypted(path) {
        return None;
    }
    let img = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let img = if img.width().max(img.height()) > max_px {
        img.resize(max_px, max_px, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let mut rgba = img.into_rgba8();
    // GPUI textures are BGRA.
    for px in rgba.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let frame = image::Frame::new(rgba);
    Some(Arc::new(RenderImage::new(vec![frame])))
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_IMAGE_KEY, parse_variants, parse_views, poster_slug};
    use std::path::Path;

    #[test]
    fn variants_come_from_the_splash_colour_selection() {
        let manifest = r#"{"devices":[{"modelId":"g502_x","resources":[
            {"key":"device_image","src":"front_black.png"},{"key":"device_image_white","src":"front_white.png"},
            {"key":"thumb_black","src":"tb.png"},{"key":"thumb_white","src":"tw.png"},
            {"key":"splash","src":"splash.json"}]}]}"#;
        let splash = r#"{"splashScreen":{"colorSelection":[
            {"imageKey":"device_image","thumbKey":"thumb_black"},
            {"imageKey":"device_image_white","thumbKey":"thumb_white"},
            {"imageKey":"device_image_gold","thumbKey":"thumb_gold"}]}}"#;
        let v = parse_variants("g502_x", Path::new("/d"), manifest, |p| p.ends_with("splash.json").then(|| splash.into()));
        // The gold variant has no image resource: dropped.
        assert_eq!(v.len(), 2);
        assert_eq!((v[1].image_key.as_str(), v[1].thumb_key.as_str()), ("device_image_white", "thumb_white"));
        assert_eq!(v[1].thumb, Path::new("/d/tw.png"));
    }

    #[test]
    fn variants_fall_back_to_device_image_resources() {
        let manifest = r#"{"devices":[{"modelId":"m","resources":[
            {"key":"device_image_lilac","src":"l.png"},{"key":"device_image","src":"d.png"},
            {"key":"device_side","src":"s.png"}]}]}"#;
        let v = parse_variants("m", Path::new("/d"), manifest, |_| None);
        let keys: Vec<&str> = v.iter().map(|v| v.image_key.as_str()).collect();
        assert_eq!(keys, [DEFAULT_IMAGE_KEY, "device_image_lilac"]);
        assert_eq!(v[1].thumb, Path::new("/d/l.png"));
        // A single image: nothing to choose.
        let one = r#"{"devices":[{"modelId":"m","resources":[{"key":"device_image","src":"d.png"}]}]}"#;
        assert!(parse_variants("m", Path::new("/d"), one, |_| None).is_empty());
    }

    #[test]
    fn preferred_front_view_keeps_the_default_geometry() {
        let manifest = r#"{"devices":[{"modelId":"m","resources":[
            {"key":"device_image","src":"d.png"},{"key":"device_image_white","src":"w.png"},
            {"key":"image_metadata","src":"metadata.json"}]}]}"#;
        let meta = r#"{"images":[{"key":"device_image","origin":{"width":100,"height":200},"assignments":[]}]}"#;
        let v = parse_views("m", Path::new("/d"), manifest, "device_image_white", |_| Some(meta.into())).expect("views");
        assert_eq!(v.views[0].path, Path::new("/d/w.png"));
        assert_eq!((v.views[0].width, v.views[0].height), (100.0, 200.0));
        // Unknown key: the default image.
        let v = parse_views("m", Path::new("/d"), manifest, "nope", |_| Some(meta.into())).expect("views");
        assert_eq!(v.views[0].path, Path::new("/d/d.png"));
    }

    #[test]
    fn parses_manifest_and_metadata() {
        let manifest = r#"{"devices":[{"modelId":"g502_hero","resources":[
            {"key":"device_image","src":"front_hero.png"},{"key":"device_side","src":"side_hero.png"},
            {"key":"image_metadata","src":"metadata.json"}]}]}"#;
        let meta = r#"{"images":[{"key":"device_image","origin":{"width":1391,"height":2700},
            "assignments":[{"slotId":"g502hero_g1_m1","marker":{"x":538,"y":614},"label":{"x":-1400,"y":164}}],
            "zones":[{"id":"ZONE_BRANDING","components":[{"renderings":[{"type":"rect","rect":{"x":"405","y":"1760","width":"300","height":"300"}}]}]}]},
            {"key":"device_side","origin":{"width":936,"height":2700},"assignments":[]}]}"#;
        let v = parse_views("g502_hero", Path::new("/d"), manifest, DEFAULT_IMAGE_KEY, |_| Some(meta.to_string())).expect("views");
        assert_eq!(v.views.len(), 2);
        let front = &v.views[0];
        assert_eq!((front.width, front.height), (1391.0, 2700.0));
        assert_eq!(front.markers[0].label.x, -1400.0);
        assert_eq!(front.zones[0].zone, "ZONE_BRANDING");
        assert_eq!(front.zones[0].w, 300.0);
        assert!(parse_views("g502_riot", Path::new("/d"), manifest, DEFAULT_IMAGE_KEY, |_| None).is_none());
    }

    #[test]
    fn remote_poster_files() {
        assert_eq!(
            super::remote_poster_file("https://shared.steamstatic.com/store_item_assets/steam/apps/730/library_600x900.jpg").as_deref(),
            Some("apps_730_library_600x900.jpg")
        );
        assert_eq!(super::remote_poster_file("pipeline://core_apps/images/x.jpg"), None);
        assert_eq!(super::remote_poster_file("https://host/../.."), None, "no hidden or parent file name");
    }

    #[test]
    fn poster_slugs() {
        assert_eq!(poster_slug("7 Days to Die"), "7_days_to_die");
        assert_eq!(poster_slug("A Plague Tale: Innocence"), "a_plague_tale_innocence");
        assert_eq!(poster_slug("007 Legends"), "007_legends");
    }
}


#[cfg(test)]
mod model_variant_tests {
    use super::*;

    /// F-HOM-12: the white StreamCam (`streamcam`) and the graphite one
    /// (`streamcam_ext1`) are offered as colours, the base model first.
    #[test]
    fn colour_extensions_are_variants() {
        let manifest = r#"{"devices":[
            {"modelId":"streamcam_ext1","resources":[{"key":"device_image","src":"front_ext1.webp"}]},
            {"modelId":"streamcam","resources":[{"key":"device_image","src":"front.webp"}]},
            {"modelId":"other","resources":[{"key":"device_image","src":"o.webp"}]}]}"#;
        let v = parse_model_variants("streamcam_ext1", Path::new("/d"), manifest);
        let keys: Vec<_> = v.iter().map(|v| v.image_key.as_str()).collect();
        assert_eq!(keys, ["@streamcam", "@streamcam_ext1"]);
        assert_eq!(v[1].thumb, Path::new("/d/front_ext1.webp"));
        assert_eq!(variant_model("@streamcam_ext1"), Some("streamcam_ext1"));
        assert_eq!(variant_model("device_image"), None);
        assert!(parse_model_variants("other", Path::new("/d"), manifest).is_empty());
    }
}
