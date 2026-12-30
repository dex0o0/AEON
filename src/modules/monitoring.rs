use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::{self, Write},
    net::IpAddr,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::PathBuf,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use sysinfo::{Components, Disks, Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use tokio::{process::Command, time::timeout};

static MEM_WARNING_ACTIVE: AtomicBool = AtomicBool::new(false);

const NETWORK_TRANSITION_CONFIRMATIONS: u8 = 2;
const NETWORK_PROBE_TARGETS: [&str; 2] = ["1.1.1.1", "8.8.8.8"];

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum NetworkStatus {
    #[default]
    Unknown,
    Online,
    Offline,
}

#[derive(Debug, Default)]
pub struct NetworkStatusTracker {
    status: NetworkStatus,
    consecutive_successes: u8,
    consecutive_failures: u8,
}

impl NetworkStatusTracker {
    pub fn status(&self) -> NetworkStatus {
        self.status
    }

    /// Require consecutive observations before reporting a connectivity transition.
    pub fn observe(&mut self, reachable: bool) -> Option<(NetworkStatus, NetworkStatus)> {
        let next_status = if reachable {
            self.consecutive_failures = 0;
            self.consecutive_successes = self.consecutive_successes.saturating_add(1);
            (self.consecutive_successes >= NETWORK_TRANSITION_CONFIRMATIONS)
                .then_some(NetworkStatus::Online)
        } else {
            self.consecutive_successes = 0;
            self.consecutive_failures = self.consecutive_failures.saturating_add(1);
            (self.consecutive_failures >= NETWORK_TRANSITION_CONFIRMATIONS)
                .then_some(NetworkStatus::Offline)
        }?;

        if self.status == next_status {
            return None;
        }

        let previous = self.status;
        self.status = next_status;
        Some((previous, next_status))
    }
}
static CPU_COMPONENTS: OnceLock<Mutex<Components>> = OnceLock::new();

const DISK_WARNING_THRESHOLD: f64 = 0.90;
const DISK_WARNING_REPEAT_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const DISK_WARNING_STATE_VERSION: u32 = 1;
const SWAP_WARNING_THRESHOLD: f64 = 0.80;
const SWAP_WARNING_REPEAT_INTERVAL: Duration = Duration::from_secs(30 * 60);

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

#[derive(Debug, Serialize, Deserialize)]
struct PersistedDiskWarningState {
    version: u32,
    last_notified_unix_seconds: HashMap<String, u64>,
}

#[derive(Debug, Default)]
struct DiskWarningTracker {
    last_notified: HashMap<String, u64>,
    state_path: Option<PathBuf>,
}

impl DiskWarningTracker {
    fn load(state_path: PathBuf) -> io::Result<Self> {
        let last_notified = match fs::read(&state_path) {
            Ok(contents) => match serde_json::from_slice::<PersistedDiskWarningState>(&contents) {
                Ok(state) if state.version == DISK_WARNING_STATE_VERSION => {
                    state.last_notified_unix_seconds
                }
                Ok(state) => {
                    eprintln!(
                        "Unsupported disk warning state version {}; starting with fresh alert state.",
                        state.version
                    );
                    HashMap::new()
                }
                Err(error) => {
                    eprintln!(
                        "Could not parse disk warning state '{}': {error}; starting with fresh alert state.",
                        state_path.display()
                    );
                    HashMap::new()
                }
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => HashMap::new(),
            Err(error) => return Err(error),
        };

        Ok(Self {
            last_notified,
            state_path: Some(state_path),
        })
    }

    fn update(
        &mut self,
        active_warnings: &[DiskWarning],
        now: SystemTime,
    ) -> io::Result<Vec<String>> {
        let previous_state = self.last_notified.clone();
        let active_mount_points: HashSet<&str> = active_warnings
            .iter()
            .map(|warning| warning.mount_point.as_str())
            .collect();

        // Clear resolved or removed mounts so a future warning is sent immediately.
        self.last_notified
            .retain(|mount_point, _| active_mount_points.contains(mount_point.as_str()));

        let now_unix_seconds = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();

        let notifications = active_warnings
            .iter()
            .filter_map(|warning| {
                let reminder_due =
                    self.last_notified
                        .get(&warning.mount_point)
                        .is_none_or(|last_sent| {
                            now_unix_seconds.saturating_sub(*last_sent)
                                >= DISK_WARNING_REPEAT_INTERVAL.as_secs()
                        });

                if !reminder_due {
                    return None;
                }

                self.last_notified
                    .insert(warning.mount_point.clone(), now_unix_seconds);

                Some(format!(
                    "Low disk space: {} is {}% full.",
                    warning.mount_point, warning.usage_percent
                ))
            })
            .collect();

        if self.last_notified != previous_state
            && let Err(error) = self.persist()
        {
            self.last_notified = previous_state;
            return Err(error);
        }

        Ok(notifications)
    }

    fn persist(&self) -> io::Result<()> {
        let Some(state_path) = &self.state_path else {
            return Ok(());
        };

        if let Some(parent) = state_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let state = PersistedDiskWarningState {
            version: DISK_WARNING_STATE_VERSION,
            last_notified_unix_seconds: self.last_notified.clone(),
        };
        let contents = serde_json::to_vec(&state)
            .map_err(|error| io::Error::other(format!("serialize disk warning state: {error}")))?;

        let temporary_path = state_path.with_extension("tmp");
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&temporary_path)?;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        file.write_all(&contents)?;
        file.sync_all()?;
        drop(file);

        fs::rename(&temporary_path, state_path)?;
        Ok(())
    }
}

#[derive(Debug, Default)]
struct SwapWarningTracker {
    last_notified: Option<Instant>,
}

impl SwapWarningTracker {
    fn should_notify(&mut self, total: u64, used: u64, now: Instant) -> bool {
        if total == 0 || (used as f64 / total as f64) < SWAP_WARNING_THRESHOLD {
            self.last_notified = None;
            return false;
        }

        let reminder_due = self.last_notified.is_none_or(|last_notified| {
            now.saturating_duration_since(last_notified) >= SWAP_WARNING_REPEAT_INTERVAL
        });

        if reminder_due {
            self.last_notified = Some(now);
        }

        reminder_due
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
    swap_warning_tracker: Mutex<SwapWarningTracker>,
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
            swap_warning_tracker: Mutex::new(SwapWarningTracker::default()),
        }
    }
}

