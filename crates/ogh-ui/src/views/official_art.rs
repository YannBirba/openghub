//! Lazy loading of official device images, thumbnails and posters
//! (see [`crate::depot`]). Everything is resolved and decoded on the
//! background executor; the views render the vector fallback until a
//! result arrives, then re-render once.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::*;

use crate::app::OpenGHubApp;
use crate::depot::{self, DeviceViews};
use crate::mock::{Application, Device, ZoneSpot};

/// Longest side of decoded images, per use.
pub const THUMB_PX: u32 = 360;
pub const POSTER_PX: u32 = 320;
/// Device views: decoded at the size the stage shows them (window height ×
/// display scale), in steps so a resize rarely decodes again; the step only
/// grows. 1400 px for every window was ~4.7 MB per G502 view, kept in RAM
/// and in the GPU atlas.
const DEVICE_STEPS: [u32; 4] = [800, 1100, 1400, 2000];
static DEVICE_PX_NOW: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(DEVICE_STEPS[0]);

/// Size for a device view whose longest side is shown at `logical_px`.
#[cfg(test)]
mod tests {
    #[test]
    fn device_size_follows_the_screen_and_only_grows() {
        use super::device_px_for;
        assert_eq!(device_px_for(644.0, 1.0), 800);
        assert_eq!(device_px_for(644.0, 1.5), 1100);
        // A smaller window afterwards keeps the decoded size.
        assert_eq!(device_px_for(400.0, 1.0), 1100);
        assert_eq!(device_px_for(5000.0, 2.0), 2000);
    }

    #[test]
    fn art_follows_the_preferred_image() {
        use super::art_key;
        assert_eq!(art_key("g502_x", None), "g502_x");
        assert_eq!(art_key("g502_x", Some("device_image")), "g502_x");
        assert_eq!(art_key("g502_x", Some("")), "g502_x");
        assert_eq!(art_key("g502_x", Some("device_image_white")), "g502_x#device_image_white");
    }

    #[test]
    fn picker_selects_the_preferred_variant() {
        use super::selected_variant;
        use crate::depot::ImageVariant;
        let v = |k: &str| ImageVariant { image_key: k.into(), thumb_key: k.into(), thumb: k.into() };
        let variants = [v("device_image"), v("device_image_white")];
        assert_eq!(selected_variant(&variants, Some("device_image_white")), Some(1));
        assert_eq!(selected_variant(&variants, None), Some(0));
        // A stored key G HUB no longer offers: the first variant.
        assert_eq!(selected_variant(&variants[1..], Some("gone")), Some(0));
        assert_eq!(selected_variant(&[], None), None);
    }
}

pub fn device_px_for(logical_px: f32, scale: f32) -> u32 {
    let need = (logical_px.max(1.0) * scale.max(1.0)).ceil() as u32;
    let step = DEVICE_STEPS
        .into_iter()
        .find(|s| *s >= need)
        .unwrap_or(DEVICE_STEPS[DEVICE_STEPS.len() - 1]);
    DEVICE_PX_NOW
        .fetch_max(step, std::sync::atomic::Ordering::Relaxed)
        .max(step)
}

/// The largest already decoded copy of `path` below `px`, if any.
pub fn smaller_cached(path: &std::path::Path, px: u32) -> Option<Arc<RenderImage>> {
    DEVICE_STEPS
        .into_iter()
        .rev()
        .filter(|s| *s < px)
        .find_map(|s| depot::cached(path, s).flatten())
}

/// The size device views are currently decoded at (small previews reuse
/// the stage's decoded image instead of keeping another copy).
pub fn device_px() -> u32 {
    DEVICE_PX_NOW.load(std::sync::atomic::Ordering::Relaxed)
}

/// Resolved art of a device model.
pub struct ModelArt {
    pub views: Option<DeviceViews>,
    pub thumbnail: Option<Arc<RenderImage>>,
    /// Lighting zones of the thumbnail (normalised to it): those of the
    /// front view when the thumbnail is that view scaled down (same aspect),
    /// as for G HUB's thumbnails, which keep the LED cut-outs.
    pub thumb_zones: Vec<ZoneSpot>,
}

/// Width / height of a decoded image.
pub fn aspect(image: &RenderImage) -> f32 {
    let s = image.size(0);
    s.width.0 as f32 / (s.height.0 as f32).max(1.0)
}

