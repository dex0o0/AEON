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
#[path = "../../tests/unit/socket_protocol.rs"]
mod tests;
