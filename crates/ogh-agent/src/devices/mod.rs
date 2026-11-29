//! Device management: discovery, identity, one I/O thread per device.

pub mod catalog;
pub mod convert;

use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{mpsc as std_mpsc, Mutex};

use ogh_hid::features::color_led::{effect_id, ramp, LedEffect};
use ogh_hid::features::onboard::OnboardMode;
use ogh_hid::sim::{SimHandle, SIM_G502_PATH};
use ogh_hid::{Device, DeviceIdentity, DpiExtState, DpiState, LightingZone, ReportRateState};
use ogh_model::{DeviceInfo, MouseInfo};
use tokio::sync::oneshot;

use crate::db::lock;
use crate::error::{ApiError, ApiResult};
use crate::lighting_fx::{Frame, MAX_ZONES};

/// What was learnt about a device when it was opened.
#[derive(Debug, Clone)]
pub struct Probe {
    /// Identity (name, unit id, features…).
    pub identity: DeviceIdentity,
    /// Sensor DPI, when the device has 0x2201.
    pub dpi: Option<DpiState>,
    /// X / Y DPI and LOD, when the device has 0x2202 (F-DPI-12).
    pub dpi_ext: Option<DpiExtState>,
    /// Report rate, when the device has 0x8060.
    pub report_rate: Option<ReportRateState>,
    /// Wireless report rate, when the device has 0x8061 with wireless
    /// rates (F-DPI-11).
    pub wireless_report_rate: Option<ReportRateState>,
    /// LED zones, when the device has 0x8070.
    pub zones: Vec<LightingZone>,
    /// Running from onboard memory.
    pub onboard_mode: bool,
    /// 0x1815 HostsInfo capability mask, when the device has it (F-PAI-05).
    pub host_capabilities: Option<u8>,
    /// 0x8123 force feedback of a racing wheel (F-WHL-01).
    pub wheel: Option<ogh_hid::features::force_feedback::State>,
}

/// Reads everything the agent needs from a freshly opened device
/// (blocking; failures of optional features are ignored).
pub fn probe(dev: &mut Device) -> Probe {
    use ogh_hid::features::{force_feedback, ids};
    let identity = dev.info().clone();
    let dpi = dev
        .has_feature(ids::ADJUSTABLE_DPI)
        .then(|| dev.dpi().ok())
        .flatten();
    let dpi_ext = dev
        .has_feature(ids::EXTENDED_ADJUSTABLE_DPI)
        .then(|| dev.dpi_ext().ok())
        .flatten();
    let report_rate = dev
        .has_feature(ids::ADJUSTABLE_REPORT_RATE)
        .then(|| dev.report_rate().ok())
        .flatten();
    let wireless_report_rate = dev
        .has_feature(ids::EXTENDED_REPORT_RATE)
        .then(|| dev.wireless_report_rate().ok().flatten())
        .flatten();
    let zones = if dev.has_feature(ids::COLOR_LED_EFFECTS) {
        dev.lighting_zones().unwrap_or_default()
    } else {
        Vec::new()
    };
    let onboard_mode = dev.has_feature(ids::ONBOARD_PROFILES)
        && matches!(dev.onboard_mode(), Ok(OnboardMode::Onboard));
    let host_capabilities = dev
        .has_feature(ids::HOSTS_INFO)
        .then(|| dev.host_capabilities().ok())
        .flatten();
    // Only the wheels the Linux kernel drives with 0x8123 (G920, G923 for
    // Xbox): the others are left alone.
    let wheel = (dev.has_feature(ids::FORCE_FEEDBACK) && force_feedback::supported_pid(identity.pid))
        .then(|| dev.force_feedback().ok())
        .flatten();
    // Technical summary for diagnostic reports: what the device exposes,
    // so a problem on a model we do not own can be understood from the log.
    let features: Vec<String> = identity
        .features
        .iter()
        .map(|f| format!("{:02X}:{:04X}v{}", f.index, f.id, f.version))
        .collect();
    let onboard = dev
        .has_feature(ids::ONBOARD_PROFILES)
        .then(|| dev.onboard_description().map_or_else(|e| format!("error: {e}"), |d| format!("{d:?}")));
    tracing::info!(
        name = %identity.name,
        pid = format!("{:04X}", identity.pid),
        index = identity.device_index,
        protocol = ?identity.protocol,
        model = ?identity.model_id,
        firmware = ?identity.firmware,
        features = %features.join(" "),
        onboard = ?onboard,
        onboard_mode,
        dpi = ?dpi,
        zones = zones.len(),
        "device probed"
    );
    Probe {
        identity,
        dpi,
        dpi_ext,
        report_rate,
        wireless_report_rate,
        zones,
        onboard_mode,
        host_capabilities,
        wheel,
    }
}

