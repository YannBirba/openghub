//! In-memory model of the settings with debounced write-behind to SQLite.
//!
//! Every read is served from memory; mutations mark entities dirty and the
//! flusher task writes them [`crate::config::WRITE_DEBOUNCE`] after the last
//! change, in one burst. Nothing runs while nothing changes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};

use ogh_model::{Application, Card, CardFilter, Profile};
use ogh_store::Store;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use tokio::sync::mpsc;

use crate::error::{AgentError, ApiError, ApiResult};

pub(crate) fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    App(String),
    Profile(String),
    Card(String),
    Setting(String),
}

/// The settings held in memory.
#[derive(Debug, Default)]
pub(crate) struct Cache {
    pub apps: Vec<Application>,
    pub profiles: Vec<Profile>,
    pub cards: Vec<Card>,
    pub settings: BTreeMap<String, Value>,
    pending: BTreeSet<Key>,
}

impl Cache {
    pub fn app(&self, id: &str) -> Option<&Application> {
        self.apps.iter().find(|a| a.id() == id)
    }

    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    pub fn card(&self, id: &str) -> Option<&Card> {
        self.cards.iter().find(|c| c.id == id)
    }

    pub fn applications(&self) -> ogh_model::Applications {
        ogh_model::Applications {
            applications: self.apps.clone(),
        }
    }

    pub fn upsert_app(&mut self, app: Application) {
        let id = app.id().to_owned();
        match self.apps.iter_mut().find(|a| a.id() == id) {
            Some(slot) => *slot = app,
            None => self.apps.push(app),
        }
        self.pending.insert(Key::App(id));
    }

    /// Removes an application and its profiles.
    pub fn remove_app(&mut self, id: &str) -> bool {
        let before = self.apps.len();
        self.apps.retain(|a| a.id() != id);
        let removed: Vec<String> = self
            .profiles
            .iter()
            .filter(|p| p.application_id == id)
            .map(|p| p.id.clone())
            .collect();
        for p in removed {
            self.remove_profile(&p);
        }
        self.pending.insert(Key::App(id.to_owned()));
        before != self.apps.len()
    }

    pub fn upsert_profile(&mut self, profile: Profile) {
        let id = profile.id.clone();
        match self.profiles.iter_mut().find(|p| p.id == id) {
            Some(slot) => *slot = profile,
            None => self.profiles.push(profile),
        }
        self.pending.insert(Key::Profile(id));
    }

    pub fn profile_mut(&mut self, id: &str) -> Option<&mut Profile> {
        let p = self.profiles.iter_mut().find(|p| p.id == id)?;
        self.pending.insert(Key::Profile(id.to_owned()));
        Some(p)
    }

    pub fn remove_profile(&mut self, id: &str) -> bool {
        let before = self.profiles.len();
        self.profiles.retain(|p| p.id != id);
        self.pending.insert(Key::Profile(id.to_owned()));
        before != self.profiles.len()
    }

    /// Makes `id` the active profile of its application.
    pub fn set_active_for_application(&mut self, id: &str) -> ApiResult<()> {
        let app = self
            .profile(id)
            .map(|p| p.application_id.clone())
            .ok_or_else(|| ApiError::not_found(format!("profile '{id}' not found")))?;
        let mut changed = Vec::new();
        for p in self.profiles.iter_mut().filter(|p| p.application_id == app) {
            let active = p.id == id;
            if p.active_for_application != active {
                p.active_for_application = active;
                changed.push(p.id.clone());
            }
        }
        self.pending.extend(changed.into_iter().map(Key::Profile));
        Ok(())
    }

    pub fn upsert_card(&mut self, card: Card) {
        let id = card.id.clone();
        match self.cards.iter_mut().find(|c| c.id == id) {
            Some(slot) => *slot = card,
            None => self.cards.push(card),
        }
        self.pending.insert(Key::Card(id));
    }

    pub fn remove_card(&mut self, id: &str) -> bool {
        let before = self.cards.len();
        self.cards.retain(|c| c.id != id);
        self.pending.insert(Key::Card(id.to_owned()));
        before != self.cards.len()
    }

