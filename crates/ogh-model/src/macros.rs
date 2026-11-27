//! Macros: the body of `MACRO_PLAYBACK` cards and of onboard button mappings.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::string_enum::string_enum;

string_enum! {
    /// Kind of macro (`macro.type`). `INVALID` is the proto3 default, used
    /// e.g. by keyboard/delay sequence components.
    pub enum MacroType {
        /// Proto3 default.
        Invalid = "INVALID",
        /// Single key (with modifiers).
        Keystroke = "KEYSTROKE",
        /// Mouse button or mouse action.
        Mouse = "MOUSE",
        /// Media key.
        Media = "MEDIA",
        /// Recorded sequence.
        Sequence = "SEQUENCE",
        /// Integration (applet) action.
        Action = "ACTION",
        /// Device action (G-Shift, profile cycle…).
        Device = "DEVICE",
        /// Audio action.
        Audio = "AUDIO",
        /// Lighting action.
        Lighting = "LIGHTING",
        /// G HUB action.
        Ghub = "GHUB",
        /// Text block (seen in the UI only).
        Text = "TEXT",
        /// Launch an application (seen in the UI only).
        LaunchApplication = "LAUNCH_APPLICATION",
        /// System action (seen in the UI only).
        System = "SYSTEM",
    }
}

string_enum! {
    /// Mouse macro action.
    pub enum MouseAction {
        /// Proto3 default.
        Invalid = "INVALID",
        /// Button press (`hidUsage` = button number, 1 = primary).
        Button = "BUTTON",
        /// Double click.
        ButtonDoubleClick = "BUTTON_DOUBLE_CLICK",
        /// Wheel up.
        WheelUp = "WHEEL_UP",
        /// Wheel down.
        WheelDown = "WHEEL_DOWN",
        /// Wheel left.
        WheelLeft = "WHEEL_LEFT",
        /// Wheel right.
        WheelRight = "WHEEL_RIGHT",
        /// DPI up.
        DpiUp = "DPI_UP",
        /// DPI down.
        DpiDown = "DPI_DOWN",
        /// DPI shift (sniper) while held.
        DpiShift = "DPI_SHIFT",
        /// DPI cycle.
        DpiCycle = "DPI_CYCLE",
        /// DPI back to default.
        DpiDefault = "DPI_DEFAULT",
        /// DPI go to shift value.
        DpiGoToShift = "DPI_GO_TO_SHIFT",
    }
}

/// `KEYSTROKE` body.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Keystroke {
    /// HID usage (keyboard page 0x07).
    pub code: u32,
    /// Modifier usages (224–231) in cards; a modifier bitmask in onboard mappings.
    pub modifiers: Vec<u32>,
    /// Character shown in the UI.
    pub display_character: String,
}

/// `MOUSE` body, also used as `mouseMacro` sequence component.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MouseMacro {
    /// Action.
    pub action: MouseAction,
    /// Button number for [`MouseAction::Button`], 0 otherwise.
    pub hid_usage: u32,
}

/// `MEDIA` body.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MediaMacro {
    /// `PLAY_PAUSE`, `STOP`, `NEXT_TRACK`, `PREVIOUS_TRACK`, `VOLUME_UP`, `VOLUME_DOWN`, `MUTE`…
    pub usage: String,
}

/// `ACTION` body (integration / applet action).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActionMacro {
    /// Action id within the integration.
    pub action_id: String,
    /// Parameters.
    pub parameters: Map<String, Value>,
    /// Parameters rejected by the integration.
    pub erroneous_parameters: Map<String, Value>,
    /// Integration GUID.
    pub integration_id: String,
}

/// `DEVICE` / `GHUB` body.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SimpleAction {
    /// e.g. `G_SHIFT`, `PROFILE_CYCLE`, `BATTERY_LIFE`, `CYCLE_GHUB_PROFILE`.
    pub action: String,
}

/// `AUDIO` body.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AudioMacro {
    /// e.g. `MUTE_MICROPHONE`, `BASS_DECREASE`.
    pub action: String,
    /// Only valid on audio devices.
    pub audio_device_only: bool,
    /// Target device prefix.
    pub device_slot_prefix: String,
}

