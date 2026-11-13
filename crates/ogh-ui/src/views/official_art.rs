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
use crate::mock::{Application, Device};

/// Longest side of decoded images, per use.
pub const THUMB_PX: u32 = 360;
pub const POSTER_PX: u32 = 320;
pub const DEVICE_PX: u32 = 1400;

/// Resolved art of a device model.
pub struct ModelArt {
    pub views: Option<DeviceViews>,
    pub thumbnail: Option<Arc<RenderImage>>,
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
                        ModelArt { views, thumbnail }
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
