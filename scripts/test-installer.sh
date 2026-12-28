#!/usr/bin/env bash

set -Eeuo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
INSTALLER="$SCRIPT_DIR/install.AEON.sh"
TEMP_DIR="$(mktemp -d)"
MOCK_BIN="$TEMP_DIR/bin"
COMMAND_LOG="$TEMP_DIR/commands.log"
mkdir -p "$MOCK_BIN"
trap 'rm -rf "$TEMP_DIR"' EXIT

cat > "$MOCK_BIN/sudo" <<'EOF'
#!/usr/bin/env bash
printf 'sudo %s\n' "$*" >> "$AEON_TEST_COMMAND_LOG"
EOF

cat > "$MOCK_BIN/cargo" <<'EOF'
#!/usr/bin/env bash
printf 'cargo %s\n' "$*" >> "$AEON_TEST_COMMAND_LOG"
EOF

cat > "$MOCK_BIN/systemctl" <<'EOF'
#!/usr/bin/env bash
printf 'systemctl %s\n' "$*" >> "$AEON_TEST_COMMAND_LOG"
EOF

cat > "$MOCK_BIN/getent" <<'EOF'
#!/usr/bin/env bash
case "$1" in
  passwd)
    printf '%s:x:1000:1000::%s:/bin/bash\n' "$(id -un)" "$HOME"
    ;;
  group) exit 2 ;;
  *) exit 2 ;;
esac
EOF

chmod +x "$MOCK_BIN/"*
export AEON_TEST_COMMAND_LOG="$COMMAND_LOG"
export PATH="$MOCK_BIN:$PATH"

INSTALL_OUTPUT="$("$INSTALLER" --dry-run)"
[[ "$INSTALL_OUTPUT" == *"[DRY-RUN] cargo build"* ]] || {
  printf '[FAIL] Install dry-run did not display the build command.\n' >&2
  exit 1
}
[[ "$INSTALL_OUTPUT" == *"[DRY-RUN] sudo install"* ]] || {
  printf '[FAIL] Install dry-run did not display installation commands.\n' >&2
  exit 1
}
[[ ! -s "$COMMAND_LOG" ]] || {
  printf '[FAIL] Install dry-run executed a mocked command:\n' >&2
  cat "$COMMAND_LOG" >&2
  exit 1
}
printf '[PASS] Install dry-run only previews operations.\n'

: > "$COMMAND_LOG"
UNINSTALL_OUTPUT="$("$INSTALLER" --uninstall --dry-run)"
[[ "$UNINSTALL_OUTPUT" == *"sudo systemctl disable --now aeon_guardian.service"* ]] || {
  printf '[FAIL] Uninstall dry-run did not preview Guardian shutdown.\n' >&2
  exit 1
}
[[ "$UNINSTALL_OUTPUT" == *"sudo rm -f --"* ]] || {
  printf '[FAIL] Uninstall dry-run did not preview file removal.\n' >&2
  exit 1
}
[[ "$UNINSTALL_OUTPUT" == *"systemctl daemon-reload"* ]] || {
  printf '[FAIL] Uninstall dry-run did not preview systemd reload.\n' >&2
  exit 1
}
[[ ! -s "$COMMAND_LOG" ]] || {
  printf '[FAIL] Uninstall dry-run executed a mocked command:\n' >&2
  cat "$COMMAND_LOG" >&2
  exit 1
}
printf '[PASS] Uninstall dry-run only previews operations.\n'

if "$INSTALLER" --invalid-option >/dev/null 2>&1; then
  printf '[FAIL] Unknown options should be rejected.\n' >&2
  exit 1
fi
printf '[PASS] Unknown installer options are rejected.\n'

# A release bundle supplies executable binaries under bin/ and must not require Cargo.
BUNDLE_DIR="$TEMP_DIR/release-bundle"
mkdir -p "$BUNDLE_DIR/bin"
cp "$INSTALLER" "$BUNDLE_DIR/install.AEON.sh"
chmod 0755 "$BUNDLE_DIR/install.AEON.sh"
for binary in AEON aeoncli aeon_guardian; do
  printf '#!/usr/bin/env bash\nexit 0\n' > "$BUNDLE_DIR/bin/$binary"
  chmod 0755 "$BUNDLE_DIR/bin/$binary"
done

: > "$COMMAND_LOG"
BUNDLE_OUTPUT="$("$BUNDLE_DIR/install.AEON.sh" --dry-run)"
[[ "$BUNDLE_OUTPUT" == *"Using bundled release binaries"* ]] || {
  printf '[FAIL] Release-bundle installer did not detect bundled binaries.\n' >&2
  exit 1
}
[[ "$BUNDLE_OUTPUT" != *"cargo build"* ]] || {
  printf '[FAIL] Release-bundle installer must not invoke Cargo.\n' >&2
  exit 1
}
[[ ! -s "$COMMAND_LOG" ]] || {
  printf '[FAIL] Release-bundle dry-run executed a mocked command:\n' >&2
  cat "$COMMAND_LOG" >&2
  exit 1
}
printf '[PASS] Release-bundle dry-run uses prebuilt binaries without Cargo.\n'
