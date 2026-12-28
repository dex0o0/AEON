#!/usr/bin/env bash

set -Eeuo pipefail

ACTION="install"
DRY_RUN=false

info() { printf '[INFO] %s\n' "$*"; }
fail() { printf '[ERROR] %s\n' "$*" >&2; exit 1; }

usage() {
  cat <<'EOF'
Usage: ./install.AEON.sh [OPTIONS]

Options:
  --dry-run       Preview operations without compiling or changing system state.
  --uninstall     Stop services and remove installed AEON binaries and unit files.
  -h, --help      Show this help message.

Examples:
  ./install.AEON.sh
  ./install.AEON.sh --dry-run
  ./install.AEON.sh --uninstall
  ./install.AEON.sh --uninstall --dry-run
EOF
}

while (($# > 0)); do
  case "$1" in
    --dry-run) DRY_RUN=true ;;
    --uninstall) ACTION="uninstall" ;;
    -h|--help) usage; exit 0 ;;
    *) fail "Unknown option: $1 (see --help)." ;;
  esac
  shift
done

if [[ ${EUID} -eq 0 ]]; then
  fail "Run this script as a regular user without sudo. It invokes sudo only for system changes."
fi

command -v sudo >/dev/null 2>&1 || fail "sudo is required."
command -v systemctl >/dev/null 2>&1 || fail "systemctl is required."

run_cmd() {
  if [[ "$DRY_RUN" == true ]]; then
    printf '[DRY-RUN]'
    printf ' %q' "$@"
    printf '\n'
  else
    "$@"
  fi
}

if [[ "$ACTION" == "uninstall" ]]; then
  if [[ "$DRY_RUN" == true ]]; then
    info "Dry-run: no services will be stopped and no files will be removed."
  else
    sudo -v
  fi

  # Stop Guardian first so it cannot request a daemon restart during removal.
  for unit in aeon_guardian.service AEON.service; do
    if [[ "$DRY_RUN" == true ]]; then
      run_cmd sudo systemctl disable --now "$unit"
    elif systemctl cat "$unit" >/dev/null 2>&1; then
      info "Stopping and disabling $unit"
      run_cmd sudo systemctl disable --now "$unit"
    else
      info "$unit is not installed; skipping service shutdown."
    fi
  done

  info "Removing AEON binaries and systemd unit files"
  run_cmd sudo rm -f -- \
    /usr/bin/AEON \
    /usr/bin/aeoncli \
    /usr/bin/aeon_guardian \
    /etc/systemd/system/AEON.service \
    /etc/systemd/system/aeon_guardian.service
  run_cmd sudo systemctl daemon-reload

  info "Uninstallation completed."
  info "User configuration under ~/.config/AEON has been preserved."
  info "The aeon group has been preserved because it may be shared or pre-existing."
  exit 0
fi

command -v getent >/dev/null 2>&1 || fail "getent is required to resolve the service user."

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
PREBUILT_DIR="$SCRIPT_DIR/bin"
RELEASE_DIR="$SCRIPT_DIR/target/release"
INSTALL_USER="$(id -un)"
PASSWD_ENTRY="$(getent passwd "$INSTALL_USER")" || fail "Could not resolve user: $INSTALL_USER"
IFS=: read -r _ _ _ _ _ INSTALL_HOME _ <<< "$PASSWD_ENTRY"
[[ -n "$INSTALL_HOME" && -d "$INSTALL_HOME" ]] || fail "Invalid home directory for $INSTALL_USER."

USE_PREBUILT=false
if [[ -x "$PREBUILT_DIR/AEON" && -x "$PREBUILT_DIR/aeoncli" && -x "$PREBUILT_DIR/aeon_guardian" ]]; then
  USE_PREBUILT=true
  BINARY_DIR="$PREBUILT_DIR"
  info "Using bundled release binaries from $PREBUILT_DIR"
else
  command -v cargo >/dev/null 2>&1 || fail "Cargo is required when installing from source. Use a prebuilt GitHub release bundle to install without Rust."
  BINARY_DIR="$RELEASE_DIR"
fi

