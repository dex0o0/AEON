# Backup module

The `aeoncli backup` command creates a TAR archive from a source file or directory. The selected compression mode is applied to the TAR stream; the output suffix identifies the actual format.

## Usage

```bash
aeoncli backup \
  --path ./data \
  --output ./backups \
  --compress gzip \
  --level 6 \
  --exclude cache \
  --verbose
```

`--output` is optional. When it is omitted, the current working directory is used.

## Compression formats

| `--compress` | Output suffix | Supported level |
| --- | --- | --- |
| `gzip` | `.tar.gz` | 0–9 |
| `bzip2` | `.tar.bz2` | 1–9 |
| `xz` | `.tar.xz` | 0–9 |
| `none` | `.tar` | Not used |

The default format is `gzip` and the default level is `6`. Invalid levels are rejected before an output archive is created. A backup is first written to a temporary file and renamed to its final name only after the TAR stream and compression stream have been finished successfully. Failed writes remove the temporary file.

## Exclusions and current scope

Pass `--exclude` more than once to provide multiple exclusion strings. Each string is matched as a substring against the full filesystem path visited by the backup walker; it is not a glob or regular expression.

The output directory must be outside the source path; the command rejects a nested output directory to prevent a backup from attempting to include its own output. The current implementation archives regular files. Symbolic links and empty directories are not included. Files are stored relative to the selected source path, preserving their directory hierarchy without embedding the source's absolute path.

## Restoring archives

Use the matching tool for the selected format. Examples:

```bash
# gzip
mkdir -p restore && tar -xzf backup.tar.gz -C restore

# bzip2
mkdir -p restore && tar -xjf backup.tar.bz2 -C restore

# xz
mkdir -p restore && tar -xJf backup.tar.xz -C restore

# uncompressed TAR
mkdir -p restore && tar -xf backup.tar -C restore
```

Review the archive contents before extracting an archive you did not create yourself.

## Tests

The backup module has round-trip tests for all four output modes. They decompress the generated stream, read the TAR entry, verify its relative path and content, and check the output suffix. Tests also cover invalid compression levels and reject an output directory nested inside the source.

The Linux CI pipeline adds an end-to-end check using the built `aeoncli` binary. It generates Gzip, Bzip2, XZ, and uncompressed TAR archives, lists and extracts each archive with the system `tar` utility, then compares the restored file byte-for-byte with the source. This checks interoperability with standard Linux archive tools in addition to the Rust decoder tests.

Run both levels of validation locally after building the release binaries:

```bash
cargo test --locked --all-targets
cargo build --locked --release --bins
bash scripts/verify-backup-formats.sh target/release/aeoncli
```

The integration script requires `tar`, `gzip`, `bzip2`, `xz`, and `cmp`.
