# PodPilot

<p align="center"><b>AirPods head mouse, gestures and dictation microphone for Linux.</b></p>

PodPilot is a downstream fork of [Pods](https://github.com/superultrainc/pods)
(SuperUltra, Inc., Rust) with the head-tracking features of
[MousePods](https://github.com/starman-tech/mousepods) (Matteo Gaudioso)
ported to Rust on top of it. Scope, status and roadmap:
[PODPILOT.md](PODPILOT.md). Licences and attribution: [NOTICE](NOTICE).

PodPilot keeps the whole Pods feature set (per-bud and case battery,
listening modes, ear detection, auto connect, and the 64 kHz PipeWire
microphone that leaves A2DP playback alone) and adds, in the same daemon
and the same AACP link:

- **Head mouse.** Turning your head moves the cursor, through a virtual
  pointer (`uinput`). The sensor stream and the microphone uplink share the
  one link, and the head mouse pauses while the microphone is on by default
  (`pause_mouse_when_mic`), so dictation never fights the cursor.
- **Gestures.** Teeth click and double teeth click act as left and right
  clicks. Nod, shake, tilt left, tilt right, look up and look down are
  detected too and can be mapped to `left_click`, `right_click` or `none`
  in the config; they default to `none`.
- **Battery health.** An estimate for each bud, drawn from how fast it
  drains while you listen. It needs one listen of at least an hour that
  uses 10 percent or more, and it is approximate.
- **OpenTrack output.** Head poses over UDP (default `127.0.0.1:4242`,
  120 Hz) for flight and driving simulators, from the same calibrated
  sensor stream.
- **Calibration profiles.** `pods-motion` derives a per-user profile (axis
  signs and lateral axis) from calibration movements; a built-in default
  profile is used until one is set in the config.
- **Omarchy panels.** A source install puts head mouse controls (enable,
  sensitivity, pause during dictation, teeth click and sample counts) in
  the panel, and `plugins/cemali.podpilot` is a standalone PodPilot bar
  widget with its own icon and pages, which also shows battery health.

Not in this build yet: spatial audio, a sim joystick output and the
Proton/Wine game bridge. They are the later phases in
[PODPILOT.md](PODPILOT.md).

## Install PodPilot

PodPilot has no releases yet, so install it from source:

```sh
git clone https://github.com/cemaliplt/podpilot.git
cd podpilot
./setup --from-source
```

`--from-source` builds with the pinned Rust toolchain and installs the
daemon as the `podsd.service` user unit, as upstream does. Build
prerequisites are listed in [CONTRIBUTING.md](CONTRIBUTING.md) under
"Build and test"; runtime requirements are summarised under
[Requirements](#requirements) below.

> There is no PodPilot download yet. The upstream `curl` installer
> installs upstream Pods without the head mouse, so use the source
> install above for PodPilot.

On Omarchy, the installer stops if the stock `pods` package is installed,
because both provide `podsd.service`. Remove it first with
`omarchy pkg drop pods`.

To use the standalone Omarchy widget instead of the panel from the source
install, link `plugins/cemali.podpilot` into
`~/.config/omarchy/plugins/cemali.podpilot`.

## Let the head mouse move the cursor

The head mouse writes to `/dev/uinput`, which only root can open on many
systems, and the installer does not change that. This udev rule gives the
user logged in at the machine access:

```sh
echo 'KERNEL=="uinput", SUBSYSTEM=="misc", TAG+="uaccess", OPTIONS+="static_node=uinput"' |
  sudo tee /etc/udev/rules.d/60-podpilot-uinput.rules
sudo udevadm control --reload
sudo udevadm trigger /dev/uinput
```

Keep the number below 73: systemd grants the access in
`73-seat-late.rules`, so a rule that sorts after it has no effect. Any
program you run can then create a virtual keyboard or mouse. The rest of
PodPilot works without this rule.

## Head mouse config

The head mouse is off by default. The daemon reads `headmouse.json` from
the same state directory as its `status.json`
(`~/.local/state/pods` unless `XDG_STATE_HOME` is set), checks it every
second while the AirPods are connected, and writes `headmouse-status.json`
next to it (`started`, `samples`, `clicks`, `moves_px`). The Omarchy
panels write the file for you: enable, sensitivity (25 to 300 percent;
100 percent is 1.0 in the file) and pause during dictation.

Minimal config by hand:

```json
{
  "enabled": true,
  "pause_mouse_when_mic": true,
  "mouse": { "sensitivity_x": 1.0, "sensitivity_y": 1.0 },
  "gesture_actions": { "nod": "left_click", "shake": "none" },
  "opentrack": { "enabled": true, "host": "127.0.0.1", "port": 4242 }
}
```

Gesture names are `teeth_click`, `teeth_double`, `nod`, `shake`,
`tilt_left`, `tilt_right`, `look_up` and `look_down`.

## The Pods base

PodPilot inherits the Pods daemon and surfaces: per-bud and case battery
with charging state, Off/Transparency/Adaptive/Noise Cancellation with the
Adaptive noise slider, Conversation Awareness, One-Bud ANC, ear detection
with MPRIS pause and resume, auto connect, battery and connection
notifications, and the 64 kHz PipeWire microphone that never switches playback
to a headset profile. One daemon, `podsd.service`, serves every desktop:
the Omarchy bar panel, GNOME Shell 46 to 51, KDE Plasma 6, and
StatusNotifierItem trays such as Waybar. On NixOS, use the flake and
Home Manager module in [docs/nix.md](docs/nix.md).

Full inherited documentation lives in the
[upstream Pods README](https://github.com/superultrainc/pods) (distro and
installer notes, desktop setup) and in this repository:
[D-Bus API](docs/dbus-api.md), [local socket protocol](docs/protocol-1.md),
[Waybar recipe](docs/waybar.md) and
[hardware tests](docs/hardware-tests.md).

Set `Experimental = true` under `[General]` in `/etc/bluetooth/main.conf`
and restart Bluetooth to enable case battery, lid and ear state while the
AirPods are away, plus auto connect. It needs an adapter that can monitor
advertisements; see the
[BlueZ notes upstream](https://github.com/superultrainc/pods#bluez-experimental-features).

## Requirements

- x86-64 or ARM64 Linux with a systemd user session, BlueZ, and PipeWire
  with PulseAudio compatibility. The source installer adds the PipeWire
  and BlueZ packages on the distros it supports, except on NixOS, where
  your system configuration provides them.
- Build tools from [CONTRIBUTING.md](CONTRIBUTING.md) ("Build and test")
  if you build from source.

## Desktops and CLI

```sh
pods status
pods watch
pods set noise anc
pods-ctl status
busctl --user introspect com.superwhisper.Pods /com/superwhisper/Pods com.superwhisper.Pods1
```

`pods status` prints the whole state as one line of JSON, and `pods watch`
prints it again on every change. `pods-ctl` is kept as a link to `pods` so
older scripts still work. The session bus name is `com.superwhisper.Pods`,
the object path is `/com/superwhisper/Pods`, and the interface is
`com.superwhisper.Pods1`. See the [D-Bus API](docs/dbus-api.md) and the
[local socket protocol](docs/protocol-1.md) for integration details.

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) before you open a pull request, and
report security issues as [SECURITY.md](SECURITY.md) describes.

## Credits and licences

PodPilot is built on Pods by SuperUltra, Inc., under the
[MIT License](LICENSE). Its head-tracking features are ported from
MousePods by Matteo Gaudioso: source code under
[Apache-2.0](LICENSE-APACHE-2.0), documentation and captures under
[CC BY 4.0](LICENSE-CC-BY-4.0.txt). Full attribution: [NOTICE](NOTICE).

Pods credits Kavish Devar and [LibrePods](https://github.com/librepods-org/librepods)
for the AirPods protocol work. The three product outlines in
`AirPodsIcon.qml`, `packaging/icons/pods-{buds,pro,max}-symbolic.svg`, and
their rasterized tray bitmaps in
`crates/daemon/src/daemon/tray/{buds,pro,max}.argb` come from
[Apple's AirPods page](https://www.apple.com/airpods/). Apple, AirPods and
AirPods Max are Apple Inc. trademarks. Apple does not sponsor or endorse
Pods or PodPilot. The MIT license excludes Apple's outlines.
