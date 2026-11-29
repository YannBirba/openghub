//! Local view-model mirroring `docs/data-model.md`, filled with demo data.
//!
//! This stands in for the agent until `ogh-model` / `ogh-protocol` are wired
//! in. Shapes follow G HUB's entities (Application → Profile → Assignment
//! slot→card, Card, Device + capabilities, Configuration) so the swap is a
//! mapping exercise rather than a redesign.

use std::collections::HashMap;

use ogh_model::lighting_keyframe::Keyframes;

use crate::macros::{Lane, MacroDef, RepeatMode, Step};

/// Device family, as `deviceType` in `/devices/list`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeviceType {
    Mouse,
    Keyboard,
    Headset,
    Camera,
}

/// `displayConnectionType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionType {
    Usb,
    Lightspeed,
    Bluetooth,
}

impl ConnectionType {
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Usb => "CONNECTION_TYPE_USB",
            Self::Lightspeed => "CONNECTION_TYPE_LIGHTSPEED",
            Self::Bluetooth => "CONNECTION_TYPE_BLUETOOTH",
        }
    }
}

/// Lighting zone (`zoneType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ZoneType {
    Primary,
    Branding,
}

impl ZoneType {
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Primary => "DEVICE_LIGHTING_ZONE_NAME_PRIMARY",
            Self::Branding => "DEVICE_LIGHTING_ZONE_NAME_BRANDING",
        }
    }
}

/// Firmware lighting effect (`effects[].id`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Off,
    Fixed,
    Cycle,
    Breathing,
    /// Software effects (F-LGT-06): animated by the agent.
    Colorwave,
    Ripple,
    Kitt,
    Decomposition,
    /// G HUB's advanced effects, animated by the agent: stars (F-LGT-11),
    /// an echo of each press (F-LGT-11), the screen (F-LGT-09) and the
    /// system sound (F-LGT-10).
    Starlight,
    EchoPress,
    ScreenSampler,
    AudioVisualizer,
    /// F-LGT-08: G HUB's keyframe animation (`KEYFRAME`), edited in its
    /// timeline overlay and animated by the agent.
    Keyframe,
    /// F-LGT-19: G HUB's onboard animation (`CUSTOM`, played from an
    /// onboard effect slot). Read from cards only, never offered.
    Custom,
}

impl Effect {
    pub const ALL: [Effect; 13] = [
        Effect::Off,
        Effect::Fixed,
        Effect::Cycle,
        Effect::Breathing,
        Effect::Colorwave,
        Effect::Ripple,
        Effect::Kitt,
        Effect::Decomposition,
        Effect::Starlight,
        Effect::EchoPress,
        Effect::ScreenSampler,
        Effect::AudioVisualizer,
        Effect::Keyframe,
    ];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Off => "OGH_EFFECT_OFF",
            Self::Fixed => "FIXED",
            Self::Cycle => "CYCLE",
            Self::Breathing => "BREATHING",
            Self::Colorwave => "COLOR_WAVE",
            Self::Ripple => "LIGHTING_EFFECT_RIPPLE",
            Self::Kitt => "KITT",
            Self::Decomposition => "DECOMPOSITION",
            Self::Starlight => "LIGHTING_EFFECT_STARLIGHT",
            Self::EchoPress => "LIGHTING_EFFECT_ECHO_PRESS",
            Self::ScreenSampler => "DEVICE_LIGHTING_EFFECT_NAME_SCREEN_SAMPLER",
            Self::AudioVisualizer => "DEVICE_LIGHTING_EFFECT_NAME_AUDIO_VISUALIZER",
            Self::Keyframe => "ANIMATION",
            Self::Custom => "DEVICE_SETTINGS_ONBOARD_LIGHTING_LABEL",
        }
    }

    /// Effects with a rate (period).
    pub fn is_animated(self) -> bool {
        // The keyframe animation has its own speed, in its editor.
        !matches!(self, Self::Off | Self::Fixed | Self::ScreenSampler | Self::AudioVisualizer | Self::Keyframe)
    }

    /// Effects with a colour of their own.
    pub fn has_color(self) -> bool {
        matches!(
            self,
            Self::Fixed | Self::Breathing | Self::Ripple | Self::Kitt | Self::Starlight | Self::EchoPress | Self::AudioVisualizer
        )
    }

    /// Effects with a second colour (`bg` of [`ZoneLighting`]): KITT's
    /// background, the starlight sky, the echo's rest colour, the
    /// background of the screen sampler and audio visualizer.
    pub fn has_background(self) -> bool {
        matches!(self, Self::Kitt | Self::Starlight | Self::EchoPress | Self::ScreenSampler | Self::AudioVisualizer)
    }

    /// Effects with a brightness (G HUB's `rippleParams` and the advanced
    /// effects' metadata have none).
    pub fn has_brightness(self) -> bool {
        !matches!(
            self,
            Self::Off
                | Self::Ripple
                | Self::Starlight
                | Self::EchoPress
                | Self::ScreenSampler
                | Self::AudioVisualizer
                | Self::Keyframe
        )
    }
}

/// A saved lighting effect (F-LGT-22, `/lighting/effect/*`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedEffect {
    pub id: String,
    pub name: String,
    /// `info.effects` of the saved effect (one per zone).
    pub effects: Vec<serde_json::Value>,
}

/// Which side of the illustration a hotspot label sits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// A configurable control on the device image, mirroring the per-slot
/// `marker {x,y}` / `label {x,y}` image metadata. Positions are relative to
/// the illustration box (0..1).
#[derive(Clone, Debug)]
pub struct Hotspot {
    /// Slot suffix, combined with the device `slot_prefix` (`g502hero_g4_m1`).
    pub slot: &'static str,
    pub marker: (f32, f32),
    pub side: Side,
    /// Card assigned when the profile has no explicit assignment.
    pub default_card: &'static str,
}

/// Where a lighting zone glows on the illustration (relative, 0..1).
#[derive(Clone, Debug)]
pub struct ZoneSpot {
    pub zone: ZoneType,
    pub center: (f32, f32),
    pub size: (f32, f32),
}

/// F-DPI-11: a device's wireless report rate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WirelessRate {
    /// Chosen rate, Hz.
    pub rate: u32,
    /// Wireless rates of the device, Hz, ascending.
    pub rates: Vec<u32>,
    /// The receiver in use carries at most 1 kHz (G HUB's 2 kHz warning).
    pub receiver_limited: bool,
}

impl WirelessRate {
    /// Rates offered in the menu: above 1 kHz only when the receiver
    /// carries them (G HUB disables them otherwise).
    pub fn offered(&self) -> Vec<u32> {
        self.rates.iter().copied().filter(|hz| !self.receiver_limited || *hz <= 1000).collect()
    }

    /// The receiver limit hides rates of this device (warning shown).
    pub fn warns(&self) -> bool {
        self.receiver_limited && self.rates.iter().any(|hz| *hz > 1000)
    }
}

#[derive(Clone, Debug)]
pub struct DpiCaps {
    pub min: u32,
    pub max: u32,
    pub step: u32,
    pub default_dpi: u32,
    pub report_rates: Vec<u32>,
    pub max_levels: usize,
    /// F-DPI-12: X/Y and LOD columns (`None`: the sensor has no 0x2202).
    pub advanced: Option<crate::dpi_advanced::AdvancedDpiCaps>,
}

/// Subset of `capabilities`.
#[derive(Clone, Debug, Default)]
pub struct Capabilities {
    pub dpi: Option<DpiCaps>,
    pub lighting_zones: Vec<ZoneSpot>,
    pub onboard_profiles: Option<usize>,
    pub assignments: bool,
    /// Number of M-states (memory banks); 0 or 1 means none.
    pub mstates: u8,
    pub webcam: bool,
    pub angle_snapping: bool,
    /// F-BAT-02: sleep timer control (`sleepTimer` / `powerOffTimer`).
    pub sleep_timer: crate::sleep_timer::Kind,
    /// DPI level LEDs (G HUB `dpiLighting`): "DPI always on" switch.
    pub dpi_lighting: bool,
    /// G HUB `hasBatteryStatus`: the "Battery Level" card is offered.
    pub battery_status: bool,
    /// G HUB `excludeGShift`: no G-Shift card for this device.
    pub exclude_g_shift: bool,
}

/// One on-board profile slot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnboardSlot {
    pub name: String,
    pub empty: bool,
    pub enabled: bool,
    pub used_percent: u8,
}

