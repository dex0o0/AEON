#!/usr/bin/env bash

set -Eeuo pipefail

if (($# != 1)); then
  printf 'Usage: %s ARCHIVE.tar.gz\n' "$0" >&2
  exit 2
fi

ARCHIVE_PATH="$(cd -- "$(dirname -- "$1")" && pwd -P)/$(basename -- "$1")"
ARCHIVE_NAME="$(basename -- "$ARCHIVE_PATH")"
[[ -f "$ARCHIVE_PATH" ]] || {
  printf '[ERROR] Release archive not found: %s\n' "$ARCHIVE_PATH" >&2
  exit 1
}
[[ "$ARCHIVE_NAME" == *.tar.gz ]] || {
  printf '[ERROR] Expected a .tar.gz release archive.\n' >&2
  exit 2
}

CHECKSUM_FILE="$ARCHIVE_PATH.sha256"
[[ -f "$CHECKSUM_FILE" ]] || {
  printf '[ERROR] Release checksum not found: %s\n' "$CHECKSUM_FILE" >&2
  exit 1
}
(
  cd -- "$(dirname -- "$ARCHIVE_PATH")"
  sha256sum --check "$(basename -- "$CHECKSUM_FILE")"
)

PACKAGE_NAME="${ARCHIVE_NAME%.tar.gz}"
VERIFY_DIR="$(mktemp -d "${TMPDIR:-/tmp}/aeon-release-verify.XXXXXX")"
trap 'rm -rf -- "$VERIFY_DIR"' EXIT

tar -xzf "$ARCHIVE_PATH" -C "$VERIFY_DIR"
BUNDLE="$VERIFY_DIR/$PACKAGE_NAME"

for file in bin/AEON bin/aeoncli bin/aeon_guardian install.AEON.sh; do
  [[ -x "$BUNDLE/$file" ]] || {
    printf '[ERROR] Missing or non-executable release file: %s\n' "$file" >&2
    exit 1
  }
done
for file in README.md LICENSE CONTRIBUTING.md ROADMAP.md BUILD-INFO.txt docs/architecture.md docs/backup.md docs/ipc-protocol.md docs/metrics.md docs/releasing.md; do
  [[ -f "$BUNDLE/$file" ]] || {
    printf '[ERROR] Missing release documentation or metadata: %s\n' "$file" >&2
    exit 1
  }
done

bash -n "$BUNDLE/install.AEON.sh"
DRY_RUN_OUTPUT="$("$BUNDLE/install.AEON.sh" --dry-run)"
[[ "$DRY_RUN_OUTPUT" == *"Using bundled release binaries"* ]] || {
  printf '[ERROR] Extracted installer did not detect the bundled binaries.\n' >&2
  exit 1
}
[[ "$DRY_RUN_OUTPUT" != *"cargo build"* ]] || {
  printf '[ERROR] Extracted release installer unexpectedly attempted a Cargo build.\n' >&2
  exit 1
}

printf '[PASS] Release archive checksum, contents, permissions, and installer dry-run verified.\n'
