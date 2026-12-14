#!/usr/bin/env python3
"""Writes the head mouse toggle and sensitivity into headmouse.json, preserving other keys."""
import json
import os
import sys


def main(argv):
    if len(argv) not in (4, 5):
        print("usage: headmouse-config.py <config.json> <0|1> <sensitivity> [pause_when_mic]", file=sys.stderr)
        return 2
    path = argv[1]
    enabled = argv[2] == "1"
    try:
        sensitivity = float(argv[3])
    except ValueError:
        print("headmouse-config: sensitivity is not a number", file=sys.stderr)
        return 2
    if not 0.1 <= sensitivity <= 4.0:
        print("headmouse-config: sensitivity out of range", file=sys.stderr)
        return 2
    config = {}
    try:
        with open(path) as handle:
            loaded = json.load(handle)
        if isinstance(loaded, dict):
            config = loaded
    except (OSError, ValueError):
        config = {}
    config["enabled"] = enabled
    if len(argv) == 5:
        config["pause_mouse_when_mic"] = argv[4] == "1"
    mouse = config.get("mouse")
    if not isinstance(mouse, dict):
        mouse = {}
    mouse["sensitivity_x"] = sensitivity
    mouse["sensitivity_y"] = sensitivity
    config["mouse"] = mouse
    os.makedirs(os.path.dirname(path) or ".", exist_ok=True)
    tmp = path + ".tmp"
    with open(tmp, "w") as handle:
        json.dump(config, handle, indent=2)
        handle.write("\n")
    os.replace(tmp, path)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
