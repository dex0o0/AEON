use std::{
    collections::{HashMap, HashSet},
    io,
    net::IpAddr,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use sysinfo::{Disks, ProcessRefreshKind, ProcessesToUpdate, System};
use tokio::{process::Command, time::timeout};

static NETWORK_IS_UP: AtomicBool = AtomicBool::new(false);
static MEM_WARNING_ACTIVE: AtomicBool = AtomicBool::new(false);

const DISK_WARNING_THRESHOLD: f64 = 0.90;
const DISK_WARNING_REPEAT_INTERVAL: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Clone, PartialEq, Eq)]
struct DiskWarning {
    mount_point: String,
    usage_percent: u8,
}

impl DiskWarning {
    fn from_usage(mount_point: String, total_space: u64, available_space: u64) -> Option<Self> {
        if total_space == 0 {
            return None;
        }

        let used_space = total_space.saturating_sub(available_space);
        let usage_ratio = used_space as f64 / total_space as f64;
        if usage_ratio < DISK_WARNING_THRESHOLD {
            return None;
        }

        Some(Self {
            mount_point,
            usage_percent: (usage_ratio * 100.0).round().clamp(0.0, 100.0) as u8,
        })
    }
}

#[derive(Debug, Default)]
struct DiskWarningTracker {
    last_notified: HashMap<String, Instant>,
}

impl DiskWarningTracker {
    fn update(&mut self, active_warnings: &[DiskWarning], now: Instant) -> Vec<String> {
        let active_mount_points: HashSet<&str> = active_warnings
            .iter()
            .map(|warning| warning.mount_point.as_str())
            .collect();

        // Clear resolved or removed mounts so a future warning is sent immediately.
        self.last_notified
            .retain(|mount_point, _| active_mount_points.contains(mount_point.as_str()));

        active_warnings
            .iter()
            .filter_map(|warning| {
                let reminder_due =
                    self.last_notified
                        .get(&warning.mount_point)
                        .is_none_or(|last_sent| {
                            now.saturating_duration_since(*last_sent)
                                >= DISK_WARNING_REPEAT_INTERVAL
                        });

                if !reminder_due {
                    return None;
                }

                self.last_notified.insert(warning.mount_point.clone(), now);

                Some(format!(
                    "Low disk space: {} is {}% full.",
                    warning.mount_point, warning.usage_percent
                ))
            })
            .collect()
    }
}

#[derive(Debug)]
pub struct Idisks {
    pub disk: Mutex<Disks>,
    // Kept as a summary for existing callers of the monitoring state.
    pub disk_warining_active: AtomicBool,
    pub disks_fill: Vec<String>,
    disk_warning_tracker: DiskWarningTracker,
}

#[derive(Debug)]
pub struct Icpu {
    pub cpu_usage: Mutex<f32>,
    pub cpu_temp: Mutex<u32>,
    pub cpu_warning_active: AtomicBool,
    pub cpu_warning_start: Mutex<Option<Instant>>,
    pub cpu_100_notif: AtomicBool,
    pub cpu_100_start: Mutex<Option<Instant>>,
}

#[derive(Debug)]
pub struct Systate {
    pub sys: System,
    pub mem_useag: Mutex<f32>,
    pub swap_usage: Mutex<f32>,
}

#[derive(Debug)]
struct IsOverheadCpu {
    value: f32,
    status: bool,
}

impl Default for Icpu {
    fn default() -> Self {
        Self {
            cpu_usage: Mutex::new(0.0),
            cpu_temp: Mutex::new(0),
            cpu_warning_active: AtomicBool::new(false),
            cpu_warning_start: Mutex::new(None),
            cpu_100_notif: AtomicBool::new(false),
            cpu_100_start: Mutex::new(None),
        }
    }
}

impl Default for Systate {
    fn default() -> Self {
        Self {
            sys: System::new(),
            mem_useag: Mutex::new(0.0),
            swap_usage: Mutex::new(0.0),
        }
    }
}

impl Default for Idisks {
    fn default() -> Self {
        Self {
            disk: Mutex::new(Disks::new_with_refreshed_list()),
            disk_warining_active: AtomicBool::new(false),
            disks_fill: Vec::new(),
            disk_warning_tracker: DiskWarningTracker::default(),
        }
    }
}

