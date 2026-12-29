use super::{memory_usage, normalize_gpu_usage_percent, parse_gpu_busy_percent};

#[test]
fn calculates_memory_usage_percentage() {
    let usage = memory_usage(8_000, 2_000);
    assert_eq!(usage.total_bytes, 8_000);
    assert_eq!(usage.used_bytes, 2_000);
    assert_eq!(usage.usage_percent, 25.0);
}

#[test]
fn reports_zero_percent_when_total_memory_is_unavailable() {
    let usage = memory_usage(0, 0);
    assert_eq!(usage.usage_percent, 0.0);
}

#[test]
fn clamps_usage_percentage_to_valid_range() {
    let usage = memory_usage(100, 120);
    assert_eq!(usage.usage_percent, 100.0);
}


#[test]
fn memory_usage_handles_fractional_percentages() {
    let usage = memory_usage(10_000, 1_250);
    assert_eq!(usage.usage_percent, 12.5);
}

#[test]
fn memory_usage_clamps_percent_but_preserves_reported_byte_counts() {
    let usage = memory_usage(1_000, 1_200);
    assert_eq!(usage.total_bytes, 1_000);
    assert_eq!(usage.used_bytes, 1_200);
    assert_eq!(usage.usage_percent, 100.0);
}

#[test]
fn memory_usage_avoids_overflow_for_large_capacities() {
    let total = u64::MAX;
    let usage = memory_usage(total, total / 2);
    assert!((49.9..=50.1).contains(&usage.usage_percent));
}

#[test]
fn gpu_usage_parser_accepts_trimmed_percentage_values() {
    assert_eq!(parse_gpu_busy_percent(" 42\n"), Some(42.0));
    assert_eq!(parse_gpu_busy_percent("0"), Some(0.0));
    assert_eq!(parse_gpu_busy_percent("100"), Some(100.0));
}

#[test]
fn gpu_usage_parser_rejects_invalid_or_out_of_range_values() {
    for value in ["", "busy", "-1", "100.1", "NaN", "inf"] {
        assert_eq!(parse_gpu_busy_percent(value), None, "accepted {value:?}");
    }
}

#[test]
fn gpu_usage_validation_rejects_non_finite_values() {
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.1, 100.1] {
        assert_eq!(normalize_gpu_usage_percent(value), None);
    }
}
