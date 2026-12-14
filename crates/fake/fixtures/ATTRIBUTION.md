# Fixture attribution

Every capture under this directory is listed here before it is used.
Entries give creator, copyright, licence, source URI, and the changes
made when the fixture was prepared.

## `cma_walk_marche_excerpt.json`

- Creator: Matteo Gaudioso (starman-tech)
- Copyright: 2026 Matteo Gaudioso (starman-tech)
- Licence: Creative Commons Attribution 4.0 International (CC BY 4.0);
  see `LICENSE-CC-BY-4.0.txt` in the repository root
- Source: https://github.com/starman-tech/mousepods
  (`captures/cma_walk.json`, AirPods 3 RemoteHID frames, `marche` phase)
- Changes: excerpted the first 400 rows of the `marche` (walking) phase
  and re-serialized them compactly. Row format unchanged:
  `[arrival_s, phase, frame_hex]`.
- Warranty disclaimer: the material is provided under CC BY 4.0 as is,
  without warranties of any kind.
- Use: walking false-positive regression for the teeth click detector
  (the `marche` phase carries no deliberate teeth clicks).

## `labo_mots_excerpt.json`

- Creator: Cem Ali Polat (cemaliplt), recorded on his own AirPods Pro 2
  (USB-C) with MousePods lab mode on 2026-12-14
- Copyright: 2026 Cem Ali Polat
- Licence: the recorder's own material, kept in this repository as a
  project test fixture (no third-party rights in the recording)
- Source: local recording `labo_mots_20261214_010624.json` (SensorDataWX
  frames, phases `pause`, `mot_non`, `mot_clic`)
- Changes: excerpted one contiguous passage (pause, spoken word, pause,
  spoken word, pause) and re-serialized it compactly. Row format
  unchanged: `[arrival_s, phase, frame_hex]`. No device identifiers are
  present in the frames.
- Use: speech and rest false-positive regression for the teeth click
  detector on the real Pro 2 SensorDataWX path. The phases are spoken
  words and pauses, not deliberate teeth clicks.
