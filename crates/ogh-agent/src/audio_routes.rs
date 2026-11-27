//! Headset and microphone routes of G HUB (F-AUD-01 – F-AUD-13, F-MIC-01 –
//! F-MIC-07).
//!
//! Templates and verbs come from G HUB's renderer (`app.min.js`: the
//! `Ax.send(<verb>, sprintf(<route>, …))` calls and the `Jse(Qte.<verb>, …)`
//! helpers), message shapes from the `logi/protocol/audio.proto` and
//! `microphone.proto` descriptors embedded in G HUB's agent. The renderer
//! only calls them for a device whose `capabilities.audio` announces the
//! function (`hasHeadsetTones`, `hasMicrophoneTest`, …) or whose type is an
//! audio one (`HEADSET`, `EARBUDS`, `SPEAKER`, `MICROPHONE`).
//!
//! G HUB 2025.3 answers `NO_SUCH_PATH` for all of them on the G502 and the
//! G213 (conformance corpus). Here:
//!
//! * the sidetone (`/audio/<id>/sidetone`, `audio.Volume {muted, gain,
//!   channel: SIDETONE}`) of a headset whose command HeadsetControl
//!   publishes ([`ogh_hid::features::headset`]) is set on the device and
//!   kept per device (it cannot be read back), written again when the
//!   headset is plugged in;
//! * a device announcing a function without a known protocol answers
//!   `NOT_SUPPORTED` (none of the supported devices does);
//! * every other device answers `NO_SUCH_PATH`, like G HUB for the G502.
//!
//! Subscriptions follow the same rule (they are only checked in-process;
//! the WebSocket layer never answers them, like G HUB).

use ogh_model::DeviceInfo;
use ogh_protocol::{AnyPayload, PathParams, Request, TypeUrl, Verb};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::agent::Inner;
use crate::api::device_id;
use crate::error::{ApiError, ApiResult};

/// G HUB's sidetone route.
pub(crate) const SIDETONE: &str = "/audio/%(id)s/sidetone";

/// `(template, verbs)`, letters of the main route table. HYPOTHESIS for
/// verbs the renderer does not use (marked): the agent's handler set is
/// not known.
pub(crate) const ROUTES: &[(&str, &str)] = &[
    // F-AUD-01, F-AUD-13: default card of the equalizer manager (UEQ).
    ("/audio/%(id)s/equalizer_manager/default_card", "G"),
    // F-AUD-02: Pro EQ stored in the headset.
    ("/audio/%(id)s/pro_equalizer_eeprom", "GS"),
    // F-AUD-03: onboard EQ and Centurion onboard EQ / noise reduction.
    ("/audio/%(id)s/onboard", "GS"),
    ("/audio/%(id)s/centurion/onboard_equalizer/save", "GSU"),
    ("/audio/%(id)s/centurion/onboard_noise_reduction", "GSU"),
    // F-AUD-04 (`U`: HYPOTHESIS, the renderer reads it after each SET).
    (SIDETONE, "GSU"),
    // F-AUD-05: surround channel test.
    ("/audio/%(id)s/start_surround_sound_test", "S"),
    ("/audio/%(id)s/stop_surround_sound_test", "S"),
    // F-AUD-06: mixing matrix and Centurion balance mixer.
    ("/audio/%(id)s/mixing_matrix/state", "GU"),
    ("/audio/%(id)s/centurion_mix", "GSU"),
    ("/audio/%(id)s/centurion_mix_info", "G"),
    ("/audio/%(id)s/centurion/mixer_mic", "GS"),
    // F-AUD-07 (`/audio/<id>/volume` is in `compat`, webcams).
    ("/audio/%(id)s/centurion/volume", "GSU"),
    ("/audio/%(id)s/centurion/mute", "S"),
    ("/audio/%(id)s/bass_level", "G"),
    ("/audio/%(id)s/mute_notification", "U"),
    ("/audio/%(id)s/volume_notifications", "U"),
    ("/audio/%(id)s/audio_player_state", "U"),
    // F-AUD-08.
    ("/audio/%(id)s/hardware_noise_reduction", "GS"),
    // F-AUD-09 (`/notifications/audio_prompt/languages` is in `compat`).
    ("/audio/%(id)s/headset_tones", "GSU"),
    ("/audio/%(id)s/headset_sonification", "GS"),
    ("/audio/%(id)s/headset_onboard_sonification/info", "G"),
    // F-AUD-10: earbuds.
    ("/audio/%(id)s/tap_action_list", "G"),
    ("/audio/%(id)s/tap_user_action", "GS"),
    ("/audio/%(id)s/molding_prep_mode", "G"),
    // Sample card check of the card editor: G HUB answers NO_SUCH_PATH.
    ("/audio/sample/card_validation", "G"),
    // F-MIC-01: LogiVoice chain of a microphone.
    ("/audio/%(id)s/logivoice/information", "G"),
    // F-MIC-03.
    ("/microphone/%(id)s/mode", "GS"),
    ("/microphone/%(id)s/polar_pattern", "GS"),
    ("/microphone/mode/changed", "U"),
    ("/microphone/polar_pattern/changed", "U"),
    // F-MIC-04.
    ("/microphone/%(id)s/test/get_state", "G"),
    ("/microphone/%(id)s/test/start_record", "S"),
    ("/microphone/%(id)s/test/stop_record", "S"),
    ("/microphone/%(id)s/test/start_playback", "S"),
    ("/microphone/%(id)s/test/stop_playback", "S"),
    ("/microphone/%(id)s/test/reset", "S"),
    ("/microphone/%(id)s/test/record_playback", "S"),
    ("/microphone/%(id)s/test/event/state_changed", "U"),
    // F-MIC-05: input gain of a microphone.
    ("/microphone/%(id)s/input_gain/info", "G"),
    // F-MIC-06.
    ("/audio/%(id)s/mic_led_support", "GS"),
    // F-MIC-07: level meters.
    ("/audio/%(id)s/meter/watch", "SR"),
    ("/audio/%(id)s/meter/data", "U"),
];