//check SWAP usage
pub fn monswap(state: &mut Systate) {
    state.sys.refresh_memory();
    let swap = sysinfo::System::free_swap(&state.sys);
    let total = sysinfo::System::total_swap(&state.sys);

    let mut mem = state.swap_usage.lock().unwrap();
    *mem = (total - swap) as f32 / 1024.0 / 1024.0;
    if total == 0 {
        return;
    }
    if (total - swap) as f32 >= total as f32 * 0.8 {
        let massage = "your use of partition swap is high\nplease check".to_string();
        notif_log_sys!(massage);
    }
}

//check CPU usage
pub fn moncpu(state: &mut Systate, icpu: &mut Icpu, value: f32) {
    state.sys.refresh_cpu_usage();
    let cpu_usage = state.sys.global_cpu_usage();
    let mut cpu = icpu.cpu_usage.lock().expect("E");
    *cpu = cpu_usage;
    drop(cpu);

    //100% send now notify
    if cpu_usage >= 99.0 {
        let mut start_opt = icpu
            .cpu_100_start
            .lock()
            .expect("Error can't lock cpu_100_start");
        if start_opt.is_none() {
            *start_opt = Some(Instant::now());
        } else {
            let elipsed = start_opt.expect("Error to ger elipsed").elapsed();
            if elipsed >= Duration::from_secs(3) {
                let already_notifed = icpu.cpu_100_notif.load(Ordering::SeqCst);

                if !already_notifed {
                    let message = cpu_critical_message(cpu_usage);
                    notif_log_sys!(message);
                    icpu.cpu_100_notif.store(true, Ordering::SeqCst);
                }
            }
        }
    }
    //if CPU usage for 5sec > value notify warning
    if cpu_usage > value {
        let mut start_opt = icpu
            .cpu_warning_start
            .lock()
            .expect("Error can't lock cpu_warning_start lock");

        if start_opt.is_none() {
            *start_opt = Some(Instant::now());
        } else {
            let elapsed = start_opt.expect("Error get elapsed").elapsed();
            if elapsed >= Duration::from_secs(10) {
                let already_warned = icpu.cpu_warning_active.load(Ordering::SeqCst);
                if !already_warned {
                    let massage = format!(
                        "your CPU for 5 secend is high\n=>{}%",
                        state.sys.global_cpu_usage()
                    );
                    notif_log_sys!(massage);
                    icpu.cpu_warning_active.store(true, Ordering::SeqCst);
                }
            }
        }
    } else {
        let mut start_opt = icpu
            .cpu_warning_start
            .lock()
            .expect("Error to unlock cpu_warning_start");

        *start_opt = None;
        if icpu.cpu_warning_active.load(Ordering::SeqCst) {
            icpu.cpu_warning_active.store(false, Ordering::SeqCst);
        }
    }

    let comp = sysinfo::Components::new_with_refreshed_list();
    let temp = comp
        .iter()
        .find(|c| {
            c.label().to_lowercase().contains("cpu") || c.label().to_lowercase().contains("core")
        })
        .map(|c| c.temperature().unwrap_or(0.0) as u32)
        .unwrap_or(0);

    if let Ok(mut cpu_temp_lock) = icpu.cpu_temp.lock() {
        *cpu_temp_lock = temp;
    }
}

//check DISK usage
pub fn check_disk(state: &mut Idisks) {
    let active_warnings = {
        let mut disks = state.disk.lock().unwrap();
        disks.refresh(false);

        disks
            .iter()
            .filter_map(|disk| {
                DiskWarning::from_usage(
                    disk.mount_point().display().to_string(),
                    disk.total_space(),
                    disk.available_space(),
                )
            })
            .collect::<Vec<_>>()
    };

    let now = Instant::now();
    let notifications = state.disk_warning_tracker.update(&active_warnings, now);

    state
        .disk_warining_active
        .store(!active_warnings.is_empty(), Ordering::SeqCst);
    state.disks_fill = active_warnings
        .iter()
        .map(|warning| format!("{} ({}% used)", warning.mount_point, warning.usage_percent))
        .collect();

    for message in notifications {
        notif_send!("{}", message);
        log_sys!("{}", message);
    }
}

