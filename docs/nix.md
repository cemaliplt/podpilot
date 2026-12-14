# NixOS and Home Manager

The flake in this repository builds PodPilot (package name `pods`) for
`x86_64-linux` and `aarch64-linux`. Try the package without installing it:

```sh
nix run github:cemaliplt/podpilot -- --version
```

The flake also provides an overlay with `pkgs.pods`.

## Home Manager

Add the flake input and import its Home Manager module into your user
configuration.

```nix
# flake.nix inputs
inputs.pods.url = "github:cemaliplt/podpilot";

# Home Manager configuration with inputs passed as a special argument
imports = [ inputs.pods.homeManagerModules.default ];
services.pods.enable = true;
```

The module installs both CLI names and the hardened user service. Enable BlueZ
and PipeWire with PulseAudio compatibility in the system configuration.

## Desktop surfaces

The desktop surfaces are separate options, set alongside
`services.pods.enable`:

| Desktop | Option | After switching |
|---|---|---|
| GNOME Shell | `services.pods.gnomeExtension.enable = true;` | Enable the extension in GNOME after logging in. |
| KDE Plasma 6 | `services.pods.plasmaWidget.enable = true;` | Add Pods to a panel from Add Widgets, or show it in the System Tray settings. |

The module options are defined in
[`packaging/nix/home-manager.nix`](../packaging/nix/home-manager.nix) and the
package in [`packaging/nix/package.nix`](../packaging/nix/package.nix).