/// What a device must announce for G HUB to drive a route.
#[derive(Debug, Clone, Copy)]
enum Need {
    /// One of these `capabilities.audio` members.
    Audio(&'static [&'static str]),
    /// This device type.
    Kind(&'static str),
    /// Any audio device type.
    AudioDevice,
}

const AUDIO_TYPES: [&str; 4] = ["HEADSET", "EARBUDS", "SPEAKER", "MICROPHONE"];

impl Need {
    fn met(self, info: &DeviceInfo) -> bool {
        match self {
            Need::Audio(names) => names.iter().any(|n| announces(info, n)),
            Need::Kind(k) => info.device_type == k,
            Need::AudioDevice => AUDIO_TYPES.contains(&info.device_type.as_str()),
        }
    }
}

/// Whether `capabilities.audio.<name>` is announced: `true`, a non-empty
/// list or an object with a member (renderer tests such as
/// `microphoneSupport.supportedPolarPatterns.length`).
fn announces(info: &DeviceInfo, name: &str) -> bool {
    match info.capabilities.extra.get("audio").and_then(|a| a.get(name)) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(m)) => !m.is_empty(),
        _ => false,
    }
}

/// The capability behind a route, and why it is refused when announced.
/// Conditions are the renderer's (`hasX()` helpers); HYPOTHESIS where
/// marked.
fn need(tpl: &str) -> Option<(Need, &'static str)> {
    let centurion = "the Centurion protocol is not implemented";
    Some(match tpl {
        "/audio/%(id)s/equalizer_manager/default_card" => (
            Need::Audio(&["hasEq", "hasProEq", "hasCenturionEq"]),
            "equalizer: G HUB applies it through Logitech's audio driver, which is not available",
        ),
        "/audio/%(id)s/pro_equalizer_eeprom" => {
            (Need::Audio(&["hasOnboardProEq"]), "onboard Pro EQ: the headset's protocol is not public")
        }
        "/audio/%(id)s/onboard" => (Need::Audio(&["hasOnboardEq"]), "onboard EQ: the headset's protocol is not public"),
        "/audio/%(id)s/centurion/onboard_equalizer/save" => (Need::Audio(&["hasCenturionOnboardEq"]), centurion),
        "/audio/%(id)s/centurion/onboard_noise_reduction" => {
            (Need::Audio(&["hasCenturionOnboardNoiseReduction"]), centurion)
        }
        SIDETONE => (Need::AudioDevice, "sidetone: no published command for this device"),
        "/audio/%(id)s/start_surround_sound_test" | "/audio/%(id)s/stop_surround_sound_test" => (
            Need::Audio(&["hasDts", "hasDtsHx2e", "hasDolby"]),
            "surround: DTS / Dolby processing is done by Logitech's audio driver, which is not available",
        ),
        "/audio/%(id)s/mixing_matrix/state" => {
            (Need::Audio(&["hasAudioMixingMatrix"]), "mixing matrix: the device's protocol is not public")
        }
        "/audio/%(id)s/centurion_mix" | "/audio/%(id)s/centurion_mix_info" => {
            (Need::Audio(&["balanceMixerInSettings"]), centurion)
        }
        // HYPOTHESIS: read with the mixing matrix.
        "/audio/%(id)s/centurion/mixer_mic" => (Need::Audio(&["hasAudioMixingMatrix"]), centurion),
        "/audio/%(id)s/centurion/volume" | "/audio/%(id)s/centurion/mute" => {
            (Need::Audio(&["hasCenturionVolumeInSettings", "hasCenturionVolumeInAcoustics"]), centurion)
        }
        "/audio/%(id)s/bass_level" => (Need::Kind("SPEAKER"), "bass level: the speakers' protocol is not public"),
        "/audio/%(id)s/mute_notification"
        | "/audio/%(id)s/volume_notifications"
        | "/audio/%(id)s/audio_player_state" => {
            (Need::AudioDevice, "volume and mute events: the device's protocol is not public")
        }
        "/audio/%(id)s/hardware_noise_reduction" => (
            Need::Audio(&["hasHardwareNoiseReduction"]),
            "noise reduction: the device's protocol is not public",
        ),
        // HYPOTHESIS: the sonification routes go with the headset tones.
        "/audio/%(id)s/headset_tones"
        | "/audio/%(id)s/headset_sonification"
        | "/audio/%(id)s/headset_onboard_sonification/info" => {
            (Need::Audio(&["hasHeadsetTones"]), "headset tones: the headset's protocol is not public")
        }
        "/audio/%(id)s/tap_action_list" | "/audio/%(id)s/tap_user_action" | "/audio/%(id)s/molding_prep_mode" => {
            (Need::Kind("EARBUDS"), "earbuds: the protocol is not public")
        }
        "/audio/%(id)s/logivoice/information" => {
            (Need::Audio(&["hasLogivoice"]), "LogiVoice: processed by Logitech's audio driver, which is not available")
        }
        "/microphone/%(id)s/mode" | "/microphone/%(id)s/polar_pattern" => {
            (Need::Audio(&["microphoneSupport"]), "microphone settings: the microphone's protocol is not public")
        }
        t if t.starts_with("/microphone/%(id)s/test/") => {
            (Need::Audio(&["hasMicrophoneTest"]), "microphone test: the device's protocol is not public")
        }
        // HYPOTHESIS: the gain information of the volume features.
        "/microphone/%(id)s/input_gain/info" => {
            (Need::Audio(&["hasMicrophoneVolumeFeatures"]), "input gain: the microphone's protocol is not public")
        }
        "/audio/%(id)s/mic_led_support" => {
            (Need::Audio(&["hasMicLedSupport"]), "microphone LED: the device's protocol is not public")
        }
        // HYPOTHESIS: the meters of the Blue VO!CE panels.
        "/audio/%(id)s/meter/watch" | "/audio/%(id)s/meter/data" => (
            Need::Audio(&["hasBlueVoice1", "hasBlueVoice2"]),
            "level meters: Blue VO!CE runs in Logitech's audio driver, which is not available",
        ),
        _ => return None,
    })
}

