use super::{average_gpu_temperature, bytes_to_mib};

#[test]
fn converts_bytes_to_mib_with_integer_truncation() {
    const MIB: u64 = 1024 * 1024;

    assert_eq!(bytes_to_mib(0), 0);
    assert_eq!(bytes_to_mib(MIB), 1);
    assert_eq!(bytes_to_mib(MIB + 123), 1);
    assert_eq!(bytes_to_mib(u64::MAX), u64::MAX / MIB);
}

#[test]
fn averages_gpu_temperatures_and_truncates_fractional_result() {
    assert_eq!(average_gpu_temperature([]), 0);
    assert_eq!(average_gpu_temperature([42]), 42);
    assert_eq!(average_gpu_temperature([40, 60]), 50);
    assert_eq!(average_gpu_temperature([40, 41]), 40);
}

#[test]
fn temperature_average_uses_wide_accumulator() {
    assert_eq!(average_gpu_temperature([u32::MAX, u32::MAX]), u32::MAX);
}
