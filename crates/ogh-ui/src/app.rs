//! Root view: navigation, shared UI state, pointer dragging, overlays and
//! toasts. Each screen lives in `views/` as an `impl OpenGHubApp` block.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui_kit::base::{Presence, Transition};
use gpui_kit::component::window_border;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{self, t, t_args};
use crate::theme::{space, text_size};
use gpui_kit::component::input::InputState;
use crate::mock::{CardCategory, MockStore, ZoneLighting, frac_to_dpi};
use crate::theme::{color, motion};
use crate::widgets::{BoundsRegistry, SliderId, frac_at};

gpui_kit::actions!(ogh, [Dismiss, FocusNext, FocusPrev, AcceptDialog]);

/// A key pressed while a confirmation is open (F-NOT-02).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmKey {
    Enter,
    Escape,
}

/// What the confirmation does with a key. Escape always refuses. Enter accepts
/// an ordinary request and refuses a dangerous one, so the safe answer is the
/// default for deletions and discards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmAnswer {
    Accept,
    Refuse,
}

pub fn confirm_answer(key: ConfirmKey, danger: bool) -> ConfirmAnswer {
    match key {
        ConfirmKey::Escape => ConfirmAnswer::Refuse,
        ConfirmKey::Enter if danger => ConfirmAnswer::Refuse,
        ConfirmKey::Enter => ConfirmAnswer::Accept,
    }
}

/// Key context of the root view.
pub const KEY_CONTEXT: &str = "OpenGHub";

/// Keyboard bindings: Escape closes the topmost layer, Tab moves focus.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", Dismiss, Some(KEY_CONTEXT)),
        KeyBinding::new("enter", AcceptDialog, Some(KEY_CONTEXT)),
        KeyBinding::new("tab", FocusNext, Some(KEY_CONTEXT)),
        KeyBinding::new("shift-tab", FocusPrev, Some(KEY_CONTEXT)),
    ]);
}

/// Top-level screens. Overlays (menus, toasts) are separate state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Home,
    Device(String),
    Settings,
}

/// Sections of the application settings screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    /// Each device's settings (F-SET-09).
    MyGear,
    About,
}

impl SettingsTab {
    /// Tabs in order (F-SET-01). G HUB's "Updates" and "Analytics" tabs are
    /// left out: no cloud updates, no usage analytics (docs/differences.md).
    pub const ALL: [SettingsTab; 3] = [SettingsTab::General, SettingsTab::MyGear, SettingsTab::About];
}

/// Tools of the device page's left rail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Assignments,
    Lighting,
    Sensitivity,
    Onboard,
    Camera,
    /// Racing wheel (F-WHL-01).
    Wheel,
    Settings,
}

impl Tool {
    const ALL: [Tool; 7] = [
        Tool::Assignments,
        Tool::Lighting,
        Tool::Sensitivity,
        Tool::Onboard,
        Tool::Camera,
        Tool::Wheel,
        Tool::Settings,
    ];

    /// Stored name (`activeDeviceMenu`, F-DEV-03).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Assignments => "ASSIGNMENTS",
            Self::Lighting => "LIGHTING",
            Self::Sensitivity => "SENSITIVITY",
            Self::Onboard => "ONBOARD",
            Self::Camera => "CAMERA",
            Self::Wheel => "WHEEL",
            Self::Settings => "SETTINGS",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.as_str() == s)
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Assignments => "DEVICE_ASSIGNMENTS_PANEL_HEADER",
            Self::Lighting => "DEVICE_LIGHTING_PANEL_HEADER",
            Self::Sensitivity => "DEVICE_DPI_PANEL_HEADER",
            Self::Onboard => "OGH_ONBOARD_MEMORY",
            Self::Camera => "WEBCAM_IMAGE",
            Self::Wheel => "WHEEL_PANEL_HEADER",
            Self::Settings => "OGH_DEVICE_SETTINGS",
        }
    }

    /// Message shown instead of a panel that the device's own memory mode
    /// disables (F-ONB-09). `None` for panels that work in both modes.
    pub fn onboard_unavailable_key(self) -> Option<&'static str> {
        match self {
            Self::Sensitivity => Some("OGH_ONBOARD_DPI_UNAVAILABLE"),
            Self::Lighting => Some("OGH_ONBOARD_LIGHTING_UNAVAILABLE"),
            Self::Assignments | Self::Onboard | Self::Camera | Self::Wheel | Self::Settings => None,
        }
    }
}

/// A deferred change applied to lighting zones.
type LightingEdit = Box<dyn Fn(&mut ZoneLighting)>;

/// Tabs of the LIGHTSYNC panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightTab {
    /// One effect for the whole device (and every device when synced).
    Presets,
    /// Per-zone effects.
    Freestyle,
    /// Animation prefabs.
    Animations,
}

/// F-PRO-14: the lockable feature of a panel: `(feature type, slots,
/// tooltip key when locked, when unlocked)`.
pub fn lock_spec(tool: Tool, slot_prefix: &str) -> Option<(&'static str, Vec<String>, &'static str, &'static str)> {
    use ogh_model::SlotId;
    Some(match tool {
        Tool::Sensitivity => (
            "MOUSE_SETTINGS",
            vec![SlotId::mouse_settings(slot_prefix).to_string()],
            "PERSISTENT_DPI_ON",
            "PERSISTENT_DPI_OFF",
        ),
        Tool::Lighting => (
            "LIGHTING",
            vec![SlotId::firmware_lighting(slot_prefix).to_string()],
            "PERSISTENT_LIGHTING_ON",
            "PERSISTENT_LIGHTING_OFF",
        ),
        // No slot named: the agent locks the master profile's button and
        // wheel slots of the model (G HUB's `configuringSlots` rule).
        Tool::Assignments => ("ASSIGNMENTS", Vec::new(), "PERSISTENT_ASSIGNMENTS_ON", "PERSISTENT_ASSIGNMENTS_OFF"),
        _ => return None,
    })
}

/// Whether `feature` is locked for the model `slot_prefix`.
pub fn is_feature_locked(pf: &ogh_model::PersistentFeatures, feature: &str, slot_prefix: &str) -> bool {
    pf.features.iter().any(|f| f.feature_type == feature && f.device_prefix == slot_prefix)
}

/// Configuration member holding the last menu per model (G HUB keeps it
/// as `activeDeviceMenu-<model>` in its renderer storage).
pub const ACTIVE_DEVICE_MENU: &str = "activeDeviceMenu";

/// F-DEV-03: the tool a device opens on: the saved one when the device
/// still offers it, else its first tool.
pub fn restored_tool(saved: Option<Tool>, tools: &[Tool]) -> Option<Tool> {
    saved.filter(|t| tools.contains(t)).or_else(|| tools.first().copied())
}

/// Saved menus of a configuration's `activeDeviceMenu` member.
pub fn saved_menus_of(extra: &serde_json::Map<String, serde_json::Value>) -> HashMap<String, Tool> {
    extra
        .get(ACTIVE_DEVICE_MENU)
        .and_then(serde_json::Value::as_object)
        .map(|m| m.iter().filter_map(|(model, t)| Some((model.clone(), Tool::parse(t.as_str()?)?))).collect())
        .unwrap_or_default()
}

/// Per-device-model UI memory (G HUB remembers the last panel per model).
#[derive(Clone, Debug)]
pub struct DeviceUi {
    pub tool: Option<Tool>,
    /// Last opened tool, kept so the panel can animate out with content.
    pub last_tool: Tool,
    pub selected_slot: Option<&'static str>,
    pub zone: usize,
    pub dpi_selected: usize,
    /// Level just added (index, animation key): it fades and slides in.
    pub dpi_added: Option<(usize, u64)>,
    /// Level being removed: it collapses and fades out, then goes.
    pub dpi_removing: Option<usize>,
    pub assign_tab: CardCategory,
    pub light_tab: LightTab,
    /// Assignment layer being edited (M-state, G-Shift).
    pub layer: crate::mock::Layer,
    /// Official view shown on the device page (front, side…).
    pub view: usize,
    /// Canvas zoom (F-DEV-04), [`ZOOM_MIN`]..=[`ZOOM_MAX`]; 1 = fitted.
    pub zoom: f32,
}

/// Canvas zoom bounds and step (F-DEV-04).
pub const ZOOM_MIN: f32 = 0.6;
pub const ZOOM_MAX: f32 = 1.6;
pub const ZOOM_STEP: f32 = 0.2;

/// Next zoom level in direction `dir` (+1 / −1), on the 0.2 grid.
pub fn zoom_step(zoom: f32, dir: i8) -> f32 {
    let z = zoom + f32::from(dir) * ZOOM_STEP;
    ((z / ZOOM_STEP).round() * ZOOM_STEP).clamp(ZOOM_MIN, ZOOM_MAX)
}

/// Configuration member of the legends shown per model (G HUB:
/// `showLegends-<model>`).
pub const SHOW_LEGENDS: &str = "showLegends";

/// Per-model booleans of a configuration member.
pub fn model_flags_of(extra: &serde_json::Map<String, serde_json::Value>, member: &str) -> HashMap<String, bool> {
    extra
        .get(member)
        .and_then(serde_json::Value::as_object)
        .map(|m| m.iter().filter_map(|(model, v)| Some((model.clone(), v.as_bool()?))).collect())
        .unwrap_or_default()
}

/// What the pointer is currently dragging.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragTarget {
    Slider(SliderId),
    DpiLevel(usize),
}

impl DragTarget {
    fn track(self) -> SliderId {
        match self {
            Self::Slider(id) => id,
            Self::DpiLevel(_) => SliderId::DpiTrack,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Success,
    Warning,
}

pub struct Toast {
    pub id: u64,
    pub text: SharedString,
    pub kind: NoticeKind,
    pub visible: bool,
    /// F-NOT-05: a long operation in progress: stays until
    /// [`OpenGHubApp::finish_progress_toast`], with a moving bar.
    pub progress: bool,
}

/// F-SET-07: G HUB's logging states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoggingState {
    Disabled,
    Enabled,
    Archiving,
    /// Archive written at this path.
    Finished(String),
}

/// What a confirmation dialog does when accepted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmAction {
    DeleteProfile(String),
    DeleteApplication(String),
    DeleteMacro(String),
    /// Lua script (F-PRO-16).
    DeleteScript(String),
    /// Factory reset of a device's onboard memory (F-DEV-06).
    FactoryReset(String),
    /// Nothing to do (information dialogs).
    Acknowledge,
    /// F-ONB-10: the onboard memory explanation is not shown again.
    HideOnboardMemoryDialog,
    /// Writes the settings again (F-SET-10 "try to fix").
    RetrySettingsWrite,
    /// The "loaded from a backup" notice was read (F-SET-10).
    AckSettingsBackup,
    /// Replaces the script editor's source with a `.lua` file (F-LUA-03).
    ImportScript(std::path::PathBuf),
    /// Unpairs `device` from `receiver` (F-PAI-04).
    Unpair { receiver: String, device: String },
    /// Forgets the Bluetooth host in slot `host` of `device` (F-PAI-05).
    ForgetHost { device: String, host: u32 },
    /// Factory profile back in one onboard slot `(device id, slot)` (F-ONB-06).
    RestoreOnboardSlot(String, usize),
    /// Webcam preset `card` of `slot`; the slot falls back to `fallback`.
    DeleteCameraPreset { slot: String, card: String, fallback: Option<String> },
    /// F-CAM-09: switches the webcam's built-in microphone (it restarts).
    CameraMicrophone { device: String, on: bool },
    /// Save the macro despite validation warnings.
    SaveMacro,
    /// Leave the macro editor without saving.
    DiscardMacro,
    /// First-launch offer: import G HUB's settings (refusing declines it).
    OfferGhubImport,
    /// Replace the configuration with G HUB's settings.
    ImportGhub,
    /// Replace the configuration with a file.
    ImportConfig(std::path::PathBuf),
    /// F-UPD-07: check the settings database and fix the configuration.
    RepairConfiguration,
    /// F-UPD-07: back the settings up, then return to the defaults.
    ResetConfiguration,
}