/// Refusal of `tpl` for `info`: NOT_SUPPORTED when the device announces
/// the function (no known protocol), NO_SUCH_PATH otherwise.
fn refusal(tpl: &str, info: &DeviceInfo) -> ApiError {
    match need(tpl) {
        Some((n, what)) if n.met(info) => ApiError::not_supported(what),
        _ => ApiError::no_such_path(),
    }
}

/// Whether `tpl` is one of these routes.
pub(crate) fn is_audio_route(tpl: &str) -> bool {
    ROUTES.iter().any(|(t, _)| *t == tpl)
}

/// The published sidetone command of a device, if any.
fn sidetone_of(info: &DeviceInfo) -> Option<ogh_hid::features::headset::Sidetone> {
    ogh_hid::features::headset::model(u16::try_from(info.pid).ok()?)?.sidetone
}

/// `capabilities.audio` of a HeadsetControl headset: G HUB's renderer shows
/// the sidetone slider in the device settings with `hasSidetoneInSettings`.
pub(crate) fn capabilities(m: &ogh_hid::features::headset::Model) -> Value {
    json!({ "hasSidetoneInSettings": m.sidetone.is_some() })
}

/// Checks an in-process (un)subscription of device route `tpl`.
pub(crate) fn check_subscription(tpl: &str, info: &DeviceInfo) -> ApiResult<()> {
    if tpl == SIDETONE && sidetone_of(info).is_some() {
        return Ok(());
    }
    Err(refusal(tpl, info))
}

