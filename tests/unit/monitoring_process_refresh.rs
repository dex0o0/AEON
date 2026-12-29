use super::process_refresh_kind;

#[test]
fn process_monitor_refreshes_cpu_and_memory_without_enumerating_tasks() {
    let refresh = process_refresh_kind();

    assert!(refresh.cpu());
    assert!(refresh.memory());
    assert!(!refresh.tasks());
}
