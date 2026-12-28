#[macro_use]
mod macros;

use aeon::modules::monitoring::{self, Icpu, Idisks, ProcessWatcher, Systate, scan_processes};
use aeon::modules::scan_sys::Sysinfo;
use aeon::socket::protocol::MAX_REQUEST_BYTES;
use aeon::socket::{
    handler,
    lib::{create_sock, socket_get_limited, socket_path},
};
use cli::DataConf;
use mimalloc::MiMalloc;
use parking_lot::RwLock;
use std::fs;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use std::{env, io};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::watch;
use tokio::task::{JoinError, JoinSet};
use tokio::time::{interval, timeout};
mod cli;

#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

const FILE_DATA_PATH: &str = ".config/AEON/config.json";
const DAEMON_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(8);
const SOCKET_CLIENT_TIMEOUT: Duration = Duration::from_secs(5);
const SOCKET_CLIENT_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);

type DaemonTask = (&'static str, io::Result<()>);

struct BoundSocket {
    listener: UnixListener,
    _cleanup: SocketPathCleanup,
}

impl BoundSocket {
    fn bind(path: &Path) -> io::Result<Self> {
        let listener = create_sock(path)?;
        let cleanup = match SocketPathCleanup::new(path) {
            Ok(cleanup) => cleanup,
            Err(error) => {
                drop(listener);
                return Err(error);
            }
        };

        Ok(Self {
            listener,
            _cleanup: cleanup,
        })
    }
}

struct SocketPathCleanup {
    path: PathBuf,
    device: u64,
    inode: u64,
}

impl SocketPathCleanup {
    fn new(path: &Path) -> io::Result<Self> {
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.file_type().is_socket() {
            return Err(io::Error::other(
                "bound IPC path is no longer a Unix socket",
            ));
        }

        Ok(Self {
            path: path.to_path_buf(),
            device: metadata.dev(),
            inode: metadata.ino(),
        })
    }
}

impl Drop for SocketPathCleanup {
    fn drop(&mut self) {
        match fs::symlink_metadata(&self.path) {
            Ok(metadata)
                if metadata.file_type().is_socket()
                    && metadata.dev() == self.device
                    && metadata.ino() == self.inode =>
            {
                if let Err(error) = fs::remove_file(&self.path) {
                    eprintln!(
                        "Could not remove the daemon's IPC socket '{}': {error}",
                        self.path.display()
                    );
                }
            }
            Ok(_) => {
                eprintln!(
                    "IPC socket path '{}' changed while the daemon was running; refusing to remove it.",
                    self.path.display()
                );
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                eprintln!(
                    "Could not inspect IPC socket path '{}' during cleanup: {error}",
                    self.path.display()
                );
            }
        }
    }
}

// MAIN function
#[tokio::main(flavor = "current_thread")]
async fn main() -> io::Result<()> {
    run().await
}

async fn read_data(path: &PathBuf) -> io::Result<DataConf> {
    if !path.exists() {
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::write(path, b"{}").await?;
    }

    let data = tokio::fs::read_to_string(path).await?;
    let config: DataConf = serde_json::from_str(&data).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "invalid configuration file '{}': {error}. Expected a JSON object with an optional numeric cputsh value between 1 and 100.",
                path.display()
            ),
        )
    })?;

    config.validate().map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid configuration file '{}': {error}", path.display()),
        )
    })?;

    Ok(config)
}