/// Zones of `views`' front view when `thumb_aspect` matches it (±2 %).
pub fn thumb_zones(views: Option<&DeviceViews>, thumb_aspect: f32) -> Vec<ZoneSpot> {
    let Some(front) = views.and_then(|v| v.views.first()) else {
        return Vec::new();
    };
    let (w, h) = (front.width.max(1.0), front.height.max(1.0));
    if ((w / h) / thumb_aspect - 1.0).abs() > 0.02 {
        return Vec::new();
    }
    front
        .zones
        .iter()
        .filter_map(|z| {
            Some(ZoneSpot {
                zone: crate::views::device::official_zone(&z.zone)?,
                center: ((z.x + z.w / 2.0) / w, (z.y + z.h / 2.0) / h),
                size: (z.w / w, z.h / h),
            })
        })
        .collect()
}

#[derive(Default)]
pub struct ArtCache {
    pub models: HashMap<String, Arc<ModelArt>>,
    pub pending_models: HashSet<String>,
    pub posters: HashMap<String, Option<Arc<RenderImage>>>,
    pub pending_posters: HashSet<String>,
    pub pending_images: HashSet<(PathBuf, u32)>,
}

impl OpenGHubApp {
    /// Art of a device's model, starting the lookup on first use.
    /// F-HOM-12: every view (home cards, list, device page) follows the
    /// device's preferred image, so the art is cached per (model, image).
    pub fn model_art(&mut self, device: &Device, cx: &mut Context<Self>) -> Option<Arc<ModelArt>> {
        let image_key = self.preferred_images.get(&device.id).map(|p| p.image_key.clone());
        let key = art_key(device.model_id.as_ref(), image_key.as_deref());
        // A colour extension chosen in the picker (`@streamcam_ext1`) is
        // another model's art, shown from its default image.
        let (model, image_key) = match image_key.as_deref().and_then(depot::variant_model) {
            Some(m) => (m.to_owned(), None),
            None => (device.model_id.to_string(), image_key),
        };
        if let Some(art) = self.art.models.get(&key) {
            return Some(art.clone());
        }
        if self.art.pending_models.insert(key.clone()) {
            let thumb_url = device.thumbnail.clone();
            let front = image_key.unwrap_or_else(|| depot::DEFAULT_IMAGE_KEY.to_owned());
            cx.spawn(async move |this, cx| {
                let m = model.clone();
                let art = cx
                    .background_spawn(async move {
                        let views = depot::device_views(&m, &front);
                        // A chosen variant replaces the generic thumbnail.
                        let variant = (front != depot::DEFAULT_IMAGE_KEY)
                            .then(|| depot::resource_path(&m, &front))
                            .flatten();
                        let thumbnail = variant
                            .or_else(|| depot::thumbnail(&m, thumb_url.as_deref()))
                            .or_else(|| views.as_ref().and_then(|v| v.views.first()).map(|v| v.path.clone()))
                            .and_then(|p| depot::load(&p, THUMB_PX));
                        let thumb_zones = thumbnail
                            .as_ref()
                            .map(|t| thumb_zones(views.as_ref(), aspect(t)))
                            .unwrap_or_default();
                        ModelArt { views, thumbnail, thumb_zones }
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.art.pending_models.remove(&key);
                    this.art.models.insert(key, Arc::new(art));
                    cx.notify();
                });
            })
            .detach();
        }
        None
    }

