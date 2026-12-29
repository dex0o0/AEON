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