fn cpu_critical_message(cpu_usage: f32) -> String {
    format!("CPU usage critical: {:.0}%.", cpu_usage)
}

//check MEMORY usage
pub fn check_mem(state: &mut Systate) {
    state.sys.refresh_memory();
    let total = state.sys.total_memory();
    let usage = state.sys.used_memory();

    let mut mem = state.mem_useag.lock().unwrap();
    *mem = usage as f32 / 1024.0 / 1024.0 / 1024.0;
    drop(mem);

    if usage as f32 >= (total as f32 * 0.8) {
        if !MEM_WARNING_ACTIVE.load(Ordering::SeqCst) {
            let massage = format!(
                "mempry usage is very high:{}",
                (usage as f32 / 1024.0 / 1024.0 / 1024.0)
            );
            notif_log_sys!(massage);
            MEM_WARNING_ACTIVE.store(true, Ordering::SeqCst);
        }
    } else {
        MEM_WARNING_ACTIVE.store(false, Ordering::SeqCst);
    }
}

/// <center><h1>Ping function</h1></center>
/// <hr/>
/// <br/>
/// <h5>Ping with</h5>
/// <br/>
/// unix command "ping 8.8.8.8"
///
/// you can use this function to other file
///```
// check_net("<ip address>").await;
///```
/// <h2>for example</h2>
///
/// ```
// check_net("8.8.8.8").await;
/// ```
const PING_COMMAND_TIMEOUT: Duration = Duration::from_secs(6);

#[cfg(unix)]
fn build_ping_command(address: IpAddr) -> Command {
    let mut command = Command::new("ping");
    command
        .args(["-n", "-W", "5", "-c", "1"])
        .arg(address.to_string())
        .kill_on_drop(true);
    command
}

#[cfg(unix)]
async fn command_output_with_timeout(
    command: &mut Command,
    deadline: Duration,
) -> io::Result<std::process::Output> {
    command.kill_on_drop(true);
    match timeout(deadline, command.output()).await {
        Ok(result) => result,
        Err(_) => Err(io::Error::new(io::ErrorKind::TimedOut, "command timed out")),
    }
}

