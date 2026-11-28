//! System audio actions of assignment cards (F-ASG-07, cards TT=06):
//! mute / unmute the default output (`MUTE_SPEAKERS`) or input
//! (`MUTE_MICROPHONE`) device, and make the next output / input device
//! the default one (`AUDIO_OUTPUT_CYCLE` / `AUDIO_INPUT_CYCLE`, payload
//! actions `SPEAKER_DEVICE_CYCLE` / `MICROPHONE_DEVICE_CYCLE`).
//!
//! * Windows: the default console endpoint's `IAudioEndpointVolume`; the
//!   default endpoint is changed through the undocumented `IPolicyConfig`.
//! * Linux: `pactl` (PulseAudio and PipeWire), else `wpctl` (PipeWire).
//!
//! The other TT=06 actions (gain, sidetone, bass, treble, surround,
//! equaliser, "make default audio device") drive a Logitech headset and
//! are not done. Calls are blocking: run them on a blocking thread.

/// Audio device direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Speakers / headphones.
    Output,
    /// Microphone.
    Input,
}

/// System audio action of a TT=06 card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioAction {
    /// Toggle the mute of the default device.
    Mute(Direction),
    /// Make the next active device the default one.
    Cycle(Direction),
}

/// System action of a TT=06 card action, `None` for headset actions.
/// Card names and payload actions are both accepted (imported cards).
pub fn card_action(action: &str) -> Option<AudioAction> {
    match action {
        "MUTE_SPEAKERS" => Some(AudioAction::Mute(Direction::Output)),
        "MUTE_MICROPHONE" => Some(AudioAction::Mute(Direction::Input)),
        "SPEAKER_DEVICE_CYCLE" | "AUDIO_OUTPUT_CYCLE" => Some(AudioAction::Cycle(Direction::Output)),
        "MICROPHONE_DEVICE_CYCLE" | "AUDIO_INPUT_CYCLE" => Some(AudioAction::Cycle(Direction::Input)),
        _ => None,
    }
}

/// Device following `current` in `ids` (enumeration order), back to the
/// first after the last; the first when `current` is unknown or absent.
pub fn next_device<'a>(ids: &'a [String], current: Option<&str>) -> Option<&'a str> {
    let next = match current.and_then(|c| ids.iter().position(|id| id == c)) {
        Some(i) => (i + 1) % ids.len(),
        None => 0,
    };
    ids.get(next).map(String::as_str)
}

