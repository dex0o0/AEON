# Release and installation guide

## Supported release package

The GitHub release workflow currently publishes a Linux x86-64 GNU bundle. It contains:

- The `AEON` daemon, `aeoncli`, and `aeon_guardian` executables under `bin/`.
- The executable `install.AEON.sh` installer.
- The README, MIT license, contributing guide, roadmap, and architecture, IPC, metrics, backup, and release documentation.
- `BUILD-INFO.txt`, containing the version tag, source commit, and target triple.
- A detached SHA-256 checksum file alongside the archive.

The installer detects the bundled executables and installs them directly. A Rust toolchain is not required when using the release bundle. Installing from a source checkout continues to build the binaries with Cargo.

## Install a release

Download the `.tar.gz` archive and its matching `.sha256` file from the [AEON Releases page](https://github.com/dex0o0/AEON/releases).

Verify the archive before extracting it:

```bash
sha256sum -c aeon-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz.sha256
tar -xzf aeon-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz
cd aeon-vX.Y.Z-x86_64-unknown-linux-gnu
./install.AEON.sh
```

Run the installer as the regular user that should own the daemon. Do not invoke it with `sudo`; it requests elevation only for the system-level operations it needs. Preview the operations first with:

```bash
./install.AEON.sh --dry-run
```

The installer enables and restarts `AEON.service` and `aeon_guardian.service`. AEON runs as the invoking user; Guardian runs as root so it can request a restart of the specific daemon unit. Review the architecture documentation and systemd unit behavior before installing on a production machine.

## Upgrade

Download and verify the newer release bundle, extract it, and run its installer as the same regular user:

```bash
./install.AEON.sh --dry-run
./install.AEON.sh
```

The installer replaces the installed binaries and unit files, reloads systemd, and restarts both services. The user configuration under `~/.config/AEON` is not removed.

## Roll back

To roll back, download the previous release bundle, verify its checksum, extract it, and run that version's installer. It reinstalls the previous binaries and service definitions. Check the previous release notes for compatibility considerations before rolling back across a release that changes the IPC protocol or configuration format.

## Uninstall

Use the installer from any extracted AEON release bundle:

```bash
./install.AEON.sh --uninstall --dry-run
./install.AEON.sh --uninstall
```

Uninstallation stops and disables Guardian before AEON, removes the three installed binaries and the two systemd unit files, and reloads systemd. It deliberately preserves `~/.config/AEON` and the `aeon` group. Review those separately before removing them manually.

## Maintainer release checklist

1. Update the package version in `Cargo.toml` and commit the change to `master`.
2. Confirm the Rust CI workflow is green on the exact commit to be released.
3. Create and push an annotated version tag that matches the Cargo package version, for example `v0.1.25`.
4. Confirm the Release workflow succeeds and publishes one archive plus its SHA-256 checksum.
5. Download the published assets, verify the checksum, extract the archive, and install it on a clean supported Linux environment before describing the release as production-ready.

The CLI version is derived from Cargo package metadata and has a unit test to prevent it from drifting from the package version. The tag-based release workflow also rejects a tag that does not exactly match the version in `Cargo.toml`.