pub struct Confirm {
    pub title: SharedString,
    pub message: SharedString,
    pub action: ConfirmAction,
    pub confirm_label: SharedString,
    pub danger: bool,
    /// Optional third button (e.g. "discard" next to "save").
    pub alternative: Option<(SharedString, ConfirmAction)>,
}

impl Confirm {
    /// A destructive confirmation ("DELETE").
    pub fn delete(title: SharedString, message: SharedString, action: ConfirmAction) -> Self {
        Self {
            title,
            message,
            action,
            confirm_label: t("APPLICATION_OVERLAY_DELETE_NOTIFICATION_CONFIRM_BUTTON_TEXT"),
            danger: true,
            alternative: None,
        }
    }
}

pub struct Notice {
    pub text: SharedString,
    pub kind: NoticeKind,
}

/// Start-up state: the splash stays up until the agent has answered once,
/// either with a snapshot or with a failure (F-ONG-01).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Startup {
    settled: bool,
}

impl Startup {
    pub fn settle(&mut self) {
        self.settled = true;
    }

    pub fn splash_shown(&self) -> bool {
        !self.settled
    }
}

/// What covers the window when a notification comes (F-NOT-06).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct BannerCover {
    /// Start-up splash: the app is not ready yet (G HUB's `isAppReady`).
    pub splash: bool,
    /// First-launch slide show (G HUB's `onboarding` route).
    pub onboarding: bool,
}

/// F-NOT-06, G HUB's `shouldHideNotification`: a banner is hidden while the
/// app is not ready or the onboarding is up, unless it is a "danger" one
/// (failures, `Warning` here). Modal dialogs do not hide it. A hidden banner
/// keeps its lifetime: a timed one expires unseen (the message stays in the
/// notification centre), a progress one shows once the cover is gone.
pub fn banner_hidden(cover: BannerCover, kind: NoticeKind) -> bool {
    (cover.splash || cover.onboarding) && kind != NoticeKind::Warning
}

/// "Device connected" notices (plus low-battery warnings) for `devices`.
/// `low_battery`: the "low battery notifications" setting (F-BAT-03).
pub fn device_greetings<'a>(devices: impl Iterator<Item = &'a crate::mock::Device>, low_battery: bool) -> Vec<Notice> {
    let mut out = Vec::new();
    let mut low = Vec::new();
    for d in devices {
        out.push(Notice {
            text: t_args("OGH_DEVICE_CONNECTED", &[("DEVICE", &d.display_name)]),
            kind: NoticeKind::Info,
        });
        if let Some(b) = d.battery.filter(|b| low_battery && *b < 20) {
            low.push(Notice {
                text: t_args(
                    "OGH_BATTERY_LEVEL",
                    &[("DEVICE", &d.display_name), ("LEVEL", &b.to_string())],
                ),
                kind: NoticeKind::Warning,
            });
        }
    }
    out.extend(low);
    out
}

/// Full-window splash: the name and a line saying what is happening.
fn render_splash() -> AnyElement {
    div()
        .id("splash")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .occlude()
        .bg(color::bg())
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(space::SM)
        .child(div().text_size(text_size::DISPLAY).font_weight(FontWeight::MEDIUM).child("Open G HUB"))
        .child(
            div()
                .text_size(text_size::SMALL)
                .text_color(color::text_muted())
                .child(t("OGH_SPLASH_STARTING")),
        )
        .into_any_element()
}

pub struct OpenGHubApp {
    pub store: MockStore,
    pub route: Route,
    pub route_seq: u64,
    pub leaving: Option<(Route, u64)>,
    pub history: Vec<Route>,
    pub device_ui: HashMap<&'static str, DeviceUi>,
    pub home_focus: usize,
    /// F-HOM-05: device id selected in the home carousel, saved as the
    /// configuration's `carouselItemSelected_home`.
    pub carousel_selected: Option<String>,
    /// F-HOM-12: preferred image per device id (agent `persistent_data`).
    pub preferred_images: HashMap<String, crate::agent_sync::PreferredImage>,
    /// F-HOM-12: the open image-variant picker, if any (owns its thumbnails).
    pub image_picker: Option<crate::views::official_art::ImagePicker>,
    pub settings_tab: SettingsTab,
    pub hovered_card: Option<usize>,
    pub hovered_hotspot: Option<&'static str>,
    pub profile_menu_open: bool,
    /// Search field of the profile menu (F-HOM-08) and its current text.
    pub profile_search: Option<Entity<InputState>>,
    /// Search field of the assignments panel (all card categories).
    pub card_search: Option<Entity<InputState>>,
    pub card_query: String,
    /// Modifiers combined with a key picked in the Keys tab (bitmask:
    /// Ctrl, Shift, Alt, Win = bits 0–3, as in G HUB's keystroke ids).
    pub key_mods: u8,
    pub profile_query: String,
    pub notifications_open: bool,
    /// F-X-04: side navigation drawer open.
    pub nav_open: bool,
    /// F-CRA-01: crash dialog shown.
    pub crash: Option<crate::crash::CrashReport>,
    /// Agent crash already answered (until the agent drops it).
    pub crash_answered: Option<String>,
    pub notices: Vec<Notice>,
    pub unread: usize,
    pub toasts: Vec<Toast>,
    /// Splash shown until the first answer from the agent (F-ONG-01).
    pub startup: Startup,
    next_toast: u64,
    pub drag: Option<DragTarget>,
    pub bounds: BoundsRegistry,
    pub apps: crate::views::applications::AppsUi,
    pub macro_editor: Option<crate::views::macro_editor::MacroEditor>,
    pub macro_open: bool,
    /// Lua script editor (F-PRO-16).
    pub script_editor: Option<crate::views::script_editor::ScriptEditorUi>,
    pub script_open: bool,
    /// "Launch application" card editor (F-ASG-11).
    pub launch_dialog: Option<crate::views::launch_dialog::LaunchDialog>,
    pub launch_open: bool,
    /// Local integrations listed by the agent (F-INT-01).
    pub integrations: Vec<crate::integrations::Integration>,
    /// G HUB's `INTEGRATION_OVERLAY` (F-INT-01).
    pub integration_overlay: Option<crate::views::integrations::IntegrationOverlay>,
    pub integration_open: bool,
    /// The script console is listened to (once per session).
    pub script_console_watched: bool,
    pub macro_inputs: Option<crate::views::macro_editor::MacroInputs>,
    pub confirm: Option<Confirm>,
    pub link: crate::views::connection::AgentLink,
    /// Live agent connection (`None` while connecting or disconnected).
    pub agent: Option<crate::agent_link::AgentClient>,
    /// Bundled device illustrations / geometry, matched to agent devices.
    pub templates: Vec<crate::mock::Device>,
    /// Device configs as last written to (or read from) the agent.
    pub pushed_configs: HashMap<(String, String), crate::mock::DeviceConfig>,
    /// Settings card id per (profile, slot).
    pub cards_by_slot: HashMap<(String, String), String>,
    pub refresh_pending: bool,
    /// Official images (lazy, background-decoded).
    pub art: crate::views::official_art::ArtCache,
    pub config_push_pending: bool,
    /// The agent's saved language was applied (first snapshot).
    pub language_synced: bool,
    /// Application of each agent macro card (Macros tab: only the active
    /// profile's application, as in G HUB).
    pub macro_apps: HashMap<String, String>,
    /// Command category whose colour swatches are open (F-ASG-24).
    pub category_color_open: Option<String>,
    /// `OGH_START` waits for the agent's devices.
    pub start_route_pending: bool,
    /// UVC controls of the webcams (raw ranges for the sliders).
    pub cam_controls: HashMap<String, Vec<crate::agent_sync::WebcamControl>>,
    /// F-CAM-09: webcam microphone gain (0 – 1) by device id.
    pub cam_mic: HashMap<String, f32>,
    /// F-AUD-04: headset sidetone gain (0 – 1) by device id, for headsets
    /// announcing it.
    pub sidetone: HashMap<String, f32>,
    /// F-CAM-12: webcams in broadcast mode (left to other software).
    pub cam_broadcast: HashMap<String, bool>,
    /// F-CAM-11: orientation of the previewed webcam (G HUB's
    /// `Webcam.Orientation.Mode`), `None` when it does not report one.
    pub cam_orientation: Option<String>,
    /// Webcam preset being renamed: `(card id, name field)` (F-CAM-02).
    pub cam_rename: Option<(String, Entity<gpui_kit::component::input::InputState>)>,
    /// F-ONB-08: name field of onboard slot `(device id, slot 1-based)`.
    pub onboard_rename: Option<(String, usize, Entity<gpui_kit::component::input::InputState>)>,
    /// Device being renamed on the home page: `(device id, name field)`
    /// (F-HOM-07).
    pub device_rename: Option<(String, Entity<gpui_kit::component::input::InputState>)>,
    /// F-DPI-12: local sensitivity presets by device model, and the one
    /// selected (session only).
    pub dpi_presets: HashMap<String, Vec<crate::dpi_advanced::DpiPreset>>,
    pub dpi_preset_selected: HashMap<String, usize>,
    /// F-DPI-12: preset being renamed `(device model, index, name field)`
    /// and the last refusal.
    pub dpi_preset_rename: Option<(String, usize, Entity<gpui_kit::component::input::InputState>)>,
    pub dpi_preset_error: Option<crate::dpi_advanced::PresetNameError>,
    /// Slot legends shown per device model (F-DEV-04; default shown).
    pub legends: HashMap<String, bool>,
    /// Device canvas in full screen: no tool rail, no panel (F-DEV-04).
    pub canvas_full: bool,
    /// Locked features (F-PRO-14), as the agent reports them.
    pub persistent_features: ogh_model::PersistentFeatures,
    /// A snapshot set the active profile once: later changes are
    /// announced (F-PRO-12), not the first one.
    pub profile_seen: bool,
    /// Last menu per device model (F-DEV-03).
    pub saved_menus: HashMap<String, Tool>,
    /// Devices ever seen (F-HOM-10).
    pub known_devices: Vec<crate::agent_sync::KnownEntry>,
    /// Wireless receivers (F-PAI-01).
    pub receivers: Vec<crate::agent_sync::ReceiverEntry>,
    /// F-PAI-01: choices made so far in the step-by-step pairing tool.
    pub pairing_wizard: crate::views::settings::PairingWizard,
    /// F-SET-07: detailed logging.
    pub logging: LoggingState,
    /// A diagnostic report is being written (button spinner).
    pub report_busy: bool,
    /// F-UPD-08: debug block of the About tab (Shift+click on the version).
    pub debug_open: bool,
    /// F-UPD-08: the agent's diagnostics, read when the block opens.
    pub diagnostics: Option<crate::maintenance::Diagnostics>,
    /// F-ONB-10: "don't show again" chosen for the onboard memory dialog.
    pub onboard_dialog_hidden: bool,
    /// F-ONG-06: coach marks already dismissed (`seenCoachMarks`).
    pub seen_coach_marks: Vec<String>,
    /// F-ONG-02: first-launch slide show.
    pub onboarding: crate::views::onboarding::Onboarding,
    /// F-UPD-04: release notes shown once after an update.
    pub release_notes: crate::views::release_notes::ReleaseNotesScreen,
    /// F-ONG-04: presentation of a newly connected model, if up.
    pub device_splash: Option<crate::device_splash::DeviceSplash>,
    /// F-ONG-05: a feature tour on screen.
    pub feature_tour: Option<crate::views::feature_tour::FeatureTour>,
    /// F-ONG-04: models presented (or skipped) during this session, so a
    /// snapshot read before the agent stored `deviceSplashShown` does not
    /// present them again.
    pub device_splash_done: std::collections::HashSet<String>,
    /// F-ONG-04: devices whose `persistentData` marks the presentation as
    /// seen (`deviceSplashShown` or `knownDevice`).
    pub device_splash_seen: std::collections::HashSet<String>,
    /// F-ONG-04: start of this UI session (ms since the epoch): a model
    /// first seen long before it is not new.
    pub session_start_ms: i64,
    /// F-DLK-02: device link waiting for its device to become active.
    pub pending_link: Option<String>,
    /// F-DEV-08: "non-interactive device" notice.
    pub non_interactive: crate::views::non_interactive::NonInteractiveNotice,
    /// F-LGT-14: lighting off after inactivity.
    pub lighting_sleep: bool,
    /// F-UPD-01: last `/updates/status` of the agent.
    pub update_status: serde_json::Value,
    /// F-UPD-02: automatic updates (`checkPeriodically`) and beta channel.
    pub update_auto: bool,
    pub update_beta: bool,
    /// Update settings read from the agent; a check was asked here.
    pub updates_loaded: bool,
    pub update_checked: bool,
    /// F-LGT-20: games may drive the lighting (G HUB's `allowLedSdk`).
    pub led_sdk: bool,
    /// F-LGT-21: devices driven by Windows Dynamic Lighting.
    pub windows_lighting: HashSet<String>,
    /// F-LGT-21: devices whose Windows Dynamic Lighting dialog is hidden.
    pub wdl_dialog_hidden: HashSet<String>,
    /// F-LGT-21: the Windows Dynamic Lighting dialog, for this device.
    pub wdl_dialog: Option<String>,
    /// F-LGT-08: the keyframe animation editor.
    pub keyframe_editor: Option<crate::views::keyframe_editor::KeyframeEditor>,
    /// F-CAM-10: live video of the camera panel being shown.
    pub cam_preview: Option<crate::camera_preview::Preview>,
    /// Webcam setting cards from the agent (F-CAM-02 duplication).
    pub cam_cards: Vec<ogh_model::Card>,
    /// The active profile's LIGHTSYNC card (F-LGT-12), rewritten by the
    /// sync switch.
    pub sync_card: Option<ogh_model::Card>,
    /// Lighting category by device signature (`MOUSE_RGB_ZONAL`…), the
    /// values of the sync card's `devices`.
    pub lighting_categories: HashMap<String, String>,
    /// Overall lighting brightness by device id, percent (F-LGT-15).
    pub overall_brightness: HashMap<String, u8>,
    /// F-LGT-09: the picture of the screen behind the region editor
    /// (`SET /lighting/screen_sampler/refresh_preview`), kept only while
    /// the screen sampler is edited.
    pub screen_preview: Option<std::sync::Arc<Image>>,
    /// Startup / shutdown effects by device id (F-LGT-16).
    pub power_effects: HashMap<String, crate::power_effects::PowerEffects>,
    /// Webcam preset groups by device (F-CAM-02).
    pub cam_presets: HashMap<String, Vec<crate::agent_sync::CamPresetGroup>>,
    /// Webcam filter choice by device (F-CAM-13).
    pub cam_filters: HashMap<String, crate::agent_sync::CamPresetGroup>,
    /// F-CAM-16: webcams restarting to apply a setting (see
    /// [`crate::agent_sync::camera_reboots_update`]).
    pub cam_rebooting: HashMap<String, (std::time::Instant, bool)>,
    /// Devices whose onboard memory is being written (F-ONB-12).
    pub onboard_saving: std::collections::HashSet<String>,
    pub focus: FocusHandle,
    pub subscriptions: Vec<Subscription>,
}

