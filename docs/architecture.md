# Architecture overview

AEON is a Linux-oriented Rust project that currently builds three binaries from one Cargo package: the main daemon (`AEON`), the command-line client (`aeoncli`), and the Guardian process (`aeon_guardian`). Shared code is exposed through the `aeon` library crate.

## Components

- `src/main.rs` starts the daemon, loads the per-user configuration from `~/.config/AEON/config.json`, initializes monitoring state, and starts the local Unix-socket listener.
- `src/cli.rs` defines the `aeoncli` commands. It exposes service-control commands through `systemctl`, CPU-threshold configuration, shell completion generation, and file/directory backups.
- `src/guardian.rs` periodically checks whether the daemon responds over the local socket. Its current recovery path uses `pkill -9 AEON` when the health check fails; this is intentionally listed as a hardening item in the roadmap and should not be treated as a production-grade supervisor yet.
- `src/modules/monitoring.rs` contains the resource and process monitoring logic.
- `src/modules/scan_sys.rs` gathers static system information.
- `src/modules/backup.rs` creates TAR archives and wraps them with the selected compression encoder.
- `src/socket/` contains the Unix-socket setup and request handling code shared by the daemon and Guardian.
- `src/port/` contains port-scanning functionality.
- `install.AEON.sh` installs built binaries and writes systemd and logrotate configuration on the target machine.

## Runtime boundaries

The daemon currently listens on `/tmp/AEON.sock`. The CLI and Guardian communicate with it through this local Unix socket. The daemon configuration currently contains a CPU threshold at `~/.config/AEON/config.json`. The main loop also invokes the network reachability probe periodically; this path still needs runtime validation and is tracked as follow-up work.

The installer is a system-changing script. It invokes `sudo`, installs binaries under `/usr/bin`, creates or updates systemd unit files, configures a system group, and writes logrotate configuration. Read the script before running it, and use a test machine or VM when evaluating installation behavior.

## Development boundaries

Keep the monitoring library independent of privileged installation behavior. Changes to daemon lifecycle, socket permissions, Guardian recovery, and installer behavior should be reviewed as security- and reliability-sensitive changes. The current project is Linux-specific; the release workflow publishes a Linux x86-64 GNU binary archive.
