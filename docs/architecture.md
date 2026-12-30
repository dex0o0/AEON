# Architecture overview

AEON is a Linux-oriented Rust project that currently builds three binaries from one Cargo package: the main daemon (`AEON`), the command-line client (`aeoncli`), and the Guardian process (`aeon_guardian`). Shared code is exposed through the `aeon` library crate.

## Components

- `src/main.rs` starts the daemon, loads the per-user configuration from `~/.config/AEON/config.json`, initializes monitoring state, and supervises the local Unix-socket listener and monitoring tasks.
- `src/cli.rs` defines the `aeoncli` commands. It exposes service-control commands through `systemctl` (including versioned JSON from `aeoncli srv status --json`), CPU-threshold configuration, machine-readable monitoring snapshots through the local IPC socket, shell completion generation, and file/directory backups.
- `src/guardian.rs` performs time-bounded health checks against the daemon socket. When the daemon is unresponsive, Guardian requests a restart of the specific `AEON.service` systemd unit; it never sends a broad process-name kill signal. Restart requests are rate-limited by a 30-second cooldown.
- `src/modules/monitoring.rs` contains resource and process monitoring logic, including the network reachability probe. Process monitoring refreshes CPU and memory metrics without enumerating Linux per-thread tasks; task-level data is not used by AEON and can make full process refreshes expensive on thread-heavy systems.
  Disk capacity is refreshed before each check. Each mount point receives its own low-space state; a warning is sent at 90% usage, repeated every 30 minutes while still critical, and reset when the mount recovers or disappears. Sustained critical CPU usage uses a concise notification.
- `src/modules/scan_sys.rs` gathers static system information.
- [Metrics reference](metrics.md) documents the published units, collector intervals, and current unavailable-reading behavior.
- `src/modules/backup.rs` creates TAR archives and wraps them with the selected compression encoder.
- `src/socket/` contains bounded Unix-socket framing, command validation, and request handling shared by the daemon and Guardian.
- `src/port/` contains port-scanning functionality.
- `install.AEON.sh` builds from the script's own directory, installs binaries and writes systemd units. It expects to be run as the target user; `sudo` is used only for privileged installation operations.

## Runtime boundaries

The daemon listens on `/run/aeon/AEON.sock`, not a shared path under `/tmp`. The `AEON.service` unit asks systemd to create the `/run/aeon` runtime directory with mode `0750`, owned by the configured service user and `aeon` group. The socket itself is set to mode `0660`. Guardian receives the same socket path through `AEON_SOCKET_PATH` and runs as root, allowing it to connect without making the socket world-accessible.

The socket path is shared by the daemon and Guardian through the `AEON_SOCKET_PATH` environment variable. An explicit `AEON_SOCKET_PATH` takes precedence. For manual runs without that override, AEON uses `$XDG_RUNTIME_DIR/aeon/AEON.sock` when `XDG_RUNTIME_DIR` is available; otherwise it falls back to `/run/aeon/AEON.sock`. Before binding, the socket helper creates missing parent directories recursively with mode `0700`; permissions on existing directories are left unchanged, so the systemd-managed `0750` directory is preserved. The binder does not remove an existing filesystem entry before binding, and daemon startup fails when the socket cannot be created. This avoids silently replacing an unrelated file or masking an IPC startup failure.

Guardian communicates with the daemon through this local Unix socket. The CLI uses systemd for service-control commands and connects to the daemon socket for monitoring snapshots. The client honors `AEON_SOCKET_PATH`, prefers an existing per-user runtime socket, and falls back to the systemd-managed socket. Guardian bounds socket requests with a three-second timeout, so a stalled socket read cannot freeze its monitoring loop.

The installer configures the daemon to run as the invoking, non-root user with the `aeon` group. Guardian runs as root because it needs permission to ask systemd to restart the system service. Its restart command is fixed to `AEON.service`, uses `systemctl --no-block`, and is limited by a cooldown; no shell is invoked and no process is selected by name. Review the Guardian unit before installation because it is a privileged service.

The network reachability probe checks two independent public IP endpoints (`1.1.1.1` and `8.8.8.8`) and considers the internet reachable when either replies. It validates each target as an IP address, passes each `ping` option as an individual argument, and enforces a four-second process deadline. A normal no-reply exit is distinguished from a `ping` execution error; an execution error leaves the current connectivity state unchanged. The monitor requires two consecutive matching observations before changing state and sends desktop notifications only for confirmed transitions.

Service output is sent to the systemd journal. The installer does not create a per-user logrotate rule because the daemon does not write to the log-file path used by the old installer.

## IPC protocol

AEON uses one newline-delimited UTF-8 frame per Unix-socket connection. Requests are command tokens with no arguments: \`PING\`, \`STATUS\`, \`CPUINFO\`, \`GPUINFO\`, and \`DISKINFO\`. Commands are case-sensitive uppercase ASCII. The request payload is limited to 64 bytes; frames must be newline-terminated and non-empty. A trailing carriage return is accepted for CRLF clients.

The daemon returns \`PONG\` for \`PING\`, JSON for the four information commands, and \`UNKNOWN\` for a syntactically valid but unsupported command. Empty, oversized, invalid-UTF-8, or unterminated frames are rejected and the connection is closed without dispatching a command. Invalid command tokens receive `ERROR`. Response frames are limited to 64 KiB. Each connection carries exactly one request and one response.

The existing Guardian commands and successful response payloads remain unchanged. See [IPC protocol](ipc-protocol.md) for the wire contract and examples.

## Daemon lifecycle and task supervision

The daemon listens for `SIGINT` and `SIGTERM`. Either signal triggers a shared shutdown notification consumed by the IPC server and each monitoring task. Monitoring loops stop at their next cancellation point; the network probe is also raced against shutdown so it can be cancelled while awaiting the probe.

The IPC server stops accepting new clients after shutdown begins. Existing client requests receive up to five seconds to complete, and the server gives active client tasks up to two seconds to drain before aborting the remainder. The daemon supervises the IPC server and monitoring tasks with a `JoinSet`; an unexpected task exit, returned error, panic, or cancellation is reported and makes the daemon exit unsuccessfully so systemd can apply its restart policy. During normal shutdown, daemon tasks have an eight-second overall drain deadline.

Network probe failures are logged and retried on the next monitoring interval; a transient network failure does not terminate the monitor task.

## Development boundaries

Keep the monitoring library independent of privileged installation behavior. Changes to daemon lifecycle, socket permissions, Guardian recovery, and installer behavior should be reviewed as security- and reliability-sensitive changes. The current project is Linux-specific; the release workflow publishes a Linux x86-64 GNU binary archive.