/// Settings key of a device's sidetone.
pub(crate) fn sidetone_key(signature: &str) -> String {
    format!("devices/{signature}/sidetone")
}

/// The kept sidetone, `audio.Volume` (proto3: `false` / `0` omitted on the
/// wire by the packer is fine, the renderer reads `gain` with a default).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, serde::Serialize)]
#[serde(default)]
pub(crate) struct Sidetone {
    pub gain: f32,
    pub muted: bool,
}

impl Default for Sidetone {
    /// HYPOTHESIS: off until set (the headset cannot be read).
    fn default() -> Self {
        Self { gain: 0.0, muted: true }
    }
}

impl Sidetone {
    /// The message G HUB's renderer reads (`100 * gain`).
    fn message(self) -> Value {
        json!({ "muted": self.muted, "gain": self.gain, "channel": "SIDETONE" })
    }

    /// Device level: muted is off, whatever the gain.
    fn level(self, s: ogh_hid::features::headset::Sidetone) -> u8 {
        if self.muted {
            0
        } else {
            s.level_of_gain(self.gain)
        }
    }
}

/// `SET` payload (`{muted, gain, channel}`, G HUB's renderer).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct VolumeRequest {
    muted: Option<bool>,
    gain: Option<f32>,
    channel: Option<String>,
}

fn volume_url() -> TypeUrl {
    TypeUrl::logi("audio", "Volume")
}

impl Inner {
    /// Answers a route of [`ROUTES`].
    pub(crate) async fn audio_route(&self, tpl: &str, req: &Request, p: &PathParams) -> ApiResult<Option<AnyPayload>> {
        if !tpl.contains("%(id)s") {
            // `/audio/sample/card_validation` (G HUB: NO_SUCH_PATH); the
            // `/microphone/*/changed` routes only take subscriptions.
            return Err(ApiError::no_such_path());
        }
        let dev = self.devices.get(device_id(p)?)?;
        match (tpl, sidetone_of(&dev.info)) {
            (SIDETONE, Some(s)) => self.sidetone(&dev, s, req).await,
            _ => Err(refusal(tpl, &dev.info)),
        }
    }

    /// F-AUD-04: GET answers the kept value; SET writes the level to the
    /// headset, keeps it and broadcasts it.
    async fn sidetone(
        &self,
        dev: &crate::devices::Connected,
        s: ogh_hid::features::headset::Sidetone,
        req: &Request,
    ) -> ApiResult<Option<AnyPayload>> {
        let key = sidetone_key(&dev.info.device_signature);
        let mut state: Sidetone = self.db.read(|c| c.setting(&key)).unwrap_or_default();
        if req.verb == Verb::Set {
            let r: VolumeRequest = crate::api::payload(req)?;
            if let Some(ch) = r.channel.as_deref() {
                if ch != "SIDETONE" {
                    return Err(ApiError::invalid_arg(format!("sidetone: channel {ch}")));
                }
            }
            if let Some(g) = r.gain {
                if !(0.0..=1.0).contains(&g) {
                    return Err(ApiError::invalid_arg(format!("sidetone: gain {g} outside 0 – 1")));
                }
                state.gain = g;
            }
            // G HUB sends `muted: gain == 0`; a gain alone unmutes.
            state.muted = r.muted.unwrap_or(r.gain.is_some_and(|g| g == 0.0));
            let level = state.level(s);
            dev.worker.call(move |d| d.set_sidetone(level)).await??;
            let v = serde_json::to_value(state).map_err(|e| ApiError::runtime(e.to_string()))?;
            self.db.write(|c| c.set_setting_value(&key, v));
            self.publish(&format!("/audio/{}/sidetone", dev.info.id), volume_url(), &state.message());
        }
        Ok(Some(AnyPayload::pack(&volume_url(), &state.message())?))
    }

