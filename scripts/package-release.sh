#!/usr/bin/env bash

set -Eeuo pipefail

usage() {
  printf 'Usage: %s VERSION COMMIT_SHA [OUTPUT_DIR]\n' "$0" >&2
}

if (($# < 2 || $# > 3)); then
  usage
  exit 2
fi

VERSION="$1"
COMMIT_SHA="$2"
OUTPUT_DIR="${3:-dist}"

[[ "$VERSION" =~ ^v[0-9A-Za-z.+_-]+$ ]] || {
  printf '[ERROR] Invalid release version label: %s\n' "$VERSION" >&2
  exit 2
}
[[ "$COMMIT_SHA" =~ ^[0-9a-fA-F]{7,40}$ ]] || {
  printf '[ERROR] Commit SHA must contain 7 to 40 hexadecimal characters.\n' >&2
  exit 2
}

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
SOURCE_ROOT="$(cd -- "$SCRIPT_DIR/.." && pwd -P)"
BINARY_DIR="$SOURCE_ROOT/target/release"

for binary in AEON aeoncli aeon_guardian; do
  if [[ ! -x "$BINARY_DIR/$binary" ]]; then
    printf '[ERROR] Release binary missing or not executable: %s\n' "$BINARY_DIR/$binary" >&2
    exit 1
  fi
done

for file in install.AEON.sh README.md LICENSE CONTRIBUTING.md ROADMAP.md; do
  if [[ ! -f "$SOURCE_ROOT/$file" ]]; then
    printf '[ERROR] Required release file is missing: %s\n' "$SOURCE_ROOT/$file" >&2
    exit 1
  fi
done
[[ -d "$SOURCE_ROOT/docs" ]] || {
  printf '[ERROR] Documentation directory is missing.\n' >&2
  exit 1
}

mkdir -p -- "$OUTPUT_DIR"
OUTPUT_DIR="$(cd -- "$OUTPUT_DIR" && pwd -P)"
PACKAGE_NAME="aeon-${VERSION}-x86_64-unknown-linux-gnu"
STAGING_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/aeon-release.XXXXXX")"
trap 'rm -rf -- "$STAGING_ROOT"' EXIT
PACKAGE_DIR="$STAGING_ROOT/$PACKAGE_NAME"

mkdir -p -- "$PACKAGE_DIR/bin"
install -m 0755 "$BINARY_DIR/AEON" "$PACKAGE_DIR/bin/AEON"
install -m 0755 "$BINARY_DIR/aeoncli" "$PACKAGE_DIR/bin/aeoncli"
install -m 0755 "$BINARY_DIR/aeon_guardian" "$PACKAGE_DIR/bin/aeon_guardian"
install -m 0755 "$SOURCE_ROOT/install.AEON.sh" "$PACKAGE_DIR/install.AEON.sh"
install -m 0644 "$SOURCE_ROOT/README.md" "$SOURCE_ROOT/LICENSE" "$SOURCE_ROOT/CONTRIBUTING.md" "$SOURCE_ROOT/ROADMAP.md" "$PACKAGE_DIR/"
cp -R -- "$SOURCE_ROOT/docs" "$PACKAGE_DIR/docs"

{
  printf 'version=%s\n' "$VERSION"
  printf 'commit=%s\n' "$COMMIT_SHA"
  printf 'target=%s\n' 'x86_64-unknown-linux-gnu'
} > "$PACKAGE_DIR/BUILD-INFO.txt"

ARCHIVE_NAME="${PACKAGE_NAME}.tar.gz"
tar -czf "$OUTPUT_DIR/$ARCHIVE_NAME" -C "$STAGING_ROOT" "$PACKAGE_NAME"
(
  cd -- "$OUTPUT_DIR"
  sha256sum "$ARCHIVE_NAME" > "$ARCHIVE_NAME.sha256"
)

printf '[INFO] Created %s\n' "$OUTPUT_DIR/$ARCHIVE_NAME"
printf '[INFO] Created %s\n' "$OUTPUT_DIR/$ARCHIVE_NAME.sha256"