/// A connected device (`deviceInfos[]`).
#[derive(Clone, Debug)]
pub struct Device {
    pub id: String,
    pub pid: u16,
    pub model_id: &'static str,
    pub display_name: String,
    pub device_type: DeviceType,
    pub connection: ConnectionType,
    pub slot_prefix: &'static str,
    pub signature: String,
    pub firmware: &'static str,
    pub battery: Option<u8>,
    pub charging: bool,
    pub capabilities: Capabilities,
    pub hotspots: Vec<Hotspot>,
    pub onboard_mode: bool,
    pub onboard_active: usize,
    /// Slots of the on-board memory, as the agent reports them.
    pub onboard_slots: Vec<OnboardSlot>,
    /// Share of the on-board memory in use, percent.
    pub onboard_storage: u8,
    pub angle_snapping: bool,
    /// F-DPI-11: wireless report rate (`/wireless/<id>/report_rate`), for
    /// devices with the `wirelessReportRate` capability.
    pub wireless_rate: Option<WirelessRate>,
    /// DPI level LEDs stay lit (`/mouse/<id>/dpi_always_on`).
    pub dpi_always_on: bool,
    /// Agent device model (`deviceModel`, without colour variant).
    pub device_model: String,
    /// F-NOT-08: desktop notifications on for this device model
    /// (`/notifications/devices/config`).
    pub notifications: bool,
    /// F-BAT-02: `/battery/<id>/sleep_timer`, minutes.
    pub sleep_timer: crate::sleep_timer::SleepTimer,
    /// F-LGT-17: power-saving effect after this many minutes idle
    /// (`inactivity.seconds`, `0`: never) …
    pub dim_after_minutes: u32,
    /// … the lighting dimmed to this percentage (`brightness` × 100).
    pub dim_brightness: u8,
    /// F-LGT-17: "turn off all lighting after", in minutes (`0`: never),
    /// from `sleep.seconds` of `/lighting/<id>/power_saving`; `None`: not
    /// set, the global inactivity setting decides.
    pub lights_off_minutes: Option<u32>,
    pub simulated: bool,
    /// `thumbnail` from the agent (`pipeline://…`), if any.
    pub thumbnail: Option<String>,
    /// Agent state (`ACTIVE`, `INITIALIZING`, `NOT_CONNECTED`…; F-HOM-02).
    pub state: String,
    /// Blocker type of a `BLOCKED` device (`MISSING_DRIVER`…; F-HOM-14).
    pub blocker: Option<String>,
    /// F-HOM-11: child of another device (`isSubdevice`).
    pub subdevice: bool,
    /// F-DEV-08: no panel to show (`capabilities.nonInteractive`).
    pub non_interactive: bool,
    /// F-ASG-19 / F-ASG-20: Fn inversion and game mode of a keyboard.
    pub keyboard: crate::keyboard::KeyboardState,
    /// F-PAI-05: hosts of a multi-host device (`None`: not one).
    pub hosts: Option<crate::hosts::Hosts>,
    /// F-WHL-01: racing wheel settings (`None`: not a wheel).
    pub wheel: Option<crate::wheel::WheelState>,
}

/// Assignment layer: memory state (M1…Mn) and the G-Shift layer, which
/// G HUB encodes in the slot id (`g502hero_g4_m1`, `…_m1_shifted`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layer {
    /// 1-based M-state.
    pub mstate: u8,
    pub shifted: bool,
}

impl Layer {
    pub const BASE: Layer = Layer { mstate: 1, shifted: false };
}

impl Default for Layer {
    fn default() -> Self {
        Self::BASE
    }
}

impl Device {
    /// Only an active device opens (F-HOM-02).
    pub fn is_ready(&self) -> bool {
        self.state.is_empty() || self.state == "ACTIVE"
    }

    /// Label of a non-active state, shown on its home card (F-HOM-02).
    pub fn state_label_key(&self) -> Option<&'static str> {
        self.status().map(|(label, _)| label)
    }

    /// F-HOM-02 / F-HOM-14: home label of the device state and its help
    /// text key, as G HUB picks them (`deviceState()` switch of its home
    /// card; a `BLOCKED` device "needs assistance", explained by its
    /// blocker type).
    pub fn status(&self) -> Option<(&'static str, Option<&'static str>)> {
        Some(match self.state.as_str() {
            "" | "ACTIVE" => return None,
            "INITIALIZING" => ("HOME_DEVICE_INITIALIZING", None),
            "LOADING_RESOURCES" => ("HOME_DEVICE_LOADING_RESOURCES", None),
            "PENDING" => ("HOME_DEVICE_PENDING", None),
            "REQUIRES_UPDATE" => ("HOME_DEVICE_DFU_REQUIRED", None),
            "DISABLED" => (
                "HOME_DEVICE_DISABLED",
                (self.device_type == DeviceType::Headset).then_some("HOME_DEVICE_AUDIO_DISABLED_TOOLTIP"),
            ),
            "BLOCKED" => (
                "HOME_DEVICE_NEEDS_ASSISTANCE_TITLE",
                Some(match self.blocker.as_deref() {
                    // Linux: the agent cannot open the device without the
                    // udev rule ("reinstall" would not help).
                    Some("MISSING_DRIVER") if cfg!(target_os = "linux") => "OGH_NEEDS_ASSISTANCE_UDEV",
                    Some("REQUIRES_REBOOT") => "HOME_DEVICE_NEEDS_ASSISTANCE_REQUIRES_REBOOT",
                    Some("MISSING_DRIVER") => "HOME_DEVICE_NEEDS_ASSISTANCE_MISSING_DRIVER",
                    Some("MISSING_APO") => "HOME_DEVICE_NEEDS_ASSISTANCE_MISSING_APO",
                    Some("DISABLED_APO") => "HOME_DEVICE_NEEDS_ASSISTANCE_DISABLED_APO",
                    Some("DEVICE_DISABLED") => "HOME_DEVICE_NEEDS_ASSISTANCE_DEVICE_DISABLED",
                    Some("DEVICE_QUARANTINED") => "HOME_DEVICE_NEEDS_ASSISTANCE_DEVICE_QUARANTINED",
                    _ => "HOME_DEVICE_NEEDS_ASSISTANCE_DEFAULT_TOOLTIP",
                }),
            ),
            // NOT_CONNECTED, PRESENT and unknown states: inactive.
            _ => (
                "HOME_DEVICE_NOT_CONNECTED",
                Some(if self.device_type == DeviceType::Headset {
                    "HOME_DEVICE_NOT_CONNECTED_HEADSET_TOOLTIP"
                } else {
                    "HOME_DEVICE_NOT_CONNECTED_TOOLTIP"
                }),
            ),
        })
    }

    /// Slot id on the base layer.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn slot_id(&self, slot: &str) -> String {
        self.slot_id_in(slot, Layer::BASE)
    }

    pub fn slot_id_in(&self, slot: &str, layer: Layer) -> String {
        format!(
            "{}_{}_m{}{}",
            self.slot_prefix,
            slot,
            layer.mstate.max(1),
            if layer.shifted { "_shifted" } else { "" }
        )
    }
}

/// `Application` (game or desktop).
#[derive(Clone, Debug)]
pub struct Application {
    pub id: String,
    /// Name or localisation key (`APPLICATION_NAME_DESKTOP`).
    pub name: String,
    pub is_custom: bool,
    /// `userPaths[0]` / detected executable; `None` for Desktop.
    pub exe_path: Option<String>,
    /// G HUB poster location (`posterUrl` / `posterPath`), if known.
    pub poster_url: Option<String>,
    /// No automatic profile switching for it (F-PRO-07).
    pub disabled: bool,
    /// Command category colours (F-ASG-24), `categoryColors`.
    pub category_colors: Vec<ogh_model::CategoryColor>,
}

impl Application {
    /// The desktop (default) application, recognised by G HUB's name key:
    /// its id differs from one installation to another.
    pub fn is_desktop(&self) -> bool {
        self.name == "APPLICATION_NAME_DESKTOP"
    }
}

/// `Assignment { slotId, cardId }`.
#[derive(Clone, Debug)]
pub struct Assignment {
    pub slot_id: String,
    pub card_id: String,
}

/// `Profile`.
#[derive(Clone, Debug)]
pub struct Profile {
    pub id: String,
    /// Name or localisation key (`PROFILE_NAME_DEFAULT`).
    pub name: String,
    pub application_id: String,
    pub active_for_application: bool,
    pub assignments: Vec<Assignment>,
}

