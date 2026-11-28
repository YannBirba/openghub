# Open G HUB on Linux

## Build the package

```sh
scripts/package-linux.sh        # → dist/OpenGHUB-linux-x86_64.tar.gz
```

The archive holds `ogh-ui`, `ogh-agent`, the language tables, a launcher, an
icon, the udev rule and `install-linux.sh`.

## Install (per user)

```sh
tar xzf OpenGHUB-linux-x86_64.tar.gz
cd OpenGHUB-linux
./install-linux.sh              # program, launcher, icon (no root)
./install-linux.sh --udev       # once, with sudo: device access without root
```

- Program: `~/.local/lib/open-g-hub/`, links in `~/.local/bin/`.
- Launcher: "Open G HUB" in the applications menu.
- Settings and logs: `~/.local/share/OpenGHUB/` (`settings.db`, `ogh-agent.log`).
- Start with the session: the Settings page writes
  `~/.config/autostart/open-g-hub.desktop` for the agent.

The UI starts the agent when it is not running (the agent sits next to it).
Closing the UI leaves the agent running: buttons, macros and profile
switching keep working.

## Device access (udev)

`70-open-g-hub.rules` gives the logged-in user (`uaccess`) access to:

- the `hidraw` nodes of Logitech devices (vendor `046d`): configuration
  (DPI, buttons, lighting, onboard memory);
- `/dev/uinput`: keystrokes, mouse actions and macros sent by the agent.

Without the rule the agent sees no device unless it runs as root.

Webcams need no rule: their V4L2 nodes (`/dev/videoN`, `uvcvideo` driver)
already get `uaccess` from systemd's own rules. The agent lists the capture
node of each Logitech camera (sysfs `index` 0) and drives the same controls
as on Windows (`VIDIOC_QUERYCTRL` / `G_CTRL` / `S_CTRL`): image, white
balance, gain, pan, tilt, zoom, exposure (UVC 100 µs units, like G HUB's
cards), exposure priority, focus.

## Foreground application (automatic profiles)

* KDE Plasma (Wayland or X11): the agent loads a small KWin script
  (`$XDG_RUNTIME_DIR/openghub-focus.js`, plugin `openghub-focus`) that
  reports each activated window's process id over D-Bus
  (`org.openghub.Focus`); native Wayland and XWayland windows are both
  seen. The script is unloaded when the agent stops.
* GNOME (Wayland or X11): the agent installs a small Shell extension
  (`~/.local/share/gnome-shell/extensions/openghub-focus@openghub`) and
  adds it to `org.gnome.shell enabled-extensions`; it reports the focused
  window's process over the same D-Bus service. GNOME loads it at the next
  login: until then, X11 / XWayland windows are followed.
* Sway / i3 (`$SWAYSOCK`, `$I3SOCK`) and Hyprland: their IPC sockets
  (window focus events with the process id).
* Other desktops: X11 `_NET_ACTIVE_WINDOW` (X11 sessions, XWayland
  windows); native Wayland windows of other compositors are not reported
  and the default profile then stays active.

## Uninstall

Development installs (per user, `~/.local`) keep only the udev rule from the
package. To drop an installed RPM without losing device access:

    sudo install -m644 packaging/linux/70-open-g-hub.rules /etc/udev/rules.d/
    sudo dnf remove open-g-hub
    sudo udevadm control --reload && sudo udevadm trigger


```sh
./install-linux.sh --uninstall  # keeps ~/.local/share/OpenGHUB
sudo rm /etc/udev/rules.d/70-open-g-hub.rules   # if installed
```

## Checked

Packages (`scripts/package-linux.sh`): binaries built with cargo-zigbuild
against glibc 2.28, so they run on RHEL / Rocky / Alma 8+, Debian 10+,
Ubuntu 20.04+, Fedora, Arch, openSUSE. The UI also needs the desktop's
libxkbcommon, libxcb and a Vulkan loader (present on any desktop).

* `open-g-hub-<version>.x86_64.rpm` (Fedora, openSUSE, RHEL): installs in
  `/usr` with the udev rule (applied at install), launcher and icon:
  `sudo dnf install ./open-g-hub-*.rpm`. Checked in a `fedora:latest`
  container: dependencies resolved, 20 languages in
  `/usr/share/open-g-hub/locales`, agent started and stopped cleanly, no
  missing library for the UI.
  Device pictures and G HUB game posters are in
  `/usr/share/open-g-hub/assets/ghub` (Logitech files: keep such a package
  for your own machine).
