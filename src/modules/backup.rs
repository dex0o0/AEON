use bzip2::Compression as Bzip2Compression;
use bzip2::write::BzEncoder;
use chrono::Local;
use flate2::Compression as GzipCompression;
use flate2::write::GzEncoder;
use std::fs::{File, OpenOptions, create_dir_all};
use std::io::Write;
use std::path::{Path, PathBuf};
use tar::Builder;
use walkdir::WalkDir;
use xz2::write::XzEncoder;

#[derive(Debug)]
pub struct BackupConfig {
    pub source_path: PathBuf,
    pub output_dir: PathBuf,
    pub compression: CompressionType,
    pub compression_level: u8,
    pub exclude_patterns: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompressionType {
    Gzip,
    Bzip2,
    Xz,
    None,
}

pub fn create_backup(config: BackupConfig) -> Result<(), String> {
    if !config.source_path.exists() {
        return Err(format!(
            "Source path does not exist: {}",
            config.source_path.display()
        ));
    }

    match config.compression {
        CompressionType::Gzip | CompressionType::Xz if config.compression_level > 9 => {
            return Err("Compression level must be between 0 and 9".to_string());
        }
        CompressionType::Bzip2 if !(1..=9).contains(&config.compression_level) => {
            return Err("Bzip2 compression level must be between 1 and 9".to_string());
        }
        CompressionType::Gzip
        | CompressionType::Bzip2
        | CompressionType::Xz
        | CompressionType::None => {}
    }

    let source_root = std::fs::canonicalize(&config.source_path)
        .map_err(|e| format!("Failed to resolve source path: {e}"))?;
    let output_root = canonicalize_with_missing_tail(&config.output_dir)
        .map_err(|e| format!("Failed to resolve output directory: {e}"))?;
    if output_root.starts_with(&source_root) {
        return Err("Output directory must be outside the source path".to_string());
    }
    create_dir_all(&config.output_dir).map_err(|e| format!("Failed to create output dir: {e}"))?;

    // Include sub-second precision so two quick backups do not share a name.
    let timestamp = Local::now().format("%Y-%m-%d_%H-%M-%S-%f");
    let temporary_path = config
        .output_dir
        .join(format!("backup_{timestamp}.tar.tmp"));
    let final_extension = match config.compression {
        CompressionType::Gzip => "tar.gz",
        CompressionType::Bzip2 => "tar.bz2",
        CompressionType::Xz => "tar.xz",
        CompressionType::None => "tar",
    };
    let final_path = config
        .output_dir
        .join(format!("backup_{timestamp}.{final_extension}"));

    let tar_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary_path)
        .map_err(|e| format!("Failed to create temporary backup: {e}"))?;

    // Finish each encoder explicitly so footer and final write errors are reported.
    let write_result = match config.compression {
        CompressionType::Gzip => {
            let encoder = GzEncoder::new(
                tar_file,
                GzipCompression::new(config.compression_level as u32),
            );
            write_tar(encoder, &config).and_then(|encoder| {
                encoder
                    .finish()
                    .map(|_| ())
                    .map_err(|e| format!("Failed to finish gzip stream: {e}"))
            })
        }
        CompressionType::Bzip2 => {
            let level = Bzip2Compression::try_new(config.compression_level as u32)
                .ok_or_else(|| "Bzip2 compression level must be between 1 and 9".to_string());
            match level {
                Ok(level) => {
                    let encoder = BzEncoder::new(tar_file, level);
                    write_tar(encoder, &config).and_then(|encoder| {
                        encoder
                            .finish()
                            .map(|_| ())
                            .map_err(|e| format!("Failed to finish bzip2 stream: {e}"))
                    })
                }
                Err(error) => Err(error),
            }
        }
        CompressionType::Xz => {
            let encoder = XzEncoder::new(tar_file, config.compression_level as u32);
            write_tar(encoder, &config).and_then(|encoder| {
                encoder
                    .finish()
                    .map(|_| ())
                    .map_err(|e| format!("Failed to finish xz stream: {e}"))
            })
        }
        CompressionType::None => write_tar(tar_file, &config).and_then(|mut file| {
            file.flush()
                .map_err(|e| format!("Failed to flush tar archive: {e}"))
        }),
    };

    if let Err(error) = write_result {
        let _ = std::fs::remove_file(&temporary_path);
        return Err(error);
    }

    if let Err(error) = std::fs::rename(&temporary_path, &final_path) {
        let _ = std::fs::remove_file(&temporary_path);
        return Err(format!("Failed to finalize backup file: {error}"));
    }

    Ok(())
}

fn canonicalize_with_missing_tail(path: &Path) -> std::io::Result<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };

    let mut existing = absolute.as_path();
    let mut missing_components = Vec::new();
    while !existing.exists() {
        let component = existing.file_name().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "output path has no existing ancestor",
            )
        })?;
        missing_components.push(component.to_os_string());
        existing = existing.parent().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "output path has no existing ancestor",
            )
        })?;
    }

    let mut resolved = std::fs::canonicalize(existing)?;
    for component in missing_components.iter().rev() {
        resolved.push(component);
    }
    Ok(resolved)
}

