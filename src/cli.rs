use aeon::daemon::log::Log;
use aeon::modules;
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use clap_complete::{Shell, generate};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{self, Write},
    path::PathBuf,
    process::Command as bash,
};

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
    Status,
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

#[cfg(test)]
mod config_tests {
    use super::{Cli, DataConf};
    use clap::{CommandFactory, Parser};

    #[test]
    fn cli_version_matches_package_version() {
        let command = Cli::command();
        let version = command
            .get_version()
            .expect("Clap version metadata should be set");

        assert_eq!(version, env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn accepts_cpu_threshold_boundaries() {
        for threshold in [1.0, 80.0, 100.0] {
            assert!(
                DataConf {
                    cputsh: Some(threshold)
                }
                .validate()
                .is_ok()
            );
        }
    }

    #[test]
    fn rejects_cpu_thresholds_outside_percentage_range() {
        for threshold in [0.0, -1.0, 100.1, f32::NAN, f32::INFINITY] {
            assert!(
                DataConf {
                    cputsh: Some(threshold)
                }
                .validate()
                .is_err()
            );
        }
    }

    #[test]
    fn missing_cpu_threshold_uses_eighty_percent_default() {
        let config = DataConf { cputsh: None };
        assert!(config.validate().is_ok());
        assert_eq!(config.cpu_threshold(), 80.0);
    }

    #[test]
    fn cli_rejects_cpu_thresholds_outside_percentage_range() {
        assert!(Cli::try_parse_from(["aeoncli", "srv", "cputsh", "0"]).is_err());
        assert!(Cli::try_parse_from(["aeoncli", "srv", "cputsh", "101"]).is_err());
    }

    #[test]
    fn cli_accepts_cpu_threshold_boundaries() {
        assert!(Cli::try_parse_from(["aeoncli", "srv", "cputsh", "1"]).is_ok());
        assert!(Cli::try_parse_from(["aeoncli", "srv", "cputsh", "100"]).is_ok());
    }
}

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
            Config::Status => {
                let out = bash::new("systemctl")
                    .args(["status", "AEON.service"])
                    .output()
                    .expect("can not run code");

                println!("{}", String::from_utf8_lossy(&out.stdout));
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
