use super::{
    is_cpu_component_label, is_overhead_cpu, process_memory_kib, process_refresh_kind,
    should_shrink_tracked_processes,
};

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

#[test]
fn cpu_component_labels_are_matched_without_allocating_lowercase_copies() {
    assert!(is_cpu_component_label("CPU Package"));
    assert!(is_cpu_component_label("coretemp Core 0"));
    assert!(is_cpu_component_label("x86 CORE 0"));
    assert!(!is_cpu_component_label("nvme Composite"));
    assert!(!is_cpu_component_label("GPU temperature"));
}

#[test]
fn tracked_process_map_only_shrinks_when_most_capacity_is_unused() {
    assert!(!should_shrink_tracked_processes(8, 8));
    assert!(!should_shrink_tracked_processes(12, 32));
    assert!(should_shrink_tracked_processes(8, 32));
    assert!(should_shrink_tracked_processes(0, 32));
    assert!(!should_shrink_tracked_processes(0, 8));
}
