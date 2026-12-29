use super::*;
use std::{
    os::unix::fs::{FileTypeExt, PermissionsExt},
    time::{SystemTime, UNIX_EPOCH},
};

fn temp_test_dir() -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock should be after the Unix epoch")
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("aeon-socket-test-{}-{nonce}", std::process::id()));
    fs::create_dir(&path).expect("test directory should be created");
    path
}

#[tokio::test]
async fn creates_missing_parent_directories_with_private_permissions() {
    let dir = temp_test_dir();
    let parent = dir.join("runtime").join("aeon");
    let path = parent.join("AEON.sock");

    let listener = create_sock(&path).expect("socket parent should be created");
    let metadata = fs::metadata(&parent).expect("socket parent should exist");

    assert_eq!(metadata.permissions().mode() & 0o777, 0o700);

    drop(listener);
    fs::remove_dir_all(&dir).expect("temporary directory should be removed");
}

#[tokio::test]
async fn preserves_permissions_of_an_existing_parent_directory() {
    let dir = temp_test_dir();
    let parent = dir.join("aeon");
    fs::create_dir(&parent).expect("parent directory should be created");
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o750))
        .expect("parent permissions should be set");
    let path = parent.join("AEON.sock");

    let listener = create_sock(&path).expect("socket should be created");
    let metadata = fs::metadata(&parent).expect("parent metadata should exist");

    assert_eq!(metadata.permissions().mode() & 0o777, 0o750);

    drop(listener);
    fs::remove_dir_all(&dir).expect("temporary directory should be removed");
}

#[tokio::test]
async fn creates_socket_with_restricted_permissions() {
    let dir = temp_test_dir();
    let path = dir.join("AEON.sock");

    let listener = create_sock(&path).expect("socket should be created");
    let metadata = fs::symlink_metadata(&path).expect("socket metadata should exist");

    assert!(metadata.file_type().is_socket());
    assert_eq!(metadata.permissions().mode() & 0o777, 0o660);

    drop(listener);
    fs::remove_file(&path).expect("socket should be removed");
    fs::remove_dir(&dir).expect("test directory should be removed");
}

#[test]
fn refuses_existing_path_without_removing_it() {
    let dir = temp_test_dir();
    let path = dir.join("AEON.sock");
    fs::write(&path, b"keep this file").expect("fixture should be written");

    assert!(create_sock(&path).is_err());
    assert_eq!(
        fs::read(&path).expect("existing file should remain"),
        b"keep this file"
    );

    fs::remove_file(&path).expect("fixture should be removed");
    fs::remove_dir(&dir).expect("test directory should be removed");
}
