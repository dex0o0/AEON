#!/usr/bin/env bash
set -euo pipefail

cli_path=${1:-target/release/aeoncli}

if [[ ! -x "$cli_path" ]]; then
    printf 'aeoncli binary is not executable: %s\n' "$cli_path" >&2
    exit 1
fi

for utility in tar gzip bzip2 xz cmp; do
    if ! command -v "$utility" >/dev/null 2>&1; then
        printf 'Required system utility is missing: %s\n' "$utility" >&2
        exit 1
    fi
done

temp_root="$(mktemp -d "${TMPDIR:-/tmp}/aeon-backup-verify.XXXXXX")"
trap 'rm -rf -- "$temp_root"' EXIT

source_dir="$temp_root/source"
mkdir -p "$source_dir/nested"
printf 'AEON external archive validation\n' > "$source_dir/nested/hello.txt"

verify_format() {
    local name="$1"
    local compression="$2"
    local extension="$3"
    local list_flags="$4"
    local extract_flags="$5"
    local output_dir="$temp_root/output-$name"
    local restore_dir="$temp_root/restore-$name"
    local archives
    local archive
    local entries

    mkdir -p "$output_dir" "$restore_dir"

    "$cli_path" backup \
        --path "$source_dir" \
        --output "$output_dir" \
        --compress "$compression" \
        --level 6

    shopt -s nullglob
    archives=("$output_dir"/backup_*"$extension")
    shopt -u nullglob

    if [[ "${#archives[@]}" -ne 1 ]]; then
        printf 'Expected exactly one %s archive, found %s\n' "$name" "${#archives[@]}" >&2
        return 1
    fi

    archive="${archives[0]}"
    entries="$(tar "$list_flags" "$archive")"
    if [[ "$entries" != "nested/hello.txt" ]]; then
        printf 'Unexpected contents in %s archive: %s\n' "$name" "$entries" >&2
        return 1
    fi

    tar "$extract_flags" "$archive" -C "$restore_dir"
    cmp -- "$source_dir/nested/hello.txt" "$restore_dir/nested/hello.txt"
    printf 'Verified %-6s archive with system tar\n' "$name"
}

verify_format gzip gzip .tar.gz -tzf -xzf
verify_format bzip2 bzip2 .tar.bz2 -tjf -xjf
verify_format xz xz .tar.xz -tJf -xJf
verify_format none none .tar -tf -xf
