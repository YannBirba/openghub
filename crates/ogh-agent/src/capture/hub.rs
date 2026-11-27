//! Capture threads shared by the devices, alive only while leased.
//!
//! A device playing a screen sampler takes a [`ScreenLease`] (one region
//! per zone), one playing an audio visualizer an [`AudioLease`]; the first
//! lease starts the thread, dropping the last one stops it. The threads
//! publish their results in atomics that the device tasks read at each
//! frame: no lock, no allocation on either side.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ogh_model::lighting_adv::Region;
use ogh_model::lighting_fx::Rgb8;

use super::audio::{next_peak, Analyzer, BANDS, SILENCE_DB};
use super::screen::{accumulate, average, plan, Sum, ROWS};
use super::{AudioSource, CaptureSources, Run, ScreenSource};
use crate::db::lock;
use crate::lighting_fx::MAX_ZONES;

/// Regions sampled at once, all devices together.
pub(crate) const MAX_REGIONS: usize = 32;
/// Longest sleep of a capture thread before it checks whether to stop.
const STOP_CHECK: Duration = Duration::from_millis(50);
/// Openings of the screen tried before giving up, and the wait between.
const OPEN_TRIES: u32 = 4;
const OPEN_RETRY: Duration = Duration::from_millis(150);
/// Without sound for this long, the bands fall silent.
const QUIET: Duration = Duration::from_millis(250);

/// A sampled region and its frequency (Hz).
type Slot = Option<(Region, u8)>;

struct Screen {
    slots: Mutex<[Slot; MAX_REGIONS]>,
    /// `0`: nothing sampled yet; else `1 << 24 | rgb`.
    colors: [AtomicU32; MAX_REGIONS],
    stop: AtomicBool,
}

struct Audio {
    /// Band levels, dBFS (`f32` bits).
    bands: [AtomicU32; BANDS],
    /// Adaptive reference, dBFS (`f32` bits).
    peak: AtomicU32,
    leases: AtomicUsize,
    stop: AtomicBool,
}

/// The capture threads.
pub(crate) struct Hub {
    sources: CaptureSources,
    screen: Mutex<Option<Arc<Screen>>>,
    audio: Mutex<Option<Arc<Audio>>>,
    /// Last capture failure logged (logged again only when it changes).
    failure: Mutex<Option<String>>,
}

fn silence() -> u32 {
    SILENCE_DB.to_bits()
}

impl Hub {
    pub(crate) fn new(sources: CaptureSources) -> Arc<Self> {
        Arc::new(Self { sources, screen: Mutex::new(None), audio: Mutex::new(None), failure: Mutex::new(None) })
    }

    fn failed(&self, what: &str, e: &str) {
        let msg = format!("{what}: {e}");
        let mut last = lock(&self.failure);
        if last.as_deref() != Some(msg.as_str()) {
            tracing::warn!("lighting capture unavailable, {msg}");
            *last = Some(msg);
        }
    }

    /// Samples `regions` (one per animated zone, `None` for the others),
    /// each at its frequency, until the lease is dropped.
    pub(crate) fn screen(self: &Arc<Self>, regions: &[Slot]) -> ScreenLease {
        let mut current = lock(&self.screen);
        let screen = match current.as_ref() {
            Some(s) => s.clone(),
            None => {
                let s = Arc::new(Screen {
                    slots: Mutex::new([None; MAX_REGIONS]),
                    colors: std::array::from_fn(|_| AtomicU32::new(0)),
                    stop: AtomicBool::new(false),
                });
                let (hub, shared) = (self.clone(), s.clone());
                let spawned = std::thread::Builder::new().name("ogh-screen".into()).spawn(move || {
                    // The thread of a previous lease may still hold the
                    // screen for a moment (Desktop Duplication allows few
                    // readers): a few tries.
                    let mut tries = 0;
                    loop {
                        match hub.sources.open_screen() {
                            Ok(src) => break screen_thread(&hub, &shared, src),
                            Err(_) if tries < OPEN_TRIES && !shared.stop.load(Ordering::SeqCst) => {
                                tries += 1;
                                std::thread::sleep(OPEN_RETRY);
                            }
                            Err(e) => break hub.failed("screen", &e),
                        }
                    }
                });
                if let Err(e) = spawned {
                    self.failed("screen", &e.to_string());
                }
                *current = Some(s.clone());
                s
            }
        };
        let mut slots = [None; MAX_ZONES];
        {
            let mut taken = lock(&screen.slots);
            for (mine, want) in slots.iter_mut().zip(regions) {
                let Some(want) = want else { continue };
                match taken.iter().position(Option::is_none) {
                    Some(free) => {
                        taken[free] = Some(*want);
                        screen.colors[free].store(0, Ordering::Relaxed);
                        *mine = Some(free as u8);
                    }
                    None => tracing::debug!("screen sampler: more than {MAX_REGIONS} regions, zone left dark"),
                }
            }
        }
        drop(current);
        ScreenLease { hub: self.clone(), screen, slots }
    }