/// Assignment panel tabs (card families).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardCategory {
    Commands,
    Keys,
    Actions,
    Macros,
    System,
}

impl CardCategory {
    pub const ALL: [CardCategory; 5] = [Self::Commands, Self::Keys, Self::Actions, Self::Macros, Self::System];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Commands => "DEVICE_ASSIGNMENTS_TAB_LABEL_COMMANDS",
            Self::Keys => "DEVICE_ASSIGNMENTS_TAB_LABEL_KEYS",
            Self::Actions => "DEVICE_ASSIGNMENTS_TAB_LABEL_ACTIONS",
            Self::Macros => "DEVICE_ASSIGNMENTS_TAB_LABEL_MACROS",
            Self::System => "DEVICE_ASSIGNMENTS_TAB_LABEL_SYSTEM",
        }
    }
}

/// `Card` restricted to the built-in macro cards.
#[derive(Clone, Debug)]
pub struct Card {
    pub id: String,
    /// Name or localisation key.
    pub name: String,
    pub category: CardCategory,
    /// Macro colour (F-MAC-12).
    pub color: Option<[u8; 3]>,
    /// Command category (`card.category`, game commands), F-ASG-24.
    pub group: String,
    /// The key a keystroke card presses (`3`, `Space`), drawn as a keycap.
    pub key: Option<gpui_kit::SharedString>,
}

/// Built-in card id scheme `0f82f693-5b78-4cf5-867e-TTVV00000000`.
pub fn builtin_card_id(tt: u8, vv: u8) -> String {
    format!("0f82f693-5b78-4cf5-867e-{tt:02x}{vv:02x}00000000")
}

/// `MOUSE_SETTINGS` card payload.
#[derive(Clone, Debug, PartialEq)]
pub struct MouseSettings {
    pub report_rate: u32,
    pub dpi_levels: Vec<u32>,
    pub default_index: usize,
    pub shift_dpi: u32,
    /// F-DPI-12: Y / LOD per level, when the sensor offers them.
    pub advanced: Option<crate::dpi_advanced::AdvancedDpi>,
}

/// One zone of a `FIRMWARE_LIGHTING_SETTINGS` card.
#[derive(Clone, Debug, PartialEq)]
pub struct ZoneLighting {
    pub zone: ZoneType,
    pub effect: Effect,
    /// Hue in degrees (0..360).
    pub hue: f32,
    /// Saturation and lightness (0..1); the hue picker uses vivid values,
    /// palettes may set pastel or neutral colours.
    pub sat: f32,
    pub lum: f32,
    /// `cycleParams.periodInMs` / breathing period, 1000–20000 (RIPPLE's
    /// rate: 2–200).
    pub period_ms: u32,
    /// 1–100.
    pub brightness: u8,
    /// KITT's background colour (`kittParams.bgColor`).
    pub bg: crate::lighting::Hsl,
    /// KITT's overlap, 1–100 %.
    pub overlap: u8,
    /// `customParams` of a [`Effect::Custom`] zone.
    pub custom: CustomEffect,
    /// Parameters of the advanced effects.
    pub advanced: AdvancedLighting,
    /// Frames of a [`Effect::Keyframe`] zone (F-LGT-08).
    pub keyframes: Keyframes,
}

/// Colour mode of the audio visualizer offered on zonal devices (G HUB:
/// fixed or reactive; the gradient is for keyboards).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioMode {
    /// `colorModeFixed`: the zone colour, brighter with the sound.
    Fixed,
    /// `colorModeReactive`: from the second colour (quiet) to the zone
    /// colour (loud).
    Reactive,
}

/// F-LGT-09/10/11: parameters of G HUB's advanced effects (colours and
/// speed are the zone's `hue`/`bg`/`period_ms`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdvancedLighting {
    /// Starlight's `starCount`, 5–100.
    pub star_count: u8,
    /// The screen region sampled.
    pub region: ogh_model::lighting_adv::Region,
    /// `colorBoost`, 0–3.
    pub color_boost: f32,
    /// `smoothing`.
    pub smoothing: bool,
    /// Samples per second.
    pub sample_rate_hz: u8,
    /// Audio colour mode.
    pub audio_mode: AudioMode,
    /// "Pulse on bass only" (16–310 Hz).
    pub bass_only: bool,
    /// `audioOptions.boostAmount`, 0–1.
    pub audio_boost: f32,
}

impl Default for AdvancedLighting {
    fn default() -> Self {
        Self {
            star_count: 50,
            region: ogh_model::lighting_adv::Region::FULL,
            color_boost: 0.0,
            smoothing: true,
            sample_rate_hz: ogh_model::lighting_adv::DEFAULT_SAMPLE_RATE_HZ,
            audio_mode: AudioMode::Fixed,
            bass_only: false,
            audio_boost: 0.0,
        }
    }
}

/// F-LGT-19: `customParams {slot, frameRate}` of a `CUSTOM` effect
/// (renderer default `frameRate` 32, i.e. 100 %).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CustomEffect {
    pub slot: u32,
    pub frame_rate: u32,
}

impl Default for CustomEffect {
    fn default() -> Self {
        Self { slot: 0, frame_rate: ogh_model::lighting::custom_effect::BASE_FRAME_RATE }
    }
}

/// Webcam image settings (`IMAGE_SETTINGS` / `CAMERA_SETTINGS`).
#[derive(Clone, Debug, PartialEq)]
pub struct CameraSettings {
    pub zoom: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub auto_focus: bool,
    pub auto_exposure: bool,
}

/// Per (profile, device) configuration.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceConfig {
    pub mouse: Option<MouseSettings>,
    pub lighting: Vec<ZoneLighting>,
    /// Selected animation prefab (index into `lighting::PREFABS`).
    pub animation: Option<usize>,
    pub camera: Option<CameraSettings>,
}

/// `homeLayout`: G HUB's `"grid"` (tiles) and `"list"` (rows), plus Open
/// G HUB's `"carousel"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeLayout {
    Grid,
    List,
    Carousel,
}

impl HomeLayout {
    /// Stored value (`configuration.homeLayout`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Grid => "grid",
            Self::List => "list",
            Self::Carousel => "carousel",
        }
    }

    /// Parses a stored value; unknown ones are G HUB's default, the grid.
    pub fn parse(s: &str) -> Self {
        match s {
            "list" => Self::List,
            "carousel" => Self::Carousel,
            _ => Self::Grid,
        }
    }
}

/// `GET /configuration`.
#[derive(Clone, Debug)]
pub struct Configuration {
    pub autolaunch: bool,
    pub language: String,
    pub notifications_enabled: bool,
    pub low_battery_notifications_enabled: bool,
    pub lock_notifications_enabled: bool,
    pub home_layout: HomeLayout,
    pub animations_enabled: bool,
}

/// The whole mock backend state.
pub struct MockStore {
    pub applications: Vec<Application>,
    pub profiles: Vec<Profile>,
    pub cards: Vec<Card>,
    /// Macros (each also exposed as a `Macros` card under the same id).
    pub macros: Vec<MacroDef>,
    pub devices: Vec<Device>,
    pub configs: HashMap<(String, String), DeviceConfig>,
    pub active_profile: String,
    /// `/profile/persistent`: overrides automatic switching when set.
    pub persistent_profile: Option<String>,
    /// LIGHTSYNC (F-LGT-12): signatures of the devices the active
    /// profile's sync card synchronises (read from the agent).
    pub lighting_synced: Vec<String>,
    pub palette: crate::lighting::PaletteKind,
    pub custom_palette: Vec<crate::lighting::Hsl>,
    /// F-LGT-22: lighting effects saved in the agent.
    pub saved_effects: Vec<SavedEffect>,
    pub configuration: Configuration,
}

pub const DESKTOP_APP: &str = "6a1c3b52-0d6c-4c8e-9b2a-1f7d2e4c9a01";
const GAME_APP: &str = "c2b7e9f4-61a2-4f1d-8e3c-5b9a0d7e2f12";
const EDITOR_APP: &str = "9e4d2a17-3b8c-4f60-a1d5-7c2e8b9f0a23";

/// Titles of the demo catalogue (original names, no real products).
const DEMO_TITLES: &[&str] = &[
    "Star Courier", "Racing Line", "Dungeon Forge", "Pixel Farm", "Orbit Tactics",
    "Midnight Drift", "Code Studio", "Frontier Kings", "Neon Rally", "Deep Salvage",
    "Glass Cannon", "Harbor Tycoon",
];