    pub fn setting<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.settings
            .get(key)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
    }

    pub fn set_setting<T: Serialize + ?Sized>(&mut self, key: &str, value: &T) -> ApiResult<()> {
        let v = serde_json::to_value(value).map_err(|e| ApiError::runtime(e.to_string()))?;
        self.set_setting_value(key, v);
        Ok(())
    }

    pub fn set_setting_value(&mut self, key: &str, v: Value) {
        if self.settings.get(key) != Some(&v) {
            self.settings.insert(key.to_owned(), v);
            self.pending.insert(Key::Setting(key.to_owned()));
        }
    }

    #[allow(dead_code)]
    pub fn remove_setting(&mut self, key: &str) {
        if self.settings.remove(key).is_some() {
            self.pending.insert(Key::Setting(key.to_owned()));
        }
    }
}

/// Snapshot of what must be written.
#[derive(Default)]
struct Batch {
    apps: Vec<(String, Option<Application>)>,
    profiles: Vec<(String, Option<Profile>)>,
    cards: Vec<(String, Option<Card>)>,
    settings: Vec<(String, Option<Value>)>,
}

impl Batch {
    fn is_empty(&self) -> bool {
        self.apps.is_empty()
            && self.profiles.is_empty()
            && self.cards.is_empty()
            && self.settings.is_empty()
    }
}

/// Cache + store + flush signalling.
pub(crate) struct Db {
    cache: Mutex<Cache>,
    store: Arc<Mutex<Store>>,
    dirty: mpsc::UnboundedSender<()>,
    /// Code of the last failed write (F-SET-10), `None` once one succeeds.
    error: Mutex<Option<&'static str>>,
}

/// G HUB's `/settings/error` code of a failed write.
fn error_code(e: &ogh_store::StoreError) -> &'static str {
    if e.is_permission() {
        "PERMISSIONS"
    } else if e.is_disk_full() {
        "DISK_FULL"
    } else {
        "GENERIC"
    }
}

impl Db {
    /// Loads everything from `store`; returns the db and the receiver the
    /// flusher task waits on.
    pub fn load(store: Store) -> Result<(Self, mpsc::UnboundedReceiver<()>), AgentError> {
        let cache = Cache {
            apps: store.list_applications()?,
            profiles: store.list_profiles()?,
            cards: store.list_cards(&CardFilter::default())?,
            settings: store.list_settings()?.into_iter().collect(),
            pending: BTreeSet::new(),
        };
        let (tx, rx) = mpsc::unbounded_channel();
        Ok((
            Self {
                cache: Mutex::new(cache),
                store: Arc::new(Mutex::new(store)),
                dirty: tx,
                error: Mutex::new(None),
            },
            rx,
        ))
    }

    /// Reads from the cache.
    pub fn read<R>(&self, f: impl FnOnce(&Cache) -> R) -> R {
        f(&lock(&self.cache))
    }

    /// Mutates the cache; dirty entities are scheduled for writing.
    pub fn write<R>(&self, f: impl FnOnce(&mut Cache) -> R) -> R {
        let mut c = lock(&self.cache);
        let r = f(&mut c);
        if !c.pending.is_empty() {
            let _ = self.dirty.send(());
        }
        r
    }

    fn take_batch(&self) -> Batch {
        let mut c = lock(&self.cache);
        let pending = std::mem::take(&mut c.pending);
        let mut b = Batch::default();
        for k in pending {
            match k {
                Key::App(id) => {
                    let v = c.app(&id).cloned();
                    b.apps.push((id, v));
                }
                Key::Profile(id) => {
                    let v = c.profile(&id).cloned();
                    b.profiles.push((id, v));
                }
                Key::Card(id) => {
                    let v = c.card(&id).cloned();
                    b.cards.push((id, v));
                }
                Key::Setting(k) => {
                    let v = c.settings.get(&k).cloned();
                    b.settings.push((k, v));
                }
            }
        }
        b
    }

    /// Writes every pending change now (blocking: call from a blocking
    /// context or at shutdown).
    pub fn flush_now(&self) -> Result<usize, ogh_store::StoreError> {
        let batch = self.take_batch();
        if batch.is_empty() {
            return Ok(0);
        }
        let r = self.write_batch(&batch);
        match &r {
            Ok(_) => *lock(&self.error) = None,
            Err(e) => {
                // Kept for the next attempt: the changes live on in memory.
                self.requeue(&batch);
                *lock(&self.error) = Some(error_code(e));
            }
        }
        r
    }

