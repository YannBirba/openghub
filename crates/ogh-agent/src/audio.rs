//! System audio actions of assignment cards (F-ASG-07, cards TT=06):
//! mute / unmute the default output (`MUTE_SPEAKERS`) or input
//! (`MUTE_MICROPHONE`) device.
//!
//! * Windows: the default console endpoint's `IAudioEndpointVolume`.
//! * Linux: `pactl` (PulseAudio and PipeWire), else `wpctl` (PipeWire).
//!
//! The other TT=06 actions (gain, sidetone, bass, treble, surround,
//! equaliser, device cycling) drive a Logitech headset and are not done.
//! Calls are blocking: run them on a blocking thread.

/// Audio device direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Speakers / headphones.
    Output,
    /// Microphone.
    Input,
}

/// Direction toggled by a TT=06 card action, `None` for headset actions.
pub fn mute_target(action: &str) -> Option<Direction> {
    match action {
        "MUTE_SPEAKERS" => Some(Direction::Output),
        "MUTE_MICROPHONE" => Some(Direction::Input),
        _ => None,
    }
}

/// Volume of a capture device (F-CAM-09: a webcam's microphone).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InputVolume {
    /// 0.0 – 1.0.
    pub gain: f32,
    pub muted: bool,
}

/// Volume of the microphone whose system name contains `name` (case
/// insensitive), after setting its gain to `set` (0.0 – 1.0) when given.
/// HYPOTHESIS: the webcam's microphone is recognised by its name
/// ("StreamCam" in "Microphone (Logitech StreamCam)" / `…Logitech_StreamCam…`).
pub fn input_volume(name: &str, set: Option<f32>) -> Result<InputVolume, String> {
    imp::input_volume(&name.to_lowercase(), set.map(|g| g.clamp(0.0, 1.0)))
}

