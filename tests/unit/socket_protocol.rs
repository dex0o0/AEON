use super::*;

#[test]
fn parses_every_supported_command() {
    assert_eq!(Request::parse("PING").unwrap(), Request::Ping);
    assert_eq!(Request::parse("STATUS").unwrap(), Request::Status);
    assert_eq!(Request::parse("CPUINFO").unwrap(), Request::CpuInfo);
    assert_eq!(Request::parse("GPUINFO").unwrap(), Request::GpuInfo);
    assert_eq!(Request::parse("DISKINFO").unwrap(), Request::DiskInfo);
}

#[test]
fn classifies_well_formed_unknown_commands() {
    assert_eq!(Request::parse("FUTURE_CMD").unwrap(), Request::Unknown);
}

#[test]
fn rejects_empty_lowercase_and_argument_bearing_requests() {
    for request in ["", "ping", "PING extra", "STATUS\nPING", "PING\r"] {
        assert_eq!(
            Request::parse(request).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
}

#[test]
fn rejects_oversized_requests() {
    let request = "A".repeat(MAX_REQUEST_BYTES + 1);
    assert_eq!(
        Request::parse(&request).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}