impl OpenGHubApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Ambient (infinite) animations pause while the window is inactive or
        // hidden: re-render on those transitions so they stop / resume.
        let subscriptions = vec![
            cx.observe_window_activation(window, |_, _, cx| cx.notify()),
        ];
        let language = i18n::system_language();
        i18n::set_language(&language);
        let mut store = MockStore::new(language);
        store.configuration.animations_enabled = !cx.reduce_motion();
        let mut app = Self {
            store,
            route: Route::Home,
            route_seq: 1,
            leaving: None,
            history: Vec::new(),
            device_ui: HashMap::new(),
            home_focus: 0,
            carousel_selected: None,
            preferred_images: HashMap::new(),
            image_picker: None,
            settings_tab: SettingsTab::General,
            hovered_card: None,
            hovered_hotspot: None,
            profile_menu_open: false,
            notifications_open: false,
            nav_open: false,
            crash: crate::crash::read_ui_marker(&crate::crash::ui_marker_path(&crate::log_file_path())),
            crash_answered: None,
            notices: Vec::new(),
            unread: 0,
            toasts: Vec::new(),
            profile_search: None,
            card_search: None,
            card_query: String::new(),
            key_mods: 0,
            profile_query: String::new(),
            startup: Startup::default(),
            next_toast: 0,
            drag: None,
            bounds: Rc::default(),
            apps: Default::default(),
            macro_editor: None,
            macro_open: false,
            script_editor: None,
            script_open: false,
            launch_dialog: None,
            launch_open: false,
            integrations: Vec::new(),
            integration_overlay: None,
            integration_open: false,
            script_console_watched: false,
            macro_inputs: None,
            confirm: None,
            link: crate::views::connection::AgentLink { connected: true, ..Default::default() },
            agent: None,
            templates: Vec::new(),
            pushed_configs: HashMap::new(),
            cards_by_slot: HashMap::new(),
            refresh_pending: false,
            art: Default::default(),
            config_push_pending: false,
            language_synced: false,
            start_route_pending: false,
            macro_apps: HashMap::new(),
            category_color_open: None,
            cam_controls: HashMap::new(),
            cam_mic: HashMap::new(),
            sidetone: HashMap::new(),
            cam_broadcast: HashMap::new(),
            cam_orientation: None,
            onboard_saving: Default::default(),
            cam_presets: HashMap::new(),
            cam_filters: HashMap::new(),
            cam_rebooting: HashMap::new(),
            cam_cards: Vec::new(),
            sync_card: None,
            lighting_categories: HashMap::new(),
            overall_brightness: HashMap::new(),
            screen_preview: None,
            power_effects: HashMap::new(),
            known_devices: Vec::new(),
            receivers: Vec::new(),
            pairing_wizard: Default::default(),
            logging: LoggingState::Disabled,
            report_busy: false,
            debug_open: false,
            diagnostics: None,
            onboard_dialog_hidden: false,
            seen_coach_marks: Vec::new(),
            onboarding: Default::default(),
            release_notes: Default::default(),
            device_splash: None,
            feature_tour: None,
            device_splash_done: Default::default(),
            device_splash_seen: Default::default(),
            session_start_ms: crate::device_splash::now_ms(),
            pending_link: None,
            non_interactive: Default::default(),
            lighting_sleep: false,
            update_status: serde_json::Value::Null,
            update_auto: true,
            update_beta: false,
            updates_loaded: false,
            update_checked: false,
            led_sdk: true,
            windows_lighting: HashSet::new(),
            wdl_dialog_hidden: HashSet::new(),
            wdl_dialog: None,
            keyframe_editor: None,
            cam_preview: None,
            saved_menus: HashMap::new(),
            profile_seen: false,
            persistent_features: Default::default(),
            legends: HashMap::new(),
            dpi_presets: HashMap::new(),
            dpi_preset_selected: HashMap::new(),
            dpi_preset_rename: None,
            dpi_preset_error: None,
            canvas_full: false,
            cam_rename: None,
            onboard_rename: None,
            device_rename: None,
            focus: cx.focus_handle(),
            subscriptions,
        };
        window.focus(&app.focus, cx);
        app.templates = app.store.devices.clone();
        if std::env::var("OGH_DEMO_DISCONNECTED").is_ok_and(|v| v != "0") {
            app.link.simulate_outage = true;
            app.agent_disconnected(cx);
        } else if std::env::var("OGH_NO_AGENT").is_err() {
            // The agent's first snapshot fills the device list (and greets
            // each device); until then the splash stays up. Showing the
            // demo catalogue meanwhile made simulated devices (StreamCam…)
            // flash on screen at launch. The in-process demo agent
            // (OGH_DEMO) serves this same catalogue, so it stays (and
            // OGH_START can open one of its devices).
            if !std::env::var("OGH_DEMO").is_ok_and(|v| v != "0") {
                app.store.devices.clear();
            }
            app.start_agent(cx);
        }
        let greetings =
            device_greetings(app.store.devices.iter(), app.store.configuration.low_battery_notifications_enabled);
        for notice in greetings {
            app.push_notice(notice);
        }
        // With a real agent the devices arrive with its first answer: the
        // start route waits for them (see `render`).
        app.start_route_pending = std::env::var("OGH_START").is_ok();
        if app.agent_answered_or_offline() {
            app.start_route_pending = false;
            app.apply_start_route(window, cx);
        }
        app
    }

    /// The device list is final: demo / no-agent mode, or the agent answered.
    fn agent_answered_or_offline(&self) -> bool {
        !self.startup.splash_shown() || std::env::var("OGH_DEMO").is_ok_and(|v| v != "0") || std::env::var("OGH_NO_AGENT").is_ok()
    }

    /// Developer convenience: `OGH_START=settings`, `OGH_START=device/dev00000000/lighting`
    /// (tools: assignments, lighting, dpi, onboard, camera, settings) or
    /// `OGH_START=grid` opens the app directly on that screen.
    fn apply_start_route(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Ok(start) = std::env::var("OGH_START") {
            self.open_route(&start, window, cx);
        }
    }

    /// Opens a start route (syntax of `OGH_START`), also sent by a second
    /// launch of the UI (`--start <route>`, F-DLK-03).
    pub fn open_route(&mut self, start: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut parts = start.split('/');
        match parts.next() {
            Some("settings") => {
                self.route = Route::Settings;
                if parts.next() == Some("gear") {
                    self.settings_tab = SettingsTab::MyGear;
                }
            }
            Some("macro") => match parts.next() {
                Some("edit") => {
                    let id = self.store.macros.first().map(|m| m.id.clone());
                    self.open_macro_editor(id, None, window, cx);
                }
                Some("record") => {
                    self.open_macro_editor(None, Some("g502hero_g4_m1".into()), window, cx);
                    self.toggle_recording(window, cx);
                }
                _ => self.open_macro_editor(None, None, window, cx),
            },
            // The editor needs the agent: opened once it is connected.
            Some("script") => {
                cx.spawn_in(window, async move |this, cx| {
                    for _ in 0..50 {
                        let opened = this
                            .update_in(cx, |this, window, cx| {
                                if this.agent.is_none() {
                                    return false;
                                }
                                let id = this.store.active_profile.clone();
                                this.open_script_editor(id, window, cx);
                                true
                            })
                            .unwrap_or(true);
                        if opened {
                            break;
                        }
                        cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
                    }
                })
                .detach();
            }
            // F-ONG-05: G HUB's `/feature-onboarding` route.
            Some("feature-onboarding") => {
                if let Some(f) = parts.next() {
                    self.open_feature_tour(f, cx);
                }
            }
            Some("apps") => {
                self.apps.open = true;
                self.apps.seq = 1;
                if let Some(sel) = parts.next() {
                    if sel == "add" {
                        self.apps.adding = true;
                    } else if let Some(a) = self.store.applications.iter().find(|a| a.name == sel || a.id == sel) {
                        self.apps.selected = a.id.clone();
                    }
                }
            }
            Some("grid") => self.store.configuration.home_layout = crate::mock::HomeLayout::Grid,
            Some("list") => self.store.configuration.home_layout = crate::mock::HomeLayout::List,
            Some("home") => self.route = Route::Home,
            Some("device") => {
                let Some(id) = parts.next().map(str::to_string) else {
                    return;
                };
                // F-DLK-02: only an active device opens; a known one that is
                // not active yet keeps the link until it is (G HUB keeps
                // its link until the device list changes).
                match device_link_step(self.store.device(&id).map(|d| d.is_ready())) {
                    LinkStep::Open => self.pending_link = None,
                    LinkStep::Wait => {
                        self.pending_link = Some(start.to_owned());
                        return;
                    }
                    LinkStep::Drop => {
                        self.pending_link = None;
                        return;
                    }
                }
                let Some((model, device_type)) = self.store.device(&id).map(|d| (d.model_id, d.device_type)) else {
                    return;
                };
                let tool = match parts.next() {
                    Some("assignments") => Some(Tool::Assignments),
                    Some("lighting") => Some(Tool::Lighting),
                    Some("dpi") => Some(Tool::Sensitivity),
                    Some("onboard") => Some(Tool::Onboard),
                    Some("camera") => Some(Tool::Camera),
                    Some("wheel") => Some(Tool::Wheel),
                    Some("settings") => Some(Tool::Settings),
                    _ => default_link_tool(device_type, &self.tools_for(&id)),
                };
                let next = parts.next();
                let light_tab = match next {
                    Some("freestyle") => LightTab::Freestyle,
                    Some("animations") => LightTab::Animations,
                    _ => LightTab::Presets,
                };
                let slot = next.and_then(|s| {
                    self.store
                        .device(&id)
                        .and_then(|d| d.hotspots.iter().find(|h| h.slot == s).map(|h| h.slot))
                });
                let assign_tab = match parts.next() {
                    Some("commands") => CardCategory::Commands,
                    Some("keys") => CardCategory::Keys,
                    Some("macros") => CardCategory::Macros,
                    Some("actions") => CardCategory::Actions,
                    _ => CardCategory::System,
                };
                self.device_ui.insert(
                    model,
                    DeviceUi {
                        tool,
                        last_tool: tool.unwrap_or(Tool::Settings),
                        selected_slot: slot,
                        zone: 0,
                        dpi_selected: 0,
                        dpi_added: None,
                        dpi_removing: None,
                        assign_tab,
                        light_tab,
                        layer: crate::mock::Layer {
                            mstate: 1,
                            shifted: std::env::var("OGH_START_GSHIFT").is_ok(),
                        },
                        // OGH_START_VIEW=1: side view.
                        view: std::env::var("OGH_START_VIEW").ok().and_then(|v| v.parse().ok()).unwrap_or(0),
                        zoom: 1.0,
                    },
                );
                self.route = Route::Device(id);
            }
            _ => {}
        }
    }

    // ── navigation ────────────────────────────────────────────────────────

    pub fn navigate(&mut self, route: Route, cx: &mut Context<Self>) {
        if route == self.route {
            return;
        }
        let old = std::mem::replace(&mut self.route, route);
        self.history.push(old.clone());
        // The accent follows the light of the device now on screen.
        self.sync_accent(cx);
        self.leaving = Some((old, self.route_seq));
        self.route_seq += 1;
        self.profile_menu_open = false;
        self.notifications_open = false;
        self.nav_open = false;
        self.hovered_card = None;
        self.hovered_hotspot = None;
        cx.notify();
    }

    pub fn back(&mut self, cx: &mut Context<Self>) {
        let target = self.history.pop().unwrap_or(Route::Home);
        let old = std::mem::replace(&mut self.route, target);
        self.leaving = Some((old, self.route_seq));
        self.route_seq += 1;
        cx.notify();
    }

    pub fn open_device(&mut self, device_id: String, cx: &mut Context<Self>) {
        // F-HOM-02: only an active device can be configured.
        if self.store.device(&device_id).is_some_and(|d| !d.is_ready()) {
            return;
        }
        // F-DEV-08: no panel: the notice instead of an empty page.
        if self.non_interactive_instead(&device_id, cx) {
            return;
        }
        if let Some(device) = self.store.device(&device_id) {
            let tools = self.tools_for(device_id.as_str());
            let model = device.model_id;
            // F-DEV-03: the menu last opened on this model, if it still
            // applies, else the first one.
            let first = restored_tool(self.saved_menus.get(model).copied(), &tools);
            self.device_ui.entry(model).or_insert_with(|| DeviceUi {
                tool: first,
                last_tool: first.unwrap_or(Tool::Settings),
                selected_slot: None,
                zone: 0,
                dpi_selected: 0,
                dpi_added: None,
                dpi_removing: None,
                assign_tab: CardCategory::System,
                light_tab: LightTab::Presets,
                layer: crate::mock::Layer::BASE,
                view: 0,
                zoom: 1.0,
            });
        }
        self.navigate(Route::Device(device_id), cx);
    }

    /// Tools offered for a device, derived from its capabilities.
    pub fn tools_for(&self, device_id: &str) -> Vec<Tool> {
        self.store.device(device_id).map(tools_for_device).unwrap_or_default()
    }

    pub fn device_ui_mut(&mut self, device_id: &str) -> Option<&mut DeviceUi> {
        let model = self.store.device(device_id)?.model_id;
        self.device_ui.get_mut(model)
    }

    pub fn device_ui(&self, device_id: &str) -> Option<&DeviceUi> {
        let model = self.store.device(device_id)?.model_id;
        self.device_ui.get(model)
    }

    /// F-PRO-14: locks the panel's feature with the active profile as the
    /// master (its settings then apply in every profile), or unlocks it.
    pub fn toggle_feature_lock(&mut self, device_id: &str, tool: Tool, cx: &mut Context<Self>) {
        let Some(prefix) = self.store.device(device_id).map(|d| d.slot_prefix) else { return };
        let Some((feature, slots, _, _)) = lock_spec(tool, prefix) else { return };
        let locked = is_feature_locked(&self.persistent_features, feature, prefix);
        if locked {
            self.persistent_features.features.retain(|f| !(f.feature_type == feature && f.device_prefix == prefix));
            self.agent_call(
                ogh_protocol::Verb::Remove,
                "/profiles/persistent_features",
                serde_json::json!({"features": [{"type": feature, "devicePrefix": prefix}]}),
                cx,
            );
        } else {
            self.persistent_features.features.push(ogh_model::PersistentFeature {
                feature_type: feature.into(),
                configuring_slots: slots.clone(),
                master_profile: self.store.active_profile.clone(),
                device_prefix: prefix.into(),
                ..Default::default()
            });
            self.agent_call(
                ogh_protocol::Verb::Set,
                "/profiles/persistent_features",
                serde_json::json!({"features": [{"type": feature, "configuringSlots": slots,
                    "masterProfile": self.store.active_profile, "devicePrefix": prefix}]}),
                cx,
            );
        }
        self.refresh_later(std::time::Duration::from_millis(300), cx);
        cx.notify();
    }

    /// F-DEV-04: shows or hides the slot legends of a model (saved).
    pub fn toggle_legends(&mut self, device_id: &str, cx: &mut Context<Self>) {
        let Some(model) = self.store.device(device_id).map(|d| d.model_id) else { return };
        let shown = !self.legends.get(model).copied().unwrap_or(true);
        self.legends.insert(model.to_owned(), shown);
        let flags: serde_json::Map<String, serde_json::Value> =
            self.legends.iter().map(|(m, v)| (m.clone(), (*v).into())).collect();
        self.push_configuration(SHOW_LEGENDS, serde_json::Value::Object(flags), cx);
        cx.notify();
    }

    /// F-DEV-04: zooms the device canvas in (+1) or out (−1).
    pub fn zoom_canvas(&mut self, device_id: &str, dir: i8, cx: &mut Context<Self>) {
        if let Some(ui) = self.device_ui_mut(device_id) {
            ui.zoom = zoom_step(ui.zoom, dir);
        }
        cx.notify();
    }

    pub fn select_tool(&mut self, device_id: &str, tool: Tool, cx: &mut Context<Self>) {
        if let Some(ui) = self.device_ui_mut(device_id) {
            ui.tool = if ui.tool == Some(tool) { None } else { Some(tool) };
            ui.last_tool = tool;
        }
        // F-DEV-03: remembered per model across sessions (saved when it
        // changes only).
        if let Some(model) = self.store.device(device_id).map(|d| d.model_id) {
            if self.saved_menus.get(model) != Some(&tool) {
                self.saved_menus.insert(model.to_owned(), tool);
                let menus: serde_json::Map<String, serde_json::Value> =
                    self.saved_menus.iter().map(|(m, t)| (m.clone(), t.as_str().into())).collect();
                self.push_configuration(ACTIVE_DEVICE_MENU, serde_json::Value::Object(menus), cx);
            }
        }
        cx.notify();
    }

    // ── profiles / applications ─────────────────────────────────────────────

    pub fn activate_profile(&mut self, profile_id: String, cx: &mut Context<Self>) {
        self.store.set_active_profile(&profile_id);
        self.agent_call(ogh_protocol::Verb::Set, "/profile/active", serde_json::json!({ "id": profile_id }), cx);
        self.profile_menu_open = false;
        if let Some(name) = self.store.active_profile().map(|p| t(&p.name)) {
            self.push_toast(
                t_args("OGH_PROFILE_ACTIVATED", &[("PROFILE", &name)]),
                NoticeKind::Success,
                cx,
            );
        }
        cx.notify();
    }

    // ── confirmations ──────────────────────────────────────────────────────

    pub fn ask_confirm(&mut self, title: SharedString, message: SharedString, action: ConfirmAction, cx: &mut Context<Self>) {
        self.confirm = Some(Confirm::delete(title, message, action));
        cx.notify();
    }

    /// F-SET-10: the agent cannot write the settings (`code` from
    /// `/settings/error`): blocking dialog, "try to fix" or "dismiss".
    pub fn settings_write_failed(&mut self, code: &str, cx: &mut Context<Self>) {
        let message = match code {
            "PERMISSIONS" => t("OGH_SETTINGS_WRITE_PERMISSIONS"),
            "DISK_FULL" => t("OGH_SETTINGS_WRITE_DISK_FULL"),
            _ => t("OGH_SETTINGS_WRITE_GENERIC"),
        };
        tracing::warn!(code, "the agent cannot write the settings");
        self.confirm = Some(Confirm {
            title: t("OGH_SETTINGS_WRITE_TITLE"),
            message,
            action: ConfirmAction::RetrySettingsWrite,
            confirm_label: t("APPLICATION_SETTINGS_WRITE_ERROR_BUTTON_TRY_FIX"),
            danger: true,
            alternative: None,
        });
        cx.notify();
    }

    /// F-SET-10: the agent loaded its settings from the backup.
    pub fn settings_from_backup_notice() -> Confirm {
        Confirm {
            title: t("OGH_SETTINGS_FROM_BACKUP_TITLE"),
            message: t("APPLICATION_SETTINGS_READ_ERROR_FROM_BACKUP"),
            action: ConfirmAction::AckSettingsBackup,
            confirm_label: t("BUTTON_OK"),
            danger: false,
            alternative: None,
        }
    }

    /// F-PRO-12: the agent switched profiles while a device page is open:
    /// a dialog says so (see [`crate::agent_sync::switch_dialog_wanted`]);
    /// the message also goes to the notification centre.
    pub fn profile_switch_dialog(&mut self, text: SharedString, cx: &mut Context<Self>) {
        self.notices.insert(0, Notice { text: text.clone(), kind: NoticeKind::Info });
        self.unread += 1;
        self.confirm = Some(Confirm {
            title: t("APPLICATION_OVERLAY_APPLICATION_PROFILE_SWITCHING_LABEL"),
            message: format!("{text} {}", t("OGH_PROFILE_SWITCH_EDITS_ACTIVE")).into(),
            action: ConfirmAction::Acknowledge,
            confirm_label: t("BUTTON_OK"),
            danger: false,
            alternative: None,
        });
        cx.notify();
    }

    /// [`Self::ask_confirm`] with the action's own button label.
    pub fn ask_confirm_as(
        &mut self,
        title: SharedString,
        message: SharedString,
        label: SharedString,
        action: ConfirmAction,
        cx: &mut Context<Self>,
    ) {
        self.confirm = Some(Confirm { confirm_label: label, ..Confirm::delete(title, message, action) });
        cx.notify();
    }

    /// Closes the open confirmation without accepting it.
    pub fn refuse_confirm(&mut self, cx: &mut Context<Self>) {
        if let Some(c) = self.confirm.take() {
            if matches!(c.action, ConfirmAction::OfferGhubImport) {
                // Declined: the agent will not offer it again.
                self.import_ghub(false, cx);
            }
        }
        cx.notify();
    }

    /// Enter in an open confirmation: accept or refuse, by [`confirm_answer`].
    pub fn enter_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(danger) = self.confirm.as_ref().map(|c| c.danger) else {
            return;
        };
        match confirm_answer(ConfirmKey::Enter, danger) {
            ConfirmAnswer::Accept => self.accept_confirm(false, window, cx),
            ConfirmAnswer::Refuse => self.refuse_confirm(cx),
        }
    }

    pub fn accept_confirm(&mut self, alternative: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(confirm) = self.confirm.take() else {
            return;
        };
        let action = if alternative {
            match confirm.alternative {
                Some((_, a)) => a,
                None => return,
            }
        } else {
            confirm.action
        };
        match action {
            ConfirmAction::DeleteMacro(id) => {
                self.store.delete_macro(&id);
                self.macro_open = false;
                // F-MAC-14: the agent removes the card and every assignment
                // using it (else the macro came back and kept playing).
                // A macro never saved to the agent is not there: not an error.
                if let Some(client) = self.agent.clone() {
                    cx.spawn(async move |this, cx| {
                        let body = serde_json::json!({ "id": id });
                        let resp = cx
                            .background_spawn(async move { client.request(ogh_protocol::Verb::Remove, "/card", Some(body)) })
                            .await;
                        let _ = this.update(cx, |this, cx| {
                            let code = resp.code();
                            if !code.is_success() && code != ogh_protocol::ResultCode::NotFound {
                                this.push_toast(
                                    crate::app::write_failed_resp(&resp),
                                    NoticeKind::Warning,
                                    cx,
                                );
                            }
                            this.refresh_from_agent(cx);
                        });
                    })
                    .detach();
                }
            }
            ConfirmAction::DeleteScript(id) => self.delete_script(id, cx),
            ConfirmAction::Acknowledge => {}
            ConfirmAction::HideOnboardMemoryDialog => {
                self.onboard_dialog_hidden = true;
                self.push_configuration("showOnBoardMemoryDialog", serde_json::json!(false), cx);
            }
            ConfirmAction::AckSettingsBackup => {
                self.push_configuration("settingsLoadedFromBackup", serde_json::json!(false), cx);
            }
            ConfirmAction::ImportScript(path) => self.load_script_file(path, window, cx),
            ConfirmAction::RetrySettingsWrite => {
                if let Some(client) = self.agent.clone() {
                    cx.spawn(async move |this, cx| {
                        let resp = cx
                            .background_spawn(async move {
                                client.request(ogh_protocol::Verb::Set, "/settings/error", Some(serde_json::json!({})))
                            })
                            .await;
                        let code = resp.payload.map(|p| p.to_value()).and_then(|v| v["code"].as_str().map(str::to_owned));
                        let _ = this.update(cx, |this, cx| match code.as_deref() {
                            Some("") => this.push_toast(t("OGH_SETTINGS_WRITE_OK"), NoticeKind::Success, cx),
                            _ => this.push_toast(t("OGH_SETTINGS_WRITE_STILL_FAILING"), NoticeKind::Warning, cx),
                        });
                    })
                    .detach();
                }
            }
            ConfirmAction::Unpair { receiver, device } => {
                self.agent_calls(
                    vec![(
                        ogh_protocol::Verb::Remove,
                        "/receivers/pair".into(),
                        serde_json::json!({ "receiverId": receiver, "deviceId": device }),
                    )],
                    cx,
                );
                self.refresh_later(std::time::Duration::from_millis(400), cx);
            }
            ConfirmAction::ForgetHost { device, host } => {
                if let Some(h) = self.store.device_mut(&device).and_then(|d| d.hosts.as_mut()) {
                    h.forgotten();
                }
                self.agent_calls(
                    vec![(
                        ogh_protocol::Verb::Set,
                        format!("/hosts_info/{device}/remove"),
                        crate::hosts::remove_payload(host),
                    )],
                    cx,
                );
                self.refresh_later(std::time::Duration::from_millis(400), cx);
            }
            ConfirmAction::RepairConfiguration => self.repair_configuration(cx),
            ConfirmAction::ResetConfiguration => self.reset_configuration(cx),
            ConfirmAction::RestoreOnboardSlot(device_id, slot) => {
                self.onboard_slot_op(&device_id, slot, "restore_default_profile", serde_json::json!({}), cx);
            }
            ConfirmAction::FactoryReset(device_id) => {
                // The toast tells the outcome: success only once the agent
                // answered (the reset rewrites several flash sectors).
                if let Some(client) = self.agent.clone() {
                    cx.spawn(async move |this, cx| {
                        let path = format!("/onboard_profiles/{device_id}/restore_defaults");
                        let resp = cx
                            .background_spawn(async move {
                                client.request(ogh_protocol::Verb::Set, &path, Some(serde_json::json!({})))
                            })
                            .await;
                        let _ = this.update(cx, |this, cx| {
                            let code = resp.code();
                            if code.is_success() {
                                this.push_toast(t("OGH_FACTORY_RESET_DONE"), NoticeKind::Success, cx);
                            } else {
                                this.push_toast(
                                    crate::app::write_failed_resp(&resp),
                                    NoticeKind::Warning,
                                    cx,
                                );
                            }
                            this.refresh_from_agent(cx);
                        });
                    })
                    .detach();
                }
            }
            ConfirmAction::DeleteCameraPreset { slot, card, fallback } => {
                let mut calls = Vec::new();
                if let Some(f) = fallback {
                    calls.push((
                        ogh_protocol::Verb::Set,
                        "/profiles/persistent_features".to_string(),
                        serde_json::json!({"assignments": [{"slotId": slot, "cardId": f}]}),
                    ));
                }
                calls.push((ogh_protocol::Verb::Remove, "/card".to_string(), serde_json::json!({ "id": card })));
                self.agent_calls(calls, cx);
                self.refresh_later(std::time::Duration::from_millis(400), cx);
            }
            ConfirmAction::CameraMicrophone { device, on } => {
                self.push_camera(&device, "microphoneEnabled", Some(if on { 1.0 } else { 0.0 }), None, cx);
                self.begin_camera_reboot(device, cx);
            }
            ConfirmAction::SaveMacro => self.commit_macro(window, cx),
            ConfirmAction::OfferGhubImport | ConfirmAction::ImportGhub => self.import_ghub(true, cx),
            ConfirmAction::ImportConfig(path) => self.import_config_file(path, cx),
            ConfirmAction::DiscardMacro => self.close_macro_editor(cx),
            ConfirmAction::DeleteProfile(id) => {
                let name = self
                    .store
                    .profiles
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| t(&p.name))
                    .unwrap_or_default();
                if self.store.delete_profile(&id) {
                    self.agent_call(ogh_protocol::Verb::Remove, "/profile", serde_json::json!({ "id": id }), cx);
                    self.push_toast(t_args("OGH_PROFILE_DELETED", &[("NAME", &name)]), NoticeKind::Info, cx);
                }
            }
            ConfirmAction::DeleteApplication(id) => {
                let name = self.store.application(&id).map(|a| t(&a.name)).unwrap_or_default();
                if self.store.delete_application(&id) {
                    self.agent_call(
                        ogh_protocol::Verb::Remove,
                        "/application",
                        serde_json::json!({ "applicationId": id }),
                        cx,
                    );
                    self.apps.selected = self
                        .store
                        .applications
                        .iter()
                        .find(|a| a.is_desktop())
                        .map_or_else(|| crate::mock::DESKTOP_APP.into(), |a| a.id.clone());
                    self.push_toast(t_args("OGH_APPLICATION_REMOVED", &[("NAME", &name)]), NoticeKind::Info, cx);
                }
            }
        }
        cx.notify();
    }

    // ── toasts & notifications ──────────────────────────────────────────────

    /// Adds an unread entry to the notification panel (no toast).
    pub fn push_notice(&mut self, notice: Notice) {
        self.notices.push(notice);
        self.unread += 1;
    }

    /// What covers the window right now (F-NOT-06).
    pub fn banner_cover(&self) -> BannerCover {
        BannerCover {
            splash: self.startup.splash_shown(),
            onboarding: self.onboarding.open || self.device_splash_shown_now() || self.feature_tour_shown_now(),
        }
    }

    pub fn push_toast(&mut self, text: SharedString, kind: NoticeKind, cx: &mut Context<Self>) {
        if !self.store.configuration.notifications_enabled {
            return;
        }
        // The same message already on screen (a refused change repeated by
        // each retry) is not stacked again.
        if self.toasts.iter().any(|t| t.visible && t.text == text) {
            return;
        }
        self.next_toast += 1;
        let id = self.next_toast;
        self.notices.insert(0, Notice { text: text.clone(), kind });
        self.unread += 1;
        // F-NOT-06: no banner while the splash or the onboarding covers the
        // window: it would expire unseen, the message stays in the centre.
        if banner_hidden(self.banner_cover(), kind) {
            return;
        }
        self.toasts.push(Toast { id, text, kind, visible: true, progress: false });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(motion::TOAST_LIFETIME).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(toast) = this.toasts.iter_mut().find(|t| t.id == id) {
                    toast.visible = false;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// F-NOT-05: shows a toast for a long operation; returns its id for
    /// [`Self::finish_progress_toast`].
    pub fn push_progress_toast(&mut self, text: SharedString, cx: &mut Context<Self>) -> u64 {
        self.next_toast += 1;
        let id = self.next_toast;
        self.toasts.push(Toast { id, text, kind: NoticeKind::Info, visible: true, progress: true });
        cx.notify();
        id
    }

    /// Closes the progress toast `id`.
    pub fn finish_progress_toast(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(t) = self.toasts.iter_mut().find(|t| t.id == id) {
            t.visible = false;
        }
        cx.notify();
    }

    // ── dragging ────────────────────────────────────────────────────────────

    pub fn begin_drag(&mut self, target: DragTarget, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.drag = Some(target);
        if let Some(f) = frac_at(&self.bounds, target.track(), position) {
            self.apply_drag(target, f);
        }
        cx.notify();
    }

    fn drag_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(target) = self.drag else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            cx.notify();
            return;
        }
        if let Some(f) = frac_at(&self.bounds, target.track(), event.position) {
            self.apply_drag(target, f);
            cx.notify();
        }
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.drag.take() else {
            return;
        };
        if let (DragTarget::DpiLevel(_), Some(device_id)) = (target, self.current_device_id()) {
            let mut selected = self.device_ui(&device_id).map(|u| u.dpi_selected).unwrap_or(0);
            if let Some(m) = self.store.config_mut(&device_id).and_then(|c| c.mouse.as_mut()) {
                crate::mock::sort_levels(m, &mut selected);
            }
            if let Some(ui) = self.device_ui_mut(&device_id) {
                ui.dpi_selected = selected;
            }
        }
        // F-CAM-09: the microphone gain, written on release.
        if let (DragTarget::Slider(SliderId::CamMic), Some(device_id)) = (target, self.current_device_id()) {
            if let Some(g) = self.cam_mic.get(&device_id).copied() {
                self.agent_call(
                    ogh_protocol::Verb::Set,
                    format!("/audio/{device_id}/volume"),
                    serde_json::json!({ "channel": "INPUT", "gain": g }),
                    cx,
                );
            }
        }
        // F-AUD-04: the sidetone, written on release.
        if let (DragTarget::Slider(SliderId::Sidetone), Some(device_id)) = (target, self.current_device_id()) {
            if let Some(g) = self.sidetone.get(&device_id).copied() {
                self.agent_call(
                    ogh_protocol::Verb::Set,
                    format!("/audio/{device_id}/sidetone"),
                    crate::audio::sidetone_payload(g),
                    cx,
                );
            }
        }
        // F-WHL-01: written on release, as G HUB (`noEventsTillMouseUp`).
        if let (
            DragTarget::Slider(SliderId::WheelRange | SliderId::WheelSensitivity | SliderId::WheelSpring),
            Some(device_id),
        ) = (target, self.current_device_id())
        {
            self.push_wheel(&device_id, cx);
        }
        // F-LGT-15: written on release, as G HUB (`noEventsTillMouseUp`).
        if let (DragTarget::Slider(SliderId::OverallBrightness), Some(device_id)) = (target, self.current_device_id()) {
            if let Some(pct) = self.overall_brightness.get(&device_id).copied() {
                self.agent_call(
                    ogh_protocol::Verb::Set,
                    format!("/lighting/{device_id}/brightness"),
                    crate::lightsync::overall_brightness_payload(pct),
                    cx,
                );
            }
        }
        // Webcam sliders are written on release (one UVC write per drag).
        if let (DragTarget::Slider(SliderId::CamControl(n)), Some(device_id)) = (target, self.current_device_id()) {
            let control = self.cam_controls.get(&device_id).and_then(|cs| cs.get(usize::from(n))).cloned();
            if let Some(c) = control {
                self.push_camera(&device_id, &c.name, Some(c.frac()), Some(false), cx);
            }
        }
        if let (DragTarget::Slider(id), Some(device_id)) = (target, self.current_device_id()) {
            let cam = self.store.config(&device_id).and_then(|c| c.camera);
            let control = match id {
                SliderId::CamZoom => Some(("zoom", cam.as_ref().map(|c| c.zoom))),
                SliderId::CamBrightness => Some(("brightness", cam.as_ref().map(|c| c.brightness))),
                SliderId::CamContrast => Some(("contrast", cam.as_ref().map(|c| c.contrast))),
                SliderId::CamSaturation => Some(("saturation", cam.as_ref().map(|c| c.saturation))),
                _ => None,
            };
            if let Some((name, Some(frac))) = control {
                self.push_camera(&device_id, name, Some(frac), None, cx);
            }
        }
        cx.notify();
    }

    pub fn current_device_id(&self) -> Option<String> {
        match &self.route {
            Route::Device(id) => Some(id.clone()),
            _ => None,
        }
    }

    fn apply_drag(&mut self, target: DragTarget, f: f32) {
        let Some(device_id) = self.current_device_id() else {
            return;
        };
        let caps = self
            .store
            .device(&device_id)
            .and_then(|d| d.capabilities.dpi.clone());
        let zone = self.device_ui(&device_id).map(|u| u.zone).unwrap_or(0);
        if let DragTarget::DpiLevel(i) = target {
            if let Some(ui) = self.device_ui_mut(&device_id) {
                ui.dpi_selected = i;
            }
        }
        let lighting_edit: Option<LightingEdit> = match target {
            DragTarget::Slider(SliderId::Speed) => {
                // Inverted like G HUB's period slider: right is faster.
                Some(Box::new(move |z| z.period_ms = crate::lighting::rate_of_frac(z.effect, f)))
            }
            DragTarget::Slider(SliderId::Brightness) => {
                let b = crate::lighting::brightness_of_frac(f);
                Some(Box::new(move |z| z.brightness = b))
            }
            DragTarget::Slider(SliderId::FrameRate) => {
                let fr = crate::lighting::frame_rate_of_frac(f);
                Some(Box::new(move |z| z.custom.frame_rate = fr))
            }
            DragTarget::Slider(SliderId::Hue) => {
                let h = (f * 360.0).round();
                Some(Box::new(move |z| {
                    z.hue = h;
                    z.sat = crate::lighting::VIVID_S;
                    z.lum = crate::lighting::VIVID_L;
                }))
            }
            DragTarget::Slider(SliderId::BgHue) => {
                let h = (f * 360.0).round();
                Some(Box::new(move |z| {
                    z.bg = crate::lighting::Hsl { h, s: crate::lighting::VIVID_S, l: crate::lighting::VIVID_L };
                }))
            }
            DragTarget::Slider(SliderId::Overlap) => {
                let o = crate::lighting::brightness_of_frac(f);
                Some(Box::new(move |z| z.overlap = o))
            }
            DragTarget::Slider(SliderId::StarCount) => {
                let n = crate::lighting::star_count_of_frac(f);
                Some(Box::new(move |z| z.advanced.star_count = n))
            }
            DragTarget::Slider(SliderId::ColorBoost) => {
                let b = crate::lighting::color_boost_of_frac(f);
                Some(Box::new(move |z| z.advanced.color_boost = b))
            }
            DragTarget::Slider(SliderId::SampleRate) => {
                let hz = crate::lighting::sample_rate_of_frac(f);
                Some(Box::new(move |z| z.advanced.sample_rate_hz = hz))
            }
            DragTarget::Slider(SliderId::AudioBoost) => {
                let b = (f.clamp(0.0, 1.0) * 100.0).round() / 100.0;
                Some(Box::new(move |z| z.advanced.audio_boost = b))
            }
            // F-LGT-08: the selected frame of the keyframe editor.
            DragTarget::Slider(SliderId::FrameHue) => {
                let h = (f * 360.0).round();
                let i = self.keyframe_frame();
                let c = crate::keyframes::rgb_of_hsl(crate::lighting::Hsl {
                    h,
                    s: crate::lighting::VIVID_S,
                    l: crate::lighting::VIVID_L,
                });
                Some(Box::new(move |z| {
                    if let Some(fr) = z.keyframes.frame_mut(i) {
                        fr.color = c;
                    }
                }))
            }
            DragTarget::Slider(SliderId::FrameLength) => {
                let len = crate::keyframes::frame_length_of_frac(f);
                let i = self.keyframe_frame();
                Some(Box::new(move |z| {
                    if let Some(fr) = z.keyframes.frame_mut(i) {
                        fr.length = len;
                    }
                }))
            }
            DragTarget::Slider(SliderId::KeyframeSpeed) => {
                let ms = crate::keyframes::keyframe_speed_of_frac(f);
                Some(Box::new(move |z| z.keyframes.speed_ms = ms))
            }
            DragTarget::Slider(
                id @ (SliderId::RegionX | SliderId::RegionY | SliderId::RegionWidth | SliderId::RegionHeight),
            ) => {
                use crate::lighting::RegionEdge;
                let edge = match id {
                    SliderId::RegionX => RegionEdge::X,
                    SliderId::RegionY => RegionEdge::Y,
                    SliderId::RegionWidth => RegionEdge::Width,
                    _ => RegionEdge::Height,
                };
                Some(Box::new(move |z| z.advanced.region = crate::lighting::region_with(z.advanced.region, edge, f)))
            }
            _ => None,
        };
        if let Some(edit) = lighting_edit {
            self.edit_lighting(&device_id, edit);
            return;
        }
        let _ = zone;
        let Some(config) = self.store.config_mut(&device_id) else {
            return;
        };
        match target {
            DragTarget::DpiLevel(i) => {
                if let (Some(caps), Some(mouse)) = (caps, config.mouse.as_mut()) {
                    // A value another level uses is skipped (the agent keeps
                    // levels unique); the list is sorted when the drag ends.
                    let v = frac_to_dpi(f, &caps);
                    let taken = mouse.dpi_levels.iter().enumerate().any(|(j, l)| j != i && *l == v);
                    if let (false, Some(level)) = (taken, mouse.dpi_levels.get_mut(i)) {
                        *level = v;
                    }
                }
            }
            DragTarget::Slider(SliderId::ShiftDpi) => {
                if let (Some(caps), Some(mouse)) = (caps, config.mouse.as_mut()) {
                    mouse.shift_dpi = frac_to_dpi(f, &caps);
                }
            }
            DragTarget::Slider(SliderId::DpiTrack) => {}
            DragTarget::Slider(
                SliderId::Speed
                | SliderId::Brightness
                | SliderId::Hue
                | SliderId::BgHue
                | SliderId::Overlap
                | SliderId::FrameRate
                | SliderId::StarCount
                | SliderId::ColorBoost
                | SliderId::SampleRate
                | SliderId::RegionX
                | SliderId::RegionY
                | SliderId::RegionWidth
                | SliderId::RegionHeight
                | SliderId::AudioBoost
                | SliderId::FrameHue
                | SliderId::FrameLength
                | SliderId::KeyframeSpeed,
            ) => {}
            DragTarget::Slider(id @ (SliderId::WheelRange | SliderId::WheelSensitivity | SliderId::WheelSpring)) => {
                if let Some(w) = self.store.device_mut(&device_id).and_then(|d| d.wheel.as_mut()) {
                    match id {
                        SliderId::WheelRange => w.range = w.range_at(f),
                        SliderId::WheelSensitivity => w.sensitivity = crate::wheel::pct_at(f),
                        _ => w.spring = crate::wheel::pct_at(f),
                    }
                }
            }
            DragTarget::Slider(SliderId::OverallBrightness) => {
                self.overall_brightness
                    .insert(device_id.clone(), crate::lightsync::overall_brightness_of_frac(f));
            }
            DragTarget::Slider(SliderId::Sidetone) => {
                if let Some(g) = self.sidetone.get_mut(&device_id) {
                    *g = crate::audio::sidetone_at(f);
                }
            }
            DragTarget::Slider(SliderId::CamMic) => {
                if let Some(g) = self.cam_mic.get_mut(&device_id) {
                    *g = (f * 100.0).round() / 100.0;
                }
            }
            DragTarget::Slider(SliderId::CamControl(n)) => {
                if let Some(c) = self.cam_controls.get_mut(&device_id).and_then(|cs| cs.get_mut(usize::from(n))) {
                    c.value = c.value_at(f);
                    c.auto = false;
                }
            }
            DragTarget::Slider(id @ (SliderId::CamZoom
            | SliderId::CamBrightness
            | SliderId::CamContrast
            | SliderId::CamSaturation)) => {
                if let Some(cam) = config.camera.as_mut() {
                    let value = (f * 100.0).round() / 100.0;
                    match id {
                        SliderId::CamZoom => cam.zoom = value,
                        SliderId::CamBrightness => cam.brightness = value,
                        SliderId::CamContrast => cam.contrast = value,
                        _ => cam.saturation = value,
                    }
                }
            }
        }
    }

    /// Applies a lighting edit according to the panel tab: one zone in
    /// Freestyle, every zone otherwise — and, when the device is synced
    /// (LIGHTSYNC), every zone of every synced device. Manual edits drop
    /// the prefab.
    pub fn edit_lighting(&mut self, device_id: &str, edit: impl Fn(&mut ZoneLighting)) {
        let (tab, zone) = self
            .device_ui(device_id)
            .map(|u| (u.light_tab, u.zone))
            .unwrap_or((LightTab::Presets, 0));
        if tab == LightTab::Freestyle {
            if let Some(config) = self.store.config_mut(device_id) {
                config.animation = None;
                if let Some(z) = config.lighting.get_mut(zone) {
                    edit(z);
                }
            }
            return;
        }
        let devices: Vec<(String, String)> = self
            .store
            .devices
            .iter()
            .filter(|d| !d.capabilities.lighting_zones.is_empty())
            .map(|d| (d.id.clone(), d.signature.clone()))
            .collect();
        let targets = crate::lightsync::sync_targets(device_id, &devices, &self.store.lighting_synced);
        for id in targets {
            if let Some(config) = self.store.config_mut(&id) {
                if tab != LightTab::Animations {
                    config.animation = None;
                }
                config.lighting.iter_mut().for_each(&edit);
            }
        }
    }

    /// Escape: closes the topmost layer (dialog → editor → overlay → menu →
    /// device panel).
    fn dismiss(&mut self, cx: &mut Context<Self>) {
        // F-CRA-01: closing the crash dialog restarts, as in G HUB.
        if self.crash.is_some() {
            self.restart_after_crash(cx);
            return;
        }
        if let Some(danger) = self.confirm.as_ref().map(|c| c.danger) {
            // Escape refuses the open confirmation (F-NOT-02).
            if confirm_answer(ConfirmKey::Escape, danger) == ConfirmAnswer::Refuse {
                self.refuse_confirm(cx);
            }
        } else if self.onboarding_shown_now() {
            self.skip_onboarding(cx);
        } else if self.release_notes_shown() {
            self.close_release_notes(cx);
        } else if self.device_splash_shown_now() {
            self.finish_device_splash(cx);
        } else if self.feature_tour_shown_now() {
            self.close_feature_tour(cx);
        } else if self.non_interactive_notice_shown() {
            self.close_non_interactive_notice(cx);
        } else if self.apps.adding {
            self.apps.adding = false;
        } else if self.apps.renaming.is_some() {
            self.cancel_rename(cx);
        } else if self.wdl_dialog.is_some() {
            self.wdl_dialog = None;
        } else if self.keyframe_editor.as_ref().is_some_and(|e| e.open) {
            self.close_keyframe_editor();
        } else if self.launch_open {
            self.launch_open = false;
        } else if self.integration_open {
            self.integration_open = false;
        } else if self.script_open {
            self.close_script_editor(cx);
        } else if self.macro_open {
            if let Some(ed) = self.macro_editor.as_mut().filter(|e| e.composer.is_some()) {
                ed.composer = None;
            } else {
                self.cancel_macro(cx);
            }
        } else if self.nav_open {
            self.nav_open = false;
        } else if self.apps.open {
            self.close_apps_overlay(cx);
        } else if self.profile_menu_open || self.notifications_open {
            self.profile_menu_open = false;
            self.notifications_open = false;
        } else if let Some(id) = self.current_device_id() {
            if let Some(ui) = self.device_ui_mut(&id) {
                ui.tool = None;
            }
        }
        cx.notify();
    }

    pub fn set_animations(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.store.configuration.animations_enabled = enabled;
        cx.set_reduce_motion(!enabled);
        cx.notify();
    }

    pub fn set_language(&mut self, code: &str, cx: &mut Context<Self>) {
        i18n::set_language(code);
        self.store.configuration.language = code.to_string();
        // Saved by the agent: kept across restarts, and the tray follows it.
        self.agent_call(
            ogh_protocol::Verb::Set,
            "/configuration",
            serde_json::json!({ "language": code }),
            cx,
        );
        cx.notify();
    }

    // ── rendering ───────────────────────────────────────────────────────────

    fn render_route(&mut self, route: &Route, seq: u64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // F-HOM-12: the image picker only lives on a device page.
        if !matches!(self.route, Route::Device(_)) {
            self.image_picker = None;
        }
        match route {
            Route::Home => self.render_home(seq, window, cx),
            Route::Device(id) => self.render_device(id.clone(), seq, window, cx),
            Route::Settings => self.render_settings(seq, window, cx),
        }
    }

    /// Renders a page wrapped in its enter / exit presence animation.
    fn page(
        &mut self,
        route: &Route,
        seq: u64,
        present: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let policy = if present {
            Transition::new(motion::PAGE_ENTER).easing(cx_easing_enter(cx))
        } else {
            Transition::new(motion::PAGE_EXIT)
        };
        let sample = Presence::new(ElementId::NamedInteger("page".into(), seq), present)
            .transition(policy)
            .sample(window, cx);
        if !sample.should_render() {
            return None;
        }
        let p = sample.progress;
        let content = self.render_route(route, seq, window, cx);
        let offset = if present { (1.0 - p) * motion::RISE } else { (1.0 - p) * -motion::RISE / 2.0 };
        Some(
            div()
                .absolute()
                .top(px(offset))
                .left_0()
                .size_full()
                .opacity(p)
                .child(content)
                .into_any_element(),
        )
    }
}