DAEMON_SOURCE="$BINARY_DIR/AEON"
CLI_SOURCE="$BINARY_DIR/aeoncli"
GUARDIAN_SOURCE="$BINARY_DIR/aeon_guardian"

if [[ "$DRY_RUN" == true ]]; then
  if [[ "$USE_PREBUILT" == true ]]; then
    info "Dry-run: bundled binaries will be installed; compilation is skipped."
  else
    info "Dry-run: compilation and all system changes are skipped."
    run_cmd cargo build --manifest-path "$SCRIPT_DIR/Cargo.toml" --target-dir "$SCRIPT_DIR/target" --locked --release --bins
  fi
else
  if [[ "$USE_PREBUILT" == false ]]; then
    info "Building AEON from $SCRIPT_DIR"
    cargo build --manifest-path "$SCRIPT_DIR/Cargo.toml" --target-dir "$SCRIPT_DIR/target" --locked --release --bins
  fi
  for binary in "$DAEMON_SOURCE" "$CLI_SOURCE" "$GUARDIAN_SOURCE"; do
    [[ -x "$binary" ]] || fail "Expected release binary not found or not executable: $binary"
  done
  sudo -v
fi

SERVICE_GROUP="aeon"
if ! getent group "$SERVICE_GROUP" >/dev/null 2>&1; then
  info "Creating system group: $SERVICE_GROUP"
  run_cmd sudo groupadd --system "$SERVICE_GROUP"
fi

AEON_UNIT_TMP="$(mktemp)"
GUARDIAN_UNIT_TMP="$(mktemp)"
trap 'rm -f "$AEON_UNIT_TMP" "$GUARDIAN_UNIT_TMP"' EXIT

cat > "$AEON_UNIT_TMP" <<EOF
[Unit]
Description=AEON system monitoring daemon
After=network.target

[Service]
Type=simple
ExecStart=/usr/bin/AEON
Restart=on-failure
RestartSec=3
User=$INSTALL_USER
Group=$SERVICE_GROUP
UMask=0007
RuntimeDirectory=aeon
RuntimeDirectoryMode=0750
Environment=AEON_SOCKET_PATH=/run/aeon/AEON.sock
NoNewPrivileges=true
ProtectSystem=full

StandardOutput=journal
StandardError=journal

[Install]
WantedBy=multi-user.target
EOF

cat > "$GUARDIAN_UNIT_TMP" <<'EOF'
[Unit]
Description=AEON Guardian Service
After=network.target AEON.service
Wants=AEON.service

[Service]
Type=simple
ExecStart=/usr/bin/aeon_guardian
Restart=on-failure
RestartSec=5
Environment=AEON_SOCKET_PATH=/run/aeon/AEON.sock
NoNewPrivileges=true
ProtectSystem=full
ProtectHome=true

StandardOutput=journal
StandardError=journal

[Install]
WantedBy=multi-user.target
EOF

info "Installing binaries"
run_cmd sudo install -D -o root -g root -m 0755 "$DAEMON_SOURCE" /usr/bin/AEON
run_cmd sudo install -D -o root -g root -m 0755 "$CLI_SOURCE" /usr/bin/aeoncli
run_cmd sudo install -D -o root -g root -m 0755 "$GUARDIAN_SOURCE" /usr/bin/aeon_guardian

info "Installing systemd unit files"
run_cmd sudo install -D -o root -g root -m 0644 "$AEON_UNIT_TMP" /etc/systemd/system/AEON.service
run_cmd sudo install -D -o root -g root -m 0644 "$GUARDIAN_UNIT_TMP" /etc/systemd/system/aeon_guardian.service

info "Enabling and restarting services"
run_cmd sudo systemctl daemon-reload
run_cmd sudo systemctl enable AEON.service aeon_guardian.service
run_cmd sudo systemctl restart AEON.service
run_cmd sudo systemctl restart aeon_guardian.service

info "Installation completed."
info "AEON runs as $INSTALL_USER (group: $SERVICE_GROUP)."
info "The daemon socket is managed under /run/aeon with restricted permissions."
info "Guardian runs as root so it can ask systemd to restart only AEON.service."
info "Service output is handled by journald; no per-user logrotate rule is installed."
