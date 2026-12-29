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
#[path = "../../tests/unit/backup.rs"]
mod tests;