/// Whether looping, purely decorative animations may run: not with reduced
/// motion, and not while the window is inactive or hidden (no frames are
/// requested then, so an idle background window costs nothing).
pub fn ambient_motion(window: &Window, cx: &App) -> bool {
    !cx.reduce_motion() && window.is_window_active()
}

pub fn easing_enter(cx: &App) -> gpui_kit::base::Easing {
    cx_easing_enter(cx)
}

fn cx_easing_enter(cx: &App) -> gpui_kit::base::Easing {
    use gpui_kit::component::ActiveTheme;
    cx.theme().motion_tokens().easing_enter.clone()
}

impl Render for OpenGHubApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.start_route_pending && self.agent_answered_or_offline() {
            self.start_route_pending = false;
            self.apply_start_route(window, cx);
        }
        // F-DLK-02: a device link waiting for its device.
        if let Some(link) = self.pending_link.clone() {
            self.open_route(&link, window, cx);
        }
        // Page transitions: the leaving page keeps rendering until it faded out.
        self.sync_configs(cx);
        let route = self.route.clone();
        let seq = self.route_seq;
        let current = self.page(&route, seq, true, window, cx);
        let leaving = match self.leaving.clone() {
            Some((old, old_seq)) => {
                let el = self.page(&old, old_seq, false, window, cx);
                if el.is_none() {
                    self.leaving = None;
                }
                el
            }
            None => None,
        };

        let top_bar = self.render_top_bar(window, cx);
        let banner = self.render_connection_banner(window, cx);
        let read_only = !self.link.connected;
        let apps_overlay = self.render_apps_overlay(window, cx);
        let macro_overlay = self.render_macro_editor(window, cx);
        let script_overlay = self.render_script_editor(window, cx);
        let launch_overlay = self.render_launch_dialog(window, cx);
        let integration_overlay = self.render_integration_overlay(window, cx);
        let keyframe_overlay = self.render_keyframe_editor(window, cx);
        let wdl_overlay = self.render_wdl_dialog(window, cx);
        let confirm = self.render_confirm(window, cx);
        let crash_dialog = self.render_crash_dialog(window, cx);
        let overlays = self.render_overlays(window, cx);
        // F-CAM-10: the capture runs only while a camera panel shows.
        let camera_open = matches!(&self.route, Route::Device(id)
            if self.device_ui(id).and_then(|u| u.tool) == Some(Tool::Camera));
        if !camera_open {
            self.cam_preview = None;
            self.cam_orientation = None;
        }
        let toasts = self.render_toasts(window, cx);
        let coach = self.render_coach_mark(window, cx);
        let onboarding = self.render_onboarding(window, cx);
        let release_notes = self.render_release_notes(window, cx);
        let non_interactive = self.render_non_interactive_notice(window, cx);
        let splash = self.startup.splash_shown().then(render_splash);

        window_border().shadow_size(px(0.)).child(
            div()
                .id("ogh-root")
                .key_context(KEY_CONTEXT)
                .track_focus(&self.focus)
                .on_action(cx.listener(|this, _: &Dismiss, _, cx| this.dismiss(cx)))
                .on_action(cx.listener(|this, _: &AcceptDialog, window, cx| this.enter_confirm(window, cx)))
                .on_action(cx.listener(|_, _: &FocusNext, window, cx| window.focus_next(cx)))
                .on_action(cx.listener(|_, _: &FocusPrev, window, cx| window.focus_prev(cx)))
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .bg(color::bg())
                .font_family(crate::fonts::ui_family())
                .text_color(color::text())
                .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| this.drag_move(ev, cx)))
                .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_drag(cx)))
                .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_drag(cx)))
                .child(top_bar)
                .children(banner)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .w_full()
                        .overflow_hidden()
                        .bg(color::bg_raised())
                        .children(leaving)
                        .children(current)
                        .when(read_only, |d| {
                            // Read-only veil: pointer input stops here while
                            // the agent is away; content stays legible.
                            d.child(
                                div()
                                    .id("read-only-veil")
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .size_full()
                                    .bg(color::bg().opacity(0.35))
                                    .occlude(),
                            )
                        }),
                )
                .children(apps_overlay)
                .children(macro_overlay)
                .children(script_overlay)
                .children(launch_overlay)
                .children(integration_overlay)
                .children(keyframe_overlay)
                .children(wdl_overlay)
                .children(overlays)
                .children(coach)
                .children(non_interactive)
                .children(release_notes)
                .children(onboarding)
                .children(confirm)
                .children(crash_dialog)
                .children(splash)
                .child(toasts),
        )
    }
}

