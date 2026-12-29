use aeon::daemon::log::Log;
use aeon::modules;
use aeon::socket::lib::{client_socket_path, socket_get, socket_send};
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use clap_complete::{Shell, generate};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Write},
    path::PathBuf,
    process::Command as bash,
    time::Duration,
};
use tokio::{net::UnixStream, time::timeout};

const MONITOR_REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
const SERVICE_UNIT: &str = "AEON.service";
const SERVICE_STATUS_PROPERTIES: &str =
    "LoadState,ActiveState,SubState,UnitFileState,MainPID,ExecMainStatus,Result";

//consts values
// const CONF_DIR:&str="/tmp/AEON/system";
// const FILE_DATA_PATH:&str="/tmp/AEON/system/config.json";

//cli conf
#[derive(Parser)]
#[command(name = "aeoncli", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "controle service")]
    Srv {
        #[command(subcommand)]
        action: Config,
    },
    #[command(about = "Read a live monitoring snapshot from the AEON daemon")]
    Monitor {
        #[command(subcommand)]
        action: MonitorAction,
    },
    #[command(short_flag = 'b', about = "Backup files and directories")]
    Backup {
        #[arg(short, long)]
        path: PathBuf,

        #[arg(short, long)]
        output: Option<PathBuf>,

        #[arg(short, long, default_value = "gzip")]
        compress: Compression,

        #[arg(short, long, default_value_t = 6)]
        level: u8,

        #[arg(short, long)]
        exclude: Vec<String>,

        #[arg(short, long)]
        verbose: bool,
    },

    #[command(about = "config auto sugestiones")]
    Complation { shell: Shell },
}

#[derive(Subcommand, Clone, Copy, Debug, PartialEq, Eq)]
enum MonitorAction {
    #[command(about = "Show the complete monitoring snapshot as JSON")]
    Status,
    #[command(about = "Show CPU metrics as JSON")]
    Cpu,
    #[command(about = "Show GPU metrics as JSON")]
    Gpu,
    #[command(about = "Show disk metrics as JSON")]
    Disk,
}


#[derive(Deserialize, Serialize, Debug, PartialEq, Eq)]
struct ServiceStatus {
    schema_version: u8,
    unit: String,
    load_state: Option<String>,
    active_state: Option<String>,
    sub_state: Option<String>,
    unit_file_state: Option<String>,
    main_pid: Option<u32>,
    exec_main_status: Option<i32>,
    result: Option<String>,
}

fn optional_status_property(properties: &BTreeMap<String, String>, key: &str) -> Option<String> {
    properties
        .get(key)
        .filter(|value| !value.is_empty() && value.as_str() != "n/a")
        .cloned()
}

fn parse_numeric_status_property<T>(
    properties: &BTreeMap<String, String>,
    key: &str,
) -> io::Result<Option<T>>
where
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    match properties.get(key).map(String::as_str) {
        None | Some("") | Some("n/a") => Ok(None),
        Some(value) => value.parse().map(Some).map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("systemd returned an invalid {key} value '{value}': {error}"),
            )
        }),
    }
}

fn parse_service_status_properties(output: &str) -> io::Result<ServiceStatus> {
    let properties = output
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect::<BTreeMap<_, _>>();

    Ok(ServiceStatus {
        schema_version: 1,
        unit: SERVICE_UNIT.to_string(),
        load_state: optional_status_property(&properties, "LoadState"),
        active_state: optional_status_property(&properties, "ActiveState"),
        sub_state: optional_status_property(&properties, "SubState"),
        unit_file_state: optional_status_property(&properties, "UnitFileState"),
        main_pid: parse_numeric_status_property(&properties, "MainPID")?,
        exec_main_status: parse_numeric_status_property(&properties, "ExecMainStatus")?,
        result: optional_status_property(&properties, "Result"),
    })
}

fn read_service_status() -> io::Result<ServiceStatus> {
    let property_argument = format!("--property={SERVICE_STATUS_PROPERTIES}");
    let output = bash::new("systemctl")
        .args(["--no-pager", "show"])
        .arg(property_argument)
        .arg(SERVICE_UNIT)
        .output()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        return Err(io::Error::other(if detail.is_empty() {
            format!("systemctl show failed with status {}", output.status)
        } else {
            format!("systemctl show failed: {detail}")
        }));
    }

    let properties = String::from_utf8(output.stdout).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("systemctl returned non-UTF-8 service status data: {error}"),
        )
    })?;

    parse_service_status_properties(&properties)
}

fn print_service_status_json() -> io::Result<()> {
    let status = read_service_status()?;
    let json = serde_json::to_string_pretty(&status).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("failed to serialize service status JSON: {error}"),
        )
    })?;
    println!("{json}");
    Ok(())
}

impl MonitorAction {
    fn request(self) -> &'static str {
        match self {
            Self::Status => "STATUS",
            Self::Cpu => "CPUINFO",
            Self::Gpu => "GPUINFO",
            Self::Disk => "DISKINFO",
        }
    }
}

#[derive(ValueEnum, Clone, Debug)]
pub enum Compression {
    Gzip,
    Bzip2,
    Xz,
    None,
}

#[derive(Subcommand, Deserialize, Serialize)]
pub enum Config {
    #[command(about = "set cputreshold for sed notification")]
    Cputsh {
        #[arg(
            value_parser = clap::value_parser!(u8).range(1..=100),
            help = "CPU warning threshold (1-100 percent)"
        )]
        value: u8,
    },
    #[command(about = "show status service")]
    Status {
        #[arg(long, help = "Print stable JSON service status")]
        json: bool,
    },
    #[command(about = "restarted service")]
    Restart,
    #[command(about = "started service")]
    Start,
    #[command(about = "stoped service")]
    Stop,
}