/// Demo applications (each with its default profile). Beyond the named
/// titles, synthetic entries exercise list virtualisation (`OGH_DEMO_CATALOG=700`).
fn demo_catalog(n: usize) -> (Vec<Application>, Vec<Profile>) {
    const A: &[&str] = &["Iron", "Silent", "Crimson", "Hollow", "Lunar", "Rogue", "Echo", "Velvet", "Static", "Amber"];
    const B: &[&str] = &["Harbor", "Circuit", "Garden", "Protocol", "Summit", "Odyssey", "Arcade", "Frontier", "Signal", "Kingdom"];
    let mut apps = Vec::with_capacity(n);
    let mut profiles = Vec::with_capacity(n);
    for i in 0..n {
        let name = match DEMO_TITLES.get(i) {
            Some(t) => (*t).to_string(),
            None => format!("{} {} {}", A[i % A.len()], B[(i / A.len()) % B.len()], i / (A.len() * B.len()) + 1),
        };
        let id = format!("d3m00000-0000-4000-8000-{i:012x}");
        let file = name.to_lowercase().replace(' ', "_");
        apps.push(Application {
            id: id.clone(),
            name,
            is_custom: false,
            exe_path: Some(format!("C:\\Games\\{file}\\{file}.exe")),
            poster_url: None,
            disabled: false,
            category_colors: Vec::new(),
        });
        profiles.push(Profile {
            id: id.clone(),
            name: "PROFILE_NAME_DEFAULT".into(),
            application_id: id,
            active_for_application: true,
            assignments: vec![],
        });
    }
    (apps, profiles)
}

fn mouse_hotspots() -> Vec<Hotspot> {
    vec![
        Hotspot { slot: "g1", marker: (0.36, 0.22), side: Side::Left, default_card: "02-01" },
        Hotspot { slot: "g2", marker: (0.64, 0.22), side: Side::Right, default_card: "02-02" },
        Hotspot { slot: "g3", marker: (0.50, 0.255), side: Side::Right, default_card: "02-03" },
        Hotspot { slot: "g7", marker: (0.297, 0.343), side: Side::Left, default_card: "04-01" },
        Hotspot { slot: "g8", marker: (0.297, 0.419), side: Side::Left, default_card: "04-02" },
        Hotspot { slot: "g9", marker: (0.50, 0.36), side: Side::Right, default_card: "09-01" },
        Hotspot { slot: "g6", marker: (0.127, 0.464), side: Side::Left, default_card: "04-03" },
        Hotspot { slot: "g4", marker: (0.157, 0.564), side: Side::Left, default_card: "02-05" },
        Hotspot { slot: "g5", marker: (0.163, 0.645), side: Side::Left, default_card: "02-04" },
        Hotspot { slot: "g10", marker: (0.65, 0.32), side: Side::Right, default_card: "04-0c" },
        Hotspot { slot: "g11", marker: (0.43, 0.32), side: Side::Left, default_card: "04-0b" },
    ]
}

fn keyboard_hotspots() -> Vec<Hotspot> {
    vec![
        Hotspot { slot: "g1", marker: (0.07, 0.36), side: Side::Left, default_card: "01-3a" },
        Hotspot { slot: "g2", marker: (0.07, 0.50), side: Side::Left, default_card: "01-3b" },
        Hotspot { slot: "g3", marker: (0.07, 0.64), side: Side::Left, default_card: "01-3c" },
        Hotspot { slot: "g4", marker: (0.89, 0.22), side: Side::Right, default_card: "03-01" },
        Hotspot { slot: "g5", marker: (0.94, 0.22), side: Side::Right, default_card: "03-05" },
    ]
}

