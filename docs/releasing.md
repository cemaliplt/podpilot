# Releasing PodPilot

PodPilot has no releases yet. This document records what a first release
needs before a `v*` tag can publish anything, because the release
machinery in this repository is inherited from Pods and is not set up for
this fork.

## Current state

- `.github/workflows/release.yml` is the Pods release workflow. Its push
  trigger still lists `main`, a branch this fork no longer has, and its
  publish job refuses to sign a tag whose commit is not reachable from
  `origin/main`. It will not publish a PodPilot tag as it stands.
- There is no PodPilot signing key. There is no `release` environment and
  no `PODS_MINISIGN_KEY` secret in this repository, and
  `packaging/pods-release.pub` still holds the upstream Pods public key.
- PodPilot is not published to Omarchy's package repository, so there is
  no Omarchy package watch following PodPilot tags.

Do not push a `v*` tag expecting a release until the setup below is done.

## Setup before the first release

1. Update `.github/workflows/release.yml` for this fork: push trigger on
   `podpilot` instead of `main`, and the publish ancestry check against
   `origin/podpilot` instead of `origin/main`.
2. Make a minisign key pair that belongs to PodPilot alone, on your own
   machine, in a new folder under `/tmp`, so the secret half cannot be
   committed by mistake. Replace `packaging/pods-release.pub` with the
   new public key and commit it through a normal pull request.
   `packaging/verify-release.sh` checks signatures against this file, so
   until it is replaced, verification trusts the upstream Pods key.
3. In this repository's settings, create an environment named `release`
   allowing only `v*` tags, add a tag ruleset for `v*` restricting tag
   creation, updates and deletion to the repository admins and the
   release maintainer, and set its enforcement to Active.
4. Store the secret half as the environment secret `PODS_MINISIGN_KEY`
   in this repository, read from the key file so it never appears on a
   command line:

   ```sh
   gh secret set PODS_MINISIGN_KEY --env release --repo cemaliplt/podpilot < "$key_dir/pods-release.key"
   ```

5. Keep one offline copy of the secret key in a password manager, then
   delete the working copy. Never commit the secret half, never paste it
   into a command line and never share it.

## Cutting a release

1. The version in `crates/daemon/Cargo.toml` is the one to release (`pods
   --version` prints it, for example `pods 1.0.0`), merged to `podpilot`
   with CI green on that commit.
2. Run the pre-tag checks that still apply (recorded upstream history has
   the full recipe and mixed-version check lists; both need real hardware
   and an Omarchy desktop, and the recipe check also needs a checkout of
   Omarchy's package repository).
3. Tag the proved commit and push the tag to this repository:

   ```sh
   git tag v1.0.0 <commit-on-podpilot>
   git push origin refs/tags/v1.0.0
   ```

   The tag must be `v` followed by the binary version, or the build job
   fails. The hyphen form marks a prerelease.

4. After `build` and `prove` pass, `publish` signs both architecture
   archives with `PODS_MINISIGN_KEY`, verifies them against
   `packaging/pods-release.pub`, attests them and publishes the GitHub
   release in this repository. Check a published release by hand from the
   checkout root:

   ```sh
   gh release download v1.0.0 --repo cemaliplt/podpilot --dir release-check
   cd release-check
   sha256sum --check --strict pods-linux-x86_64-1.0.0.tar.zst.sha256
   minisign -Vm pods-linux-x86_64-1.0.0.tar.zst -p ../packaging/pods-release.pub
   ```

## Pull a bad release

Inside the first hours, before anyone installs it, take the release out
of sight with one of these, not both:

```sh
gh release edit v1.0.1 --repo cemaliplt/podpilot --prerelease
```

or delete it:

```sh
gh release delete v1.0.1 --repo cemaliplt/podpilot
```

Then ship the fix as a new version. A prerelease also drops out of
`releases/latest`.

## Omarchy package

PodPilot has no package in `omacom/omarchy-pkgs`. The recipe machinery
inherited from Pods lives in
[packaging/omarchy/pods/README.md](../packaging/omarchy/pods/README.md);
it only becomes relevant if a PodPilot package is ever submitted, and it
must not be submitted as it stands.
