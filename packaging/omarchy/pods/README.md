# The Omarchy recipe for Pods

> Inherited from Pods. PodPilot does not publish a `pods` package to
> Omarchy's package repository and has no releases for the recipe watch to
> follow. This folder stays as recipe machinery for a possible future
> submission; do not submit it as it stands. See
> [docs/releasing.md](../../../docs/releasing.md).

This folder is the recipe Pods submits to Omarchy's package repository as `pkgbuilds/pods/`. With it
published, `omarchy pkg add pods` installs the daemon, the `pods` and `pods-ctl` commands and the bar
widget, and later versions arrive with `omarchy update`.

| File | What it does |
|---|---|
| `PKGBUILD` | Downloads the signed release archive, checks its signature against `pods-release.pub` and its `VERSION`, and installs the files below. |
| `.omarchy/package.json` | Omarchy's metadata: the fast ring, a 24 hour hold, and a watch on this repository's stable `vX.Y.Z` releases. The watch rewrites `pkgver` and the checksums. |
| `90-pods-user-setup.hook` | A pacman hook that runs `package-user-setup` after an install or an upgrade of `pods`. |
| `package-user-setup` | Runs as root. For every logged-in user it restarts a running daemon onto the new binary and starts `pods-setup.service`. It does nothing in a chroot or an image build, and it exits 0 even when one user's session fails. |
| `test.sh` | Runs `package-user-setup` against stub `systemctl`, `systemd-detect-virt` and `systemd-notify`. Omarchy's self-test runner finds it by its name. |

The per-user script and both systemd units come from the release archive (`package/` in the bundle),
not from this folder, so a fix to them ships with the next Pods tag.

## Installed files

| Path | From |
|---|---|
| `/usr/bin/pods`, `/usr/bin/pods-ctl` | `bin/pods`, and a link to it |
| `/usr/lib/systemd/user/podsd.service`, `pods-setup.service` | `package/` in the bundle |
| `/usr/lib/systemd/user/graphical-session.target.wants/pods-setup.service` | a link, so the setup runs at each login |
| `/usr/share/pods/setup-user`, `/usr/share/pods/plugin/` | `package/setup-user` and `plugin/` in the bundle |
| `/usr/share/icons/hicolor/scalable/status/pods-*-symbolic.svg` | `icons/` in the bundle |
| `/usr/share/licenses/pods/`, `/usr/share/doc/pods/README.md` | `licenses/` and `README.md` in the bundle |
| `/usr/share/libalpm/hooks/90-pods-user-setup.hook`, `/usr/lib/pods/package-user-setup` | this folder |

## Check before a tag

`packaging/ci/omarchy-recipe-check.sh` builds this recipe against a local x86_64 bundle and checks the
package on Omarchy's stable, rc and edge channels. It needs rootless podman, network access and a
checkout of Omarchy's package repository:

```bash
packaging/ci/omarchy-recipe-check.sh dist/pods-linux-x86_64-<version>.tar.zst ../omarchy-pkgs
```

It makes a throwaway signing key inside its container, so it needs no release key. It first shows
that an archive changed after signing and an archive signed by another key both stop in `prepare()`,
then builds the package, then installs it on each channel and runs Omarchy's own inspector,
`ldd -r /usr/bin/pods`, `pods --version` and a check that `pods-ctl` links to `pods`. CI does not run
it, because it needs podman and Omarchy's mirrors.

## Submitting to Omarchy

The recipe folder carries no checksums and no public key. The checksums depend on the first public
release, and the public key is tracked at `packaging/pods-release.pub`. In a branch of Omarchy's
package repository, after the first stable release is public:

1. Copy this folder to `pkgbuilds/pods/`, leaving out this README.
2. Copy `packaging/pods-release.pub` from this repository beside the PKGBUILD.
3. Run `updpkgsums` (from `pacman-contrib`) in `pkgbuilds/pods/`. It writes `sha256sums`,
   `sha256sums_x86_64` and `sha256sums_aarch64` from the release assets. Never write `SKIP`.
4. Run `bin/release-owners pods` and commit the line it adds to `release/owners.json`.
5. Run `tests/pinned-sources.sh`, `python tests/recipe-hygiene.py` and `bash pkgbuilds/pods/test.sh`.

## Removal

`omarchy pkg drop pods` removes the package's system files. A daemon that is running keeps running
from the removed binary until the session ends. Stop it, before or after the drop.

```bash
systemctl --user stop podsd.service
```

If per-user setup created a widget link or enabled the packaged daemon, use this Bash snippet to
remove those links once their targets are gone. It removes the setup marker before the enable link,
so a later install enables the daemon again. If a removal fails, fix the cause and run the snippet
again.

```bash
plugin_link="$HOME/.config/omarchy/plugins/superwhisper.pods"
unit_link="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/graphical-session.target.wants/podsd.service"
setup_done="${XDG_CONFIG_HOME:-$HOME/.config}/pods/package-setup.done"

if [[ -L $plugin_link && ! -e $plugin_link && $(readlink -- "$plugin_link") == /usr/share/pods/plugin ]]; then
    unlink -- "$plugin_link"
fi
if [[ -L $unit_link && ! -e $unit_link && $(readlink -- "$unit_link") == /usr/lib/systemd/user/podsd.service ]]; then
    rm -f -- "$setup_done" && unlink -- "$unit_link"
fi
```
