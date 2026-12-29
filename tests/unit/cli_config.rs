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
