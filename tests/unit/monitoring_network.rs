use super::{
    NetworkStatus, NetworkStatusTracker, build_ping_command, classify_ping_output,
    command_output_with_timeout, parse_probe_target,
};
use std::net::IpAddr;
use std::time::Duration;
use tokio::process::Command;

#[test]
fn parses_ipv4_probe_targets() {
    assert_eq!(
        parse_probe_target("192.0.2.1").unwrap(),
        IpAddr::from([192, 0, 2, 1])
    );
}

#[test]
fn parses_ipv6_probe_targets() {
    assert_eq!(
        parse_probe_target("2001:db8::1").unwrap(),
        "2001:db8::1".parse::<IpAddr>().unwrap()
    );
}

#[test]
fn rejects_non_ip_probe_targets() {
    for target in ["", "--help", "example.com", "192.0.2.1:80", " 192.0.2.1 "] {
        let error = parse_probe_target(target).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    }
}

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
        ["-n", "-W", "3", "-c", "1", "192.0.2.1"]
    );
}

#[tokio::test]
async fn enforces_command_deadline_and_kills_child_on_drop() {
    let mut command = Command::new("sleep");
    command.arg("5");

    let error = command_output_with_timeout(&mut command, Duration::from_millis(25))
        .await
        .unwrap_err();

    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
}

#[test]
fn ping_exit_status_distinguishes_no_reply_from_probe_errors() {
    use std::{os::unix::process::ExitStatusExt, process::Output};

    let output = |code: i32, stderr: &[u8]| Output {
        status: std::process::ExitStatus::from_raw(code << 8),
        stdout: Vec::new(),
        stderr: stderr.to_vec(),
    };

    assert!(classify_ping_output(&output(0, b"")).unwrap());
    assert!(!classify_ping_output(&output(1, b"")).unwrap());
    let error = classify_ping_output(&output(2, b"socket permission denied")).unwrap_err();
    assert!(error.to_string().contains("socket permission denied"));
}

#[test]
fn network_state_requires_two_consecutive_observations_to_change() {
    let mut tracker = NetworkStatusTracker::default();

    assert_eq!(tracker.status(), NetworkStatus::Unknown);
    assert_eq!(tracker.observe(true), None);
    assert_eq!(tracker.status(), NetworkStatus::Unknown);
    assert_eq!(
        tracker.observe(true),
        Some((NetworkStatus::Unknown, NetworkStatus::Online))
    );

    assert_eq!(tracker.observe(false), None);
    assert_eq!(tracker.observe(true), None);
    assert_eq!(tracker.status(), NetworkStatus::Online);

    assert_eq!(tracker.observe(false), None);
    assert_eq!(
        tracker.observe(false),
        Some((NetworkStatus::Online, NetworkStatus::Offline))
    );
    assert_eq!(tracker.observe(true), None);
    assert_eq!(
        tracker.observe(true),
        Some((NetworkStatus::Offline, NetworkStatus::Online))
    );
}

#[test]
fn initial_offline_state_is_reported_once_after_confirmation() {
    let mut tracker = NetworkStatusTracker::default();

    assert_eq!(tracker.observe(false), None);
    assert_eq!(
        tracker.observe(false),
        Some((NetworkStatus::Unknown, NetworkStatus::Offline))
    );
    assert_eq!(tracker.observe(false), None);
    assert_eq!(tracker.status(), NetworkStatus::Offline);
}
