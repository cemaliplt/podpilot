# PodPilot

**PodPilot** — AirPods head mouse + dictation microphone for Linux, in one
application.

PodPilot is a downstream fork of [Pods](https://github.com/superultrainc/pods)
(Superwhisper's Rust daemon: battery, listening modes, ear detection and the
64 kHz PipeWire microphone) with the head-tracking features of
[MousePods](https://github.com/starman-tech/mousepods) (Matteo Gaudioso)
ported on top: head mouse, jaw/head gestures, calibration, OpenTrack/sim
joystick/game outputs, and spatial audio. A single AACP session carries both
the sensor stream (opcode `0x17`) and the microphone uplink (opcode `0x58`),
so the mouse and the microphone run at the same time.

## Name and identity

*Pilot* is the head: you steer the cursor by turning your head, and you
"talk" commands (dictation, teeth-click) to the same buds. The mascot is a
bud wearing a pilot cap, with a small "tık!" (click) tag for the teeth-click
gesture. PodPilot keeps the Omarchy bar panel's theme-following colours, but
uses its own glyph/icon and a second panel page for head-mouse settings, so
it is recognisably a different application from stock Pods.

## Scope

In scope (phased, see below): head mouse (`uinput`), the gesture engine
(teeth click/double, nod, shake, tilts, look, jaw clench), calibration
profiles, OpenTrack UDP output, sim joystick, Proton/Wine game bridge,
spatial audio (HRTF rendered through a PipeWire sink; HRTF data downloaded
at runtime, not shipped), and a simple settings page as the second page of
the Omarchy bar widget. Head-mouse settings live in their own state file,
separate from Pods' settings, so the two applications' settings never mix.

Explicitly out of scope: the Garmin watch module, silent speech, Android
headset HID tracking, the browser extension, and a standalone web UI server
(the widget page replaces it).

## Roadmap

- **Phase 0 — foundation (this branch):** fork setup, dual-upstream remotes,
  licence files and attribution (`NOTICE`), this document, and a 60-second
  soak test closing the remaining spike questions (per-service sensor rates
  and uplink payload validation on hardware).
- **Phase 1 — core:** sensor stream start/demux on the existing link loop
  (additive), `pods-motion` (SensorDataWX/RHID decode, motion engine,
  calibration profiles), `pods-gestures` (starting with teeth click),
  `uinput` output. Fake-motion fixtures in the `fake` crate so the port is
  testable without hardware. Head-mouse setting default-off; mic behaviour
  unchanged.
- **Phase 2 — outputs and settings UI:** OpenTrack UDP, sim joystick, game
  bridge; calibration flow; Omarchy widget second page (enable, sensitivity,
  teeth-click test status).
- **Phase 3 — spatial audio:** `pods-spatial` crate, PipeWire sink, runtime
  HRTF download with its MIT attribution recorded in `NOTICE`.

## Maintenance

`main` tracks upstream Pods for rebasing; PodPilot work lives on this
`podpilot` branch as additive crates/modules with small integration diffs.
MousePods is tracked as the `mousepods` remote for reference; ported files
carry per-file derivation headers (Apache-2.0, see `NOTICE`). Every phase
is reviewed for licence cleanliness before merging: no AGPL code or
dependencies, every new third-party component recorded in `NOTICE` first.

## Licensing rules for ported code

These rules are gates, not guidance: ported code does not merge without them.

- Every Rust file containing code derived from MousePods starts with:

  ```rust
  // Licensed under the Apache License, Version 2.0 (the "License");
  // you may not use this file except in compliance with the License.
  // Derived from MousePods (https://github.com/starman-tech/mousepods)
  // Copyright 2026 Matteo Gaudioso (starman-tech)
  // Changes to the original Python implementation: Rust port for PodPilot.
  ```

- Every reused MousePods documentation file, finding, or capture (CC BY 4.0)
  carries its attribution with the material itself — an inline header where
  the format allows comments, otherwise an entry in the fixtures manifest
  next to the files (creator, copyright notice, licence reference, warranty
  disclaimer, source URI, and a "changes made" note). The canonical
  manifest location is `crates/fake/fixtures/ATTRIBUTION.md`.
- New third-party components are recorded in `NOTICE` before their phase
  merges. No AGPL code or dependencies, ever (see scope exclusions above).
- Dependency licences are checked with `cargo deny check` whenever
  dependencies change; the allow-list in `deny.toml` must not grow an
  AGPL entry.

## Licences

Pods parts: MIT (see `LICENSE`). MousePods-derived parts: Apache-2.0
(see `LICENSE-APACHE-2.0`); MousePods documentation/findings/captures:
CC BY 4.0 (see `LICENSE-CC-BY-4.0.txt`). Full attribution: `NOTICE`.
