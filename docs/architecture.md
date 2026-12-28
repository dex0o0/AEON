# Architecture overview

AEON is a Linux-oriented Rust project that currently builds three binaries from one Cargo package: the main daemon (`AEON`), the command-line client (`aeoncli`), and the Guardian process (`aeon_guardian`). Shared code is exposed through the `aeon` library crate.

## Components

- `src/main.rs` starts the daemon, loads the per-user configuration from `~/.config/AEON/config.json`, initializes monitoring state, and starts the local Unix-socket listener.
- `src/cli.rs` defines the `aeoncli` commands. It exposes service-control commands through `systemctl`, CPU-threshold configuration, shell completion generation, and file/directory backups.
- `src/guardian.rs` performs time-bounded health checks against the daemon socket. When the daemon is unresponsive, Guardian requests a restart of the specific `AEON.service` systemd unit; it never sends a broad process-name kill signal. Restart requests are rate-limited by a 30-second cooldown.
- `src/modules/monitoring.rs` contains resource and process monitoring logic, including the network reachability probe.
  Disk capacity is refreshed before each check. Each mount point receives its own low-space state; a warning is sent at 90% usage, repeated every 30 minutes while still critical, and reset when the mount recovers or disappears. Sustained critical CPU usage uses a concise notification.
- `src/modules/scan_sys.rs` gathers static system information.
- `src/modules/backup.rs` creates TAR archives and wraps them with the selected compression encoder.
- `src/socket/` contains the Unix-socket setup and request handling code shared by the daemon and Guardian.
- `src/port/` contains port-scanning functionality.
- `install.AEON.sh` builds from the script's own directory, installs binaries and writes systemd units. It expects to be run as the target user; `sudo` is used only for privileged installation operations.

## Runtime boundaries

The daemon currently listens on `/tmp/AEON.sock`. The CLI and Guardian communicate with it through this local Unix socket. Guardian bounds socket requests with a three-second timeout, so a stalled socket read cannot freeze its monitoring loop.

The installer configures the daemon to run as the invoking, non-root user with the `aeon` group. Guardian runs as root because it needs permission to ask systemd to restart the system service. Its restart command is fixed to `AEON.service`, uses `systemctl --no-block`, and is limited by a cooldown; no shell is invoked and no process is selected by name. Review the Guardian unit before installation because it is a privileged service.

The network reachability probe validates that its target is an IP address, passes each `ping` option as an individual argument, and enforces a six-second process deadline. The Linux `ping` process is killed if the deadline expires.

Service output is sent to the systemd journal. The installer does not create a per-user logrotate rule because the daemon does not write to the log-file path used by the old installer.

## Development boundaries

Keep the monitoring library independent of privileged installation behavior. Changes to daemon lifecycle, socket permissions, Guardian recovery, and installer behavior should be reviewed as security- and reliability-sensitive changes. The current project is Linux-specific; the release workflow publishes a Linux x86-64 GNU binary archive.
