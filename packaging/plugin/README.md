# AirPods bar widget

The `superwhisper.pods` bar widget for the Omarchy shell. It shows what the
Pods daemon, `podsd.service`, reports about the connected AirPods, and sends
your changes back through the `pods` client.

## Features

- A bar mark in the shape of the connected AirPods: buds, Pro buds or
  headphones. It turns the theme's urgent colour when a bud or the headphones
  are at 20 percent or below and not charging.
- The mark hides when no AirPods are connected and no battery reading is coming
  in. Its tooltip names the device, the levels and the listening mode.
- Optionally, on a horizontal bar, the lower bud's or the headphones' battery
  percentage beside the mark.
- Left click opens or closes the panel. Right click steps to the next listening mode.
- The panel shows the battery of each bud and the case, with the lid state, or
  of the headphones. Below that come the listening modes this model has, the
  Adaptive noise slider, Conversation Awareness, One-Bud ANC and ear detection.
- A head mouse section (PodPilot): enable the head mouse, set its
  sensitivity, choose whether it pauses during dictation, and read the
  teeth click and sensor sample counts from `headmouse-status.json`. It is
  off by default, and moving the cursor needs access to `/dev/uinput`; see
  the [README](https://github.com/cemaliplt/podpilot#let-the-head-mouse-move-the-cursor).
- Shell IPC target `pods`: `open` or `show`, `close` or `hide`, `toggle`,
  `refresh`, `noise` (the next listening mode) and `status` (the current one).

## Keys

| Key | Action |
| --- | --- |
| `j`/`k` or Up and Down | Move between rows |
| `h`/`l` or Left and Right on Adaptive noise | Change the level in steps of 5 percent |
| Enter or Space | Choose a listening mode or ear detection choice, turn a switch on or off, or open and close Ear detection |
| Esc | Close the panel |
| Tab | Move to the neighbouring panel |
| `r` | Read the daemon's status again |
| `o`, `t`, `n`, `a` | Off, Transparency, Noise Cancellation, Adaptive, where the model has them |
| `c` | Turn Conversation Awareness on or off, where the model has it |
| `b` | Turn One-Bud ANC on or off, where the model has it |
| `e` | Step through the ear detection choices |

`o`, `t`, `n`, `a`, `c`, `b` and `e` need connected AirPods.

## Settings

```sh
omarchy bar set superwhisper.pods hideWhenDisconnected false --json
omarchy bar set superwhisper.pods showBatteryPercent true --json
```

`ctlPath` names the `pods-ctl` program for a daemon older than this widget.
Leave it empty to find `pods-ctl` on `PATH`.

## Requirements

- The Omarchy shell.
- `podsd.service` running. The widget reads the status file it writes,
  `$XDG_STATE_HOME/pods/status.json`, or `~/.local/state/pods/status.json`
  when `XDG_STATE_HOME` is not set.
- The `pods` client on `PATH`, which the Pods installers and the `pods`
  package put there.