#[cfg(test)]
mod startup_tests {
    use super::Startup;

    /// F-ONG-01: the splash stays up until the agent has answered once.
    #[test]
    fn splash_lasts_until_the_first_agent_answer() {
        let mut startup = Startup::default();
        assert!(startup.splash_shown());
        startup.settle();
        assert!(!startup.splash_shown());
        startup.settle();
        assert!(!startup.splash_shown(), "later answers do not bring it back");
    }

    /// One "connected" notice per device given, nothing for an empty list
    /// (the real agent's devices are greeted from its first snapshot).
    #[test]
    fn greetings_follow_the_given_devices() {
        let store = crate::mock::MockStore::new("en".into());
        assert!(super::device_greetings(std::iter::empty(), true).is_empty());
        let notices = super::device_greetings(store.devices.iter().take(1), true);
        assert_eq!(notices.len(), 1 + usize::from(store.devices[0].battery.is_some_and(|b| b < 20)));
        assert!(notices[0].text.contains(store.devices[0].display_name.as_str()));
        // F-BAT-03: a low battery warns only with the setting on.
        let mut low = store.devices[0].clone();
        low.battery = Some(8);
        assert_eq!(super::device_greetings(std::iter::once(&low), true).len(), 2);
        assert_eq!(super::device_greetings(std::iter::once(&low), false).len(), 1);
    }
}

