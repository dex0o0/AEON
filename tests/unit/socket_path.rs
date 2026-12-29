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


#[test]
fn explicit_socket_override_has_highest_priority() {
    let path = resolve_client_socket_path(
        Some(OsString::from("/custom/AEON.sock")),
        Some(OsString::from("/run/user/1000")),
        true,
        true,
    );
    assert_eq!(path, PathBuf::from("/custom/AEON.sock"));
}

#[test]
fn existing_user_socket_is_preferred() {
    let path =
        resolve_client_socket_path(None, Some(OsString::from("/run/user/1000")), true, true);
    assert_eq!(path, PathBuf::from("/run/user/1000/aeon/AEON.sock"));
}

#[test]
fn system_socket_is_used_when_user_socket_is_missing() {
    let path =
        resolve_client_socket_path(None, Some(OsString::from("/run/user/1000")), false, true);
    assert_eq!(path, PathBuf::from(DEFAULT_SOCKET_PATH));
}

#[test]
fn user_runtime_path_is_fallback_when_no_socket_exists() {
    let path =
        resolve_client_socket_path(None, Some(OsString::from("/run/user/1000")), false, false);
    assert_eq!(path, PathBuf::from("/run/user/1000/aeon/AEON.sock"));
}

#[test]
fn system_path_is_fallback_without_xdg_runtime_directory() {
    let path = resolve_client_socket_path(None, None, false, false);
    assert_eq!(path, PathBuf::from(DEFAULT_SOCKET_PATH));
}
