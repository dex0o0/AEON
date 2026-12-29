use super::memory_usage;

    use super::memory_usage;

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