/// `LIGHTING` body.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LightingMacro {
    /// e.g. `CYCLE_FIRMWARE_BRIGHTNESS`.
    pub action: String,
    /// Handled by the device firmware.
    pub firmware_lighting_action: bool,
    /// Saved lighting effect (F-LGT-22) applied by an
    /// [`LightingMacro::APPLY_SAVED_EFFECT`] macro step (F-MAC-09, Open G HUB
    /// extension: G HUB has no such step). Absent otherwise.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub effect_id: String,
}

impl LightingMacro {
    /// `action` of the macro step that applies a saved lighting effect.
    ///
    /// HYPOTHESIS: G HUB's macro editor has no lighting-effect step (its
    /// "effect" step is a microphone effect, see [`KeptStep::MicEffect`]);
    /// this action is Open G HUB's own. G HUB shows such a step as a system
    /// step named after the effect and does not play it.
    pub const APPLY_SAVED_EFFECT: &'static str = "APPLY_SAVED_EFFECT";

    /// The saved effect this step applies, if it is such a step.
    pub fn saved_effect(&self) -> Option<&str> {
        (self.action == Self::APPLY_SAVED_EFFECT && !self.effect_id.is_empty()).then_some(self.effect_id.as_str())
    }
}

/// Steps of G HUB's macro editor that Open G HUB keeps as they are (round
/// trip) but does not play (F-MAC-09). Forms from G HUB's renderer
/// (`app.asar`, `editPresetEvent` / `editEffectEvent` / `editSampleEvent`):
/// the step is the chosen card's macro without `onboardable`, `actionName`
/// and `icon`, named after the element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeptStep {
    /// Integration action (`START_EDITING_MACRO_ACTION`):
    /// `{type: ACTION, name, action: {integrationId, actionId…}}`.
    IntegrationAction,
    /// Blue VO!CE preset (`START_EDITING_MACRO_PRESET`):
    /// `{type: AUDIO_SETTINGS, name, audioSettings: {type: BLUEVOICE_2,
    /// cardId}}`; needs a Blue VO!CE microphone or headset.
    BlueVoicePreset,
    /// Microphone voice effect (`START_EDITING_MACRO_EFFECT`):
    /// `{type: AUDIO_SETTINGS, name, audioSettings: {type: EFFECT, cardId}}`.
    MicEffect,
    /// Sound sample (`START_EDITING_MACRO_SAMPLE`):
    /// `{type: AUDIO_SAMPLE, name, audioSample: {category…}}`; played by
    /// G HUB's sampler on an audio device.
    AudioSample,
}

/// F-ASG-15: whether `m` (`None`: no card) may be assigned to `slot_id`.
/// G HUB's rule (renderer, `ASSIGNMENT_LIMITATION_FOR_SCROLL_TOOLTIP`):
/// a slot whose id contains `scroll` (wheel up / down) takes only a key,
/// a media key or a mouse action other than a DPI one.
pub fn allowed_on_slot(slot_id: &str, m: Option<&Macro>) -> bool {
    if !slot_id.contains("scroll") {
        return true;
    }
    match m.map(Macro::kind) {
        None => true,
        Some(MacroKind::Keystroke(_) | MacroKind::Media(_)) => true,
        Some(MacroKind::Mouse(mm)) => !mm.action.as_str().contains("DPI"),
        Some(_) => false,
    }
}

/// `LAUNCH_APPLICATION` body (G HUB renderer: `macro.app`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppLaunch {
    /// Program to start.
    pub executable_path: String,
    /// Its arguments (G HUB: at most 10, 128 characters each).
    pub argument_list: Vec<String>,
}

/// `mouse` sequence component of G HUB's macro editor: one button
/// transition or one wheel notch (recorded macros use `mouseMacro`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MouseEvent {
    /// Button down / up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub button: Option<ButtonEvent>,
    /// Wheel notch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wheel: Option<WheelEvent>,
}

/// Button transition (`hidUsage`: 1 left, 2 right, 3 middle, 4, 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ButtonEvent {
    /// Pressed (`true`) or released.
    pub is_down: bool,
    /// Button number.
    pub hid_usage: u32,
}

/// Wheel notch: `hidUsage` 6 = vertical (positive up), 7 = horizontal
/// (positive right), as G HUB's renderer reads them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WheelEvent {
    /// Up or right.
    pub is_positive: bool,
    /// [`Self::VERTICAL`] or [`Self::HORIZONTAL`].
    pub hid_usage: u32,
}