    /// Writes the kept sidetone to a headset just plugged in (it does not
    /// keep it; HYPOTHESIS, like the anti-flicker of webcams).
    pub(crate) async fn restore_sidetone(&self, dev: &crate::devices::Connected) {
        let Some(s) = sidetone_of(&dev.info) else { return };
        let key = sidetone_key(&dev.info.device_signature);
        let Some(state) = self.db.read(|c| c.setting::<Sidetone>(&key)) else { return };
        let level = state.level(s);
        match dev.worker.call(move |d| d.set_sidetone(level)).await {
            Ok(Ok(_)) => {}
            Ok(Err(e)) => tracing::warn!(id = %dev.info.id, "sidetone not restored: {e}"),
            Err(e) => tracing::warn!(id = %dev.info.id, "sidetone not restored: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{announces, check_subscription, need, refusal, Sidetone, ROUTES, SIDETONE};
    use ogh_model::DeviceInfo;
    use ogh_protocol::ResultCode;
    use serde_json::json;

    fn device(kind: &str, audio: serde_json::Value) -> DeviceInfo {
        let mut d = DeviceInfo { device_type: kind.into(), ..Default::default() };
        d.capabilities.extra.insert("audio".into(), audio);
        d
    }

    #[test]
    fn every_device_route_has_a_capability() {
        for (tpl, verbs) in ROUTES {
            assert!(!verbs.is_empty(), "{tpl}");
            if tpl.contains("%(id)s") {
                assert!(need(tpl).is_some(), "{tpl} has no capability");
            }
        }
    }

    /// Like G HUB for the G502: no capability, no route; an announced
    /// function without protocol is NOT_SUPPORTED.
    #[test]
    fn refusals_follow_the_capabilities() {
        let mouse = device("MOUSE", json!({}));
        for (tpl, _) in ROUTES.iter().filter(|(t, _)| t.contains("%(id)s")) {
            assert_eq!(refusal(tpl, &mouse).code, ResultCode::NoSuchPath, "{tpl}");
        }
        let mic = device("MICROPHONE", json!({"hasMicrophoneTest": true, "microphoneSupport": {"supportedPolarPatterns": ["CARDIOID"]}}));
        assert_eq!(refusal("/microphone/%(id)s/test/start_record", &mic).code, ResultCode::NotSupported);
        assert_eq!(refusal("/microphone/%(id)s/polar_pattern", &mic).code, ResultCode::NotSupported);
        assert_eq!(refusal("/audio/%(id)s/headset_tones", &mic).code, ResultCode::NoSuchPath);
        let buds = device("EARBUDS", json!({}));
        assert_eq!(refusal("/audio/%(id)s/tap_action_list", &buds).code, ResultCode::NotSupported);
        assert_eq!(refusal(SIDETONE, &buds).code, ResultCode::NotSupported, "audio device without command");
        assert!(announces(&mic, "microphoneSupport"));
        assert!(!announces(&device("HEADSET", json!({"hasDts": false, "x": []})), "hasDts"));
        assert_eq!(check_subscription(SIDETONE, &mouse).unwrap_err().code, ResultCode::NoSuchPath);
    }

    #[test]
    fn sidetone_levels_and_message() {
        let s = ogh_hid::features::headset::model(ogh_hid::features::headset::G535_PID)
            .and_then(|m| m.sidetone)
            .unwrap();
        assert_eq!(Sidetone::default().level(s), 0, "off until set");
        assert_eq!(Sidetone { gain: 0.3, muted: false }.level(s), 30);
        assert_eq!(Sidetone { gain: 0.3, muted: true }.level(s), 0);
        assert_eq!(
            Sidetone { gain: 0.5, muted: false }.message(),
            json!({"muted": false, "gain": 0.5, "channel": "SIDETONE"})
        );
    }
}
