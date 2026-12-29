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