    /// Analyses the system sound until the lease is dropped.
    pub(crate) fn audio(self: &Arc<Self>) -> AudioLease {
        let mut current = lock(&self.audio);
        let audio = match current.as_ref() {
            Some(a) => a.clone(),
            None => {
                let a = Arc::new(Audio {
                    bands: std::array::from_fn(|_| AtomicU32::new(silence())),
                    peak: AtomicU32::new(silence()),
                    leases: AtomicUsize::new(0),
                    stop: AtomicBool::new(false),
                });
                let (hub, shared) = (self.clone(), a.clone());
                let spawned = std::thread::Builder::new().name("ogh-audio".into()).spawn(move || {
                    match hub.sources.open_audio() {
                        Ok(src) => audio_thread(&hub, &shared, src),
                        Err(e) => hub.failed("sound", &e),
                    }
                });
                if let Err(e) = spawned {
                    self.failed("sound", &e.to_string());
                }
                *current = Some(a.clone());
                a
            }
        };
        audio.leases.fetch_add(1, Ordering::SeqCst);
        drop(current);
        AudioLease { hub: self.clone(), audio }
    }

    /// A small picture of the screen as a BMP file (region editor). Blocks:
    /// call it on a blocking thread.
    pub(crate) fn preview(&self) -> Result<Vec<u8>, String> {
        let mut src = self.sources.open_screen()?;
        super::screen::preview(src.as_mut())
    }

    /// Capture threads running (tests).
    pub(crate) fn running(&self) -> (bool, bool) {
        (lock(&self.screen).is_some(), lock(&self.audio).is_some())
    }
}

/// Regions of one device being sampled.
pub(crate) struct ScreenLease {
    hub: Arc<Hub>,
    screen: Arc<Screen>,
    slots: [Option<u8>; MAX_ZONES],
}

impl ScreenLease {
    /// Average colour of the region of zone `i` (its rank), `None` before
    /// the first picture or when the screen cannot be read.
    pub(crate) fn color(&self, i: usize) -> Option<Rgb8> {
        let slot = usize::from(self.slots.get(i).copied().flatten()?);
        let v = self.screen.colors[slot].load(Ordering::Relaxed);
        (v != 0).then_some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
    }
}

impl Drop for ScreenLease {
    fn drop(&mut self) {
        let mut current = lock(&self.hub.screen);
        let mut taken = lock(&self.screen.slots);
        for slot in self.slots.iter().flatten() {
            taken[usize::from(*slot)] = None;
        }
        if taken.iter().all(Option::is_none) {
            self.screen.stop.store(true, Ordering::SeqCst);
            if current.as_ref().is_some_and(|s| Arc::ptr_eq(s, &self.screen)) {
                *current = None;
            }
        }
    }
}

/// The sound analysis, for one device.
pub(crate) struct AudioLease {
    hub: Arc<Hub>,
    audio: Arc<Audio>,
}

impl AudioLease {
    /// Band levels (dBFS) into `out`; returns the adaptive reference.
    pub(crate) fn bands(&self, out: &mut [f32; BANDS]) -> f32 {
        for (o, b) in out.iter_mut().zip(&self.audio.bands) {
            *o = f32::from_bits(b.load(Ordering::Relaxed));
        }
        f32::from_bits(self.audio.peak.load(Ordering::Relaxed))
    }
}

impl Drop for AudioLease {
    fn drop(&mut self) {
        let mut current = lock(&self.hub.audio);
        if self.audio.leases.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.audio.stop.store(true, Ordering::SeqCst);
            if current.as_ref().is_some_and(|a| Arc::ptr_eq(a, &self.audio)) {
                *current = None;
            }
        }
    }
}

/// Sleeps `d`, waking early when `stop` is set.
fn nap(d: Duration, stop: &AtomicBool) {
    let end = Instant::now() + d;
    loop {
        let now = Instant::now();
        if now >= end || stop.load(Ordering::SeqCst) {
            return;
        }
        std::thread::sleep((end - now).min(STOP_CHECK));
    }
}

fn screen_thread(hub: &Hub, screen: &Screen, mut src: Box<dyn ScreenSource>) {
    tracing::debug!("screen sampling started");
    let mut runs = [Run::default(); MAX_REGIONS * ROWS];
    let mut owner = [0u8; MAX_REGIONS * ROWS];
    let mut sums: [Sum; MAX_REGIONS] = [[0; 4]; MAX_REGIONS];
    let mut slots: [Slot; MAX_REGIONS] = [None; MAX_REGIONS];
    while !screen.stop.load(Ordering::SeqCst) {
        let started = Instant::now();
        slots.copy_from_slice(&*lock(&screen.slots));
        let rate = slots.iter().flatten().map(|s| s.1).max().unwrap_or(1).max(1);
        let (w, h) = src.size();
        let mut n = 0;
        for (i, slot) in slots.iter().enumerate() {
            if let Some((region, _)) = slot {
                let k = plan(region, w, h, &mut runs[n..]);
                owner[n..n + k].fill(i as u8);
                n += k;
            }
        }
        sums.iter_mut().for_each(|s| *s = [0; 4]);
        match src.read(&runs[..n], &mut |j, px| accumulate(px, &mut sums[usize::from(owner[j])])) {
            Ok(true) => {
                for (i, slot) in slots.iter().enumerate() {
                    if let (Some(_), Some([r, g, b])) = (slot, average(&sums[i])) {
                        let v = 1 << 24 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b);
                        screen.colors[i].store(v, Ordering::Relaxed);
                    }
                }
            }
            Ok(false) => {}
            Err(e) => {
                hub.failed("screen", &e);
                break;
            }
        }
        nap((Duration::from_secs(1) / u32::from(rate)).saturating_sub(started.elapsed()), &screen.stop);
    }
    tracing::debug!("screen sampling stopped");
}

