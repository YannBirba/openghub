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

Detected through X11 (`_NET_ACTIVE_WINDOW`), which also covers XWayland
windows. Native Wayland windows are not reported (no portable protocol):
the active profile then stays on the default one.

## Uninstall

```sh
./install-linux.sh --uninstall  # keeps ~/.local/share/OpenGHUB
sudo rm /etc/udev/rules.d/70-open-g-hub.rules   # if installed
```

## Checked

On WSL2 (WSLg, Wayland, software rendering): packaged, installed in a
temporary home, the UI started the agent next to it, the agent created its
settings, first frame in 167 ms, empty-state screen shown (no Logitech
device visible in WSL); with a simulated G502 the device page, DPI levels
and selectors render as on Windows. Not checked on a real Linux machine with
a Logitech device (udev rule, hidraw, uinput) or webcam (V4L2: built and
unit-tested, ioctl numbers checked, not run against a camera).
