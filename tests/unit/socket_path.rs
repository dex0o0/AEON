use super::*;

#[test]
fn explicit_socket_path_takes_precedence_over_runtime_directory() {
    let path = resolve_socket_path(
        Some(OsString::from("/custom/AEON.sock")),
        Some(OsString::from("/run/user/1000")),
    );

    assert_eq!(path, PathBuf::from("/custom/AEON.sock"));
}

#[test]
fn uses_xdg_runtime_directory_for_manual_runs() {
    let path = resolve_socket_path(None, Some(OsString::from("/run/user/1000")));

    assert_eq!(path, PathBuf::from("/run/user/1000/aeon/AEON.sock"));
}

#[test]
fn falls_back_to_system_runtime_path_without_environment_overrides() {
    let path = resolve_socket_path(None, None);

    assert_eq!(path, PathBuf::from(DEFAULT_SOCKET_PATH));
}