/// Registry path of the device at `index` of the receiver at `receiver`.
pub fn paired_path(receiver: &str, index: u8) -> String {
    format!("{receiver}#{index}")
}

/// The receiver path of a [`paired_path`] (`None` for a corded device).
pub fn receiver_of(path: &str) -> Option<&str> {
    let (r, i) = path.rsplit_once('#')?;
    i.parse::<u8>().ok().filter(|i| ogh_hid::transport::RECEIVER_SLOTS.contains(i)).map(|_| r)
}

/// An opened, probed device not yet registered.
pub struct Opened {
    device: Device,
    sim: Option<SimHandle>,
    probe: Probe,
    path: String,
}

impl Opened {
    /// Opens and probes a device by path (blocking).
    pub fn open(path: &str) -> ogh_hid::Result<Self> {
        if path == SIM_G502_PATH {
            return Self::simulated();
        }
        let mut device = Device::open_path(path)?;
        let probe = probe(&mut device);
        Ok(Self {
            device,
            sim: None,
            probe,
            path: path.to_owned(),
        })
    }

    /// A device found behind a receiver: registered under
    /// `<receiver path>#<index>`.
    pub fn paired(mut device: Device, receiver_path: &str, index: u8) -> Self {
        let probe = probe(&mut device);
        Self { device, sim: None, probe, path: paired_path(receiver_path, index) }
    }

    /// Opens a fresh simulated G502 HERO (blocking).
    pub fn simulated() -> ogh_hid::Result<Self> {
        Self::simulated_device(ogh_hid::sim::SimDevice::g502_hero())
    }

    /// Opens an emulated device (e.g. a wireless variant; blocking).
    pub fn simulated_device(dev: ogh_hid::sim::SimDevice) -> ogh_hid::Result<Self> {
        let (mut device, sim) = Device::open_simulated_device(dev)?;
        let probe = probe(&mut device);
        Ok(Self {
            device,
            sim: Some(sim),
            probe,
            path: SIM_G502_PATH.to_owned(),
        })
    }
}

/// Work for a device thread: any call, or a lighting frame sent as is
/// (no boxed closure, no one-shot reply: about 30 per second).
enum Job {
    Call(Box<dyn FnOnce(&mut Device) + Send>),
    Frame(FrameJob, FrameReply),
}

/// Handle on the I/O thread owning a device. The thread sleeps in `recv`
/// until a job arrives and exits when every handle is dropped.
#[derive(Clone)]
pub struct DeviceWorker {
    tx: std_mpsc::Sender<Job>,
}

impl DeviceWorker {
    fn spawn(mut device: Device, name: &str) -> std::io::Result<Self> {
        let (tx, rx) = std_mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name(format!("ogh-hid-{name}"))
            .stack_size(256 * 1024)
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    match job {
                        Job::Call(f) => f(&mut device),
                        Job::Frame(frame, reply) => reply.send(frame.write(&mut device)),
                    }
                }
            })?;
        Ok(Self { tx })
    }

    /// Runs `f` on the device thread.
    pub async fn call<R, F>(&self, f: F) -> ApiResult<R>
    where
        R: Send + 'static,
        F: FnOnce(&mut Device) -> R + Send + 'static,
    {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Job::Call(Box::new(move |d| {
                let _ = tx.send(f(d));
            })))
            .map_err(|_| stopped())?;
        rx.await.map_err(|_| stopped())
    }
}

fn stopped() -> ApiError {
    ApiError::runtime("device thread stopped")
}

/// One frame of a software lighting effect (F-LGT-06) or of a game's
/// lighting (F-INT-05): FIXED colours, not persisted, ramp NO.
#[derive(Debug, Clone)]
pub(crate) struct FrameJob {
    /// `(zone index, colour)`, the first `len` meaningful.
    pub frame: Frame,
    /// Zones whose colour changed (the only ones written).
    pub changed: [bool; MAX_ZONES],
    pub len: usize,
    /// Lights off after inactivity (F-LGT-14/17), checked before each zone:
    /// a frame queued before the lights went off must not light them again.
    pub asleep: Option<tokio::sync::watch::Receiver<bool>>,
}

