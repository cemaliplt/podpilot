# Interface labels

The Omarchy panel, the GNOME extension, the KDE Plasma widget and the desktop
tray say the same thing in the same words. This table is the contract:
`tests/ui_labels.test.js` reads it and checks every surface against it, so a
label changes here first.

Each surface keeps the shared labels below in one file rather than spelling
them as literals elsewhere; surface-only settings pages, such as Plasma's
poll-interval configuration, keep their own labels:

| Surface | Source of its words |
|---|---|
| Omarchy | `Model.js` |
| GNOME | `packaging/gnome-extension/pods@superwhisper.com/shared.js` |
| Plasma | `Model.js` (staged into the widget) |
| Tray | `crates/daemon/src/daemon/tray/labels.rs` |

A surface column reads `yes` when that surface shows the label as written,
`lower` when it shows it in lower case after a comma (the tray's battery rows
read `Left 65%, in ear`), and `no` when it never shows it.

Casing rules the table does not repeat:

- Labels are sentence case, except the product names Conversation Awareness,
  One-Bud ANC and Noise Cancellation, which keep Apple's capitals.
- The Omarchy panel draws section titles and its header status in capitals,
  as every stock Omarchy panel does. The words are the same.
- The tray marks one letter of a menu row as its keyboard mnemonic. The words
  are the same.

## Labels

| Key | Label | Omarchy | GNOME | Plasma | Tray |
|---|---|---|---|---|---|
| `mode.off` | Off | yes | yes | yes | yes |
| `mode.transparency` | Transparency | yes | yes | yes | yes |
| `mode.adaptive` | Adaptive | yes | yes | yes | yes |
| `mode.anc` | Noise Cancellation | yes | yes | yes | yes |
| `section.battery` | Battery | yes | yes | yes | no |
| `battery.health` | Battery health | yes | no | no | no |
| `section.mode` | Listening mode | yes | yes | yes | no |
| `adaptive.title` | Adaptive noise | yes | yes | yes | yes |
| `switch.ca` | Conversation Awareness | yes | yes | yes | yes |
| `switch.ca.caption` | Lower the volume when you start talking | yes | yes | yes | no |
| `switch.onebud` | One-Bud ANC | yes | yes | yes | yes |
| `switch.onebud.caption` | Keep noise cancellation on with one pod in | yes | yes | yes | no |
| `ear.title` | Ear detection | yes | yes | yes | yes |
| `ear.buds.one` | Pause when one is out | yes | yes | yes | yes |
| `ear.buds.both` | Pause when both are out | yes | yes | yes | yes |
| `ear.buds.off` | Never pause | yes | yes | yes | yes |
| `ear.headset.pause` | Pause when removed | yes | yes | yes | yes |
| `ear.headset.off` | Never pause | yes | yes | yes | yes |
| `battery.left` | Left | yes | yes | yes | yes |
| `battery.right` | Right | yes | yes | yes | yes |
| `battery.case` | Case | yes | yes | yes | yes |
| `battery.headphones` | Headphones | yes | yes | yes | yes |
| `meta.in-ear` | In ear | yes | yes | yes | lower |
| `meta.charging` | Charging | yes | yes | yes | lower |
| `meta.open` | Open | yes | yes | yes | lower |
| `meta.closed` | Closed | yes | yes | yes | lower |
| `status.connected` | Connected | no | yes | yes | no |
| `status.not-connected` | Not connected | yes | yes | yes | yes |
| `status.not-changed` | Not changed | no | yes | no | no |
| `status.daemon-down` | Pods is not running | yes | yes | yes | no |
| `status.guidance` | Run systemctl --user start podsd to see your AirPods. | yes | yes | yes | no |

## Ear detection on a headset

AirPods Max come off whole, so the daemon's two pause settings behave the same
on them (`crates/core/src/policy/ear.rs`). A headset shows two choices:
`Pause when removed`, which is checked for either pause setting and sets
`one`, and `Never pause`, which sets `off`. Buds show all three.
