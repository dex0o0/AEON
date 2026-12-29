use super::{is_overhead_cpu, process_memory_kib, process_refresh_kind};

#[test]
fn process_monitor_refreshes_cpu_and_memory_without_enumerating_tasks() {
    let refresh = process_refresh_kind();

    assert!(refresh.cpu());
    assert!(refresh.memory());
    assert!(!refresh.tasks());
}


#[test]
fn normalizes_process_cpu_by_logical_core_count() {
    let usage = is_overhead_cpu(160.0, 2.0);
    assert_eq!(usage.value, 80.0);
    assert!(!usage.status);

    let critical = is_overhead_cpu(162.0, 2.0);
    assert_eq!(critical.value, 81.0);
    assert!(critical.status);
}

#[test]
fn process_cpu_normalization_handles_zero_and_invalid_inputs() {
    for (raw, cores) in [
        (0.0, 8.0),
        (50.0, 0.0),
        (50.0, -1.0),
        (f32::NAN, 8.0),
        (f32::INFINITY, 8.0),
        (-10.0, 8.0),
    ] {
        let usage = is_overhead_cpu(raw, cores);
        assert_eq!(usage.value, 0.0, "unexpected output for {raw}/{cores}");
        assert!(!usage.status);
    }
}

#[test]
fn process_cpu_normalization_caps_values_at_one_hundred_percent() {
    let usage = is_overhead_cpu(400.0, 2.0);
    assert_eq!(usage.value, 100.0);
    assert!(usage.status);
}

#[test]
fn converts_process_memory_bytes_to_kibibytes() {
    assert_eq!(process_memory_kib(0), 0.0);
    assert_eq!(process_memory_kib(1024), 1.0);
    assert_eq!(process_memory_kib(1536), 1.5);
}