#[derive(Deserialize, Serialize, Debug)]
pub struct DataConf {
    pub cputsh: Option<f32>,
}

impl DataConf {
    pub const DEFAULT_CPU_THRESHOLD: f32 = 80.0;

    pub fn validate(&self) -> Result<(), &'static str> {
        if let Some(threshold) = self.cputsh
            && (!threshold.is_finite() || !(1.0..=100.0).contains(&threshold))
        {
            return Err("CPU threshold must be a finite number between 1 and 100 percent.");
        }

        Ok(())
    }

    pub fn cpu_threshold(&self) -> f32 {
        self.cputsh.unwrap_or(Self::DEFAULT_CPU_THRESHOLD)
    }
}

async fn print_monitor_data(request: &str) -> io::Result<()> {
    let response = timeout(MONITOR_REQUEST_TIMEOUT, async {
        let mut stream = UnixStream::connect(client_socket_path()).await?;
        socket_send(&mut stream, request).await?;
        socket_get(&mut stream).await
    })
    .await
    .map_err(|_| {
        io::Error::new(
            io::ErrorKind::TimedOut,
            "timed out while requesting monitoring data from the AEON daemon",
        )
    })??;

    let data: serde_json::Value = serde_json::from_str(&response).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("AEON daemon returned an invalid monitoring response: {error}"),
        )
    })?;

    let formatted = serde_json::to_string_pretty(&data).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("failed to format monitoring JSON: {error}"),
        )
    })?;
    println!("{formatted}");
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/cli_config.rs"]
mod config_tests;

// fn get_data(){
//     let path = PathBuf::from_str(FILE_DATA_PATH).expect("Error to convert path");
//     create_dir_conf(&path);
// }

#[allow(unused)]
fn create_dir_conf(path: &PathBuf) {
    let path_dir = path.parent().expect("Error parent");
    if !path_dir.exists() {
        let _ = fs::create_dir_all(path_dir)
            .map_err(|e| Log::save_log("ERRORS", format!("can't create dir config:{}", e)));
    }
    if !path.exists() {
        let _ = fs::File::create(path)
            .map_err(|e| Log::save_log("ERRORS", format!("can't create file config:{}", e)));
    }
}

#[allow(unused)]
async fn save_conf(data: DataConf) {
    let homedir = env::home_dir().expect("Error homedir");
    let conf_path = homedir.join(".config/AEON/config.json");
    let mut file = fs::File::create(&conf_path).expect("Error");
    let json = serde_json::to_string_pretty(&data).expect("Error");
    file.write_all(json.as_bytes())
        .expect("Error can not write data");
}

#[allow(unused)]
#[tokio::main]
async fn main() -> io::Result<()> {
    let homedir = env::home_dir().expect("Error homedir");
    let conf_path = homedir.join(".config/AEON/config.json");
    create_dir_conf(&conf_path);
    let cli = Cli::parse();
    match cli.command {
        Command::Srv { action } => match action {
            Config::Cputsh { value } => {
                let conf = DataConf {
                    cputsh: Some(value as f32),
                };
                save_conf(conf).await;
            }
            Config::Status { json } => {
                if json {
                    print_service_status_json()?;
                } else {
                    let out = bash::new("systemctl")
                        .args(["status", "AEON.service"])
                        .output()
                        .expect("can not run code");

                    println!("{}", String::from_utf8_lossy(&out.stdout));
                }
            }
            Config::Start => {
                let out = bash::new("systemctl")
                    .args(["start", "AEON.service"])
                    .output()
                    .expect("can not run code");

                println!("{}", String::from_utf8_lossy(&out.stdout));
            }
            Config::Restart => {
                let out = bash::new("systemctl")
                    .args(["restart", "AEON.service"])
                    .output()
                    .expect("can not run code");

                println!("{}", String::from_utf8_lossy(&out.stdout));
            }
            Config::Stop => {
                let out = bash::new("systemctl")
                    .args(["stop", "AEON.service"])
                    .output()
                    .expect("can not run code");

                println!("{}", String::from_utf8_lossy(&out.stdout));
            }
        },
        Command::Monitor { action } => {
            print_monitor_data(action.request()).await?;
        }
        Command::Complation { shell } => {
            let mut cmd = Cli::command();
            let name = cmd.get_name().to_string();
            generate(shell, &mut cmd, name, &mut std::io::stdout());
        }
        Command::Backup {
            path,
            output,
            compress,
            level,
            exclude,
            verbose,
        } => {
            let compression = match compress {
                Compression::Gzip => modules::backup::CompressionType::Gzip,
                Compression::Bzip2 => modules::backup::CompressionType::Bzip2,
                Compression::Xz => modules::backup::CompressionType::Xz,
                Compression::None => modules::backup::CompressionType::None,
            };

            // Determine output directory
            let output_dir = output.unwrap_or_else(|| {
                std::env::current_dir().expect("Failed to get current directory")
            });

            // Create config
            let config = modules::backup::BackupConfig {
                source_path: path,
                output_dir,
                compression,
                compression_level: level,
                exclude_patterns: exclude,
            };

            // Run backup
            if verbose {
                println!("Starting backup...");
                println!("Source: {}", config.source_path.display());
                println!("Output: {}", config.output_dir.display());
                println!("Compression: {:?}", config.compression);
            }

            match modules::backup::create_backup(config) {
                Ok(_) => {
                    println!("Backup completed successfully!");
                }
                Err(e) => {
                    eprintln!("Backup failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
    }
    Ok(())
}
