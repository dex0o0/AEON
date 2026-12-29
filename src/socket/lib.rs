use std::{
    ffi::OsString,
    fs, io,
    os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
};

pub const SOCKET_PATH_ENV: &str = "AEON_SOCKET_PATH";
pub const DEFAULT_SOCKET_PATH: &str = "/run/aeon/AEON.sock";

pub fn socket_path() -> PathBuf {
    resolve_socket_path(
        std::env::var_os(SOCKET_PATH_ENV),
        std::env::var_os("XDG_RUNTIME_DIR"),
    )
}

pub fn client_socket_path() -> PathBuf {
    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR");
    let runtime_socket_exists = runtime_dir
        .as_ref()
        .is_some_and(|dir| Path::new(dir).join("aeon/AEON.sock").exists());

    resolve_client_socket_path(
        std::env::var_os(SOCKET_PATH_ENV),
        runtime_dir,
        runtime_socket_exists,
        Path::new(DEFAULT_SOCKET_PATH).exists(),
    )
}

fn resolve_client_socket_path(
    socket_override: Option<OsString>,
    runtime_dir: Option<OsString>,
    runtime_socket_exists: bool,
    system_socket_exists: bool,
) -> PathBuf {
    if let Some(path) = socket_override {
        return PathBuf::from(path);
    }

    let runtime_socket = runtime_dir.map(|dir| PathBuf::from(dir).join("aeon/AEON.sock"));
    if runtime_socket_exists {
        if let Some(path) = runtime_socket.as_ref() {
            return path.clone();
        }
    }

    if system_socket_exists {
        return PathBuf::from(DEFAULT_SOCKET_PATH);
    }

    runtime_socket.unwrap_or_else(|| PathBuf::from(DEFAULT_SOCKET_PATH))
}


fn resolve_socket_path(
    socket_override: Option<OsString>,
    runtime_dir: Option<OsString>,
) -> PathBuf {
    if let Some(path) = socket_override {
        return PathBuf::from(path);
    }

    if let Some(runtime_dir) = runtime_dir {
        return PathBuf::from(runtime_dir).join("aeon/AEON.sock");
    }

    PathBuf::from(DEFAULT_SOCKET_PATH)
}

// Bind without deleting an existing filesystem entry. Missing parent directories
// are created with private permissions; existing directory permissions are preserved.
pub fn create_sock(path: impl AsRef<Path>) -> io::Result<UnixListener> {
    let path = path.as_ref();
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
    }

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
        if let Ok(current) = fs::symlink_metadata(path)
            && current.file_type().is_socket()
            && current.dev() == metadata.dev()
            && current.ino() == metadata.ino()
        {
            let _ = fs::remove_file(path);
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
#[path = "../../tests/unit/socket_path.rs"]
mod path_tests;

#[cfg(test)]
#[path = "../../tests/unit/socket_framing.rs"]
mod framing_tests;

#[cfg(test)]
#[path = "../../tests/unit/socket_creation.rs"]
mod tests;
