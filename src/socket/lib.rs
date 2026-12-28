use std::{
    fs, io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
};

pub const SOCKET_PATH_ENV: &str = "AEON_SOCKET_PATH";
pub const DEFAULT_SOCKET_PATH: &str = "/run/aeon/AEON.sock";

pub fn socket_path() -> PathBuf {
    std::env::var_os(SOCKET_PATH_ENV)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_SOCKET_PATH))
}

// Send a newline-terminated message through the Unix socket.
pub async fn socket_send(stream: &mut UnixStream, msg: &str) -> io::Result<()> {
    let format_msg = format!("{}\n", msg);
    stream.write_all(format_msg.as_bytes()).await?;
    stream.flush().await?;
    Ok(())
}

// Read one newline-terminated message from the Unix socket.
pub async fn socket_get(stream: &mut UnixStream) -> io::Result<String> {
    let mut reader = BufReader::new(stream);
    let mut response = String::new();

    reader.read_line(&mut response).await?;

    Ok(response.trim().to_string())
}

// Bind without deleting an existing filesystem entry. The parent directory
// must be created and permissioned by the service manager or the caller.
pub fn create_sock(path: impl AsRef<Path>) -> io::Result<UnixListener> {
    let path = path.as_ref();
    let listener = UnixListener::bind(path)?;

    if let Err(error) = fs::set_permissions(path, fs::Permissions::from_mode(0o660)) {
        drop(listener);
        let _ = fs::remove_file(path);
        return Err(error);
    }

    Ok(listener)
}

pub async fn respond(stream: &mut UnixStream, msg: &str, cmd_name: &str) {
    if let Err(e) = socket_send(stream, cmd_name).await {
        log_error!("{}:{}:{}", msg, cmd_name, e);
    }
}

#[cfg(test)]
mod tests {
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
}