impl Idisks {
    pub fn with_state_file(path: PathBuf) -> io::Result<Self> {
        let disk_warning_tracker = DiskWarningTracker::load(path)?;
        Ok(Self {
            disk_warning_tracker,
            ..Self::default()
        })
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

// Check swap usage and notify at most once per reminder interval while usage is high.
pub fn monswap(state: &mut Systate) {
    state.sys.refresh_memory();
    let free = sysinfo::System::free_swap(&state.sys);
    let total = sysinfo::System::total_swap(&state.sys);
    let used = total.saturating_sub(free);

    let mut swap_usage = state.swap_usage.lock().unwrap();
    *swap_usage = used as f32 / 1024.0 / 1024.0;
    drop(swap_usage);

    let should_notify =
        state
            .swap_warning_tracker
            .lock()
            .unwrap()
            .should_notify(total, used, Instant::now());

    if should_notify {
        let usage_percent = used as f64 / total as f64 * 100.0;
        let message = format!("Swap usage high: {usage_percent:.0}% used.");
        notif_log_sys!(message);
    }
}

fn contains_ascii_case_insensitive(value: &str, needle: &str) -> bool {
    value.as_bytes().windows(needle.len()).any(|window| {
        window
            .iter()
            .zip(needle.bytes())
            .all(|(actual, expected)| actual.eq_ignore_ascii_case(&expected))
    })
}

fn is_cpu_component_label(label: &str) -> bool {
    contains_ascii_case_insensitive(label, "cpu") || contains_ascii_case_insensitive(label, "core")
}

fn cpu_temperature() -> u32 {
    let components =
        CPU_COMPONENTS.get_or_init(|| Mutex::new(Components::new_with_refreshed_list()));
    let mut components = components.lock().unwrap();
    components.refresh(false);

    components
        .iter()
        .find(|component| is_cpu_component_label(component.label()))
        .and_then(|component| component.temperature())
        .unwrap_or(0.0) as u32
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
                    let massage = format!("your CPU 5s high {:.2}%", state.sys.global_cpu_usage());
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

    let temp = cpu_temperature();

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

    let notifications = match state
        .disk_warning_tracker
        .update(&active_warnings, SystemTime::now())
    {
        Ok(notifications) => notifications,
        Err(error) => {
            eprintln!("Could not persist disk warning state: {error}");
            Vec::new()
        }
    };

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

fn parse_probe_target(target: &str) -> io::Result<IpAddr> {
    target
        .parse::<IpAddr>()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))
}

/// Run one bounded ICMP probe. Exit code 1 means no reply; other failures
/// are treated as probe errors so they cannot masquerade as an outage.
const PING_COMMAND_TIMEOUT: Duration = Duration::from_secs(4);

#[cfg(unix)]
fn build_ping_command(address: IpAddr) -> Command {
    let mut command = Command::new("ping");
    command
        .args(["-n", "-W", "3", "-c", "1"])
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
fn classify_ping_output(output: &std::process::Output) -> io::Result<bool> {
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        Some(code) => {
            let details = String::from_utf8_lossy(&output.stderr);
            let details = details.trim();
            if details.is_empty() {
                Err(io::Error::other(format!("ping exited with status {code}")))
            } else {
                Err(io::Error::other(format!(
                    "ping exited with status {code}: {details}"
                )))
            }
        }
        None => Err(io::Error::other(
            "ping process terminated without an exit status",
        )),
    }
}

#[cfg(unix)]
pub async fn check_net(ip: &str) -> io::Result<bool> {
    let address = parse_probe_target(ip)?;
    let mut command = build_ping_command(address);
    let output = command_output_with_timeout(&mut command, PING_COMMAND_TIMEOUT).await?;
    classify_ping_output(&output)
}

/// Treat the internet as reachable when either independent public endpoint replies.
/// A command/runtime failure leaves the observation indeterminate instead of marking
/// the network offline.
#[cfg(unix)]
pub async fn check_internet() -> io::Result<bool> {
    let mut unreachable_targets = 0;
    let mut last_error = None;

    for target in NETWORK_PROBE_TARGETS {
        match check_net(target).await {
            Ok(true) => return Ok(true),
            Ok(false) => unreachable_targets += 1,
            Err(error) => last_error = Some(error),
        }
    }

    if unreachable_targets == NETWORK_PROBE_TARGETS.len() {
        Ok(false)
    } else if let Some(error) = last_error {
        Err(error)
    } else {
        Ok(false)
    }
}

#[cfg(all(test, unix))]
#[path = "../../tests/unit/monitoring_network.rs"]
mod network_probe_tests;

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

fn process_memory_kib(memory_bytes: u64) -> f64 {
    memory_bytes as f64 / 1024.0
}

fn process_refresh_kind() -> ProcessRefreshKind {
    ProcessRefreshKind::nothing()
        .with_cpu()
        .with_memory()
        .without_tasks()
}

#[cfg(test)]
#[path = "../../tests/unit/monitoring_process_refresh.rs"]
mod process_refresh_tests;

fn should_shrink_tracked_processes(len: usize, capacity: usize) -> bool {
    capacity >= 16 && len.saturating_mul(4) <= capacity
}

pub fn scan_processes(state: &mut Systate, watcher: &ProcessWatcher) {
    let is_first = watcher.is_first_run.swap(false, Ordering::SeqCst);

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

    tracked.retain(|pid, _| processes.contains_key(&Pid::from_u32(*pid)));
    if should_shrink_tracked_processes(tracked.len(), tracked.capacity()) {
        tracked.shrink_to_fit();
    }
    let num_cores = state.sys.cpus().len() as f32;

    processes.iter().for_each(|(pid, process)| {
        let raw_cpu = process.cpu_usage();
        let cpu = is_overhead_cpu(raw_cpu, num_cores);
        let mem = process_memory_kib(process.memory());

        // dbg!(mem, watcher.mem_threshold);
        // dbg!(raw_cpu, num_cores, cpu);

        let is_suspicious = cpu.status || mem > watcher.mem_threshold;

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
                        existing.name,
                        pid,
                        cpu.value,
                        mem / 1024.0
                    );
                    log_sys!("{}", msg);
                }
            } else {
                tracked.insert(
                    pid.as_u32(),
                    Process {
                        pid: pid.as_u32(),
                        name: process.name().to_string_lossy().into_owned(),
                        cpu_usage: cpu.value,
                        mem_usage: mem,
                        run_time: 0,
                        first_seen: now,
                    },
                );
            }
        } else if let Some(recovered) = tracked.remove(&pid.as_u32()) {
            let msg = format!(" {} PID {} is now normal", recovered.name, pid);
            log_sys!("Process:{}", msg);
        }
    });
}

fn is_overhead_cpu(raw_core: f32, num_core: f32) -> IsOverheadCpu {
    let total_cpu_usage =
        if raw_core.is_finite() && raw_core > 0.0 && num_core.is_finite() && num_core > 0.0 {
            (raw_core / num_core).clamp(0.0, 100.0)
        } else {
            0.0
        };

    IsOverheadCpu {
        value: total_cpu_usage,
        status: total_cpu_usage > 80.0,
    }
}

#[cfg(test)]
#[path = "../../tests/unit/monitoring_notifications.rs"]
mod notification_tests;