fn write_tar<W: Write>(writer: W, config: &BackupConfig) -> Result<W, String> {
    let mut archive = Builder::new(writer);

    for entry in WalkDir::new(&config.source_path) {
        let entry = entry.map_err(|e| format!("Walkdir error: {e}"))?;

        if should_exclude(entry.path(), &config.exclude_patterns) {
            continue;
        }

        if entry.file_type().is_file() {
            let archive_path = entry
                .path()
                .strip_prefix(&config.source_path)
                .map_err(|e| format!("Failed to build archive path: {e}"))?;
            let mut file = File::open(entry.path())
                .map_err(|e| format!("Failed to open {}: {e}", entry.path().display()))?;
            archive
                .append_file(archive_path, &mut file)
                .map_err(|e| format!("Failed to add file to archive: {e}"))?;
        }
    }

    archive
        .finish()
        .map_err(|e| format!("Failed to finish tar archive: {e}"))?;
    archive
        .into_inner()
        .map_err(|e| format!("Failed to retrieve archive writer: {e}"))
}

fn should_exclude(path: &Path, patterns: &[String]) -> bool {
    let path_str = path.to_string_lossy();
    patterns.iter().any(|pattern| path_str.contains(pattern))
}

#[cfg(test)]
mod tests {
    use super::{BackupConfig, CompressionType, create_backup};
    use bzip2::read::BzDecoder;
    use flate2::read::GzDecoder;
    use std::fs;
    use std::io::{Cursor, Read};
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};
    use tar::Archive;
    use xz2::read::XzDecoder;

    fn unique_temp_dir() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock must be after UNIX_EPOCH")
            .as_nanos();
        std::env::temp_dir().join(format!("aeon-backup-test-{}-{nonce}", std::process::id()))
    }

    fn decode_archive(path: &Path, compression: CompressionType) -> Vec<u8> {
        let mut file = fs::File::open(path).expect("backup should exist");
        let mut decoded = Vec::new();

        match compression {
            CompressionType::Gzip => GzDecoder::new(file).read_to_end(&mut decoded).unwrap(),
            CompressionType::Bzip2 => BzDecoder::new(file).read_to_end(&mut decoded).unwrap(),
            CompressionType::Xz => XzDecoder::new(file).read_to_end(&mut decoded).unwrap(),
            CompressionType::None => file.read_to_end(&mut decoded).unwrap(),
        };

        decoded
    }

    #[test]
    fn creates_readable_archives_for_each_selected_format() {
        let root = unique_temp_dir();
        let source = root.join("source");
        let nested = source.join("nested");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("hello.txt"), b"AEON backup format test").unwrap();

        let cases = [
            (CompressionType::Gzip, "gzip", ".tar.gz"),
            (CompressionType::Bzip2, "bzip2", ".tar.bz2"),
            (CompressionType::Xz, "xz", ".tar.xz"),
            (CompressionType::None, "none", ".tar"),
        ];

        for (compression, directory, extension) in cases {
            let output_dir = root.join(directory);
            let config = BackupConfig {
                source_path: source.clone(),
                output_dir: output_dir.clone(),
                compression,
                compression_level: 6,
                exclude_patterns: Vec::new(),
            };

            create_backup(config).expect("backup creation should succeed");

            let files: Vec<_> = fs::read_dir(&output_dir)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .collect();
            assert_eq!(files.len(), 1, "one backup should be created");
            let backup_path = &files[0];
            assert!(
                backup_path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .ends_with(extension),
                "backup extension should match the selected compression format"
            );

            let tar_bytes = decode_archive(backup_path, compression);
            let mut archive = Archive::new(Cursor::new(tar_bytes));
            let mut entries = archive.entries().unwrap();
            {
                let mut entry = entries.next().unwrap().unwrap();
                assert_eq!(
                    entry.path().unwrap().as_ref(),
                    Path::new("nested/hello.txt")
                );
                let mut contents = String::new();
                entry.read_to_string(&mut contents).unwrap();
                assert_eq!(contents, "AEON backup format test");
            }
            assert!(entries.next().is_none());
        }

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_output_directory_inside_source() {
        let root = unique_temp_dir();
        let source = root.join("source");
        let output = source.join("backups");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("hello.txt"), b"test").unwrap();

        let config = BackupConfig {
            source_path: source,
            output_dir: output.clone(),
            compression: CompressionType::Gzip,
            compression_level: 6,
            exclude_patterns: Vec::new(),
        };

        let error = create_backup(config).expect_err("nested output must be rejected");
        assert!(error.contains("outside the source path"));
        assert!(
            !output.exists(),
            "rejected output directory must not be created"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_invalid_compression_levels_before_creating_output() {
        let root = unique_temp_dir();
        let source = root.join("source");
        let output = root.join("output");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("hello.txt"), b"test").unwrap();

        let invalid_cases = [
            (CompressionType::Gzip, 10, "between 0 and 9"),
            (CompressionType::Bzip2, 0, "between 1 and 9"),
            (CompressionType::Xz, 10, "between 0 and 9"),
        ];

        for (compression, compression_level, expected_message) in invalid_cases {
            let config = BackupConfig {
                source_path: source.clone(),
                output_dir: output.clone(),
                compression,
                compression_level,
                exclude_patterns: Vec::new(),
            };

            let error = create_backup(config).expect_err("invalid level must be rejected");
            assert!(error.contains(expected_message));
            assert!(
                !output.exists(),
                "invalid input must not create output files"
            );
        }

        fs::remove_dir_all(root).unwrap();
    }
}