impl MockStore {
    pub fn new(language: String) -> Self {
        // Built-ins as the agent defines them (see `crate::cards`).
        let mut cards = crate::cards::builtin_cards();

        let applications = vec![
            Application { id: DESKTOP_APP.into(), name: "APPLICATION_NAME_DESKTOP".into(), is_custom: false, exe_path: None, poster_url: None, disabled: false, category_colors: Vec::new() },
            Application {
                id: GAME_APP.into(),
                name: "Arena Shooter".into(),
                is_custom: false,
                exe_path: Some("C:\\Games\\Arena Shooter\\arena.exe".into()),
                poster_url: None,
                disabled: false,
                category_colors: Vec::new(),
            },
            Application {
                id: EDITOR_APP.into(),
                name: "Photo Editor".into(),
                is_custom: true,
                exe_path: Some("C:\\Program Files\\Photo Editor\\editor.exe".into()),
                poster_url: None,
                disabled: false,
                category_colors: Vec::new(),
            },
        ];
        let demo_count = std::env::var("OGH_DEMO_CATALOG")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(DEMO_TITLES.len());
        let (demo_apps, demo_profiles) = demo_catalog(demo_count);
        let mut applications = applications;
        applications.extend(demo_apps);

        let profiles = vec![
            Profile {
                id: DESKTOP_APP.into(),
                name: "PROFILE_NAME_DEFAULT".into(),
                application_id: DESKTOP_APP.into(),
                active_for_application: true,
                assignments: vec![],
            },
            Profile {
                id: GAME_APP.into(),
                name: "PROFILE_NAME_DEFAULT".into(),
                application_id: GAME_APP.into(),
                active_for_application: true,
                assignments: vec![Assignment {
                    slot_id: "g502hero_g6_m1".into(),
                    card_id: builtin_card_id(0x04, 0x03),
                }],
            },
            Profile {
                id: "3f0a9b21-7c44-4e2b-9d1e-6a8c5f3b7e34".into(),
                name: "Sniper".into(),
                application_id: GAME_APP.into(),
                active_for_application: false,
                assignments: vec![],
            },
            Profile {
                id: EDITOR_APP.into(),
                name: "PROFILE_NAME_DEFAULT".into(),
                application_id: EDITOR_APP.into(),
                active_for_application: true,
                assignments: vec![],
            },
        ];

        let mut profiles = profiles;
        profiles.extend(demo_profiles);

        let devices = vec![
            Device {
                id: "dev00000000".into(),
                pid: 0xc08b,
                model_id: "g502_hero",
                display_name: "G502 HERO".into(),
                device_type: DeviceType::Mouse,
                connection: ConnectionType::Usb,
                slot_prefix: "g502hero",
                signature: "MOUSE.g502hero.00.F1A2B3C4".into(),
                firmware: "U1 85.4.13",
                battery: None,
                charging: false,
                capabilities: Capabilities {
                    dpi: Some(DpiCaps {
                        min: 100,
                        max: 25600,
                        step: 50,
                        default_dpi: 1000,
                        report_rates: vec![125, 250, 500, 1000],
                        max_levels: 5,
                        // The real G502 HERO only has 0x2201.
                        advanced: None,
                    }),
                    lighting_zones: vec![
                        ZoneSpot { zone: ZoneType::Primary, center: (0.5, 0.46), size: (0.16, 0.05) },
                        ZoneSpot { zone: ZoneType::Branding, center: (0.5, 0.753), size: (0.17, 0.13) },
                    ],
                    onboard_profiles: Some(5),
                    assignments: true,
                    mstates: 0,
                    webcam: false,
                    angle_snapping: true,
                    sleep_timer: crate::sleep_timer::Kind::None,
                    dpi_lighting: true,
                    battery_status: false,
                    exclude_g_shift: false,
                },
                hotspots: mouse_hotspots(),
                onboard_mode: false,
                onboard_active: 0,
                onboard_slots: vec![],
                onboard_storage: 0,
                angle_snapping: false,
                wireless_rate: None,
                dpi_always_on: false,
                device_model: "g502_hero".into(),
                notifications: true,
                sleep_timer: crate::sleep_timer::SleepTimer { shutdown: 0, ..Default::default() },
                dim_after_minutes: 0,
                dim_brightness: 50,
                lights_off_minutes: None,
                simulated: false,
                thumbnail: None,
                state: "ACTIVE".into(),
                blocker: None,
                subdevice: false,
                non_interactive: false,
                keyboard: Default::default(),
                wheel: None,
                hosts: None,
            },
            Device {
                id: "dev00000001".into(),
                pid: 0x0893,
                model_id: "streamcam",
                display_name: "StreamCam".into(),
                device_type: DeviceType::Camera,
                connection: ConnectionType::Usb,
                slot_prefix: "streamcam",
                signature: "CAMERA.streamcam.1.ABCD0001".into(),
                firmware: "2.1.137",
                battery: None,
                charging: false,
                capabilities: Capabilities {
                    webcam: true,
                    ..Capabilities::default()
                },
                hotspots: vec![],
                onboard_mode: false,
                onboard_active: 0,
                onboard_slots: vec![],
                onboard_storage: 0,
                angle_snapping: false,
                wireless_rate: None,
                dpi_always_on: false,
                device_model: "streamcam".into(),
                notifications: true,
                sleep_timer: crate::sleep_timer::SleepTimer { shutdown: 0, ..Default::default() },
                dim_after_minutes: 0,
                dim_brightness: 50,
                lights_off_minutes: None,
                simulated: false,
                thumbnail: None,
                state: "ACTIVE".into(),
                blocker: None,
                subdevice: false,
                non_interactive: false,
                keyboard: Default::default(),
                wheel: None,
                hosts: None,
            },
            Device {
                id: "dev90000002".into(),
                pid: 0xc547,
                model_id: "demo_keyboard",
                display_name: "Demo TKL Keyboard".into(),
                device_type: DeviceType::Keyboard,
                connection: ConnectionType::Lightspeed,
                slot_prefix: "demokbd",
                signature: "KEYBOARD.demokbd.00.5E1D0001".into(),
                firmware: "0.9.0-sim",
                battery: Some(76),
                charging: false,
                capabilities: Capabilities {
                    lighting_zones: vec![
                        ZoneSpot { zone: ZoneType::Primary, center: (0.508, 0.565), size: (0.8, 0.58) },
                        ZoneSpot { zone: ZoneType::Branding, center: (0.5, 0.16), size: (0.14, 0.06) },
                    ],
                    onboard_profiles: Some(3),
                    assignments: true,
                    mstates: 3,
                    sleep_timer: crate::sleep_timer::Kind::Shutdown,
                    dpi_lighting: false,
                    battery_status: true,
                    exclude_g_shift: false,
                    ..Capabilities::default()
                },
                hotspots: keyboard_hotspots(),
                onboard_mode: false,
                onboard_active: 0,
                onboard_slots: vec![],
                onboard_storage: 0,
                angle_snapping: false,
                wireless_rate: None,
                dpi_always_on: false,
                device_model: "demo_keyboard".into(),
                notifications: true,
                sleep_timer: crate::sleep_timer::SleepTimer { shutdown: 5, ..Default::default() },
                dim_after_minutes: 0,
                dim_brightness: 50,
                lights_off_minutes: None,
                simulated: true,
                thumbnail: None,
                state: "ACTIVE".into(),
                blocker: None,
                subdevice: false,
                non_interactive: false,
                keyboard: Default::default(),
                wheel: None,
                hosts: None,
            },
            Device {
                id: "dev90000003".into(),
                pid: 0x0af7,
                model_id: "demo_headset",
                display_name: "Demo Wireless Headset".into(),
                device_type: DeviceType::Headset,
                connection: ConnectionType::Bluetooth,
                slot_prefix: "demohs",
                signature: "HEADSET.demohs.00.5E1D0002".into(),
                firmware: "0.9.0-sim",
                battery: Some(18),
                charging: true,
                capabilities: Capabilities {
                    lighting_zones: vec![ZoneSpot {
                        zone: ZoneType::Primary,
                        center: (0.5, 0.66),
                        size: (0.82, 0.25),
                    }],
                    sleep_timer: crate::sleep_timer::Kind::Advanced,
                    dpi_lighting: false,
                    battery_status: true,
                    exclude_g_shift: false,
                    ..Capabilities::default()
                },
                hotspots: vec![],
                onboard_mode: false,
                onboard_active: 0,
                onboard_slots: vec![],
                onboard_storage: 0,
                angle_snapping: false,
                wireless_rate: None,
                dpi_always_on: false,
                device_model: "demo_headset".into(),
                notifications: true,
                sleep_timer: crate::sleep_timer::SleepTimer { shutdown: 30, ..Default::default() },
                dim_after_minutes: 0,
                dim_brightness: 50,
                lights_off_minutes: None,
                simulated: true,
                thumbnail: None,
                state: "ACTIVE".into(),
                blocker: None,
                subdevice: false,
                non_interactive: false,
                keyboard: Default::default(),
                wheel: None,
                hosts: None,
            },
        ];


        let demo_macro = MacroDef {
            id: "6d61630a-0000-4000-8000-000000000001".into(),
            name: "Quick paste".into(),
            application_id: DESKTOP_APP.into(),
            mode: RepeatMode::NoRepeat,
            steps: vec![
                (Lane::Press, Step::KeyDown("Ctrl".into())),
                (Lane::Press, Step::KeyDown("V".into())),
                (Lane::Press, Step::KeyUp("V".into())),
                (Lane::Press, Step::KeyUp("Ctrl".into())),
                (Lane::Press, Step::Delay(120)),
                (Lane::Press, Step::KeyDown("Enter".into())),
                (Lane::Press, Step::KeyUp("Enter".into())),
            ],
            use_default_delay: true,
            default_delay: crate::macros::DEFAULT_DELAY_MS,
            color: Some(crate::macros::MACRO_COLORS[1]),
        };
        cards.push(Card {
            id: demo_macro.id.clone(),
            name: demo_macro.name.clone(),
            category: CardCategory::Macros,
            color: demo_macro.color,
            group: String::new(),
            key: None,
        });

        Self {
            applications,
            profiles,
            cards,
            macros: vec![demo_macro],
            devices,
            configs: HashMap::new(),
            active_profile: DESKTOP_APP.into(),
            persistent_profile: None,
            lighting_synced: Vec::new(),
            palette: crate::lighting::PaletteKind::Signature,
            custom_palette: Vec::new(),
            saved_effects: Vec::new(),
            configuration: Configuration {
                autolaunch: true,
                language,
                notifications_enabled: true,
                low_battery_notifications_enabled: true,
                lock_notifications_enabled: false,
                home_layout: HomeLayout::Carousel,
                animations_enabled: true,
            },
        }
    }

    pub fn device(&self, id: &str) -> Option<&Device> {
        self.devices.iter().find(|d| d.id == id)
    }

    pub fn device_mut(&mut self, id: &str) -> Option<&mut Device> {
        self.devices.iter_mut().find(|d| d.id == id)
    }