async fn run() -> io::Result<()> {
    println!("Daemon started...");

    let homedir = env::home_dir().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "could not determine the home directory",
        )
    })?;
    let path_conf = homedir.join(FILE_DATA_PATH);
    let conf = read_data(&path_conf).await?;
    if conf.cputsh.is_none() {
        eprintln!("CPU threshold is missing from configuration; using 80%.");
    }
    let cputsh = conf.cpu_threshold();

    let state = Arc::new(RwLock::new(Systate::default()));
    let idisk = Arc::new(RwLock::new(Idisks::default()));
    let icpu = Arc::new(RwLock::new(Icpu::default()));

    let static_info = {
        let mut sys_static = Sysinfo::default();
        if let Err(error) = sys_static.auto_fill() {
            eprintln!("Could not collect all static system information: {error}");
        }

        Arc::new(handler::StaticSystemInfo {
            cpu_brand: sys_static.cpu_brand,
            physical_cores: sys_static.physical_cores,
            total_processor: sys_static.total_processor,
            hyperthreading_enabled: sys_static.hyperthreading_enabled,
            gpu: sys_static.gpu,
            gpu_brand: sys_static.gpu_brand,
            gpu_memory_as_mb: sys_static.gpu_memory_as_mb,
            gpu_temperatuer_celsius: sys_static.gpu_temperatuer_celsius,
        })
    };

    let sock_path = socket_path();
    let listener = BoundSocket::bind(&sock_path).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!(
                "failed to start IPC socket at '{}': {error}",
                sock_path.display()
            ),
        )
    })?;
    println!("socket run on path: '{}'", sock_path.display());

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let mut tasks: JoinSet<DaemonTask> = JoinSet::new();

    let server_idisk = Arc::clone(&idisk);
    let server_icpu = Arc::clone(&icpu);
    let server_static_info = Arc::clone(&static_info);
    let server_shutdown = shutdown_rx.clone();
    tasks.spawn(async move {
        (
            "ipc-server",
            run_socket_server(
                listener,
                server_idisk,
                server_icpu,
                server_static_info,
                server_shutdown,
            )
            .await,
        )
    });

    let cpu_state = Arc::clone(&state);
    let cpu_icpu = Arc::clone(&icpu);
    let cpu_shutdown = shutdown_rx.clone();
    tasks.spawn(async move {
        (
            "cpu-memory-monitor",
            monitor_cpu_memory(cpu_state, cpu_icpu, cputsh, cpu_shutdown).await,
        )
    });

    let disk_idisk = Arc::clone(&idisk);
    let disk_shutdown = shutdown_rx.clone();
    tasks.spawn(async move {
        (
            "disk-monitor",
            monitor_disk(disk_idisk, disk_shutdown).await,
        )
    });

    let network_shutdown = shutdown_rx.clone();
    tasks.spawn(async move { ("network-monitor", monitor_network(network_shutdown).await) });

    let process_state = Arc::clone(&state);
    let process_watcher = Arc::new(ProcessWatcher::default());
    let process_shutdown = shutdown_rx;
    tasks.spawn(async move {
        (
            "process-monitor",
            monitor_processes(process_state, process_watcher, process_shutdown).await,
        )
    });

    let mut shutdown_error = tokio::select! {
        signal_result = wait_for_shutdown_signal() => signal_result.err(),
        completed_task = tasks.join_next() => Some(unexpected_task_exit(completed_task)),
    };

    let _ = shutdown_tx.send(true);
    if let Some(error) = &shutdown_error {
        eprintln!("Daemon stopping after task or signal failure: {error}");
    } else {
        println!("Shutdown signal received; stopping daemon tasks...");
    }

    let drain_result = timeout(DAEMON_SHUTDOWN_TIMEOUT, async {
        let mut first_failure = None;
        while let Some(result) = tasks.join_next().await {
            if let Some(error) = task_failure(result) {
                eprintln!("Daemon task failed while shutting down: {error}");
                if first_failure.is_none() {
                    first_failure = Some(error);
                }
            }
        }
        first_failure
    })
    .await;

    match drain_result {
        Ok(Some(error)) => {
            if shutdown_error.is_none() {
                shutdown_error = Some(error);
            }
        }
        Ok(None) => {}
        Err(_) => {
            eprintln!(
                "Daemon tasks did not stop within {:?}; aborting remaining tasks.",
                DAEMON_SHUTDOWN_TIMEOUT
            );
            tasks.abort_all();
            while tasks.join_next().await.is_some() {}
            if shutdown_error.is_none() {
                shutdown_error = Some(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "daemon tasks exceeded the shutdown deadline",
                ));
            }
        }
    }

    match shutdown_error {
        Some(error) => Err(error),
        None => {
            println!("Daemon stopped cleanly.");
            Ok(())
        }
    }
}

async fn wait_for_shutdown_signal() -> io::Result<()> {
    use tokio::signal::unix::{SignalKind, signal};

    let mut terminate = signal(SignalKind::terminate())?;
    tokio::select! {
        result = tokio::signal::ctrl_c() => result,
        _ = terminate.recv() => Ok(()),
    }
}

async fn wait_for_shutdown(shutdown: &mut watch::Receiver<bool>) {
    if *shutdown.borrow() {
        return;
    }
    let _ = shutdown.changed().await;
}

fn unexpected_task_exit(result: Option<Result<DaemonTask, JoinError>>) -> io::Error {
    match result {
        Some(Ok((name, Ok(())))) => {
            io::Error::other(format!("daemon task '{name}' exited unexpectedly"))
        }
        Some(Ok((name, Err(error)))) => io::Error::new(
            error.kind(),
            format!("daemon task '{name}' failed: {error}"),
        ),
        Some(Err(error)) => {
            io::Error::other(format!("daemon task panicked or was cancelled: {error}"))
        }
        None => io::Error::other("all daemon tasks exited unexpectedly"),
    }
}

fn task_failure(result: Result<DaemonTask, JoinError>) -> Option<io::Error> {
    match result {
        Ok((_name, Ok(()))) => None,
        Ok((name, Err(error))) => Some(io::Error::new(
            error.kind(),
            format!("daemon task '{name}' failed: {error}"),
        )),
        Err(error) => Some(io::Error::other(format!(
            "daemon task panicked or was cancelled: {error}"
        ))),
    }
}