* Without zig / cargo-generate-rpm: `scripts/package-linux-rpmbuild.sh
  [release]` builds the same RPM with `rpmbuild` from this host's binaries,
  into `dist/`.
* `OpenGHUB-linux-x86_64.tar.gz` (any distribution, per-user
  `install-linux.sh`). Agent checked in `rockylinux:8` (glibc 2.28),
  `ubuntu:22.04` and `debian:12` containers.

On WSL2 (WSLg, pure Wayland with `DISPLAY` unset, software rendering): the
portable UI showed its first frame in 439 ms and connected to the agent;
private memory: agent 1.7–2.2 MB, UI 60 MB (llvmpipe). Logs:
`~/.local/share/OpenGHUB/ogh-agent.log`, `~/.local/state/OpenGHUB/ogh-ui.log`.
Not checked on a real Linux machine with a Logitech device (udev rule,
hidraw, uinput) or webcam (V4L2: built and unit-tested, ioctl numbers
checked, not run against a camera).

### First real machine (2026-11-28, Fedora 45, KDE Plasma 6 Wayland, RPM)

Hardware: G502 HERO (USB), StreamCam. Read-only checks over the agent API,
logs and `/proc`; writes limited to DPI and lighting brightness, each restored.

Works:
* udev rule: `/dev/hidraw*` (046d) and `/dev/uinput` writable by the user.
* G502: attached in 208 ms, DPI 800 (range 100–25600), report rates,
  lighting state, onboard mode and 5 onboard slots read; G6–G11 diverted.
* StreamCam: 15 V4L2 controls read (brightness … audio mode), orientation,
  microphone mode; live preview opens `/dev/video0`.
* Writes on the G502: DPI 800 → 1000 → 800 (23 ms, read back from the
  mouse), lighting brightness 1 → 0.3 → 1.
* uinput: `UinputSynth` (app code) creates its device in 0.5 ms and sends
  events (a net-zero pointer move).
* Physical buttons: G7/G8 pressed by hand → `button down … DPI_DOWN/DPI_UP`
  (latency ≈ 8 ms), DPI changed on the mouse, OSD notification shown.
  No macro is assigned in the active profile, so macro playback on a key
  press was not exercised (uinput itself works, see above).
* Foreground app: the KWin script reports windows (native Wayland).
* Tray (SNI) shows; a click starts the UI in ~0.5 s. UI cold start
  0.40–0.45 s to the first frame.
* Idle: agent 13 MB RSS / 0 % CPU; UI 248 MB RSS (143 MB private) / 0 % CPU.
* `cargo test --workspace`: 826 passed, 3 failed for environment reasons
  (see TODO).

* Game scan ("Scan now"): 2 Steam games added (Counter-Strike 2,
  Esports Manager 2026) with their Steam folders. Steam only; no
  automatic scan at startup.

* Per-game profile: CS2 (native Linux build) in the foreground switches to
  its profile at once and back to the desktop profile on leaving; the
  diverted buttons follow the profile.
* Device pictures and G HUB posters are now packaged
  (`/usr/share/open-g-hub/assets/ghub`); Steam games G HUB does not know
  get Steam's library art, downloaded once into `~/.cache/OpenGHUB/posters`.

* Game commands without G HUB: the agent read the real CS2 key file
  (Source 2 `.vcfg` in Steam `userdata`) and made 25 command cards with the
  player's keys, named from the built-in catalogue (« Couteau » on 3).

* Macro on a real press: the CS2 "Couteau" command on G6 plays in the game
  (button → key in 0.1 ms, key released on button up).

* Other desktops, in throwaway podman containers
  (`scripts/containers/test-desktops.sh sway gnome`, nothing shown, low
  priority, no host folder mounted): headless Sway and GNOME Shell 51 report
  a native terminal, `notepad.exe` under Wine and a `Game.exe` started with
  Proton's variables to the agent (3/3 each). Found and fixed on the way:
  GNOME 51 (Fedora 45) refused the focus extension (`shell-version` stopped
  at 50; the running version is now added), and a Wine program on C: was
  reported as `pfx/dosdevices/c:/…` instead of `pfx/drive_c/…`.
  Hyprland (`test-desktops.sh hyprland`, Arch image, nested in headless
  Sway) does not start on this machine: Aquamarine needs a GBM-capable GPU
  and the GPU is NVIDIA with the proprietary driver. Its IPC is covered by a
  stand-in Hyprland in `wm_ipc` tests.