    pub fn active_profile(&self) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == self.active_profile)
    }

    pub fn application(&self, id: &str) -> Option<&Application> {
        self.applications.iter().find(|a| a.id == id)
    }

    /// Sets or removes (`None`) the colour of the command category `tag` of
    /// an application (F-ASG-24). `false` when the application is unknown.
    pub fn set_category_color(&mut self, application_id: &str, tag: &str, rgb: Option<[u8; 3]>) -> bool {
        let Some(app) = self.applications.iter_mut().find(|a| a.id == application_id) else {
            return false;
        };
        let hex = rgb.map(crate::macros::hex);
        ogh_model::application::set_category_color(&mut app.category_colors, tag, hex.as_deref());
        true
    }

    pub fn profiles_of(&self, application_id: &str) -> impl Iterator<Item = &Profile> {
        let application_id = application_id.to_string();
        self.profiles
            .iter()
            .filter(move |p| p.application_id == application_id)
    }

    pub fn card(&self, id: &str) -> Option<&Card> {
        self.cards.iter().find(|c| c.id == id)
    }

    pub fn set_active_profile(&mut self, profile_id: &str) {
        let Some(app_id) = self
            .profiles
            .iter()
            .find(|p| p.id == profile_id)
            .map(|p| p.application_id.clone())
        else {
            return;
        };
        for p in &mut self.profiles {
            if p.application_id == app_id {
                p.active_for_application = p.id == profile_id;
            }
        }
        self.active_profile = profile_id.to_string();
    }

    /// Adds a custom application with its default profile; returns its id.
    pub fn add_application(&mut self, name: String, exe_path: Option<String>) -> String {
        let id = self.new_id();
        self.applications.push(Application { id: id.clone(), name, is_custom: true, exe_path, poster_url: None, disabled: false, category_colors: Vec::new() });
        self.profiles.push(Profile {
            id: id.clone(),
            name: "PROFILE_NAME_DEFAULT".into(),
            application_id: id.clone(),
            active_for_application: true,
            assignments: vec![],
        });
        id
    }

    /// A fresh UUID. A per-session counter restarted at each launch and
    /// could reuse the id of a card or profile the agent already stores
    /// (overwriting it).
    pub fn new_id(&mut self) -> String {
        uuid::Uuid::new_v4().to_string()
    }

    /// Creates a profile named `name` for an application; returns its id.
    pub fn create_profile(&mut self, application_id: &str, name: String) -> Option<String> {
        self.application(application_id)?;
        let id = self.new_id();
        self.profiles.push(Profile {
            id: id.clone(),
            name,
            application_id: application_id.to_string(),
            active_for_application: false,
            assignments: vec![],
        });
        Some(id)
    }

    /// Copies a profile (assignments and per-device configuration).
    pub fn duplicate_profile(&mut self, profile_id: &str, name: String) -> Option<String> {
        let app = self.profiles.iter().find(|p| p.id == profile_id)?.application_id.clone();
        self.copy_profile_to(profile_id, &app, name)
    }

    /// Copies a profile (assignments and device settings) into
    /// `application_id`, never active there (G HUB's `duplicateProfile`:
    /// `activeForApplication: false`, new id). `None` when the profile or
    /// the application is unknown.
    pub fn copy_profile_to(&mut self, profile_id: &str, application_id: &str, name: String) -> Option<String> {
        let mut source = self.profiles.iter().find(|p| p.id == profile_id)?.clone();
        self.application(application_id)?;
        source.application_id = application_id.to_owned();
        let id = self.new_id();
        let configs: Vec<_> = self
            .configs
            .iter()
            .filter(|((p, _), _)| p == profile_id)
            .map(|((_, d), c)| ((id.clone(), d.clone()), c.clone()))
            .collect();
        self.configs.extend(configs);
        self.profiles.push(Profile {
            id: id.clone(),
            name,
            application_id: source.application_id,
            active_for_application: false,
            assignments: source.assignments,
        });
        Some(id)
    }

    pub fn rename_profile(&mut self, profile_id: &str, name: String) {
        if let Some(p) = self.profiles.iter_mut().find(|p| p.id == profile_id) {
            p.name = name;
        }
    }

    /// Whether a profile is its application's default (same id, undeletable).
    pub fn is_default_profile(&self, profile_id: &str) -> bool {
        self.profiles
            .iter()
            .any(|p| p.id == profile_id && p.application_id == profile_id)
    }

    /// Deletes a non-default profile. If it was active the application's
    /// default profile takes over; a persistent lock on it is released.
    pub fn delete_profile(&mut self, profile_id: &str) -> bool {
        if self.is_default_profile(profile_id) {
            return false;
        }
        let Some(pos) = self.profiles.iter().position(|p| p.id == profile_id) else {
            return false;
        };
        let removed = self.profiles.remove(pos);
        self.configs.retain(|(p, _), _| p != profile_id);
        if self.persistent_profile.as_deref() == Some(profile_id) {
            self.persistent_profile = None;
        }
        if removed.active_for_application || self.active_profile == profile_id {
            let fallback = removed.application_id.clone();
            if self.active_profile == profile_id {
                self.set_active_profile(&fallback);
            } else if let Some(p) = self.profiles.iter_mut().find(|p| p.id == fallback) {
                p.active_for_application = true;
            }
        }
        true
    }

    /// Forgets a custom application and its profiles (Desktop is permanent).
    pub fn delete_application(&mut self, application_id: &str) -> bool {
        if application_id == DESKTOP_APP || self.application(application_id).is_none() {
            return false;
        }
        let ids: Vec<String> = self.profiles_of(application_id).map(|p| p.id.clone()).collect();
        self.profiles.retain(|p| p.application_id != application_id);
        self.configs.retain(|(p, _), _| !ids.contains(p));
        self.applications.retain(|a| a.id != application_id);
        if ids.contains(&self.active_profile) {
            self.set_active_profile(DESKTOP_APP);
        }
        if self.persistent_profile.as_ref().is_some_and(|p| ids.contains(p)) {
            self.persistent_profile = None;
        }
        true
    }

    /// Macros of an application.
    pub fn macros_of(&self, application_id: &str) -> impl Iterator<Item = &MacroDef> {
        let application_id = application_id.to_string();
        self.macros.iter().filter(move |m| m.application_id == application_id)
    }

    /// Creates or updates a macro and its card; returns its id.
    pub fn save_macro(&mut self, mut def: MacroDef) -> String {
        if def.id.is_empty() {
            def.id = self.new_id();
        }
        def.name = def.name.trim().to_string();
        let id = def.id.clone();
        match self.cards.iter_mut().find(|c| c.id == id) {
            Some(card) => {
                card.name = def.name.clone();
                card.color = def.color;
            }
            None => self.cards.push(Card {
                id: id.clone(),
                name: def.name.clone(),
                category: CardCategory::Macros,
                color: def.color,
                group: String::new(),
                key: None,
            }),
        }
        match self.macros.iter_mut().find(|m| m.id == id) {
            Some(m) => *m = def,
            None => self.macros.push(def),
        }
        id
    }

    /// Deletes a macro, its card and every assignment using it.
    pub fn delete_macro(&mut self, id: &str) {
        self.macros.retain(|m| m.id != id);
        self.cards.retain(|c| c.id != id);
        for p in &mut self.profiles {
            p.assignments.retain(|a| a.card_id != id);
        }
    }

    /// Card assigned to `hotspot` on `device` for the active profile, on
    /// the base layer (factory default when not reassigned).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn assigned_card(&self, device: &Device, hotspot: &Hotspot) -> Option<&Card> {
        self.assigned_card_in(device, hotspot, Layer::BASE)
    }

    /// Card on a given layer. Only the base layer has factory defaults; the
    /// other M-states and the G-Shift layer start empty.
    pub fn assigned_card_in(&self, device: &Device, hotspot: &Hotspot, layer: Layer) -> Option<&Card> {
        let slot_id = device.slot_id_in(hotspot.slot, layer);
        if let Some(card_id) = self.explicit_assignment(&slot_id) {
            return self.card(&card_id);
        }
        if layer != Layer::BASE {
            return None;
        }
        let card_id = hotspot
            .default_card
            .split_once('-')
            .map(|(tt, vv)| {
                builtin_card_id(
                    u8::from_str_radix(tt, 16).unwrap_or(0),
                    u8::from_str_radix(vv, 16).unwrap_or(0),
                )
            })
            .unwrap_or_default();
        self.card(&card_id)
    }

    /// Card id explicitly assigned to `slot_id` in the active profile.
    pub fn explicit_assignment(&self, slot_id: &str) -> Option<String> {
        self.active_profile()
            .and_then(|p| p.assignments.iter().find(|a| a.slot_id == slot_id))
            .map(|a| a.card_id.clone())
    }

    /// Restores the default of a slot (removes the explicit assignment).
    pub fn unassign(&mut self, slot_id: &str) -> bool {
        let active = self.active_profile.clone();
        let Some(p) = self.profiles.iter_mut().find(|p| p.id == active) else {
            return false;
        };
        let before = p.assignments.len();
        p.assignments.retain(|a| a.slot_id != slot_id);
        p.assignments.len() != before
    }

    pub fn assign(&mut self, slot_id: String, card_id: String) {
        let active = self.active_profile.clone();
        if let Some(p) = self.profiles.iter_mut().find(|p| p.id == active) {
            p.assignments.retain(|a| a.slot_id != slot_id);
            p.assignments.push(Assignment { slot_id, card_id });
        }
    }

    /// Configuration of `device` under the active profile (created on demand).
    pub fn config_mut(&mut self, device_id: &str) -> Option<&mut DeviceConfig> {
        let device = self.device(device_id)?.clone();
        let key = (self.active_profile.clone(), device_id.to_string());
        Some(self.configs.entry(key).or_insert_with(|| default_config(&device)))
    }

    pub fn config(&self, device_id: &str) -> Option<DeviceConfig> {
        let device = self.device(device_id)?;
        let key = (self.active_profile.clone(), device_id.to_string());
        Some(
            self.configs
                .get(&key)
                .cloned()
                .unwrap_or_else(|| default_config(device)),
        )
    }
}

