# Waybar

Pods shows up in Waybar in one of two ways: as an icon in Waybar's `tray`
module, which needs no setup, or as battery text in a `custom/pods` module you
add yourself.

## Tray icon

The daemon publishes a StatusNotifierItem tray item with a DBusMenu menu. It
appears in the Waybar tray on Hyprland and Sway when AirPods are connected or
reporting battery levels nearby. Middle click cycles the listening mode, and
scrolling steps the Adaptive level by 5 percent while Adaptive is on.

The daemon hides the item when it finds the Omarchy widget, when GNOME Shell
reports the GNOME extension enabled, or when the Plasma widget is on a panel or
in the system tray. Set `PODS_TRAY=0` or `PODS_TRAY=1` in the daemon's
environment to turn the item off or force it on.

## Battery text module

To show the battery as text in Waybar instead, add a `custom/pods` module fed
by `pods watch`, which prints the state as one JSON line per change. Save this
filter as `~/.config/waybar/pods.jq`; it needs `jq`:

```jq
# Reads the state lines `pods watch` prints and writes one Waybar line for each.
def mode: .noise_mode as $m
  | if $m >= 0 and $m <= 3 then ["Off", "Noise Cancellation", "Transparency", "Adaptive"][$m] else empty end;
(if .is_headset then [["", .headset]] else [["L ", .left], ["R ", .right]] end
  | map(select(.[1].available == true))) as $cells
| if ($cells | length) == 0 then {text: ""} else
    ($cells | map(.[1].level) | min) as $low
    | {
        text: "\($low)%",
        percentage: $low,
        tooltip: ([([.model_name, .device_name] | map(select(. != null and . != "")) | first) // "AirPods",
                   ($cells | map("\(.[0])\(.[1].level)%") | join(" ")),
                   (if .connected then (if .supports_noise_control then mode else empty end) else "Not connected" end)]
                  | join(" · ")),
        class: ((if .connected then ["connected"] else ["away"] end)
                + (if any($cells[]; .[1].level <= 20 and .[1].charging != true) then ["low"] else [] end))
      }
  end
```

Then add the module to the Waybar configuration and style its classes. An
empty `text` hides the module, so it disappears when nothing is heard and,
through the final `echo`, while the daemon is stopped:

```json
"custom/pods": {
  "exec": "pods watch | jq --unbuffered --compact-output --from-file ~/.config/waybar/pods.jq; echo '{\"text\": \"\"}'",
  "return-type": "json",
  "escape": true,
  "restart-interval": 5,
  "format": "{text}"
}
```

```css
#custom-pods.away { opacity: 0.6; }
#custom-pods.low { color: #e05a5a; }
```
