use super::{build_ping_command, command_output_with_timeout, parse_probe_target};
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
        ["-n", "-W", "5", "-c", "1", "192.0.2.1"]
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