/// Toggles the mute of the default `dir` device; returns the new state
/// (`true` = muted) when the platform tells it.
pub fn toggle_mute(dir: Direction) -> Result<Option<bool>, String> {
    imp::toggle_mute(dir)
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eCapture, eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Media::Audio::DEVICE_STATE_ACTIVE;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ};
    use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;

    use super::{Direction, InputVolume};

    pub fn input_volume(name: &str, set: Option<f32>) -> Result<InputVolume, String> {
        let err = |e: windows::core::Error| e.message();
        // SAFETY: COM initialisation of this (blocking) thread, then plain
        // calls on interfaces owned for the duration of the call; the
        // string from PropVariantToStringAlloc is freed once read.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(err)?;
            let list = devices.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE).map_err(err)?;
            for i in 0..list.GetCount().map_err(err)? {
                let Ok(device) = list.Item(i) else { continue };
                let Ok(props) = device.OpenPropertyStore(STGM_READ) else { continue };
                let Ok(value) = props.GetValue(&PKEY_Device_FriendlyName) else { continue };
                let Ok(text) = PropVariantToStringAlloc(&value) else { continue };
                let friendly = text.to_string().unwrap_or_default();
                CoTaskMemFree(Some(text.0.cast()));
                if !friendly.to_lowercase().contains(name) {
                    continue;
                }
                let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).map_err(err)?;
                if let Some(g) = set {
                    volume.SetMasterVolumeLevelScalar(g, std::ptr::null()).map_err(err)?;
                }
                return Ok(InputVolume {
                    gain: volume.GetMasterVolumeLevelScalar().map_err(err)?,
                    muted: volume.GetMute().map_err(err)?.as_bool(),
                });
            }
            Err(format!("no microphone named like '{name}'"))
        }
    }

    pub fn toggle_mute(dir: Direction) -> Result<Option<bool>, String> {
        let err = |e: windows::core::Error| e.message();
        // SAFETY: COM initialisation of this (blocking) thread, then plain
        // calls on interfaces owned for the duration of the call.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(err)?;
            let flow = match dir {
                Direction::Output => eRender,
                Direction::Input => eCapture,
            };
            let device = devices.GetDefaultAudioEndpoint(flow, eConsole).map_err(err)?;
            let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).map_err(err)?;
            let muted = !volume.GetMute().map_err(err)?.as_bool();
            volume.SetMute(muted, std::ptr::null()).map_err(err)?;
            Ok(Some(muted))
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::process::{Command, Stdio};

    use super::{Direction, InputVolume};

    fn pactl(args: &[&str]) -> Result<String, String> {
        let out = Command::new("pactl").args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().map_err(|e| format!("pactl: {e}"))?;
        if !out.status.success() {
            return Err(format!("pactl {} failed", args.join(" ")));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// Source (not a monitor) of `pactl list short sources` whose name
    /// contains `name`.
    pub(super) fn source_named(list: &str, name: &str) -> Option<String> {
        list.lines()
            .filter_map(|l| l.split('\t').nth(1))
            .find(|s| !s.ends_with(".monitor") && s.to_lowercase().contains(name))
            .map(str::to_owned)
    }

    /// First percentage of `pactl get-source-volume` (`… / 65% / …`).
    pub(super) fn percent(text: &str) -> Option<f32> {
        let p = text.split('/').map(str::trim).find(|t| t.ends_with('%'))?;
        p.trim_end_matches('%').trim().parse::<f32>().ok().map(|v| v / 100.0)
    }

    pub fn input_volume(name: &str, set: Option<f32>) -> Result<InputVolume, String> {
        let source = source_named(&pactl(&["list", "short", "sources"])?, name)
            .ok_or_else(|| format!("no microphone named like '{name}'"))?;
        if let Some(g) = set {
            let pct = format!("{}%", (g * 100.0).round());
            pactl(&["set-source-volume", &source, &pct])?;
        }
        let gain = percent(&pactl(&["get-source-volume", &source])?).ok_or("unreadable volume")?;
        let muted = pactl(&["get-source-mute", &source])?.contains("yes");
        Ok(InputVolume { gain, muted })
    }

    /// `(program, arguments)` tried in order.
    pub(super) fn commands(dir: Direction) -> [(&'static str, [&'static str; 3]); 2] {
        match dir {
            Direction::Output => [
                ("pactl", ["set-sink-mute", "@DEFAULT_SINK@", "toggle"]),
                ("wpctl", ["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]),
            ],
            Direction::Input => [
                ("pactl", ["set-source-mute", "@DEFAULT_SOURCE@", "toggle"]),
                ("wpctl", ["set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"]),
            ],
        }
    }

    pub fn toggle_mute(dir: Direction) -> Result<Option<bool>, String> {
        let mut last = String::from("no audio control program");
        for (program, args) in commands(dir) {
            match Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status() {
                Ok(s) if s.success() => return Ok(None),
                Ok(s) => last = format!("{program} failed ({s})"),
                Err(e) => last = format!("{program}: {e}"),
            }
        }
        Err(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_actions() {
        assert_eq!(mute_target("MUTE_SPEAKERS"), Some(Direction::Output));
        assert_eq!(mute_target("MUTE_MICROPHONE"), Some(Direction::Input));
        assert_eq!(mute_target("BASS_INCREASE"), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn linux_sources() {
        let list = "52\talsa_output.pci.monitor\tPipeWire\ts32le 2ch\tSUSPENDED\n\
                    53\talsa_input.usb-046d_Logitech_StreamCam_ABC-02.analog-stereo\tPipeWire\ts16le 2ch\tRUNNING\n";
        assert_eq!(
            imp::source_named(list, "streamcam").as_deref(),
            Some("alsa_input.usb-046d_Logitech_StreamCam_ABC-02.analog-stereo")
        );
        assert!(imp::source_named(list, "brio").is_none());
        let v = "Volume: front-left: 42598 /  65% / -11,23 dB,   front-right: 42598 /  65% / -11,23 dB";
        assert_eq!(imp::percent(v), Some(0.65));
    }

    #[cfg(not(windows))]
    #[test]
    fn linux_commands() {
        let c = imp::commands(Direction::Input);
        assert_eq!(c[0], ("pactl", ["set-source-mute", "@DEFAULT_SOURCE@", "toggle"]));
        assert_eq!(c[1].0, "wpctl");
    }

    /// Real device (run on a desktop: `cargo test -- --ignored`): toggles
    /// the microphone twice, back to its first state.
    #[test]
    #[ignore = "changes the machine's microphone mute"]
    fn toggles_the_real_microphone_twice() {
        let a = toggle_mute(Direction::Input).expect("first toggle");
        let b = toggle_mute(Direction::Input).expect("second toggle");
        if let (Some(a), Some(b)) = (a, b) {
            assert_ne!(a, b, "state changed and came back");
        }
    }
}