    /// F-HOM-12: opens the image picker of `device`, listing its variants
    /// and decoding their small thumbnails in the background. They are
    /// owned by the picker and freed when it closes.
    pub fn open_image_picker(&mut self, device: &Device, cx: &mut Context<Self>) {
        if self.image_picker.as_ref().is_some_and(|p| p.device_id == device.id) {
            return;
        }
        self.image_picker = Some(ImagePicker { device_id: device.id.clone(), variants: None, thumbs: HashMap::new() });
        let model = device.model_id.to_string();
        let device_id = device.id.clone();
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_spawn(async move {
                    let variants = depot::image_variants(&model);
                    let thumbs: HashMap<String, Arc<RenderImage>> = variants
                        .iter()
                        .filter_map(|v| Some((v.image_key.clone(), depot::decode(&v.thumb, PICKER_PX)?)))
                        .collect();
                    (variants, thumbs)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(p) = this.image_picker.as_mut().filter(|p| p.device_id == device_id) {
                    p.variants = Some(loaded.0);
                    p.thumbs = loaded.1;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// F-HOM-12: G HUB's `SET_PREFERRED_DEVICE_IMAGE`: saves the variant in
    /// the device's agent `persistent_data`; the art follows at once.
    pub fn set_preferred_image(&mut self, device: &Device, variant: &depot::ImageVariant, cx: &mut Context<Self>) {
        let chosen = crate::agent_sync::PreferredImage {
            image_key: variant.image_key.clone(),
            thumb_key: variant.thumb_key.clone(),
        };
        let previous = self.preferred_images.insert(device.id.clone(), chosen.clone());
        if previous.as_ref() == Some(&chosen) {
            return;
        }
        // The previous art of this device is not shown any more.
        let model = device.model_id.to_string();
        let old = art_key(&model, previous.as_ref().map(|p| p.image_key.as_str()));
        if !self.preferred_images.iter().any(|(id, p)| *id != device.id && art_key(&model, Some(&p.image_key)) == old) {
            self.art.models.remove(&old);
        }
        let path = format!("/devices/{}/persistent_data", device.id);
        self.agent_call(ogh_protocol::Verb::Set, path, crate::agent_sync::preferred_image_payload(&chosen), cx);
        cx.notify();
    }

    /// A decoded image (downscaled to `max_px`), loading it on first use.
    pub fn depot_image(&mut self, path: &std::path::Path, max_px: u32, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        if let Some(hit) = depot::cached(path, max_px) {
            return hit;
        }
        let key = (path.to_path_buf(), max_px);
        if self.art.pending_images.insert(key.clone()) {
            cx.spawn(async move |this, cx| {
                let p = key.0.clone();
                cx.background_spawn(async move { depot::load(&p, max_px) }).await;
                let _ = this.update(cx, |this, cx| {
                    this.art.pending_images.remove(&key);
                    cx.notify();
                });
            })
            .detach();
        }
        None
    }

    /// Official poster of an application, if one exists.
    pub fn poster_image(&mut self, app: &Application, display: &str, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        // Keyed by application and poster URL: a URL arriving later (a scan
        // gives Steam games their poster) is looked up again.
        let key = format!("{}\u{0}{}", app.id, app.poster_url.as_deref().unwrap_or(""));
        if let Some(hit) = self.art.posters.get(&key) {
            return hit.clone();
        }
        if self.art.pending_posters.insert(key.clone()) {
            let id = key;
            let name = display.to_string();
            let url = app.poster_url.clone();
            cx.spawn(async move |this, cx| {
                let img = cx
                    .background_spawn(async move {
                        depot::poster(&name, url.as_deref()).and_then(|p| depot::load(&p, POSTER_PX))
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.art.pending_posters.remove(&id);
                    this.art.posters.insert(id, img);
                    cx.notify();
                });
            })
            .detach();
        }
        None
    }
}

/// Longest side of the picker thumbnails.
pub const PICKER_PX: u32 = 96;

/// F-HOM-12: the open image picker of one device.
pub struct ImagePicker {
    pub device_id: String,
    /// `None` while the variants are being read.
    pub variants: Option<Vec<depot::ImageVariant>>,
    /// Decoded thumbnails by image key.
    pub thumbs: HashMap<String, Arc<RenderImage>>,
}

/// Art cache key: the model, plus the preferred image when it is not the
/// default one (so devices of one model share their default art).
pub fn art_key(model: &str, image_key: Option<&str>) -> String {
    match image_key.filter(|k| !k.is_empty() && *k != depot::DEFAULT_IMAGE_KEY) {
        Some(k) => format!("{model}#{k}"),
        None => model.to_owned(),
    }
}

/// The variant shown as selected: the preferred image, else the default.
pub fn selected_variant(variants: &[depot::ImageVariant], preferred: Option<&str>) -> Option<usize> {
    let key = preferred.filter(|k| !k.is_empty()).unwrap_or(depot::DEFAULT_IMAGE_KEY);
    variants.iter().position(|v| v.image_key == key).or((!variants.is_empty()).then_some(0))
}
