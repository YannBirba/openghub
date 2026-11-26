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

On KDE Plasma the foreground application comes from KWin (native Wayland
windows included); checked against a stand-in KWin on the D-Bus session
bus (`kwin::tests::kwin_reports_the_active_window`), not yet on a real
Plasma session.