impl WheelEvent {
    /// `hidUsage` of the vertical wheel.
    pub const VERTICAL: u32 = 6;
    /// `hidUsage` of the horizontal wheel.
    pub const HORIZONTAL: u32 = 7;
}

/// `textBlock` sequence component.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TextBlock {
    /// Text typed character by character.
    pub text: String,
}

/// `keyboard` sequence component.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KeyboardEvent {
    /// HID usage, serialised as a decimal **string** (`"224"`).
    pub hid_usage: String,
    /// Key down (`true`) or up.
    pub is_down: bool,
    /// Label.
    pub display_name: String,
}

impl KeyboardEvent {
    /// Numeric HID usage.
    pub fn usage(&self) -> Option<u16> {
        self.hid_usage.parse().ok()
    }
}

/// `delay` sequence component.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DelayEvent {
    /// Duration in milliseconds (stored form omits 0: `"delay": {}`).
    pub duration_ms: u32,
}

/// One step of a sequence. Exactly one of `keyboard`, `delay`, `mouse_macro`,
/// `text_block`, `keystroke`, `media`, `app` is expected; see
/// [`SequenceComponent::kind`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SequenceComponent {
    /// Key event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyboard: Option<KeyboardEvent>,
    /// Pause.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delay: Option<DelayEvent>,
    /// Mouse event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mouse_macro: Option<MouseMacro>,
    /// Editor mouse event (button transition or wheel notch).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mouse: Option<MouseEvent>,
    /// Text typed as is (G HUB renderer: `textBlock: {text}`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_block: Option<TextBlock>,
    /// System step: a shortcut (G HUB renderer: the preset macro itself,
    /// `{type, name, keystroke}`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keystroke: Option<Keystroke>,
    /// System step: a media key (`{type: MEDIA, name, media}`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media: Option<MediaMacro>,
    /// Application to start (`{name, app}`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<AppLaunch>,
    /// Lighting step: a G HUB lighting card's macro (`{type: LIGHTING,
    /// name, lighting}`), or a saved effect to apply (F-MAC-09).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lighting: Option<LightingMacro>,
    /// `MOUSE` for mouse components, `INVALID` otherwise.
    #[serde(rename = "type")]
    pub component_type: MacroType,
    /// Label (`SECONDARY_CLICK`…).
    pub name: String,
    /// Unknown component kinds.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Borrowed view of a [`SequenceComponent`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ComponentKind<'a> {
    /// Key event.
    Keyboard(&'a KeyboardEvent),
    /// Pause.
    Delay(&'a DelayEvent),
    /// Mouse event.
    Mouse(&'a MouseMacro),
    /// Mouse button down or up (editor form).
    Button(&'a ButtonEvent),
    /// One wheel notch (editor form).
    Wheel(&'a WheelEvent),
    /// Text to type.
    Text(&'a str),
    /// Shortcut (system step).
    Keystroke(&'a Keystroke),
    /// Media key (system step).
    Media(&'a MediaMacro),
    /// Application to start.
    Launch(&'a AppLaunch),
    /// Lighting action or saved effect.
    Lighting(&'a LightingMacro),
    /// G HUB step kept but not played.
    Kept(KeptStep),
    /// Not recognised.
    Unknown,
}

impl Sequence {
    /// F-MAC-17: can the macro go to the onboard memory? As G HUB marks
    /// them (its settings: `onboardable: true` on played-once sequences
    /// of keys, clicks and delays, absent on a repeat-while-held one).
    /// HYPOTHESIS for the cases not observed: toggle and press / held /
    /// release sequences, and text, media, shortcut or launch steps,
    /// which onboard memory cannot play, are not onboardable.
    pub fn onboardable(&self) -> bool {
        let lanes_empty = [&self.press_sequence, &self.held_sequence, &self.release_sequence, &self.toggle_sequence]
            .iter()
            .all(|b| b.components.is_empty());
        !self.use_repeat_actions
            && !self.use_toggle_actions
            && lanes_empty
            && self.simple_sequence.components.iter().all(|c| match c.kind() {
                ComponentKind::Keyboard(_) | ComponentKind::Delay(_) | ComponentKind::Button(_) => true,
                ComponentKind::Mouse(m) => m.action == MouseAction::Button,
                _ => false,
            })
    }
}

impl SequenceComponent {
    /// Which kind of step this is.
    pub fn kind(&self) -> ComponentKind<'_> {
        if let Some(k) = &self.keyboard {
            ComponentKind::Keyboard(k)
        } else if let Some(d) = &self.delay {
            ComponentKind::Delay(d)
        } else if let Some(m) = &self.mouse_macro {
            ComponentKind::Mouse(m)
        } else if let Some(b) = self.mouse.as_ref().and_then(|m| m.button.as_ref()) {
            ComponentKind::Button(b)
        } else if let Some(w) = self.mouse.as_ref().and_then(|m| m.wheel.as_ref()) {
            ComponentKind::Wheel(w)
        } else if let Some(t) = &self.text_block {
            ComponentKind::Text(&t.text)
        } else if let Some(k) = &self.keystroke {
            ComponentKind::Keystroke(k)
        } else if let Some(m) = &self.media {
            ComponentKind::Media(m)
        } else if let Some(a) = &self.app {
            ComponentKind::Launch(a)
        } else if let Some(l) = &self.lighting {
            ComponentKind::Lighting(l)
        } else if let Some(k) = self.kept_step() {
            ComponentKind::Kept(k)
        } else {
            ComponentKind::Unknown
        }
    }

    /// The G HUB step kept in `extra`, if any (see [`KeptStep`]).
    fn kept_step(&self) -> Option<KeptStep> {
        if self.extra.contains_key("action") {
            return Some(KeptStep::IntegrationAction);
        }
        if self.extra.contains_key("audioSample") {
            return Some(KeptStep::AudioSample);
        }
        match self.extra.get("audioSettings")?.get("type").and_then(Value::as_str) {
            Some("BLUEVOICE_2") => Some(KeptStep::BlueVoicePreset),
            Some("EFFECT") => Some(KeptStep::MicEffect),
            _ => None,
        }
    }

    /// Step applying the saved lighting effect `effect_id` (F-MAC-09), named
    /// after the effect.
    pub fn lighting_effect(effect_id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            lighting: Some(LightingMacro {
                action: LightingMacro::APPLY_SAVED_EFFECT.to_owned(),
                firmware_lighting_action: false,
                effect_id: effect_id.into(),
            }),
            component_type: MacroType::Lighting,
            name: name.into(),
            ..Default::default()
        }
    }

    /// Key event component.
    pub fn key(usage: u16, is_down: bool, display_name: impl Into<String>) -> Self {
        Self {
            keyboard: Some(KeyboardEvent {
                hid_usage: usage.to_string(),
                is_down,
                display_name: display_name.into(),
            }),
            ..Default::default()
        }
    }

    /// Delay component.
    pub fn delay_ms(duration_ms: u32) -> Self {
        Self {
            delay: Some(DelayEvent { duration_ms }),
            ..Default::default()
        }
    }
}

/// A list of steps (`simpleSequence`, `pressSequence`…).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SequenceBlock {
    /// Steps.
    pub components: Vec<SequenceComponent>,
    /// Can be interrupted by a new press.
    pub interruptible: bool,
}

/// `SEQUENCE` body.
///
/// `simple` plays once on press; `press`/`held`/`release` play on press,
/// repeatedly while held and on release (`useRepeatActions`); `toggle` is
/// started/stopped by successive presses (`useToggleActions`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Sequence {
    /// Played once.
    pub simple_sequence: SequenceBlock,
    /// Played on press.
    pub press_sequence: SequenceBlock,
    /// Repeated while held.
    pub held_sequence: SequenceBlock,
    /// Played on release.
    pub release_sequence: SequenceBlock,
    /// Toggle mode block.
    pub toggle_sequence: SequenceBlock,
    /// Insert `default_delay` between steps.
    pub use_default_delay: bool,
    /// Default delay in ms (UI default 50).
    pub default_delay: u32,
    /// Toggle mode.
    pub use_toggle_actions: bool,
    /// Simple mode.
    pub use_simple_actions: bool,
    /// Press/held/release mode.
    pub use_repeat_actions: bool,
    /// Show up/down events in the editor.
    pub show_up_down: bool,
}

/// Colour of a macro (F-MAC-12), as G HUB's macro editor writes it:
/// `macro.color = {"hex": "#rrggbb"}` (lower-case), absent when the macro
/// has no colour. Other members are kept.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MacroColor {
    /// `#rrggbb`.
    pub hex: String,
    /// Unknown members.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl MacroColor {
    /// Colour from 8-bit components (lower-case hex, as G HUB writes it).
    pub fn from_rgb8([r, g, b]: [u8; 3]) -> Self {
        Self { hex: format!("#{r:02x}{g:02x}{b:02x}"), extra: Map::new() }
    }

    /// 8-bit components; `None` when `hex` is not `#rrggbb`.
    pub fn rgb8(&self) -> Option<[u8; 3]> {
        crate::color::parse_hex(&self.hex)
    }
}

/// A macro. Common fields plus one body selected by `type`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Macro {
    /// Kind.
    #[serde(rename = "type")]
    pub macro_type: MacroType,
    /// Optional id.
    pub id: String,
    /// Optional name.
    pub name: String,
    /// Icon.
    pub icon: String,
    /// Label of the action (e.g. `CTRL + C`, `MB4`).
    pub action_name: String,
    /// Can be written to onboard memory.
    pub onboardable: bool,
    /// Restricts the macro to some devices.
    pub target_signatures: Vec<String>,
    /// Colour chosen in the macro editor (F-MAC-12); `None`: no colour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<MacroColor>,
    /// `KEYSTROKE` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keystroke: Option<Keystroke>,
    /// `MOUSE` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mouse: Option<MouseMacro>,
    /// `MEDIA` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media: Option<MediaMacro>,
    /// `SEQUENCE` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence: Option<Sequence>,
    /// `ACTION` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<ActionMacro>,
    /// `DEVICE` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<SimpleAction>,
    /// `AUDIO` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioMacro>,
    /// `LIGHTING` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lighting: Option<LightingMacro>,
    /// `GHUB` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ghub: Option<SimpleAction>,
    /// `LAUNCH_APPLICATION` body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<AppLaunch>,
    /// Bodies of kinds not modelled (`text`, …).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Borrowed, typed view of a macro body.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MacroKind<'a> {
    /// Single key.
    Keystroke(&'a Keystroke),
    /// Mouse action.
    Mouse(&'a MouseMacro),
    /// Media key.
    Media(&'a MediaMacro),
    /// Sequence.
    Sequence(&'a Sequence),
    /// Integration action.
    Action(&'a ActionMacro),
    /// Device action.
    Device(&'a SimpleAction),
    /// Audio action.
    Audio(&'a AudioMacro),
    /// Lighting action.
    Lighting(&'a LightingMacro),
    /// G HUB action.
    Ghub(&'a SimpleAction),
    /// Application to launch.
    Launch(&'a AppLaunch),
    /// Body missing or of an unmodelled kind.
    Other,
}

impl Macro {
    /// Typed view of the body. The body present wins over `type`, so the
    /// sparse stored form (where `type` might be omitted) is handled too.
    pub fn kind(&self) -> MacroKind<'_> {
        if let Some(b) = &self.keystroke {
            MacroKind::Keystroke(b)
        } else if let Some(b) = &self.mouse {
            MacroKind::Mouse(b)
        } else if let Some(b) = &self.media {
            MacroKind::Media(b)
        } else if let Some(b) = &self.sequence {
            MacroKind::Sequence(b)
        } else if let Some(b) = &self.action {
            MacroKind::Action(b)
        } else if let Some(b) = &self.device {
            MacroKind::Device(b)
        } else if let Some(b) = &self.audio {
            MacroKind::Audio(b)
        } else if let Some(b) = &self.lighting {
            MacroKind::Lighting(b)
        } else if let Some(b) = &self.ghub {
            MacroKind::Ghub(b)
        } else if let Some(b) = &self.app {
            MacroKind::Launch(b)
        } else {
            MacroKind::Other
        }
    }

    /// The [`MacroType`] implied by the body present (falls back to `type`).
    pub fn effective_type(&self) -> MacroType {
        match self.kind() {
            MacroKind::Keystroke(_) => MacroType::Keystroke,
            MacroKind::Mouse(_) => MacroType::Mouse,
            MacroKind::Media(_) => MacroType::Media,
            MacroKind::Sequence(_) => MacroType::Sequence,
            MacroKind::Action(_) => MacroType::Action,
            MacroKind::Device(_) => MacroType::Device,
            MacroKind::Audio(_) => MacroType::Audio,
            MacroKind::Lighting(_) => MacroType::Lighting,
            MacroKind::Ghub(_) => MacroType::Ghub,
            MacroKind::Launch(_) => MacroType::LaunchApplication,
            MacroKind::Other => self.macro_type.clone(),
        }
    }

    /// A `KEYSTROKE` macro.
    pub fn keystroke(code: u32, modifiers: Vec<u32>) -> Self {
        Self {
            macro_type: MacroType::Keystroke,
            keystroke: Some(Keystroke {
                code,
                modifiers,
                display_character: String::new(),
            }),
            ..Default::default()
        }
    }

    /// A `MOUSE` macro.
    pub fn mouse(action: MouseAction, hid_usage: u32) -> Self {
        Self {
            macro_type: MacroType::Mouse,
            mouse: Some(MouseMacro { action, hid_usage }),
            ..Default::default()
        }
    }

    /// A `SEQUENCE` macro.
    pub fn sequence(sequence: Sequence) -> Self {
        Self {
            macro_type: MacroType::Sequence,
            sequence: Some(sequence),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sparse_sequence_component_parses() {
        // Stored (sparse) form: `type` and zero values omitted.
        let c: SequenceComponent = serde_json::from_value(json!({"delay": {}})).unwrap();
        assert_eq!(
            c.kind(),
            ComponentKind::Delay(&DelayEvent { duration_ms: 0 })
        );
        let c: SequenceComponent =
            serde_json::from_value(json!({"keyboard": {"hidUsage": "224", "isDown": true}}))
                .unwrap();
        match c.kind() {
            ComponentKind::Keyboard(k) => assert_eq!((k.usage(), k.is_down), (Some(224), true)),
            other => panic!("{other:?}"),
        }
        let c: SequenceComponent = serde_json::from_value(json!({"name": "x"})).unwrap();
        assert_eq!(c.kind(), ComponentKind::Unknown);
        assert_eq!(SequenceComponent::delay_ms(5).delay.unwrap().duration_ms, 5);
        assert_eq!(
            SequenceComponent::key(4, false, "A")
                .keyboard
                .unwrap()
                .hid_usage,
            "4"
        );
    }

    #[test]
    fn kind_follows_body() {
        let m = Macro::keystroke(6, vec![224]);
        assert!(matches!(m.kind(), MacroKind::Keystroke(k) if k.code == 6));
        let sparse: Macro =
            serde_json::from_value(json!({"ghub": {"action": "CYCLE_GHUB_PROFILE"}})).unwrap();
        assert_eq!(sparse.macro_type, MacroType::Invalid);
        assert_eq!(sparse.effective_type(), MacroType::Ghub);
        let unknown: Macro =
            serde_json::from_value(json!({"type": "TEXT", "text": {"content": "hi"}})).unwrap();
        assert_eq!(unknown.kind(), MacroKind::Other);
        assert_eq!(unknown.effective_type(), MacroType::Text);
        assert_eq!(
            serde_json::to_value(&unknown).unwrap()["text"]["content"],
            "hi"
        );
        assert_eq!(
            Macro::mouse(MouseAction::Button, 1).effective_type(),
            MacroType::Mouse
        );
        assert_eq!(
            Macro::sequence(Sequence::default()).effective_type(),
            MacroType::Sequence
        );
    }
}

#[cfg(test)]
mod color_tests {
    use super::{Macro, MacroColor};
    use serde_json::json;

    /// F-MAC-12: G HUB's `macro.color {hex}` round-trips; a macro without
    /// colour writes no `color` member (G HUB cards stay unchanged).
    #[test]
    fn macro_color_round_trips_with_and_without() {
        let v = json!({"type": "SEQUENCE", "name": "m", "color": {"hex": "#ff8800"}, "sequence": {}});
        let m: Macro = serde_json::from_value(v).unwrap();
        assert_eq!(m.color.as_ref().and_then(MacroColor::rgb8), Some([0xff, 0x88, 0]));
        assert!(!m.extra.contains_key("color"), "typed, not an unknown member");
        let back = serde_json::to_value(&m).unwrap();
        assert_eq!(back["color"], json!({"hex": "#ff8800"}));
        let again: Macro = serde_json::from_value(back).unwrap();
        assert_eq!(again, m);

        let plain: Macro = serde_json::from_value(json!({"type": "SEQUENCE", "sequence": {}})).unwrap();
        assert_eq!(plain.color, None);
        assert!(serde_json::to_value(&plain).unwrap().get("color").is_none());

        assert_eq!(MacroColor::from_rgb8([0, 0xa9, 0xe0]).hex, "#00a9e0");
        let odd: MacroColor = serde_json::from_value(json!({"hex": "#ABCDEF", "tag": "x"})).unwrap();
        assert_eq!(odd.rgb8(), Some([0xab, 0xcd, 0xef]));
        assert_eq!(serde_json::to_value(&odd).unwrap()["tag"], "x");
    }
}

#[cfg(test)]
mod scroll_tests {
    use super::*;

    /// F-ASG-15: G HUB's limits on wheel up / down slots.
    #[test]
    fn scroll_slots_take_keys_media_and_non_dpi_mouse_actions() {
        let mouse = |a: MouseAction| Macro { mouse: Some(MouseMacro { action: a, hid_usage: 0 }), ..Default::default() };
        let key = Macro::keystroke(0x04, vec![]);
        let seq = Macro { sequence: Some(Sequence::default()), ..Default::default() };
        let up = "g903_scroll_up_m1";
        assert!(allowed_on_slot(up, None));
        assert!(allowed_on_slot(up, Some(&key)));
        assert!(allowed_on_slot(up, Some(&mouse(MouseAction::WheelUp))));
        assert!(!allowed_on_slot(up, Some(&mouse(MouseAction::DpiUp))));
        assert!(!allowed_on_slot(up, Some(&seq)), "no macro");
        assert!(allowed_on_slot("g502hero_g4_m1", Some(&seq)), "other slots: anything");
    }
}

#[cfg(test)]
mod step_tests {
    use super::{ComponentKind, KeptStep, LightingMacro, Sequence, SequenceComponent};
    use serde_json::json;

    /// F-MAC-09: G HUB's action / preset / effect / sample steps (forms of
    /// its renderer) are recognised and written back unchanged; the
    /// saved-effect lighting step round-trips too.
    #[test]
    fn editor_steps_round_trip() {
        let steps = json!([
            {"type": "ACTION", "name": "Mute", "action": {"integrationId": "g", "actionId": "a"}},
            {"type": "AUDIO_SETTINGS", "name": "Broadcaster 1",
             "audioSettings": {"type": "BLUEVOICE_2", "cardId": "c1"}},
            {"type": "AUDIO_SETTINGS", "name": "Robot", "audioSettings": {"type": "EFFECT", "cardId": "c2"}},
            {"type": "AUDIO_SAMPLE", "name": "Airhorn", "audioSample": {"category": "PRESET_LOGI_G"}},
            {"type": "LIGHTING", "name": "Fire",
             "lighting": {"action": "APPLY_SAVED_EFFECT", "firmwareLightingAction": false, "effectId": "e1"}},
            {"type": "LIGHTING", "name": "CYCLE_FIRMWARE_BRIGHTNESS",
             "lighting": {"action": "CYCLE_FIRMWARE_BRIGHTNESS", "firmwareLightingAction": true}}
        ]);
        let seq: Sequence =
            serde_json::from_value(json!({"simpleSequence": {"components": steps.clone()}})).unwrap();
        let kinds: Vec<_> = seq.simple_sequence.components.iter().map(SequenceComponent::kind).collect();
        assert_eq!(kinds[0], ComponentKind::Kept(KeptStep::IntegrationAction));
        assert_eq!(kinds[1], ComponentKind::Kept(KeptStep::BlueVoicePreset));
        assert_eq!(kinds[2], ComponentKind::Kept(KeptStep::MicEffect));
        assert_eq!(kinds[3], ComponentKind::Kept(KeptStep::AudioSample));
        let ComponentKind::Lighting(l) = kinds[4] else { panic!("lighting step") };
        assert_eq!(l.saved_effect(), Some("e1"));
        let ComponentKind::Lighting(l) = kinds[5] else { panic!("lighting step") };
        assert_eq!(l.saved_effect(), None);
        assert!(!seq.onboardable());
        let back = serde_json::to_value(&seq).unwrap();
        assert_eq!(back["simpleSequence"]["components"], steps);
        assert_eq!(
            serde_json::to_value(SequenceComponent::lighting_effect("e1", "Fire")).unwrap(),
            steps[4]
        );
        assert_eq!(LightingMacro::APPLY_SAVED_EFFECT, "APPLY_SAVED_EFFECT");
    }
}