impl FrameJob {
    fn write(&self, d: &mut Device) -> ogh_hid::Result<()> {
        for (i, (zone, color)) in self.frame.iter().enumerate().take(self.len) {
            if !self.changed[i] {
                continue;
            }
            if self.asleep.as_ref().is_some_and(|a| *a.borrow()) {
                break;
            }
            let params = LedEffect::Fixed { color: *color }.with_ramp(ramp::NO);
            d.set_zone_effect_raw(*zone, effect_id::FIXED, &params, false)?;
        }
        Ok(())
    }
}

/// Answer of a frame: `None` when the device thread dropped the job.
type FrameAnswer = (u32, Option<ogh_hid::Result<()>>);

/// Where the device thread answers a frame; answers `None` if the job is
/// dropped unanswered (the thread stopped), so the writer never hangs.
struct FrameReply {
    tx: Option<tokio::sync::mpsc::UnboundedSender<FrameAnswer>>,
    seq: u32,
}

impl FrameReply {
    fn send(mut self, r: ogh_hid::Result<()>) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send((self.seq, Some(r)));
        }
    }
}

impl Drop for FrameReply {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send((self.seq, None));
        }
    }
}

/// Writes lighting frames on device threads. Its answer channel is made
/// once: a frame allocates nothing (the channel reuses its blocks).
pub(crate) struct FrameWriter {
    tx: tokio::sync::mpsc::UnboundedSender<FrameAnswer>,
    rx: tokio::sync::mpsc::UnboundedReceiver<FrameAnswer>,
    seq: u32,
}

impl FrameWriter {
    pub(crate) fn new() -> Self {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        Self { tx, rx, seq: 0 }
    }

    /// Writes `job` on the thread of `worker`; `Err` when it is gone.
    pub(crate) async fn write(&mut self, worker: &DeviceWorker, job: FrameJob) -> ApiResult<ogh_hid::Result<()>> {
        self.seq = self.seq.wrapping_add(1);
        let reply = FrameReply { tx: Some(self.tx.clone()), seq: self.seq };
        worker.tx.send(Job::Frame(job, reply)).map_err(|_| stopped())?;
        // Answers of frames whose wait was cancelled are skipped.
        loop {
            match self.rx.recv().await {
                Some((seq, answer)) if seq == self.seq => return answer.ok_or_else(stopped),
                Some(_) => {}
                None => return Err(stopped()),
            }
        }
    }
}

/// A registered device (connected or not).
struct Entry {
    info: DeviceInfo,
    path: String,
    connected: bool,
    worker: Option<DeviceWorker>,
    sim: Option<SimHandle>,
    probe: Probe,
}

/// A connected device, as handed to handlers.
#[derive(Clone)]
pub struct Connected {
    /// Its `Device.Info`.
    pub info: DeviceInfo,
    /// I/O thread.
    pub worker: DeviceWorker,
    /// Probe results.
    pub probe: Probe,
}

impl Connected {
    /// `mouse.Info`, for devices with a DPI sensor.
    pub fn mouse_info(&self) -> Option<MouseInfo> {
        catalog::mouse_info(&self.probe)
    }
}

/// Registry of the devices seen during this session.
///
/// Ids are `dev00000000`, `dev00000001`… in order of first appearance; a
/// device that comes back (same signature) gets its id back, like G HUB.
#[derive(Default)]
pub struct DeviceManager {
    entries: Mutex<Vec<Entry>>,
    next: AtomicU32,
}

impl DeviceManager {
    /// Registers an opened device; returns its `Device.Info`.
    pub fn insert(&self, opened: Opened) -> std::io::Result<DeviceInfo> {
        let Opened {
            device,
            sim,
            probe,
            path,
        } = opened;
        let mut entries = lock(&self.entries);
        let draft = catalog::device_info("", &path, &probe);
        let reuse = entries
            .iter()
            .position(|e| !e.connected && e.info.device_signature == draft.device_signature);
        let id = match reuse {
            Some(i) => entries[i].info.id.clone(),
            None => format!("dev{:08}", self.next.fetch_add(1, Ordering::Relaxed)),
        };
        let mut info = draft;
        info.id = id.clone();
        let worker = DeviceWorker::spawn(device, &id)?;
        let entry = Entry {
            info: info.clone(),
            path,
            connected: true,
            worker: Some(worker),
            sim,
            probe,
        };
        match reuse {
            Some(i) => entries[i] = entry,
            None => entries.push(entry),
        }
        Ok(info)
    }