#[cfg(test)]
mod banner_tests {
    use super::{banner_hidden, BannerCover, NoticeKind};

    /// F-NOT-06: banners hide under the splash and the onboarding, except
    /// failures (G HUB's "danger" class); nothing hides them otherwise.
    #[test]
    fn banners_hide_under_splash_and_onboarding_except_failures() {
        let free = BannerCover::default();
        let splash = BannerCover { splash: true, onboarding: false };
        let onboarding = BannerCover { splash: false, onboarding: true };
        let both = BannerCover { splash: true, onboarding: true };
        for kind in [NoticeKind::Info, NoticeKind::Success, NoticeKind::Warning] {
            assert!(!banner_hidden(free, kind), "{kind:?}");
        }
        for cover in [splash, onboarding, both] {
            assert!(banner_hidden(cover, NoticeKind::Info), "{cover:?}");
            assert!(banner_hidden(cover, NoticeKind::Success), "{cover:?}");
            assert!(!banner_hidden(cover, NoticeKind::Warning), "{cover:?}");
        }
    }
}

#[cfg(test)]
mod lock_tests {
    use super::{is_feature_locked, lock_spec, Tool};

    /// F-PRO-14: the DPI and lighting panels lock G HUB's features on the
    /// model's slots; a lock read from G HUB is recognised.
    #[test]
    fn panel_locks() {
        let (f, slots, on, off) = lock_spec(Tool::Sensitivity, "g502hero").unwrap();
        assert_eq!((f, slots.as_slice()), ("MOUSE_SETTINGS", ["g502hero_mouse_settings".to_string()].as_slice()));
        assert!(crate::i18n::has(on) && crate::i18n::has(off));
        let (f, slots, _, _) = lock_spec(Tool::Lighting, "g502hero").unwrap();
        assert_eq!((f, slots[0].as_str()), ("LIGHTING", "g502hero_lighting_setting_firmware"));
        let (f, slots, on, off) = lock_spec(Tool::Assignments, "g502hero").unwrap();
        assert_eq!(f, "ASSIGNMENTS");
        assert!(slots.is_empty(), "the agent picks the master profile's button slots");
        assert!(crate::i18n::has(on) && crate::i18n::has(off));
        assert!(lock_spec(Tool::Settings, "g502hero").is_none());
        let pf: ogh_model::PersistentFeatures = serde_json::from_value(serde_json::json!({"features": [
            {"type": "LIGHTING", "configuringSlots": ["g502hero_lighting_setting_firmware"], "devicePrefix": "g502hero"}
        ]}))
        .unwrap();
        assert!(is_feature_locked(&pf, "LIGHTING", "g502hero"));
        assert!(!is_feature_locked(&pf, "MOUSE_SETTINGS", "g502hero"));
        assert!(!is_feature_locked(&pf, "LIGHTING", "g903"));
    }
}

