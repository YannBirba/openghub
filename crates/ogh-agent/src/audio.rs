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

/// Toggles the mute of the default `dir` device; returns the new state
/// (`true` = muted) when the platform tells it.
pub fn toggle_mute(dir: Direction) -> Result<Option<bool>, String> {
    imp::toggle_mute(dir)
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eCapture, eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

    use super::Direction;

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

    use super::Direction;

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
