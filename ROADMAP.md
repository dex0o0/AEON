# AEON Roadmap

This roadmap describes the intended direction of AEON. Items are proposals or planned work unless marked complete; priorities may change as the codebase is validated.

## Current focus: reliability baseline

- [x] Use the selected compression implementation for Gzip, Bzip2, XZ, and uncompressed TAR output.
- [x] Validate compression levels before creating an archive.
- [x] Add round-trip tests for each backup format and invalid-level tests.
- [x] Add pull-request CI for formatting, linting, tests, and release builds.
- [x] Add tag-based Linux binary releases with SHA-256 checksums.
- [x] Confirm the first GitHub Actions run for the new pipeline is green.
- [x] Run the backup round-trip tests on a supported Linux host and inspect each generated archive with system tools.

## Phase 1 — Daemon and IPC hardening

- [x] Replace the fixed `/tmp/AEON.sock` location with a controlled runtime directory and explicit ownership/permissions.
- [x] Define and document the socket request/response protocol, including malformed and unknown requests.
- [x] Add graceful shutdown and task cancellation to the daemon.
- [x] Supervise monitoring tasks and surface task failures instead of silently discarding them.
- [x] Replace Guardian's broad process-name kill with a service-scoped systemd restart, bounded socket requests, and a restart cooldown.

## Phase 2 — Installer and service reliability

- [x] Make installation paths independent of the caller's current working directory.
- [x] Add preflight checks, clear privilege boundaries, and safely quoted paths and service-user handling.
- [x] Add an uninstall path and a dry-run mode.
- [x] Make systemd unit installation repeatable and use journald instead of creating an unmatched per-user logrotate rule.
- [ ] Add a documented least-privilege service account and systemd sandboxing where compatible.

## Phase 3 — Configuration and CLI

- [x] Validate CPU threshold configuration and report malformed or out-of-range values with actionable errors.
- [x] Derive the CLI version from Cargo package metadata and test that they stay synchronized.
- [x] Add versioned, stable JSON output for systemd service status.
- [x] Add machine-readable monitoring snapshots through `aeoncli monitor` (CPU, GPU, disk, RAM, and swap).
- [ ] Improve backup exclusions with explicit relative-path or glob semantics, while preserving a clear compatibility story.
- [ ] Add tests for CLI argument parsing and configuration handling.

## Phase 4 — Monitoring and observability

- [x] Add tests around CPU, memory, disk, network, process, and GPU data conversion.
- [ ] Validate process-monitor memory usage on a thread-heavy Linux host after disabling unnecessary per-thread task enumeration.
- [x] Refresh disk capacity data and send independent reminders no more than once every 24 hours while a mount remains at least 90% full; persist reminder and recovery state across restarts.
- [x] Shorten the sustained 100% CPU notification to a single-line critical-usage message.
- [x] Fix and test network probe argument handling, IP validation, and process timeout behavior.
- [x] Document metric units, sampling intervals, and current unavailable-device behavior.
- [ ] Represent unavailable sensor/device readings explicitly instead of using numeric zero sentinels.
- [x] Rate-limit repeated swap warnings to one notification per 30 minutes while usage remains above 80%; reset after recovery.
- [ ] Add structured logs and consistent error reporting across daemon modules.
- [ ] Document supported Linux distributions, kernel expectations, and optional GPU requirements.

## Phase 5 — Packaging and distribution

- [x] Build one release bundle containing prebuilt binaries, the installer, documentation, build metadata, and a SHA-256 checksum.
- [x] Smoke-test the extracted release bundle installer without requiring a Rust toolchain.

- [ ] Validate release artifacts on a clean Linux VM.
- [ ] Add reproducible build metadata and release provenance.
- [ ] Evaluate additional Linux architectures after dependency and runtime validation.
- [x] Publish installation, upgrade, and rollback instructions for release bundles.
- [ ] Add a troubleshooting guide.