#[cfg(test)]
mod canvas_tests {
    use super::{model_flags_of, zoom_step, ZOOM_MAX, ZOOM_MIN};

    /// F-DEV-04: zoom moves on a 20 % grid within its bounds; legends
    /// are read per model.
    #[test]
    fn zoom_and_legends() {
        assert!((zoom_step(1.0, 1) - 1.2).abs() < 1e-6);
        assert!((zoom_step(1.0, -1) - 0.8).abs() < 1e-6);
        assert_eq!(zoom_step(ZOOM_MAX, 1), ZOOM_MAX);
        assert_eq!(zoom_step(ZOOM_MIN, -1), ZOOM_MIN);
        let mut z = 1.0;
        for _ in 0..3 {
            z = zoom_step(z, 1);
        }
        assert!((z - 1.6).abs() < 1e-6, "no drift: {z}");
        let extra: serde_json::Map<String, serde_json::Value> =
            serde_json::from_value(serde_json::json!({"showLegends": {"g502_hero": false, "x": "bad"}})).unwrap();
        let f = model_flags_of(&extra, "showLegends");
        assert_eq!(f.get("g502_hero"), Some(&false));
        assert_eq!(f.len(), 1);
    }
}

#[cfg(test)]
mod menu_tests {
    use super::{restored_tool, saved_menus_of, Tool};