/// Makes the next active `dir` device the default one; returns its system
/// id, `None` when there is no other device to switch to.
pub fn cycle_default(dir: Direction) -> Result<Option<String>, String> {
    imp::cycle_default(dir)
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
    use std::ffi::c_void;

    use windows::core::{IUnknown, IUnknown_Vtbl, Interface, GUID, HRESULT, PCWSTR};
    use windows::Win32::Media::Audio::{
        eCapture, eCommunications, eConsole, eMultimedia, eRender, ERole, IMMDevice, IMMDeviceEnumerator,
        MMDeviceEnumerator,
    };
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

    /// `IPolicyConfig` (undocumented, Windows 7 and later): the interface
    /// the Sound control panel uses to change the default endpoint.
    /// HYPOTHESIS: CLSID, IID and method order as published by the
    /// community (`PolicyConfig.h`); not observed in G HUB.
    #[repr(transparent)]
    #[derive(Clone)]
    struct IPolicyConfig(IUnknown);

    /// `CPolicyConfigClient`.
    const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

    #[repr(C)]
    #[allow(non_snake_case)]
    struct IPolicyConfigVtbl {
        base: IUnknown_Vtbl,
        // GetMixFormat, GetDeviceFormat, ResetDeviceFormat, SetDeviceFormat,
        // GetProcessingPeriod, SetProcessingPeriod, GetShareMode,
        // SetShareMode, GetPropertyValue, SetPropertyValue: not called.
        _unused: [usize; 10],
        SetDefaultEndpoint: unsafe extern "system" fn(this: *mut c_void, id: PCWSTR, role: ERole) -> HRESULT,
        _set_endpoint_visibility: usize,
    }

    // SAFETY: `IPolicyConfig` is a COM interface pointer whose vtable starts
    // with IUnknown's, laid out as `IPolicyConfigVtbl`.
    unsafe impl Interface for IPolicyConfig {
        type Vtable = IPolicyConfigVtbl;
        const IID: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    }

    /// Id of a device (`{0.0.0.00000000}.{guid}`).
    unsafe fn device_id(device: &IMMDevice) -> windows::core::Result<String> {
        // SAFETY: the string returned by GetId is read, then freed.
        unsafe {
            let id = device.GetId()?;
            let text = id.to_string().unwrap_or_default();
            CoTaskMemFree(Some(id.0.cast()));
            Ok(text)
        }
    }

    pub fn cycle_default(dir: Direction) -> Result<Option<String>, String> {
        let err = |e: windows::core::Error| e.message();
        let flow = match dir {
            Direction::Output => eRender,
            Direction::Input => eCapture,
        };
        // SAFETY: COM initialisation of this (blocking) thread, then calls
        // on interfaces owned for the duration of the call; the wide id
        // outlives the SetDefaultEndpoint calls that read it.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(err)?;
            let list = devices.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE).map_err(err)?;
            let mut ids = Vec::new();
            for i in 0..list.GetCount().map_err(err)? {
                if let Ok(id) = list.Item(i).and_then(|d| device_id(&d)) {
                    ids.push(id);
                }
            }
            let current = devices.GetDefaultAudioEndpoint(flow, eConsole).and_then(|d| device_id(&d)).ok();
            let Some(next) = super::next_device(&ids, current.as_deref()) else {
                return Ok(None);
            };
            if current.as_deref() == Some(next) {
                return Ok(None);
            }
            let policy: IPolicyConfig = CoCreateInstance(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL).map_err(err)?;
            let wide: Vec<u16> = next.encode_utf16().chain(Some(0)).collect();
            for role in [eConsole, eMultimedia, eCommunications] {
                (policy.vtable().SetDefaultEndpoint)(policy.as_raw(), PCWSTR(wide.as_ptr()), role).ok().map_err(err)?;
            }
            Ok(Some(next.to_owned()))
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::process::{Command, Stdio};

    use super::{Direction, InputVolume};

    fn pactl(args: &[&str]) -> Result<String, String> {
        run("pactl", args)
    }

    /// Source (not a monitor) of `pactl list short sources` whose name
    /// contains `name`.
    pub(super) fn source_named(list: &str, name: &str) -> Option<String> {
        // The device's display name ("StreamCam") against lower-cased
        // source names: both sides lower-cased.
        let name = name.to_lowercase();
        list.lines()
            .filter_map(|l| l.split('\t').nth(1))
            .find(|s| !s.ends_with(".monitor") && s.to_lowercase().contains(&name))
            .map(str::to_owned)
    }

    /// A sound card of `pactl list short cards` whose name contains `name`
    /// (case-insensitive).
    pub(super) fn card_named(list: &str, name: &str) -> bool {
        let name = name.to_lowercase();
        list.lines().filter_map(|l| l.split('\t').nth(1)).any(|c| c.to_lowercase().contains(&name))
    }

    /// First percentage of `pactl get-source-volume` (`… / 65% / …`).
    pub(super) fn percent(text: &str) -> Option<f32> {
        let p = text.split('/').map(str::trim).find(|t| t.ends_with('%'))?;
        p.trim_end_matches('%').trim().parse::<f32>().ok().map(|v| v / 100.0)
    }

    pub fn input_volume(name: &str, set: Option<f32>) -> Result<InputVolume, String> {
        let Some(source) = source_named(&pactl(&["list", "short", "sources"])?, name) else {
            // The camera's sound card is there but its profile is "off"
            // (PipeWire / PulseAudio setting): say so rather than "absent".
            let cards = pactl(&["list", "short", "cards"]).unwrap_or_default();
            return Err(if card_named(&cards, name) {
                format!("the microphone of '{name}' is turned off in the system sound settings (audio profile off)")
            } else {
                format!("no microphone named like '{name}'")
            });
        };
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

    /// `pactl` arguments listing the `dir` devices.
    pub(super) fn pactl_list(dir: Direction) -> [&'static str; 3] {
        match dir {
            Direction::Output => ["list", "short", "sinks"],
            Direction::Input => ["list", "short", "sources"],
        }
    }

    /// `pactl` arguments reading the default `dir` device (pactl 15+).
    pub(super) fn pactl_get_default(dir: Direction) -> [&'static str; 1] {
        match dir {
            Direction::Output => ["get-default-sink"],
            Direction::Input => ["get-default-source"],
        }
    }

    /// `pactl` arguments making `name` the default `dir` device.
    pub(super) fn pactl_set_default(dir: Direction, name: &str) -> [String; 2] {
        let verb = match dir {
            Direction::Output => "set-default-sink",
            Direction::Input => "set-default-source",
        };
        [verb.to_owned(), name.to_owned()]
    }

    /// Device names of `pactl list short sinks|sources`, in order; the
    /// monitors of outputs are not microphones.
    pub(super) fn pactl_names(list: &str) -> Vec<String> {
        list.lines()
            .filter_map(|l| l.split('\t').nth(1))
            .filter(|s| !s.ends_with(".monitor"))
            .map(str::to_owned)
            .collect()
    }

    /// Default device of `pactl info` (older pactl without get-default-*).
    pub(super) fn pactl_info_default(info: &str, dir: Direction) -> Option<String> {
        let key = match dir {
            Direction::Output => "Default Sink:",
            Direction::Input => "Default Source:",
        };
        info.lines().find_map(|l| l.trim().strip_prefix(key)).map(|v| v.trim().to_owned())
    }

    /// Node ids of the `dir` devices in the `Audio` part of `wpctl status`,
    /// in order, and the default one (marked `*`).
    /// HYPOTHESIS: layout of wpctl 0.4/0.5 (`│  *   46. Name [vol: 0.40]`
    /// under ` ├─ Sinks:` / ` ├─ Sources:`).
    pub(super) fn wpctl_nodes(status: &str, dir: Direction) -> (Vec<String>, Option<String>) {
        let header = match dir {
            Direction::Output => "Sinks:",
            Direction::Input => "Sources:",
        };
        let (mut ids, mut default) = (Vec::new(), None);
        let (mut audio, mut inside) = (false, false);
        for line in status.lines() {
            if !line.starts_with([' ', '│', '├', '└']) && !line.trim().is_empty() {
                audio = line.trim() == "Audio";
                inside = false;
                continue;
            }
            let body = line.trim_start_matches([' ', '│', '├', '└', '─']).trim_end();
            if body.ends_with(':') {
                inside = audio && body == header;
                continue;
            }
            if !inside {
                continue;
            }
            let (star, rest) = match body.strip_prefix('*') {
                Some(r) => (true, r.trim_start()),
                None => (false, body),
            };
            let Some((id, _)) = rest.split_once('.') else { continue };
            if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            if star {
                default = Some(id.to_owned());
            }
            ids.push(id.to_owned());
        }
        (ids, default)
    }

    /// Longest wait for one `pactl` / `wpctl` call (a stalled sound server
    /// made a volume read take 4 s).
    const RUN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

    fn run(program: &str, args: &[&str]) -> Result<String, String> {
        use std::io::Read;
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("{program}: {e}"))?;
        // Read on a thread: a full pipe must not block the wait below.
        let mut stdout = child.stdout.take().ok_or("no stdout")?;
        let reader = std::thread::spawn(move || {
            let mut out = Vec::new();
            let _ = stdout.read_to_end(&mut out);
            out
        });
        let started = std::time::Instant::now();
        let status = loop {
            match child.try_wait().map_err(|e| e.to_string())? {
                Some(status) => break status,
                None if started.elapsed() > RUN_TIMEOUT => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("{program} {} timed out", args.join(" ")));
                }
                None => std::thread::sleep(std::time::Duration::from_millis(5)),
            }
        };
        let out = reader.join().unwrap_or_default();
        if !status.success() {
            return Err(format!("{program} {} failed", args.join(" ")));
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    fn cycle_pactl(dir: Direction) -> Result<Option<String>, String> {
        let names = pactl_names(&pactl(&pactl_list(dir))?);
        let current = match pactl(&pactl_get_default(dir)) {
            Ok(name) => Some(name.trim().to_owned()),
            Err(_) => pactl_info_default(&pactl(&["info"])?, dir),
        };
        let Some(next) = super::next_device(&names, current.as_deref()) else { return Ok(None) };
        if current.as_deref() == Some(next) {
            return Ok(None);
        }
        let [verb, name] = pactl_set_default(dir, next);
        pactl(&[&verb, &name])?;
        Ok(Some(next.to_owned()))
    }

    fn cycle_wpctl(dir: Direction) -> Result<Option<String>, String> {
        let (ids, current) = wpctl_nodes(&run("wpctl", &["status"])?, dir);
        let Some(next) = super::next_device(&ids, current.as_deref()) else { return Ok(None) };
        if current.as_deref() == Some(next) {
            return Ok(None);
        }
        run("wpctl", &["set-default", next])?;
        Ok(Some(next.to_owned()))
    }

    pub fn cycle_default(dir: Direction) -> Result<Option<String>, String> {
        cycle_pactl(dir).or_else(|a| cycle_wpctl(dir).map_err(|b| format!("{a}; {b}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_actions() {
        assert_eq!(card_action("MUTE_SPEAKERS"), Some(AudioAction::Mute(Direction::Output)));
        assert_eq!(card_action("MUTE_MICROPHONE"), Some(AudioAction::Mute(Direction::Input)));
        assert_eq!(card_action("BASS_INCREASE"), None);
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
        // The agent passes the display name, capitalised.
        assert!(imp::source_named(list, "StreamCam").is_some());
        let cards = "48\talsa_card.usb-046d_Logitech_StreamCam_ABCD0001-02\tmodule-alsa-card.c\n";
        assert!(imp::card_named(cards, "StreamCam") && !imp::card_named(cards, "Brio"));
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

    #[test]
    fn cycle_actions() {
        assert_eq!(card_action("SPEAKER_DEVICE_CYCLE"), Some(AudioAction::Cycle(Direction::Output)));
        assert_eq!(card_action("AUDIO_INPUT_CYCLE"), Some(AudioAction::Cycle(Direction::Input)));
        assert_eq!(card_action("MAKE_DEFAULT_SOURCE"), None);
    }

    #[test]
    fn next_device_wraps_in_enumeration_order() {
        let ids: Vec<String> = ["a", "b", "c"].map(String::from).into();
        assert_eq!(next_device(&ids, Some("a")), Some("b"));
        assert_eq!(next_device(&ids, Some("c")), Some("a"));
        assert_eq!(next_device(&ids, Some("gone")), Some("a"));
        assert_eq!(next_device(&ids, None), Some("a"));
        assert_eq!(next_device(&ids[..1], Some("a")), Some("a"));
        assert_eq!(next_device(&[], Some("a")), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn linux_cycle_commands() {
        let sources = "52\talsa_output.pci.analog-stereo.monitor\tPipeWire\ts32le 2ch\tSUSPENDED\n\
                       53\talsa_input.usb-046d_StreamCam.analog-stereo\tPipeWire\ts16le 2ch\tRUNNING\n\
                       54\talsa_input.pci.analog-stereo\tPipeWire\ts32le 2ch\tSUSPENDED\n";
        let names = imp::pactl_names(sources);
        assert_eq!(names, ["alsa_input.usb-046d_StreamCam.analog-stereo", "alsa_input.pci.analog-stereo"]);
        let next = next_device(&names, Some("alsa_input.pci.analog-stereo")).unwrap();
        assert_eq!(imp::pactl_set_default(Direction::Input, next), ["set-default-source", "alsa_input.usb-046d_StreamCam.analog-stereo"]);
        assert_eq!(imp::pactl_list(Direction::Output), ["list", "short", "sinks"]);
        assert_eq!(imp::pactl_get_default(Direction::Output), ["get-default-sink"]);
        let info = "Server Name: PulseAudio (on PipeWire 1.0.5)\nDefault Sink: sink_b\nDefault Source: src_a\n";
        assert_eq!(imp::pactl_info_default(info, Direction::Output).as_deref(), Some("sink_b"));
        assert_eq!(imp::pactl_info_default(info, Direction::Input).as_deref(), Some("src_a"));
    }

    #[cfg(not(windows))]
    #[test]
    fn linux_wpctl_status() {
        let status = "PipeWire 'pipewire-0' [1.0.5, u@host, cookie:1]\n \
                      └─ Clients:\n        33. pipewire                            [1.0.5, u@host, pid:1]\n\n\
                      Audio\n \
                      ├─ Devices:\n \
                      │      42. Built-in Audio                      [alsa]\n \
                      │  \n \
                      ├─ Sinks:\n \
                      │      46. Built-in Audio Analog Stereo        [vol: 0.40]\n \
                      │  *   58. USB Headset Analog Stereo           [vol: 0.60]\n \
                      │  \n \
                      ├─ Sources:\n \
                      │  *   47. Built-in Audio Analog Stereo        [vol: 1.00]\n \
                      │  \n \
                      └─ Streams:\n\n\
                      Video\n \
                      ├─ Sinks:\n \
                      │      90. Not audio\n";
        let (ids, default) = imp::wpctl_nodes(status, Direction::Output);
        assert_eq!(ids, ["46", "58"]);
        assert_eq!(default.as_deref(), Some("58"));
        assert_eq!(next_device(&ids, default.as_deref()), Some("46"));
        let (ids, default) = imp::wpctl_nodes(status, Direction::Input);
        assert_eq!((ids, default.as_deref()), (vec!["47".to_owned()], Some("47")));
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
