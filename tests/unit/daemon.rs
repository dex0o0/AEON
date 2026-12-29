use super::*;
use tokio::time::Duration;

fn temp_config_path() -> PathBuf {
    let directory = temp_socket_dir();
    fs::create_dir_all(&directory).unwrap();
    directory.join("config.json")
}

#[tokio::test]
async fn missing_config_uses_default_cpu_threshold() {
    let path = temp_config_path();

    let config = read_data(&path).await.unwrap();

    assert_eq!(config.cpu_threshold(), 80.0);
    assert!(path.exists());
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[tokio::test]
async fn malformed_config_returns_actionable_invalid_data_error() {
    let path = temp_config_path();
    fs::write(&path, b"{ invalid").unwrap();

    let error = read_data(&path).await.unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert!(error.to_string().contains("invalid configuration file"));
    assert!(error.to_string().contains("cputsh"));
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[tokio::test]
async fn out_of_range_config_threshold_is_rejected() {
    let path = temp_config_path();
    fs::write(&path, br#"{"cputsh": 125}"#).unwrap();

    let error = read_data(&path).await.unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert!(error.to_string().contains("between 1 and 100 percent"));
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[tokio::test]
async fn null_config_threshold_uses_default() {
    let path = temp_config_path();
    fs::write(&path, br#"{"cputsh": null}"#).unwrap();

    let config = read_data(&path).await.unwrap();

    assert_eq!(config.cpu_threshold(), 80.0);
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[tokio::test]
async fn bound_socket_removes_its_socket_path_on_drop() {
    let temp_dir = temp_socket_dir();
    fs::create_dir_all(&temp_dir).unwrap();
    let socket_path = temp_dir.join("AEON.sock");

    {
        let _socket = BoundSocket::bind(&socket_path).unwrap();
        assert!(socket_path.exists());
    }

    assert!(!socket_path.exists());
    fs::remove_dir_all(temp_dir).unwrap();
}

#[tokio::test]
async fn socket_cleanup_preserves_a_replaced_path() {
    let temp_dir = temp_socket_dir();
    fs::create_dir_all(&temp_dir).unwrap();
    let socket_path = temp_dir.join("AEON.sock");
    let moved_socket_path = temp_dir.join("original.sock");

    let socket = BoundSocket::bind(&socket_path).unwrap();
    fs::rename(&socket_path, &moved_socket_path).unwrap();
    fs::write(&socket_path, b"preserve this file").unwrap();
    drop(socket);

    assert_eq!(fs::read(&socket_path).unwrap(), b"preserve this file");
    fs::remove_file(&socket_path).unwrap();
    fs::remove_file(&moved_socket_path).unwrap();
    fs::remove_dir_all(temp_dir).unwrap();
}

fn temp_socket_dir() -> PathBuf {
    use std::time::{SystemTime, UNIX_EPOCH};

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("aeon-daemon-test-{}-{nonce}", std::process::id()))
}

#[tokio::test]
async fn shutdown_watch_releases_waiters() {
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let waiter = tokio::spawn(async move {
        let mut shutdown_rx = shutdown_rx;
        timeout(Duration::from_secs(1), wait_for_shutdown(&mut shutdown_rx))
            .await
            .is_ok()
    });

    shutdown_tx.send(true).unwrap();

    assert!(waiter.await.unwrap());
}