/// Factory defaults for a device.
pub fn default_config(device: &Device) -> DeviceConfig {
    let mouse = device.capabilities.dpi.as_ref().map(|caps| MouseSettings {
        report_rate: caps.report_rates.iter().copied().max().unwrap_or(1000),
        dpi_levels: vec![800, 1200, 1600, 2400, 3200],
        default_index: 1,
        shift_dpi: 400,
        advanced: caps.advanced.map(|_| crate::dpi_advanced::AdvancedDpi {
            enabled: false,
            rows: vec![crate::dpi_advanced::AdvancedRow::default(); 5],
        }),
    });
    let lighting = device
        .capabilities
        .lighting_zones
        .iter()
        .map(|z| ZoneLighting {
            zone: z.zone,
            effect: match z.zone {
                ZoneType::Primary => Effect::Fixed,
                ZoneType::Branding => Effect::Breathing,
            },
            hue: 172.0,
            sat: crate::lighting::VIVID_S,
            lum: crate::lighting::VIVID_L,
            period_ms: 6000,
            brightness: 100,
            bg: crate::lighting::BLACK,
            overlap: 100,
            custom: CustomEffect::default(),
            advanced: AdvancedLighting::default(),
            keyframes: Keyframes::default(),
        })
        .collect();
    let camera = device.capabilities.webcam.then_some(CameraSettings {
        zoom: 0.0,
        brightness: 0.5,
        contrast: 0.5,
        saturation: 0.5,
        auto_focus: true,
        auto_exposure: true,
    });
    DeviceConfig { mouse, lighting, animation: None, camera }
}

/// Position of a DPI value on a logarithmic track (`0..=1`).
///
/// Sensitivity is perceived multiplicatively, and a linear 100–25600 track
/// crowds every useful value into its first tenth.
pub fn dpi_to_frac(value: u32, caps: &DpiCaps) -> f32 {
    let (min, max) = (caps.min.max(1) as f32, caps.max.max(2) as f32);
    ((value.max(1) as f32 / min).ln() / (max / min).ln()).clamp(0.0, 1.0)
}

/// Inverse of [`dpi_to_frac`], snapped to the device step.
pub fn frac_to_dpi(f: f32, caps: &DpiCaps) -> u32 {
    let (min, max) = (caps.min.max(1) as f32, caps.max.max(2) as f32);
    snap_dpi(min * (max / min).powf(f.clamp(0.0, 1.0)), caps)
}

/// Snaps a DPI value to the device grid.
pub fn snap_dpi(value: f32, caps: &DpiCaps) -> u32 {
    let step = caps.step.max(1) as f32;
    let snapped = (value / step).round() * step;
    (snapped as u32).clamp(caps.min, caps.max)
}

/// Level `i` moved by `dir` steps, skipping values other levels already
/// use (the agent keeps levels unique, so a duplicate would vanish); `None`
/// at the edge of the range.
pub fn step_level_unique(levels: &[u32], i: usize, dir: i32, caps: &DpiCaps) -> Option<u32> {
    let mut v = *levels.get(i)?;
    loop {
        let next = snap_dpi(v as f32 + dir as f32 * caps.step.max(1) as f32, caps);
        if next == v {
            return None;
        }
        v = next;
        if !levels.iter().enumerate().any(|(j, l)| j != i && *l == v) {
            return Some(v);
        }
    }
}

/// Sorts the levels ascending (as the agent stores them), keeping the
/// default level and the selected row on their values.
pub fn sort_levels(m: &mut MouseSettings, selected: &mut usize) {
    let default = m.dpi_levels.get(m.default_index).copied();
    let sel = m.dpi_levels.get(*selected).copied();
    // The advanced rows (F-DPI-12) move with their level.
    let mut order: Vec<usize> = (0..m.dpi_levels.len()).collect();
    order.sort_by_key(|&j| m.dpi_levels[j]);
    order.dedup_by_key(|j| m.dpi_levels[*j]);
    crate::dpi_advanced::permute_rows(m, &order);
    m.dpi_levels.sort_unstable();
    m.dpi_levels.dedup();
    if let Some(d) = default.and_then(|d| m.dpi_levels.iter().position(|l| *l == d)) {
        m.default_index = d;
    }
    if let Some(s) = sel.and_then(|s| m.dpi_levels.iter().position(|l| *l == s)) {
        *selected = s;
    }
    m.default_index = m.default_index.min(m.dpi_levels.len().saturating_sub(1));
}

#[cfg(test)]
mod tests {

    /// F-HOM-04: layouts round-trip through G HUB's stored values.
    #[test]
    fn home_layout_values() {
        for l in [HomeLayout::Grid, HomeLayout::List, HomeLayout::Carousel] {
            assert_eq!(HomeLayout::parse(l.as_str()), l);
        }
        assert_eq!(HomeLayout::parse(""), HomeLayout::Grid, "G HUB's default");
    }

    /// New ids are random UUIDs, distinct across sessions.
    #[test]
    fn new_ids_are_unique_uuids() {
        let mut a = MockStore::new("en-US".into());
        let mut b = MockStore::new("en-US".into());
        let (x, y) = (a.new_id(), b.new_id());
        assert_ne!(x, y, "two sessions never reuse an id");
        assert!(uuid::Uuid::parse_str(&x).is_ok());
    }

    /// The desktop application is found by its name key, whatever its id
    /// (it cannot be disabled or forgotten).
    #[test]
    fn desktop_application_is_found_by_name() {
        let mut desktop = MockStore::new("en-US".into()).applications.remove(0);
        assert!(desktop.is_desktop());
        desktop.id = "6f7a1b3e-real-install-id".into();
        assert!(desktop.is_desktop(), "any id");
        desktop.name = "Counter-Strike 2".into();
        assert!(!desktop.is_desktop());
    }

    /// F-HOM-02: only ACTIVE opens; every other state has its home label.
    #[test]
    fn device_states_have_labels_and_only_active_opens() {
        let mut d = MockStore::new("en-US".into()).devices.remove(0);
        assert!(d.is_ready());
        assert_eq!(d.state_label_key(), None);
        for (state, key) in [
            ("INITIALIZING", "HOME_DEVICE_INITIALIZING"),
            ("PRESENT", "HOME_DEVICE_NOT_CONNECTED"),
            ("PENDING", "HOME_DEVICE_PENDING"),
            ("LOADING_RESOURCES", "HOME_DEVICE_LOADING_RESOURCES"),
            ("REQUIRES_UPDATE", "HOME_DEVICE_DFU_REQUIRED"),
            ("BLOCKED", "HOME_DEVICE_NEEDS_ASSISTANCE_TITLE"),
            ("NOT_CONNECTED", "HOME_DEVICE_NOT_CONNECTED"),
        ] {
            d.state = state.into();
            assert!(!d.is_ready(), "{state} must not open");
            assert_eq!(d.state_label_key(), Some(key));
            assert!(crate::i18n::has(key), "{key} has a text");
            if let Some((_, Some(help))) = d.status() {
                assert!(crate::i18n::has(help), "{help} has a text");
            }
        }
    }

    /// F-HOM-14: a blocked device is explained by its blocker type.
    #[test]
    fn blocked_devices_explain_why() {
        let mut d = MockStore::new("en-US".into()).devices.remove(0);
        d.state = "BLOCKED".into();
        for (blocker, help) in [
            (None, "HOME_DEVICE_NEEDS_ASSISTANCE_DEFAULT_TOOLTIP"),
            (Some("REQUIRES_REBOOT"), "HOME_DEVICE_NEEDS_ASSISTANCE_REQUIRES_REBOOT"),
            (Some("DEVICE_QUARANTINED"), "HOME_DEVICE_NEEDS_ASSISTANCE_DEVICE_QUARANTINED"),
            (
                Some("MISSING_DRIVER"),
                if cfg!(target_os = "linux") { "OGH_NEEDS_ASSISTANCE_UDEV" } else { "HOME_DEVICE_NEEDS_ASSISTANCE_MISSING_DRIVER" },
            ),
        ] {
            d.blocker = blocker.map(str::to_owned);
            assert_eq!(d.status(), Some(("HOME_DEVICE_NEEDS_ASSISTANCE_TITLE", Some(help))));
            assert!(crate::i18n::has(help), "{help} has a text");
        }
    }

    use super::*;