    /// F-DEV-03: a device opens on its model's last menu when it still has
    /// it; stored names round-trip; unknown ones are ignored.
    #[test]
    fn last_menu_per_model() {
        for t in Tool::ALL {
            assert_eq!(Tool::parse(t.as_str()), Some(t));
        }
        let mouse = [Tool::Assignments, Tool::Lighting, Tool::Sensitivity, Tool::Settings];
        assert_eq!(restored_tool(Some(Tool::Lighting), &mouse), Some(Tool::Lighting));
        assert_eq!(restored_tool(Some(Tool::Camera), &mouse), Some(Tool::Assignments), "not offered");
        assert_eq!(restored_tool(None, &mouse), Some(Tool::Assignments));
        assert_eq!(restored_tool(None, &[]), None);

        let extra: serde_json::Map<String, serde_json::Value> = serde_json::from_value(serde_json::json!({
            "activeDeviceMenu": {"g502_hero": "LIGHTING", "streamcam": "CAMERA", "old": "NOPE"}
        }))
        .unwrap();
        let saved = saved_menus_of(&extra);
        assert_eq!(saved.get("g502_hero"), Some(&Tool::Lighting));
        assert_eq!(saved.get("streamcam"), Some(&Tool::Camera));
        assert_eq!(saved.len(), 2);
    }
}

#[cfg(test)]
mod confirm_tests {
    use super::{confirm_answer, ConfirmAnswer, ConfirmKey};

    /// F-NOT-02: Escape refuses; Enter accepts an ordinary request and
    /// refuses a dangerous one.
    #[test]
    fn keys_answer_a_confirmation_by_its_danger() {
        assert_eq!(confirm_answer(ConfirmKey::Escape, false), ConfirmAnswer::Refuse);
        assert_eq!(confirm_answer(ConfirmKey::Escape, true), ConfirmAnswer::Refuse);
        assert_eq!(confirm_answer(ConfirmKey::Enter, false), ConfirmAnswer::Accept);
        assert_eq!(confirm_answer(ConfirmKey::Enter, true), ConfirmAnswer::Refuse);
    }
}

/// The rail's tools for a device (F-DEV-02). Order follows G HUB's menu
/// builder: a mouse leads with DPI, then assignments and lighting; other
/// devices list DPI last. Settings always comes last.
/// F-DLK-02: what becomes of a device link, by the state of its device
/// (`Some(active)`, `None` when unknown).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkStep {
    /// Open the device.
    Open,
    /// Known but not active yet: keep the link.
    Wait,
    /// Unknown device: forget the link.
    Drop,
}

pub fn device_link_step(ready: Option<bool>) -> LinkStep {
    match ready {
        Some(true) => LinkStep::Open,
        Some(false) => LinkStep::Wait,
        None => LinkStep::Drop,
    }
}

/// F-DLK-02: the menu a link opens when it names none: the webcam menu of
/// a camera (G HUB sets `activeDeviceMenu-<model>` to WEBCAM), else the
/// first menu of the device.
pub fn default_link_tool(device_type: crate::mock::DeviceType, tools: &[Tool]) -> Option<Tool> {
    if device_type == crate::mock::DeviceType::Camera && tools.contains(&Tool::Camera) {
        return Some(Tool::Camera);
    }
    tools.first().copied()
}

pub fn tools_for_device(d: &crate::mock::Device) -> Vec<Tool> {
    let caps = &d.capabilities;
    let mut tools = Vec::new();
    let dpi_first = d.device_type == crate::mock::DeviceType::Mouse;
    if dpi_first && caps.dpi.is_some() {
        tools.push(Tool::Sensitivity);
    }
    if caps.assignments {
        tools.push(Tool::Assignments);
    }
    if !caps.lighting_zones.is_empty() {
        tools.push(Tool::Lighting);
    }
    if !dpi_first && caps.dpi.is_some() {
        tools.push(Tool::Sensitivity);
    }
    if caps.webcam {
        tools.push(Tool::Camera);
    }
    // F-WHL-01: only for a device announcing an operating range.
    if d.wheel.is_some() {
        tools.push(Tool::Wheel);
    }
    if caps.onboard_profiles.is_some() {
        tools.push(Tool::Onboard);
    }
    tools.push(Tool::Settings);
    tools
}

#[cfg(test)]
mod tools_tests {
    use super::{default_link_tool, device_link_step, tools_for_device, LinkStep, Tool};
    use crate::mock::{Device, DeviceType, MockStore};

    /// F-DLK-02: a link opens an active device, waits for a known one and
    /// is dropped for an unknown one; without a menu, a camera opens on its
    /// webcam menu, other devices on their first menu.
    #[test]
    fn device_links_wait_for_an_active_device() {
        assert_eq!(device_link_step(Some(true)), LinkStep::Open);
        assert_eq!(device_link_step(Some(false)), LinkStep::Wait);
        assert_eq!(device_link_step(None), LinkStep::Drop);
        let cam = [Tool::Lighting, Tool::Camera, Tool::Settings];
        assert_eq!(default_link_tool(DeviceType::Camera, &cam), Some(Tool::Camera));
        assert_eq!(default_link_tool(DeviceType::Mouse, &cam), Some(Tool::Lighting));
        assert_eq!(default_link_tool(DeviceType::Camera, &[Tool::Settings]), Some(Tool::Settings));
        assert_eq!(default_link_tool(DeviceType::Mouse, &[]), None);
    }

    fn sample(id: &str) -> Device {
        let mut d = MockStore::new("en-US".into()).devices.remove(0);
        d.id = id.into();
        d
    }

    /// F-DEV-02: a G502 gets DPI first, then assignments and lighting,
    /// onboard memory, and settings last.
    #[test]
    fn a_mouse_lists_its_tools_in_g_hub_order() {
        let mouse = sample("dev00000000");
        assert_eq!(mouse.device_type, DeviceType::Mouse);
        assert_eq!(
            tools_for_device(&mouse),
            vec![Tool::Sensitivity, Tool::Assignments, Tool::Lighting, Tool::Onboard, Tool::Settings]
        );
    }

    /// F-WHL-01: the wheel panel only for a device announcing an
    /// operating range.
    #[test]
    fn the_wheel_panel_needs_the_capability() {
        let mut d = sample("dev1");
        assert!(!tools_for_device(&d).contains(&Tool::Wheel));
        let caps = serde_json::json!({"operatingRange": {"minimum": 180, "maximum": 900}});
        d.wheel = crate::wheel::WheelState::of(caps.as_object().unwrap(), &serde_json::json!({}));
        let tools = tools_for_device(&d);
        assert!(tools.contains(&Tool::Wheel));
        assert_eq!(tools.last(), Some(&Tool::Settings));
        assert_eq!(Tool::parse("WHEEL"), Some(Tool::Wheel));
    }

    /// F-DEV-02: a device without DPI or onboard memory loses those tools.
    #[test]
    fn a_device_without_dpi_or_onboard_memory_loses_them() {
        let mut plain = sample("dev-plain");
        plain.capabilities.dpi = None;
        plain.capabilities.onboard_profiles = None;
        plain.device_type = DeviceType::Keyboard;
        let tools = tools_for_device(&plain);
        assert!(!tools.contains(&Tool::Sensitivity));
        assert!(!tools.contains(&Tool::Onboard));
        assert_eq!(tools.last(), Some(&Tool::Settings));
    }
}

/// Toast text of a change the agent refused: its code and, when it gave
/// one, its reason (what the device or the store answered).
pub fn write_failed(code: &str, what: &str) -> SharedString {
    let what = what.trim();
    let what = if what.is_empty() { String::new() } else { format!(" : {what}") };
    crate::i18n::t_args("OGH_AGENT_WRITE_FAILED", &[("CODE", code), ("WHAT", &what)])
}

/// [`write_failed`] of an agent response.
pub fn write_failed_resp(resp: &ogh_protocol::Response) -> SharedString {
    let what = resp.result.as_ref().map(|r| r.what.as_str()).unwrap_or("");
    write_failed(resp.code().as_str(), what)
}
