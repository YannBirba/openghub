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
    pub fn model_art(&mut self, device: &Device, cx: &mut Context<Self>) -> Option<Arc<ModelArt>> {
        let model = device.model_id.to_string();
        if let Some(art) = self.art.models.get(&model) {
            return Some(art.clone());
        }
        if self.art.pending_models.insert(model.clone()) {
            let thumb_url = device.thumbnail.clone();
            cx.spawn(async move |this, cx| {
                let m = model.clone();
                let art = cx
                    .background_spawn(async move {
                        let views = depot::device_views(&m);
                        let thumbnail = depot::thumbnail(&m, thumb_url.as_deref())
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
                    this.art.pending_models.remove(&model);
                    this.art.models.insert(model, Arc::new(art));
                    cx.notify();
                });
            })
            .detach();
        }
        None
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
        if let Some(hit) = self.art.posters.get(&app.id) {
            return hit.clone();
        }
        if self.art.pending_posters.insert(app.id.clone()) {
            let id = app.id.clone();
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