    #[test]
    fn dpi_steps_skip_used_values_and_levels_stay_sorted() {
        let caps = DpiCaps { min: 100, max: 25600, step: 50, default_dpi: 800, report_rates: vec![], max_levels: 5, advanced: None };
        let levels = [800, 850, 900, 950];
        assert_eq!(step_level_unique(&levels, 3, -1, &caps), Some(750), "900, 850, 800 are taken");
        assert_eq!(step_level_unique(&levels, 0, 1, &caps), Some(1000));
        assert_eq!(step_level_unique(&[100, 200], 0, -1, &caps), None);
        let mut m = MouseSettings { report_rate: 1000, dpi_levels: vec![800, 850, 900, 750], default_index: 0, shift_dpi: 800, advanced: None };
        let mut selected = 3;
        sort_levels(&mut m, &mut selected);
        assert_eq!(m.dpi_levels, vec![750, 800, 850, 900]);
        assert_eq!((m.default_index, selected), (1, 0), "default and selection follow their values");
    }

    #[test]
    fn builtin_ids_follow_scheme() {
        assert_eq!(builtin_card_id(0x01, 0x43), "0f82f693-5b78-4cf5-867e-014300000000");
    }

    #[test]
    fn dpi_snaps_to_step_and_range() {
        let caps = DpiCaps { min: 100, max: 25600, step: 50, default_dpi: 1000, report_rates: vec![1000], max_levels: 5, advanced: None };
        assert_eq!(snap_dpi(1234.0, &caps), 1250);
        assert_eq!(snap_dpi(10.0, &caps), 100);
        assert_eq!(snap_dpi(99999.0, &caps), 25600);
        assert!((dpi_to_frac(1600, &caps) - 0.5).abs() < 1e-4);
        assert_eq!(frac_to_dpi(0.5, &caps), 1600);
        assert_eq!(frac_to_dpi(dpi_to_frac(2400, &caps), &caps), 2400);
    }

    #[test]
    fn profile_lifecycle() {
        let mut store = MockStore::new("en-US".into());
        let app = GAME_APP;
        let id = store.create_profile(app, "Raid".into()).unwrap();
        let copy = store.duplicate_profile(&id, "Raid copy".into()).unwrap();
        assert_eq!(store.profiles_of(app).count(), 4);
        store.set_active_profile(&copy);
        store.persistent_profile = Some(copy.clone());
        assert!(store.delete_profile(&copy));
        assert_eq!(store.active_profile, app, "default profile takes over");
        assert_eq!(store.persistent_profile, None);
        assert!(!store.delete_profile(app), "default profile is permanent");
        store.rename_profile(&id, "Boss".into());
        assert!(store.profiles_of(app).any(|p| p.name == "Boss"));
    }

    /// F-ASG-02: a card dropped on a button is written to the slot of the
    /// layer being edited (M-state and G-Shift), and no other layer changes.
    #[test]
    fn drop_on_a_button_writes_only_the_current_layer() {
        let mut store = MockStore::new("en-US".into());
        let dev = store.devices[0].clone();
        let hs = dev.hotspots[7].clone(); // g4
        let card = builtin_card_id(0x03, 0x01);
        let m2_shifted = Layer { mstate: 2, shifted: true };
        store.assign(dev.slot_id_in(hs.slot, m2_shifted), card.clone());
        assert_eq!(store.explicit_assignment("g502hero_g4_m2_shifted").as_deref(), Some(card.as_str()));
        assert!(store.explicit_assignment("g502hero_g4_m1").is_none(), "base layer untouched");
        assert!(store.explicit_assignment("g502hero_g4_m2").is_none(), "M2 without G-Shift untouched");
        assert!(store.assigned_card_in(&dev, &hs, m2_shifted).is_some());
        assert!(store.assigned_card_in(&dev, &hs, Layer::BASE).is_some(), "base still shows the default card");
    }

    #[test]
    fn layers_and_restore_default() {
        let store_base = MockStore::new("en-US".into());
        let mut store = store_base;
        let dev = store.devices[0].clone();
        let hs = dev.hotspots[7].clone(); // g4, default Forward
        let shifted = Layer { mstate: 1, shifted: true };
        assert_eq!(dev.slot_id_in("g4", shifted), "g502hero_g4_m1_shifted");
        assert_eq!(dev.slot_id_in("g4", Layer { mstate: 2, shifted: false }), "g502hero_g4_m2");
        assert!(store.assigned_card_in(&dev, &hs, shifted).is_none(), "shifted layer starts empty");
        store.assign(dev.slot_id_in("g4", shifted), builtin_card_id(0x03, 0x01));
        assert_eq!(
            store.assigned_card_in(&dev, &hs, shifted).map(|c| c.name.as_str()),
            Some("ASSIGNMENT_NAME_MEDIA_PLAY_PAUSE")
        );
        assert_eq!(store.assigned_card(&dev, &hs).map(|c| c.name.as_str()), Some("ASSIGNMENT_NAME_FORWARD"));
        store.assign(dev.slot_id("g4"), builtin_card_id(0x03, 0x02));
        assert!(store.unassign(&dev.slot_id("g4")));
        assert_eq!(store.assigned_card(&dev, &hs).map(|c| c.name.as_str()), Some("ASSIGNMENT_NAME_FORWARD"));
        assert!(!store.unassign(&dev.slot_id("g4")), "nothing left to restore");
    }

    #[test]
    fn macro_card_lifecycle() {
        let mut store = MockStore::new("en-US".into());
        let mut m = MacroDef::new(String::new(), DESKTOP_APP.into());
        m.name = " Burst ".into();
        let id = store.save_macro(m);
        assert_eq!(store.card(&id).map(|c| (c.name.as_str(), c.category)), Some(("Burst", CardCategory::Macros)));
        store.assign("g502hero_g4_m1".into(), id.clone());
        store.delete_macro(&id);
        assert!(store.card(&id).is_none());
        assert!(store.active_profile().unwrap().assignments.iter().all(|a| a.card_id != id));
    }

    #[test]
    fn application_lifecycle() {
        let mut store = MockStore::new("en-US".into());
        let id = store.add_application("Tool".into(), Some("C:\\tool.exe".into()));
        assert_eq!(store.profiles_of(&id).count(), 1);
        store.set_active_profile(&id);
        assert!(store.delete_application(&id));
        assert_eq!(store.active_profile, DESKTOP_APP);
        assert!(!store.delete_application(DESKTOP_APP));
    }

    #[test]
    fn profile_switch_and_assignment() {
        let mut store = MockStore::new("en-US".into());
        store.set_active_profile(GAME_APP);
        let dev = store.devices[0].clone();
        let hs = dev.hotspots[6].clone();
        assert_eq!(store.assigned_card(&dev, &hs).map(|c| c.name.as_str()), Some("ASSIGNMENT_NAME_DPI_SHIFT"));
        store.assign(dev.slot_id(hs.slot), builtin_card_id(0x03, 0x01));
        assert_eq!(store.assigned_card(&dev, &hs).map(|c| c.name.as_str()), Some("ASSIGNMENT_NAME_MEDIA_PLAY_PAUSE"));
    }
}

#[cfg(test)]
mod color_tests {
    use super::{MockStore, DESKTOP_APP};
    use crate::macros::MacroDef;

    /// F-MAC-12: the macro colour follows the saved macro to its card.
    #[test]
    fn saved_macro_colour_reaches_its_card() {
        let mut store = MockStore::new("en-US".into());
        let mut m = MacroDef::new(String::new(), DESKTOP_APP.into());
        m.name = "Tinted".into();
        m.color = Some([1, 2, 3]);
        let id = store.save_macro(m.clone());
        assert_eq!(store.card(&id).and_then(|c| c.color), Some([1, 2, 3]));
        m.id = id.clone();
        m.color = None;
        store.save_macro(m);
        assert_eq!(store.card(&id).and_then(|c| c.color), None);
    }

    /// F-ASG-24: one colour per category, removable; unknown application.
    #[test]
    fn category_colour_is_set_and_removed() {
        let mut store = MockStore::new("en-US".into());
        assert!(store.set_category_color(DESKTOP_APP, "Combat", Some([0xff, 0, 0])));
        assert!(store.set_category_color(DESKTOP_APP, "Combat", Some([0, 0xff, 0])));
        let colors = &store.application(DESKTOP_APP).unwrap().category_colors;
        assert_eq!(crate::macros::category_color(colors, "Combat"), Some([0, 0xff, 0]));
        assert_eq!(colors.len(), 1);
        assert!(store.set_category_color(DESKTOP_APP, "Combat", None));
        assert!(store.application(DESKTOP_APP).unwrap().category_colors.is_empty());
        assert!(!store.set_category_color("nope", "Combat", None));
    }
}
