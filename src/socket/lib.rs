use std::{
    fs, io,
    os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
};

pub const SOCKET_PATH_ENV: &str = "AEON_SOCKET_PATH";
pub const DEFAULT_SOCKET_PATH: &str = "/run/aeon/AEON.sock";

pub fn socket_path() -> PathBuf {
    std::env::var_os(SOCKET_PATH_ENV)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_SOCKET_PATH))
}

// Bind without deleting an existing filesystem entry. The parent directory
// must be created and permissioned by the service manager or the caller.
pub fn create_sock(path: impl AsRef<Path>) -> io::Result<UnixListener> {
    let path = path.as_ref();
    let listener = UnixListener::bind(path)?;
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_socket() => metadata,
        Ok(_) => {
            drop(listener);
            return Err(io::Error::other(
                "bound IPC path is no longer a Unix socket",
            ));
        }
        Err(error) => {
            drop(listener);
            return Err(error);
        }
    };

    if let Err(error) = fs::set_permissions(path, fs::Permissions::from_mode(0o660)) {
        drop(listener);
        if let Ok(current) = fs::symlink_metadata(path) {
            if current.file_type().is_socket()
                && current.dev() == metadata.dev()
                && current.ino() == metadata.ino()
            {
                let _ = fs::remove_file(path);
            }
        }
        return Err(error);
    }

    Ok(listener)
}

pub const MAX_FRAME_BYTES: usize = 64 * 1024;

pub async fn socket_send(stream: &mut UnixStream, msg: &str) -> io::Result<()> {
    if msg.len() > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "IPC frame exceeds the maximum allowed size",
        ));
    }
    if msg.bytes().any(|byte| matches!(byte, b'\n' | b'\r')) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "IPC frame must not contain newline characters",
        ));
    }
    stream.write_all(msg.as_bytes()).await?;
    stream.write_all(b"\n").await?;
    stream.flush().await
}

pub async fn socket_get_limited(stream: &mut UnixStream, max_bytes: usize) -> io::Result<String> {
    let mut frame = Vec::with_capacity(max_bytes.min(128));
    loop {
        let mut byte = [0_u8; 1];
        match stream.read_exact(&mut byte).await {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "IPC peer closed before sending a complete frame",
                ));
            }
            Err(error) => return Err(error),
        }
        if byte[0] == b'\n' {
            break;
        }
        if frame.len() == max_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "IPC frame exceeds the maximum allowed size",
            ));
        }
        frame.push(byte[0]);
    }
    if frame.last() == Some(&b'\r') {
        frame.pop();
    }
    if frame.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "IPC frame must not be empty",
        ));
    }
    String::from_utf8(frame).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "IPC frame must contain valid UTF-8",
        )
    })
}

pub async fn socket_get(stream: &mut UnixStream) -> io::Result<String> {
    socket_get_limited(stream, MAX_FRAME_BYTES).await
}

pub async fn respond(stream: &mut UnixStream, msg: &str, cmd_name: &str) {
    if let Err(e) = socket_send(stream, cmd_name).await {
        log_error!("{}:{}:{}", msg, cmd_name, e);
    }
}

#[cfg(test)]
mod framing_tests {
    use super::*;
    use tokio::io::AsyncWriteExt;
    use tokio::net::UnixStream;

    #[tokio::test]
    async fn reads_one_newline_terminated_frame() {
        let (mut client, mut server) = UnixStream::pair().unwrap();
        client.write_all(b"PING\r\n").await.unwrap();
        assert_eq!(socket_get_limited(&mut server, 64).await.unwrap(), "PING");
    }

    #[tokio::test]
    async fn rejects_empty_frames() {
        let (mut client, mut server) = UnixStream::pair().unwrap();
        client.write_all(b"\n").await.unwrap();
        assert_eq!(
            socket_get_limited(&mut server, 64)
                .await
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[tokio::test]
    async fn rejects_oversized_frames() {
        let (mut client, mut server) = UnixStream::pair().unwrap();
        client.write_all(b"12345").await.unwrap();
        assert_eq!(
            socket_get_limited(&mut server, 4).await.unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[tokio::test]
    async fn rejects_unterminated_frames_on_eof() {
        let (mut client, mut server) = UnixStream::pair().unwrap();
        client.write_all(b"PING").await.unwrap();
        drop(client);
        assert_eq!(
            socket_get_limited(&mut server, 64)
                .await
                .unwrap_err()
                .kind(),
            io::ErrorKind::UnexpectedEof
        );
    }

    #[tokio::test]
    async fn rejects_newline_injection_on_send() {
        let (mut client, _server) = UnixStream::pair().unwrap();
        assert_eq!(
            socket_send(&mut client, "PING\nSTATUS")
                .await
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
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
