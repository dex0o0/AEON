# AEON

AEON is an experimental, Linux-oriented system monitoring daemon and command-line toolkit written in Rust. The repository currently builds a daemon, a CLI client, and a Guardian process from one Cargo package.

> **Status:** Experimental. The monitoring and backup code is under active development. The installer uses `sudo` for system changes and installs Guardian as a privileged systemd service; review `install.AEON.sh` and [the architecture notes](docs/architecture.md) before installing.

## Features

- Periodic monitoring for CPU, memory, swap, disk usage, and process activity.
- Network reachability probing against two independent public IP endpoints, with bounded `ping` execution, debounced connectivity transitions, and desktop notifications; static CPU/GPU information and live GPU usage where supported.
- Local daemon communication over a newline-framed Unix-domain socket with bounded frames and strict command validation.
- Graceful `SIGINT`/`SIGTERM` shutdown, supervised background tasks, and bounded cleanup of active IPC clients.
- CLI commands for service control, live monitoring snapshots, CPU-threshold configuration, shell completion, and backups.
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
| `tests/` | Rust unit tests (`tests/unit/`) and shell integration checks |
| `docs/` | Architecture and backup documentation |

See [the architecture overview](docs/architecture.md) for component boundaries and current runtime behavior.

## Requirements

- Linux with systemd (the prebuilt release targets `x86_64-unknown-linux-gnu`)
- sudo access for system installation
- For source builds: a stable Rust toolchain with Rust 2024 edition support, Cargo, and a working native build toolchain for dependencies that require native compilation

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
aeoncli srv status --json
aeoncli srv start
aeoncli srv restart
aeoncli srv stop
```

Use `aeoncli srv status --json` for stable JSON service state. The output includes `schema_version`, unit load/active/sub states, enablement state, main PID, process exit status, and systemd result; unavailable properties are `null`. The original `aeoncli srv status` output remains unchanged.

Read live monitoring data as JSON:

```bash
aeoncli monitor status
aeoncli monitor cpu
aeoncli monitor gpu
aeoncli monitor disk
```

The complete status snapshot includes CPU, GPU, disk, RAM, and swap metrics. RAM and swap values include total and used bytes plus a usage percentage.

Set the CPU notification threshold (valid range: 1-100 percent):

```bash
aeoncli srv cputsh 80
```

The daemon validates `~/.config/AEON/config.json` at startup. A malformed JSON file or a `cputsh` value outside the 1-100 range produces an actionable error instead of silently reverting to the default. If `cputsh` is omitted or set to `null`, AEON uses 80 percent.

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

`install.AEON.sh` targets Linux systems using systemd. Run it as the regular account that should own the daemon; **do not run it with `sudo`**. It builds from the script's own directory, then uses `sudo` to install binaries, create the `aeon` group, and write and enable the systemd units. AEON runs as that regular user, while Guardian runs as root so it can restart only `AEON.service` through systemd. Logs are collected by journald.

The installer configures a systemd-managed runtime directory at `/run/aeon`; the daemon socket is `/run/aeon/AEON.sock`, restricted to the service user and `aeon` group. The daemon and Guardian share the configured path through `AEON_SOCKET_PATH`. For manual runs, AEON uses `$XDG_RUNTIME_DIR/aeon/AEON.sock` when available, creating the missing parent directory with mode `0700`. An explicit `AEON_SOCKET_PATH` always takes precedence.

The daemon handles `SIGINT` and `SIGTERM` by stopping its monitoring loops, ceasing to accept new IPC connections, and allowing active IPC clients and background tasks a bounded period to finish. An unexpected exit or panic in a supervised daemon task is reported and causes a non-zero daemon exit, allowing systemd's restart policy to take effect.

```bash
chmod +x ./install.AEON.sh
./install.AEON.sh
```

The installer enables and restarts both services. When run from a source checkout, it builds the three binaries with Cargo. When run from a GitHub release bundle, it detects the bundled executables under `bin/` and installs them directly, so Rust and Cargo are not required. Preview the planned installation without changing system state:

```bash
./install.AEON.sh --dry-run
```

Remove the installed binaries and systemd units with:

```bash
./install.AEON.sh --uninstall
```

Use `--uninstall --dry-run` to preview removal first. Uninstall stops and disables Guardian before AEON, removes the three installed binaries and the two systemd unit files, then reloads systemd. It deliberately preserves `~/.config/AEON` and the `aeon` group; review those separately before removing them manually.

## CI and releases

GitHub Actions runs formatting checks, Clippy, tests, installer checks, and a release build for pull requests targeting `master`, pushes to `master`, and version tags. On Ubuntu, CI also creates each backup format with `aeoncli`, lists and extracts it with the system `tar` utility, and compares the restored file with its source. Pushing a tag matching `v*` starts the release workflow, which publishes one Linux `x86_64-unknown-linux-gnu` archive containing the three binaries, installer, README, license, and documentation, together with a SHA-256 checksum. The normal CI pipeline and release workflow both build and validate the extracted bundle by checking its checksum, contents, executable permissions, and installer's dry-run mode before publishing it. See [Release and installation guide](docs/releasing.md).

## Documentation

- [Architecture overview](docs/architecture.md)
- [IPC protocol](docs/ipc-protocol.md)
- [Metrics reference](docs/metrics.md)
- [Backup module](docs/backup.md)
- [Contributing](CONTRIBUTING.md)
- [Roadmap](ROADMAP.md)

## License

AEON is licensed under the MIT License. See [LICENSE](LICENSE).
