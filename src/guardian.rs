use aeon::socket::lib::{socket_get, socket_send};
use std::time::{Duration, Instant};
use tokio::net::UnixStream;
use tokio::process::Command;
use tokio::time::{self, timeout};

const SOCK_PATH: &str = "/tmp/AEON.sock";
const SOCKET_REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
const RESTART_COOLDOWN: Duration = Duration::from_secs(30);

async fn request_daemon(command: &str) -> Option<String> {
    timeout(SOCKET_REQUEST_TIMEOUT, async {
        let mut stream = UnixStream::connect(SOCK_PATH).await.ok()?;
        socket_send(&mut stream, command).await.ok()?;
        socket_get(&mut stream).await.ok()
    })
    .await
    .ok()
    .flatten()
}

async fn check_health() -> bool {
    request_daemon("PING").await.as_deref() == Some("PONG")
}

fn build_restart_command() -> Command {
    let mut command = Command::new("systemctl");
    command.args(["--no-block", "restart", "AEON.service"]);
    command
}

async fn restart_daemon() {
    let result = build_restart_command().status().await;

    match result {
        Ok(status) if status.success() => {
            println!("[GUARDIAN] requested restart of AEON.service");
        }
        Ok(status) => {
            eprintln!("[GUARDIAN] systemd rejected AEON.service restart: {status}");
        }
        Err(error) => {
            eprintln!("[GUARDIAN] failed to request AEON.service restart: {error}");
        }
    }
}

async fn print_daemon_response(command: &str, label: &str) {
    match request_daemon(command).await {
        Some(response) => println!("{label}: {response:#?}"),
        None => eprintln!("[GUARDIAN] {label} request failed or timed out"),
    }
}

async fn get_status() {
    print_daemon_response("STATUS", "STATUS").await;
}

async fn get_cpu() {
    print_daemon_response("CPUINFO", "CPU").await;
}

async fn get_gpu() {
    print_daemon_response("GPUINFO", "GPU").await;
}

async fn get_disk() {
    print_daemon_response("DISKINFO", "DISK").await;
}

#[tokio::main]
async fn main() {
    let mut interval = time::interval(Duration::from_secs(5));
    let mut last_restart: Option<Instant> = None;

    loop {
        interval.tick().await;

        if check_health().await {
            last_restart = None;
            get_status().await;
            get_disk().await;
            get_cpu().await;
            get_gpu().await;
            continue;
        }

        println!("[GUARDIAN] AEON health check failed");

        let restart_due = last_restart
            .map(|last| last.elapsed() >= RESTART_COOLDOWN)
            .unwrap_or(true);

        if restart_due {
            restart_daemon().await;
            last_restart = Some(Instant::now());
        } else {
            println!("[GUARDIAN] restart suppressed by cooldown");
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn recovery_targets_only_the_aeon_systemd_unit() {
        let command = super::build_restart_command();
        let args = command
            .as_std()
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>();

        assert_eq!(
            command.as_std().get_program().to_string_lossy(),
            "systemctl"
        );
        assert_eq!(
            args.iter().map(String::as_str).collect::<Vec<_>>(),
            ["--no-block", "restart", "AEON.service"]
        );
    }
}