    /// Marks a device disconnected (its I/O thread ends); returns its
    /// info with `state = ABSENT`.
    pub fn detach(&self, id: &str) -> Option<DeviceInfo> {
        let mut entries = lock(&self.entries);
        let e = entries
            .iter_mut()
            .find(|e| e.info.id == id && e.connected)?;
        e.connected = false;
        e.worker = None;
        e.sim = None;
        e.info.state = "ABSENT".into();
        Some(e.info.clone())
    }

    /// Id of the connected device opened from `path`.
    pub fn id_of_path(&self, path: &str) -> Option<String> {
        lock(&self.entries)
            .iter()
            .find(|e| e.connected && e.path == path)
            .map(|e| e.info.id.clone())
    }

    /// Paths of connected (non simulated) devices.
    pub fn hardware_paths(&self) -> HashSet<String> {
        lock(&self.entries)
            .iter()
            .filter(|e| e.connected && e.sim.is_none())
            .map(|e| e.path.clone())
            .collect()
    }

    /// `Device.Info` of every connected device.
    pub fn connected(&self) -> Vec<DeviceInfo> {
        lock(&self.entries)
            .iter()
            .filter(|e| e.connected)
            .map(|e| e.info.clone())
            .collect()
    }

    /// Connected devices with their workers.
    pub fn connected_handles(&self) -> Vec<Connected> {
        lock(&self.entries)
            .iter()
            .filter_map(|e| {
                Some(Connected {
                    info: e.info.clone(),
                    worker: e.worker.clone()?,
                    probe: e.probe.clone(),
                })
            })
            .collect()
    }

    /// A connected device: `NO_SUCH_PATH` for an id never seen,
    /// `NOT_CONNECTED` for a device that went away.
    pub fn get(&self, id: &str) -> ApiResult<Connected> {
        let entries = lock(&self.entries);
        let e = entries
            .iter()
            .find(|e| e.info.id == id)
            .ok_or_else(ApiError::no_such_path)?;
        match (&e.worker, e.connected) {
            (Some(w), true) => Ok(Connected {
                info: e.info.clone(),
                worker: w.clone(),
                probe: e.probe.clone(),
            }),
            _ => Err(ApiError::not_connected(id)),
        }
    }

    /// Sets the `state` of connected device `id` (`INITIALIZING`, `ACTIVE`…).
    pub fn set_state(&self, id: &str, state: &str) -> Option<DeviceInfo> {
        let mut entries = lock(&self.entries);
        let e = entries.iter_mut().find(|e| e.info.id == id && e.connected)?;
        e.info.state = state.into();
        Some(e.info.clone())
    }

    /// Updates the cached onboard-mode flag of a device.
    pub fn set_onboard_flag(&self, id: &str, onboard: bool) -> Option<DeviceInfo> {
        let mut entries = lock(&self.entries);
        let e = entries.iter_mut().find(|e| e.info.id == id)?;
        e.info.onboard_mode = onboard;
        e.probe.onboard_mode = onboard;
        Some(e.info.clone())
    }

    /// Simulator handle of a simulated device.
    pub fn sim_handle(&self, id: &str) -> Option<SimHandle> {
        lock(&self.entries)
            .iter()
            .find(|e| e.info.id == id && e.connected)
            .and_then(|e| e.sim.clone())
    }
}

#[cfg(test)]
mod paired_tests {
    use super::{paired_path, receiver_of};

    #[test]
    fn paired_paths() {
        let p = paired_path(r"\\?\HID#VID_046D&PID_C539&MI_02#7&1&0000#{4d1e55b2}", 3);
        assert_eq!(receiver_of(&p), Some(r"\\?\HID#VID_046D&PID_C539&MI_02#7&1&0000#{4d1e55b2}"));
        assert_eq!(receiver_of("/dev/hidraw3#1"), Some("/dev/hidraw3"));
        assert_eq!(receiver_of("/dev/hidraw3"), None);
        assert_eq!(receiver_of("/dev/hidraw3#9"), None, "slots 1–6 only");
        assert_eq!(receiver_of(r"\\?\HID#VID_046D&PID_C08B&MI_01&Col05#8&2e27e18a&0&0004#{4d1e55b2-f16f-11cf-88cb-001111000030}"), None);
    }
}