* Webcam colour without G HUB: the agent reads the extended model from
  Logitech's Device Information extension unit (selector 11); the real
  graphite StreamCam reads 1, so `streamcam_ext1` (graphite art), as G HUB
  recorded. No white StreamCam was read.

Problems found:
* Macro presses lost, and keys 1–4 seen stuck in CS2 (2026-11-28): the
  virtual keyboard was created on the first macro press, in the middle of
  the game; KWin drops the events sent before it opens the new device.
  Fixed: the device is created as soon as a button is diverted, the first
  send waits 300 ms after its creation, a held key is recorded before it
  goes down (a failed send still releases it), and a failed uinput write
  re-creates the device once. The stuck 1–4 keys are not explained by the
  app log (every key down had its key up); KWin's journal was not read.
* No device images: the packages ship no `assets/ghub`, and on Linux the
  only other source is a Windows G HUB (`/mnt/c/...`, WSL); the UI log shows
  `image depots roots=[]`. `OGH_ASSETS_DIR=<repo>/assets/ghub` brings them back.
* Tray click with the UI already open: the second launch hands over to the
  first, which asks the compositor to activate its window without an
  activation token; KWin refuses focus (window only marked as demanding
  attention). The SNI `ProvideXdgActivationToken` is not used and the token is
  not forwarded through the single-instance socket. Checked: with another
  window focused, a tray click made the agent start `ogh-ui`, which handed
  over, and the KWin focus script reported no activation of the UI (it
  reported one as soon as the other window closed).
* Slow start right after a UI closes: relaunched 0.2 s after the previous UI
  was stopped, the UI showed its first frame after 8.7 s (6.9 s before
  `platform created`, i.e. in the single-instance claim and platform set-up
  while the old process still exits); 0.4 s and later: normal. The 3.9 s
  start in the first log followed a close the same way. A build with a log
  after the single-instance claim measured it at 0 ms in 6 relaunches (0.1–1 s
  after a close, previous UI alive 2–20 s, camera panel or not), none slow:
  the lost time is in GPUI's platform set-up (Wayland / GPU), intermittent.
* Device images, once files are there: `depot::thumbnail` and
  `depot::device_views` resolve and decode the G502 thumbnail (132×256) and
  both views from `assets/ghub` (temporary test, removed).
* `ogh-ui` zombies: the agent starts the UI with `Command::spawn` and never
  waits for it; one zombie per tray opening.
* The agent, started by the UI, inherits GPU descriptors without
  `O_CLOEXEC` (`/dev/dri/renderD128`, `udmabuf`, llvmpipe memfd).
* `settings backup not written: sqlite: database table is locked` at the
  first start: no `settings.db.bak` (written at the second start).
* The agent loses `org.openghub.Focus` for good when another client takes the
  name (seen when `kwin::tests` ran on the real session bus): automatic profiles
  stop until the agent restarts. It should hold the name without
  `AllowReplacement`, or claim it back.
* Webcam preview: once, ~45 `Device or resource busy` errors in one second with
  piled-up `/webcam/.../orientation` requests (up to 1.3 s); likely the leaving
  page re-creating the preview on each frame of its fade-out
  (`camera_preview_view` is rendered by the leaving page, then dropped by
  `render`). Not reproduced by route changes with an inactive window.
* Single-instance race: the first UI acknowledges a wake before checking that
  its window still exists; a tray click while it is quitting shows nothing.
* `.SystemUIFont` missing on every start (harmless fallback).
* `autolaunch` is off by default: after a reboot no agent or tray until the UI
  is opened once (the Settings page writes the autostart entry).

On KDE Plasma the foreground application comes from KWin (native Wayland
windows included); checked against a stand-in KWin on the D-Bus session
bus (`kwin::tests::kwin_reports_the_active_window`), not yet on a real
Plasma session.
