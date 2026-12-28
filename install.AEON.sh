#!/usr/bin/env bash

set -Eeuo pipefail

info() {
  printf '[INFO] %s\n' "$*"
}

fail() {
  printf '[ERROR] %s\n' "$*" >&2
  exit 1
}

if [[ ${EUID} -eq 0 ]]; then
  fail "Run this installer as a regular user without sudo. It invokes sudo only for system changes."
fi

command -v sudo >/dev/null 2>&1 || fail "sudo is required."
command -v cargo >/dev/null 2>&1 || fail "Cargo is required. Install Rust and Cargo, then retry."
command -v getent >/dev/null 2>&1 || fail "getent is required to resolve the service user."

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
RELEASE_DIR="$SCRIPT_DIR/target/release"
INSTALL_USER="$(id -un)"
PASSWD_ENTRY="$(getent passwd "$INSTALL_USER")" || fail "Could not resolve user: $INSTALL_USER"
IFS=: read -r _ _ _ _ _ INSTALL_HOME _ <<< "$PASSWD_ENTRY"

[[ -n "$INSTALL_HOME" && -d "$INSTALL_HOME" ]] || fail "Invalid home directory for $INSTALL_USER."

DAEMON_SOURCE="$RELEASE_DIR/AEON"
CLI_SOURCE="$RELEASE_DIR/aeoncli"
GUARDIAN_SOURCE="$RELEASE_DIR/aeon_guardian"

info "Building AEON from $SCRIPT_DIR"
cargo build --manifest-path "$SCRIPT_DIR/Cargo.toml" --target-dir "$SCRIPT_DIR/target" --locked --release --bins

for binary in "$DAEMON_SOURCE" "$CLI_SOURCE" "$GUARDIAN_SOURCE"; do
  [[ -x "$binary" ]] || fail "Expected release binary not found or not executable: $binary"
done

sudo -v

SERVICE_GROUP="aeon"
if ! getent group "$SERVICE_GROUP" >/dev/null 2>&1; then
  info "Creating system group: $SERVICE_GROUP"
  sudo groupadd --system "$SERVICE_GROUP"
fi

info "Installing binaries"
sudo install -D -o root -g root -m 0755 "$DAEMON_SOURCE" /usr/bin/AEON
sudo install -D -o root -g root -m 0755 "$CLI_SOURCE" /usr/bin/aeoncli
sudo install -D -o root -g root -m 0755 "$GUARDIAN_SOURCE" /usr/bin/aeon_guardian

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

info "Installing systemd unit files"
sudo install -D -o root -g root -m 0644 "$AEON_UNIT_TMP" /etc/systemd/system/AEON.service
sudo install -D -o root -g root -m 0644 "$GUARDIAN_UNIT_TMP" /etc/systemd/system/aeon_guardian.service

info "Enabling and restarting services"
sudo systemctl daemon-reload
sudo systemctl enable AEON.service aeon_guardian.service
sudo systemctl restart AEON.service
sudo systemctl restart aeon_guardian.service

info "Installation completed."
info "AEON runs as $INSTALL_USER (group: $SERVICE_GROUP)."
info "The daemon socket is managed under /run/aeon with restricted permissions."
info "Guardian runs as root so it can ask systemd to restart only AEON.service."
info "Service output is handled by journald; no per-user logrotate rule is installed."