    /// Runs `f` on the store (tests).
    pub fn with_store<R>(&self, f: impl FnOnce(&Store) -> R) -> R {
        f(&lock(&self.store))
    }

    /// Code of the last failed write, if the settings are not saved.
    pub fn write_error(&self) -> Option<&'static str> {
        *lock(&self.error)
    }

    /// Marks the keys of `b` pending again.
    fn requeue(&self, b: &Batch) {
        let mut c = lock(&self.cache);
        c.pending.extend(b.apps.iter().map(|(id, _)| Key::App(id.clone())));
        c.pending.extend(b.profiles.iter().map(|(id, _)| Key::Profile(id.clone())));
        c.pending.extend(b.cards.iter().map(|(id, _)| Key::Card(id.clone())));
        c.pending.extend(b.settings.iter().map(|(k, _)| Key::Setting(k.clone())));
    }

    fn write_batch(&self, batch: &Batch) -> Result<usize, ogh_store::StoreError> {
        let mut store = lock(&self.store);
        let mut n = 0;
        // Upserts parents first, deletions children first.
        for (_, app) in &batch.apps {
            if let Some(app) = app {
                store.upsert_application(app)?;
                n += 1;
            }
        }
        for (_, p) in &batch.profiles {
            if let Some(p) = p {
                store.upsert_profile(p)?;
                n += 1;
            }
        }
        for (id, c) in &batch.cards {
            match c {
                Some(c) => store.upsert_card(c)?,
                None => {
                    store.delete_card(id)?;
                }
            }
            n += 1;
        }
        for (k, v) in &batch.settings {
            match v {
                Some(v) => store.set_setting(k, v)?,
                None => {
                    store.delete_setting(k)?;
                }
            }
            n += 1;
        }
        for (id, p) in &batch.profiles {
            if p.is_none() {
                store.delete_profile(id)?;
                n += 1;
            }
        }
        for (id, a) in &batch.apps {
            if a.is_none() {
                store.delete_application(id)?;
                n += 1;
            }
        }
        tracing::debug!("flushed {n} changes to the store");
        Ok(n)
    }

    /// The whole configuration as a G HUB settings document (pending
    /// changes written first). Blocking.
    pub fn export_document(&self) -> Result<ogh_model::GhubSettingsDocument, AgentError> {
        self.flush_now()?;
        Ok(lock(&self.store).export_ghub_document()?)
    }

    /// Replaces the store contents with `f` (an import), keeping the
    /// settings listed in `keep`, then reloads the cache. Blocking.
    pub fn replace_with(
        &self,
        keep: &[&str],
        f: impl FnOnce(&mut Store) -> Result<ogh_store::ImportReport, AgentError>,
    ) -> Result<ogh_store::ImportReport, AgentError> {
        self.flush_now()?;
        let kept: Vec<(String, Value)> = self.read(|c| {
            keep.iter()
                .filter_map(|k| c.settings.get(*k).map(|v| ((*k).to_owned(), v.clone())))
                .collect()
        });
        let mut store = lock(&self.store);
        let report = f(&mut store)?;
        for (k, v) in &kept {
            store.set_setting(k, v)?;
        }
        let fresh = Cache {
            apps: store.list_applications()?,
            profiles: store.list_profiles()?,
            cards: store.list_cards(&CardFilter::default())?,
            settings: store.list_settings()?.into_iter().collect(),
            pending: BTreeSet::new(),
        };
        *lock(&self.cache) = fresh;
        Ok(report)
    }

    /// Flushes on the blocking pool.
    pub async fn flush(self: &Arc<Self>) {
        let db = self.clone();
        match tokio::task::spawn_blocking(move || db.flush_now()).await {
            Ok(Ok(_)) => {}
            Ok(Err(e)) => tracing::error!("cannot write settings: {e}"),
            Err(e) => tracing::error!("flush task failed: {e}"),
        }
    }
}
