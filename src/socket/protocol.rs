use std::io;

pub const MAX_REQUEST_BYTES: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Request {
    Ping,
    Status,
    CpuInfo,
    GpuInfo,
    DiskInfo,
    Unknown,
}

impl Request {
    pub fn parse(input: &str) -> io::Result<Self> {
        let bytes = input.as_bytes();
        if bytes.is_empty()
            || bytes.len() > MAX_REQUEST_BYTES
            || !bytes.iter().all(|byte| {
                byte.is_ascii_uppercase() || byte.is_ascii_digit() || matches!(*byte, b'_' | b'-')
            })
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "IPC request must be a non-empty uppercase command token",
            ));
        }
        Ok(match input {
            "PING" => Self::Ping,
            "STATUS" => Self::Status,
            "CPUINFO" => Self::CpuInfo,
            "GPUINFO" => Self::GpuInfo,
            "DISKINFO" => Self::DiskInfo,
            _ => Self::Unknown,
        })
    }
}

#[cfg(test)]
mod tests {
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
}