async fn monitor_cpu_memory(
    state: Arc<RwLock<Systate>>,
    icpu: Arc<RwLock<Icpu>>,
    cpu_threshold: f32,
    mut shutdown: watch::Receiver<bool>,
) -> io::Result<()> {
    let mut ticker = interval(Duration::from_secs(1));

    loop {
        tokio::select! {
            _ = wait_for_shutdown(&mut shutdown) => break,
            _ = ticker.tick() => {
                let mut state = state.write();
                let mut icpu = icpu.write();

                monitoring::monswap(&mut state);
                monitoring::moncpu(&mut state, &mut icpu, cpu_threshold);
                monitoring::check_mem(&mut state);
            }
        }
    }

    Ok(())
}

async fn monitor_disk(
    idisk: Arc<RwLock<Idisks>>,
    mut shutdown: watch::Receiver<bool>,
) -> io::Result<()> {
    let mut ticker = interval(Duration::from_secs(2));

    loop {
        tokio::select! {
            _ = wait_for_shutdown(&mut shutdown) => break,
            _ = ticker.tick() => {
                let mut idisk = idisk.write();
                monitoring::check_disk(&mut idisk);
            }
        }
    }

    Ok(())
}

async fn monitor_network(mut shutdown: watch::Receiver<bool>) -> io::Result<()> {
    let mut ticker = interval(Duration::from_secs(60));

    loop {
        tokio::select! {
            _ = wait_for_shutdown(&mut shutdown) => break,
            _ = ticker.tick() => {
                tokio::select! {
                    _ = wait_for_shutdown(&mut shutdown) => return Ok(()),
                    result = monitoring::check_net("8.8.8.8") => {
                        if let Err(error) = result {
                            eprintln!("Network monitoring probe failed: {error}");
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

async fn monitor_processes(
    state: Arc<RwLock<Systate>>,
    watcher: Arc<ProcessWatcher>,
    mut shutdown: watch::Receiver<bool>,
) -> io::Result<()> {
    let mut ticker = interval(Duration::from_secs(10));

    loop {
        tokio::select! {
            _ = wait_for_shutdown(&mut shutdown) => break,
            _ = ticker.tick() => {
                let mut state = state.write();
                scan_processes(&mut state, &watcher);
            }
        }
    }

    Ok(())
}

async fn run_socket_server(
    listener: BoundSocket,
    idisk: Arc<RwLock<Idisks>>,
    icpu: Arc<RwLock<Icpu>>,
    static_info: Arc<handler::StaticSystemInfo>,
    mut shutdown: watch::Receiver<bool>,
) -> io::Result<()> {
    let mut clients = JoinSet::new();

    loop {
        tokio::select! {
            _ = wait_for_shutdown(&mut shutdown) => break,
            accepted = listener.listener.accept() => {
                let (stream, _) = accepted?;
                let client_idisk = Arc::clone(&idisk);
                let client_icpu = Arc::clone(&icpu);
                let client_static_info = Arc::clone(&static_info);

                clients.spawn(async move {
                    serve_socket_client(
                        stream,
                        client_idisk,
                        client_icpu,
                        client_static_info,
                    )
                    .await;
                });
            }
            result = clients.join_next(), if !clients.is_empty() => {
                if let Some(Err(error)) = result {
                    eprintln!("IPC client task failed: {error}");
                }
            }
        }
    }

    let drain_result = timeout(SOCKET_CLIENT_DRAIN_TIMEOUT, async {
        while let Some(result) = clients.join_next().await {
            if let Err(error) = result {
                eprintln!("IPC client task failed during shutdown: {error}");
            }
        }
    })
    .await;

    if drain_result.is_err() {
        eprintln!(
            "IPC clients did not finish within {:?}; aborting remaining connections.",
            SOCKET_CLIENT_DRAIN_TIMEOUT
        );
        clients.abort_all();
        while clients.join_next().await.is_some() {}
    }

    Ok(())
}

async fn serve_socket_client(
    mut stream: UnixStream,
    idisk: Arc<RwLock<Idisks>>,
    icpu: Arc<RwLock<Icpu>>,
    static_info: Arc<handler::StaticSystemInfo>,
) {
    let request = timeout(
        SOCKET_CLIENT_TIMEOUT,
        socket_get_limited(&mut stream, MAX_REQUEST_BYTES),
    )
    .await;

    match request {
        Ok(Ok(message)) => {
            handler::handler(&mut stream, &message, idisk, icpu, static_info).await;
        }
        Ok(Err(error)) => {
            eprintln!("Failed to read IPC request: {error}");
        }
        Err(_) => {
            eprintln!(
                "IPC client exceeded the {:?} request timeout.",
                SOCKET_CLIENT_TIMEOUT
            );
        }
    }
}

#[cfg(test)]
mod tests {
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
}
