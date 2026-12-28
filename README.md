# AEON

AEON is an experimental, Linux-oriented system monitoring daemon and command-line toolkit written in Rust. The repository currently builds a daemon, a CLI client, and a Guardian process from one Cargo package.

> **Status:** Experimental. The monitoring and backup code is under active development. The installer and Guardian still need additional safety and lifecycle hardening; review `install.AEON.sh` before running it on a real machine.

## Features

- Periodic monitoring for CPU, memory, swap, disk usage, and process activity.
- Experimental network connectivity probing, plus static CPU/GPU information and live GPU usage where supported.
- Local daemon communication over a Unix-domain socket.
- CLI commands for service control, CPU-threshold configuration, shell completion, and backups.
- TAR backups with Gzip, Bzip2, XZ, or no compression.

## Project layout

| Path | Purpose |
| --- | --- |
| `src/main.rs` | Main daemon entry point |
| `src/cli.rs` | `aeoncli` command-line interface |
| `src/guardian.rs` | Daemon health-check companion |
| `src/modules/monitoring.rs` | Resource and process monitoring |
| `src/modules/scan_sys.rs` | Static system information |
| `src/modules/backup.rs` | TAR archive creation and compression |
| `src/socket/` | Unix-socket communication |
| `src/port/` | Port-scanning code |
| `install.AEON.sh` | Linux system installer |
| `docs/` | Architecture and backup documentation |

See [the architecture overview](docs/architecture.md) for component boundaries and current runtime behavior.

## Requirements

- Linux
- A stable Rust toolchain with Rust 2024 edition support
- Cargo
- A working native build toolchain for dependencies that require native compilation

## Build

```bash
git clone https://github.com/dex0o0/AEON.git
cd AEON
cargo build --locked --release --bins
```

The release build produces:

- `target/release/AEON` — main daemon
- `target/release/aeoncli` — command-line client
- `target/release/aeon_guardian` — health-check companion

## CLI examples

Show available commands:

```bash
aeoncli --help
aeoncli srv --help
```

Show or control the systemd service:

```bash
aeoncli srv status
aeoncli srv start
aeoncli srv restart
aeoncli srv stop
```

Set the CPU notification threshold:

```bash
aeoncli srv cputsh 80
```

### Create a backup

```bash
aeoncli backup \
  --path ./data \
  --output ./backups \
  --compress xz \
  --level 6 \
  --exclude cache \
  --verbose
```

Supported formats are `gzip`, `bzip2`, `xz`, and `none`. See [Backup documentation](docs/backup.md) for valid levels, archive behavior, exclusions, and restore commands.

## Installation

`install.AEON.sh` is intended for Linux systems using systemd. It performs privileged system changes: it uses `sudo`, installs binaries under `/usr/bin`, creates or updates systemd units, configures a system group, and writes logrotate configuration. Inspect the script and understand its effects before running it.

```bash
chmod +x ./install.AEON.sh
./install.AEON.sh
```

For development or testing, prefer building and running binaries manually instead of installing system services. The installer is not currently documented as a reversible or non-destructive operation.

## CI and releases

GitHub Actions runs formatting checks, Clippy, tests, and a release build for pull requests targeting `master`, pushes to `master`, and version tags. Pushing a tag matching `v*` starts the release workflow, which publishes a Linux `x86_64-unknown-linux-gnu` archive containing the three binaries, README, and license, together with a SHA-256 checksum.

## Documentation

- [Architecture overview](docs/architecture.md)
- [Backup module](docs/backup.md)
- [Contributing](CONTRIBUTING.md)
- [Roadmap](ROADMAP.md)

## License

AEON is licensed under the MIT License. See [LICENSE](LICENSE).