fn audio_thread(hub: &Hub, audio: &Audio, mut src: Box<dyn AudioSource>) {
    tracing::debug!(rate = src.sample_rate(), "sound analysis started");
    let mut analyzer = Analyzer::new(src.sample_rate());
    let mut buf = [0.0f32; 1024];
    let mut bands = [SILENCE_DB; BANDS];
    let mut peak = SILENCE_DB;
    let mut last = Instant::now();
    let mut heard = Instant::now();
    while !audio.stop.load(Ordering::SeqCst) {
        let n = match src.read(&mut buf) {
            Ok(n) => n,
            Err(e) => {
                hub.failed("sound", &e);
                break;
            }
        };
        if n == 0 {
            if heard.elapsed() > QUIET {
                audio.bands.iter().for_each(|b| b.store(silence(), Ordering::Relaxed));
            }
            continue;
        }
        heard = Instant::now();
        analyzer.push(&buf[..n], &mut bands, |b| {
            let now = Instant::now();
            let loudest = b.iter().copied().fold(SILENCE_DB, f32::max);
            peak = next_peak(peak, loudest, (now - last).as_secs_f32());
            last = now;
            for (o, v) in audio.bands.iter().zip(b) {
                o.store(v.to_bits(), Ordering::Relaxed);
            }
            audio.peak.store(peak.to_bits(), Ordering::Relaxed);
        });
    }
    tracing::debug!("sound analysis stopped");
}

#[cfg(test)]
mod tests {
    use super::Hub;
    use crate::capture::{AudioSource, CaptureSources, Run, ScreenSource};
    use ogh_model::lighting_adv::Region;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    struct Grey;

    impl ScreenSource for Grey {
        fn size(&self) -> (u32, u32) {
            (64, 32)
        }
        fn read(&mut self, runs: &[Run], each: &mut dyn FnMut(usize, &[u8])) -> Result<bool, String> {
            let row = [100u8; 64 * 4];
            for (i, r) in runs.iter().enumerate() {
                each(i, &row[..(r.x1 - r.x0) as usize * 4]);
            }
            Ok(true)
        }
    }

    struct Silent;

    impl AudioSource for Silent {
        fn sample_rate(&self) -> u32 {
            48_000
        }
        fn read(&mut self, out: &mut [f32]) -> Result<usize, String> {
            std::thread::sleep(Duration::from_millis(5));
            out.fill(0.0);
            Ok(out.len())
        }
    }

    fn wait(what: &str, mut f: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !f() {
            assert!(Instant::now() < end, "timed out: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Capture runs only while leased; the source is opened once per run.
    #[test]
    fn threads_live_while_leased() {
        let opened = Arc::new(AtomicUsize::new(0));
        let count = opened.clone();
        let hub = Hub::new(CaptureSources {
            screen: Some(Arc::new(move || {
                count.fetch_add(1, Ordering::SeqCst);
                Ok(Box::new(Grey) as Box<dyn ScreenSource>)
            })),
            audio: Some(Arc::new(|| Ok(Box::new(Silent) as Box<dyn AudioSource>))),
        });
        assert_eq!(hub.running(), (false, false));
        let a = hub.screen(&[Some((Region::FULL, 30)), None]);
        let b = hub.screen(&[Some((Region::NEW, 30))]);
        wait("colours", || a.color(0).is_some() && b.color(0).is_some());
        assert_eq!((a.color(0), a.color(1)), (Some([100, 100, 100]), None));
        assert_eq!(opened.load(Ordering::SeqCst), 1, "one thread for both devices");
        drop(a);
        assert_eq!(hub.running(), (true, false));
        drop(b);
        assert_eq!(hub.running(), (false, false), "stopped with the last lease");

        let sound = hub.audio();
        let mut bands = [0.0; super::BANDS];
        let peak = sound.bands(&mut bands);
        assert!(bands.iter().all(|b| *b <= -100.0) && peak <= -100.0);
        drop(sound);
        assert_eq!(hub.running(), (false, false));
    }

    #[test]
    fn a_missing_source_leaves_the_zones_dark() {
        let hub = Hub::new(CaptureSources {
            screen: Some(Arc::new(|| Err("no display".into()))),
            audio: None,
        });
        let lease = hub.screen(&[Some((Region::FULL, 10))]);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(lease.color(0), None);
        assert!(hub.preview().is_err());
    }
}
