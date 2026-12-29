use super::{
    Cli, DataConf, MonitorAction, ServiceStatus, parse_service_status_properties,
};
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

#[test]
fn monitor_commands_are_available() {
    for args in [
        ["aeoncli", "monitor", "status"],
        ["aeoncli", "monitor", "cpu"],
        ["aeoncli", "monitor", "gpu"],
        ["aeoncli", "monitor", "disk"],
    ] {
        assert!(
            Cli::try_parse_from(args).is_ok(),
            "failed to parse {args:?}"
        );
    }
}

#[test]
fn monitor_actions_map_to_supported_ipc_requests() {
    assert_eq!(MonitorAction::Status.request(), "STATUS");
    assert_eq!(MonitorAction::Cpu.request(), "CPUINFO");
    assert_eq!(MonitorAction::Gpu.request(), "GPUINFO");
    assert_eq!(MonitorAction::Disk.request(), "DISKINFO");
}

#[test]
fn service_status_accepts_json_flag_without_changing_plain_status() {
    assert!(Cli::try_parse_from(["aeoncli", "srv", "status"]).is_ok());
    assert!(Cli::try_parse_from(["aeoncli", "srv", "status", "--json"]).is_ok());
}

#[test]
fn parses_complete_systemd_service_status_properties() {
    let status = parse_service_status_properties(
        "LoadState=loaded\nActiveState=active\nSubState=running\nUnitFileState=enabled\nMainPID=4242\nExecMainStatus=0\nResult=success\n",
    )
    .unwrap();

    assert_eq!(
        status,
        ServiceStatus {
            schema_version: 1,
            unit: "AEON.service".to_string(),
            load_state: Some("loaded".to_string()),
            active_state: Some("active".to_string()),
            sub_state: Some("running".to_string()),
            unit_file_state: Some("enabled".to_string()),
            main_pid: Some(4242),
            exec_main_status: Some(0),
            result: Some("success".to_string()),
        }
    );
}

#[test]
fn missing_and_not_applicable_properties_are_serialized_as_null() {
    let status = parse_service_status_properties(
        "LoadState=not-found\nActiveState=inactive\nSubState=dead\nUnitFileState=not-found\nMainPID=0\nExecMainStatus=n/a\nResult=\n",
    )
    .unwrap();

    assert_eq!(status.load_state.as_deref(), Some("not-found"));
    assert_eq!(status.main_pid, Some(0));
    assert_eq!(status.exec_main_status, None);
    assert_eq!(status.result, None);

    let json = serde_json::to_value(status).unwrap();
    assert!(json["exec_main_status"].is_null());
    assert!(json["result"].is_null());
    assert_eq!(json["schema_version"], 1);
}

#[test]
fn invalid_numeric_service_status_is_rejected() {
    let error = parse_service_status_properties("MainPID=not-a-pid\n").unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    assert!(error.to_string().contains("MainPID"));
}