#[cfg(unix)]
pub async fn check_net(ip: &str) -> io::Result<()> {
    let address = ip
        .parse::<IpAddr>()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;

    let mut command = build_ping_command(address);
    let ping_result = command_output_with_timeout(&mut command, PING_COMMAND_TIMEOUT).await;

    match ping_result {
        Ok(output) => {
            let was_net_up = NETWORK_IS_UP.load(Ordering::SeqCst);

            if output.status.success() {
                if !was_net_up {
                    notif_send!("network is up");
                    log_error!("network is up");
                    NETWORK_IS_UP.store(true, Ordering::SeqCst);
                }
            } else if was_net_up {
                notif_send!("network is down");
                log_error!("network is down");
                NETWORK_IS_UP.store(false, Ordering::SeqCst);
            }
        }
        Err(error) => {
            eprintln!("Failed to execute ping command:{}", error);
            let was_net_up = NETWORK_IS_UP.load(Ordering::SeqCst);
            if was_net_up {
                let message = format!("network connection lost:{}", error);
                notif_send!("{}", message);
                log_error!("network connection lost");
                NETWORK_IS_UP.store(false, Ordering::SeqCst);
            }
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod network_probe_tests {
    use super::build_ping_command;
    use std::net::IpAddr;

    #[test]
    fn ping_flags_are_passed_as_separate_arguments() {
        let address = "192.0.2.1".parse::<IpAddr>().unwrap();
        let command = build_ping_command(address);
        let args = command
            .as_std()
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>();

        assert_eq!(
            args.iter().map(String::as_str).collect::<Vec<_>>(),
            ["-n", "-W", "5", "-c", "1", "192.0.2.1"]
        );
    }

    #[tokio::test]
    async fn rejects_non_ip_probe_targets() {
        let error = super::check_net("--help").await.unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    }

    #[tokio::test]
    async fn enforces_command_deadline() {
        let mut command = tokio::process::Command::new("sleep");
        command.arg("5");

        let error =
            super::command_output_with_timeout(&mut command, std::time::Duration::from_millis(25))
                .await
                .unwrap_err();

        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    }
}

#[derive(Debug, Clone)]
pub struct Process {
    pub pid: u32,
    pub name: String,
    pub cpu_usage: f32,
    pub mem_usage: f64,
    pub run_time: u64,
    pub first_seen: Instant,
}

#[derive(Debug)]
pub struct ProcessWatcher {
    pub tracked_processes: Mutex<HashMap<u32, Process>>,
    pub cpu_threshold: f32,
    pub mem_threshold: f64,
    pub time_threshold: u64,
    pub warning_active: AtomicBool,
    pub is_first_run: AtomicBool,
}

impl Default for ProcessWatcher {
    fn default() -> Self {
        Self {
            tracked_processes: Mutex::new(HashMap::new()),
            cpu_threshold: 80.0,
            mem_threshold: 1024.0 * 1024.0 * 5.0,
            time_threshold: 300,
            warning_active: AtomicBool::new(false),
            is_first_run: AtomicBool::new(true),
        }
    }
}

fn process_refresh_kind() -> ProcessRefreshKind {
    ProcessRefreshKind::nothing()
        .with_cpu()
        .with_memory()
        .without_tasks()
}

#[cfg(test)]
mod process_refresh_tests {
    use super::process_refresh_kind;

    #[test]
    fn process_monitor_refreshes_cpu_and_memory_without_enumerating_tasks() {
        let refresh = process_refresh_kind();

        assert!(refresh.cpu());
        assert!(refresh.memory());
        assert!(!refresh.tasks());
    }
}

pub fn scan_processes(state: &mut Systate, watcher: &ProcessWatcher) {
    let is_first = watcher.is_first_run.swap(false, Ordering::SeqCst);

    state.sys.refresh_cpu_usage();

    // Process monitoring only needs each process's CPU and memory usage.
    // On Linux, the default refresh also enumerates every thread (task), which
    // can multiply the number of entries retained by sysinfo on thread-heavy hosts.
    state
        .sys
        .refresh_processes_specifics(ProcessesToUpdate::All, true, process_refresh_kind());

    if is_first {
        return;
    }

    let processes = state.sys.processes();
    let mut tracked = watcher.tracked_processes.lock().unwrap();
    let now = Instant::now();

    tracked.retain(|pid, _| processes.keys().any(|p| p.as_u32() == *pid));
    tracked.shrink_to_fit();
    let num_cores = state.sys.cpus().len() as f32;

    processes.iter().for_each(|(pid, process)| {
        let raw_cpu = process.cpu_usage();
        let cpu = is_overhead_cpu(raw_cpu, num_cores);
        let mem = process.memory() as f64 / 1024.0;

        // dbg!(mem, watcher.mem_threshold);
        // dbg!(raw_cpu, num_cores, cpu);

        let name = process.name().to_string_lossy().to_string();

        let is_suspicious = cpu.status || mem > watcher.mem_threshold;

        // dbg!(
        //     mem,
        //     watcher.mem_threshold,
        //     mem,
        //     watcher.mem_threshold,
        //     raw_cpu
        // );

        if is_suspicious {
            if let Some(existing) = tracked.get_mut(&pid.as_u32()) {
                existing.cpu_usage = cpu.value;
                existing.mem_usage = mem;

                existing.run_time = now.duration_since(existing.first_seen).as_secs();
                if existing.run_time >= watcher.time_threshold {
                    let msg = format!(
                        "Suspicious process detected\n\
                        Name:{}\n\
                        PID:{}\n\
                        CPU:{:.2}%\n\
                        Memory:{:.2}MB",
                        name,
                        pid,
                        cpu.value,
                        mem / 1024.0
                    );
                    // notif_log_sys!(msg);
                    log_sys!("{}", msg);
                }
            } else {
                tracked.insert(
                    pid.as_u32(),
                    Process {
                        pid: pid.as_u32(),
                        name: name.clone(),
                        cpu_usage: cpu.value,
                        mem_usage: mem,
                        run_time: 0,
                        first_seen: now,
                    },
                );
            }
        } else {
            if tracked.remove(&pid.as_u32()).is_some() {
                let msg = format!(" {} PID {} is now normal", name, pid);
                log_sys!("Process:{}", msg);
                // notif_log_sys!(msg);
                // dbg!(msg);
            }
        }
    });
    if tracked.is_empty() {
        tracked.shrink_to_fit();
    }
}

fn is_overhead_cpu(raw_core: f32, num_core: f32) -> IsOverheadCpu {
    if raw_core == 0.0 {
        return IsOverheadCpu {
            value: raw_core,
            status: false,
        };
    }

    let total_cpu_usage = raw_core / num_core;
    if total_cpu_usage > 80.0 {
        IsOverheadCpu {
            value: total_cpu_usage,
            status: true,
        }
    } else {
        IsOverheadCpu {
            value: total_cpu_usage,
            status: false,
        }
    }
}

#[cfg(test)]
mod notification_tests {
    use super::{
        DISK_WARNING_REPEAT_INTERVAL, DiskWarning, DiskWarningTracker, cpu_critical_message,
    };
    use std::time::{Duration, Instant};

    fn warning(mount_point: &str, usage_percent: u8) -> DiskWarning {
        DiskWarning {
            mount_point: mount_point.to_string(),
            usage_percent,
        }
    }

    #[test]
    fn disk_warning_threshold_is_ninety_percent() {
        assert!(DiskWarning::from_usage("/".into(), 100, 10).is_some());
        assert!(DiskWarning::from_usage("/".into(), 100, 11).is_none());
        assert!(DiskWarning::from_usage("/".into(), 0, 0).is_none());
    }

    #[test]
    fn sends_a_disk_warning_the_first_time_it_becomes_critical() {
        let mut tracker = DiskWarningTracker::default();
        let now = Instant::now();

        let messages = tracker.update(&[warning("/", 95)], now);

        assert_eq!(messages, ["Low disk space: / is 95% full."]);
    }

    #[test]
    fn repeats_disk_warning_after_the_reminder_interval() {
        let mut tracker = DiskWarningTracker::default();
        let now = Instant::now();
        let active = [warning("/home", 97)];

        assert_eq!(tracker.update(&active, now).len(), 1);
        assert!(
            tracker
                .update(
                    &active,
                    now + DISK_WARNING_REPEAT_INTERVAL - Duration::from_secs(1)
                )
                .is_empty()
        );

        let reminders = tracker.update(&active, now + DISK_WARNING_REPEAT_INTERVAL);
        assert_eq!(reminders, ["Low disk space: /home is 97% full."]);
    }

    #[test]
    fn resolved_disk_warning_is_reset_and_notifies_again_if_it_reappears() {
        let mut tracker = DiskWarningTracker::default();
        let now = Instant::now();
        let active = [warning("/", 92)];

        assert_eq!(tracker.update(&active, now).len(), 1);
        assert!(
            tracker
                .update(&[], now + Duration::from_secs(60))
                .is_empty()
        );

        let notifications = tracker.update(&active, now + Duration::from_secs(120));
        assert_eq!(notifications.len(), 1);
    }

    #[test]
    fn tracks_each_mount_point_independently() {
        let mut tracker = DiskWarningTracker::default();
        let now = Instant::now();
        let both = [warning("/", 95), warning("/home", 96)];

        assert_eq!(tracker.update(&both, now).len(), 2);
        assert!(
            tracker
                .update(&[warning("/", 95)], now + Duration::from_secs(60))
                .is_empty()
        );

        let home_returns = tracker.update(
            &[warning("/", 95), warning("/home", 96)],
            now + Duration::from_secs(120),
        );
        assert_eq!(home_returns, ["Low disk space: /home is 96% full."]);
    }

    #[test]
    fn cpu_critical_notification_is_short_and_clear() {
        assert_eq!(cpu_critical_message(100.0), "CPU usage critical: 100%.");
    }
}
