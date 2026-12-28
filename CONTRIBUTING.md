# Contributing

Thank you for helping improve AEON. Changes should be focused, tested, and documented where they affect user-visible behavior.

## Development setup

- A stable Rust toolchain with Rust 2024 edition support.
- A Linux environment for runtime and service integration testing.

Build the project:

```bash
cargo build --locked
```

Run the local quality checks:

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features
cargo test --locked --all-targets
cargo build --locked --release --bins
```

## Pull requests

1. Create a focused branch from `master`.
2. Keep related code, tests, and documentation together.
3. Run the checks above and describe any checks that could not be run.
4. Include reproduction steps for bug fixes and expected behavior for new features.
5. Do not include generated binaries, local configuration, credentials, or machine-specific output.

GitHub Actions runs formatting, Clippy, tests, and a release build for pull requests targeting `master` and pushes to `master` or version tags. The release workflow publishes Linux x86-64 GNU binaries when a `v*` tag is pushed.

## System-level changes

Changes that affect systemd, process management, Unix-socket permissions, `/usr/bin`, user/group membership, or logrotate configuration need explicit testing on a disposable Linux system. Do not assume that a successful Rust build proves the installer or daemon is safe to run on a host.
