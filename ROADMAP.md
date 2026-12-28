# AEON Roadmap

This roadmap describes the intended direction of AEON. Items are proposals or planned work unless marked complete; priorities may change as the codebase is validated.

## Current focus: reliability baseline

- [x] Use the selected compression implementation for Gzip, Bzip2, XZ, and uncompressed TAR output.
- [x] Validate compression levels before creating an archive.
- [x] Add round-trip tests for each backup format and invalid-level tests.
- [x] Add pull-request CI for formatting, linting, tests, and release builds.
- [x] Add tag-based Linux binary releases with SHA-256 checksums.
- [ ] Confirm the first GitHub Actions run for the new pipeline is green.
- [ ] Run the backup round-trip tests on a supported Linux host and inspect each generated archive with system tools.

## Phase 1 — Daemon and IPC hardening

- [ ] Replace the fixed `/tmp/AEON.sock` location with a controlled runtime directory and explicit ownership/permissions.
- [ ] Define and document the socket request/response protocol, including malformed and unknown requests.
- [ ] Add graceful shutdown and task cancellation to the daemon.
- [ ] Supervise monitoring tasks and surface task failures instead of silently discarding them.
- [ ] Replace Guardian's broad `pkill -9` recovery with PID- or service-aware recovery and bounded restart behavior.

## Phase 2 — Installer and service reliability

- [ ] Make installation paths independent of the caller's current working directory.
- [ ] Add preflight checks, clear privilege boundaries, and safer quoting for paths and usernames.
- [ ] Add an uninstall path and a dry-run mode.
- [ ] Make systemd and logrotate updates idempotent without deleting unrelated user changes.
- [ ] Add a documented least-privilege service account and systemd sandboxing where compatible.

## Phase 3 — Configuration and CLI

- [ ] Validate configuration values and report parse errors with actionable messages.
- [ ] Keep the CLI version synchronized with the Cargo package version.
- [ ] Add stable machine-readable output for service and monitoring status.
- [ ] Improve backup exclusions with explicit relative-path or glob semantics, while preserving a clear compatibility story.
- [ ] Add tests for CLI argument parsing and configuration handling.

## Phase 4 — Monitoring and observability

- [ ] Add tests around CPU, memory, disk, network, process, and GPU data conversion.
- [ ] Fix and test the network reachability probe argument handling.
- [ ] Define metric units, sampling intervals, and unavailable-device behavior.
- [ ] Add structured logs and consistent error reporting across daemon modules.
- [ ] Document supported Linux distributions, kernel expectations, and optional GPU requirements.

## Phase 5 — Packaging and distribution

- [ ] Validate release artifacts on a clean Linux VM.
- [ ] Add reproducible build metadata and release provenance.
- [ ] Evaluate additional Linux architectures after dependency and runtime validation.
- [ ] Publish installation, upgrade, rollback, and troubleshooting guides.
