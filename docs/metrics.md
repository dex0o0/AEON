# Metrics reference

This document describes the metric units, update cadence, and unavailable-reading behavior implemented by the current AEON daemon. It is a description of current behavior, not a promise that every sensor is available on every Linux host.

## IPC and CLI output

The following commands print JSON received from the local daemon:

```bash
aeoncli monitor status
aeoncli monitor cpu
aeoncli monitor gpu
aeoncli monitor disk
```

`monitor status` returns the complete snapshot. The dedicated commands return the same CPU, GPU, and disk data used by the corresponding IPC requests.

### Status fields

| Field | Type / unit | Meaning |
| --- | --- | --- |
| `cpu_usage` | number, percent | Current global CPU usage reported by `sysinfo`. |
| `cpu_temp` | integer, °C | First detected component whose label contains `cpu` or `core`. |
| `gpu` | object | GPU identity, startup-time memory and temperature data, plus a live utilization reading where supported. |
| `disk` | array | One entry per detected disk/mount point. |
| `memory` | object | RAM total, used bytes, and percentage. |
| `swap` | object | Swap total, used bytes, and percentage. |

Each `memory` and `swap` object contains:

| Property | Unit | Meaning |
| --- | --- | --- |
| `total_bytes` | bytes | Total RAM or swap capacity reported by `sysinfo`. |
| `used_bytes` | bytes | Used capacity. |
| `usage_percent` | percent | `used_bytes / total_bytes * 100`, clamped to 0–100. When total capacity is zero, the percentage is zero. |

Each item in `disk` contains `name`, `mount_point`, `total_space`, and `available_space`. The two capacity fields are bytes.

The `gpu` object contains `name`, `brand`, `memory_md`, `temp_cel`, and `usage`. `memory_md` is the currently named field for GPU memory in MiB; `temp_cel` is temperature in degrees Celsius; `usage` is a percentage.

The dedicated `CPUINFO`, `GPUINFO`, and `DISKINFO` IPC responses retain their existing structures. See [the IPC protocol](ipc-protocol.md) for request framing and response details.

## Update intervals

| Collector | Interval | Data refreshed |
| --- | ---: | --- |
| CPU, RAM, and swap | 1 second | Global CPU usage, CPU temperature lookup, RAM usage, and swap usage. |
| Disk | 2 seconds | Disk capacity and per-mount low-space state. |
| Network reachability | 60 seconds | A ping probe to `8.8.8.8`; this result is used for transition notifications and is not included in the monitoring JSON. |
| Process scan | 10 seconds | Per-process CPU and memory data used by the suspicious-process tracker. Linux per-thread task enumeration is disabled. |

These are daemon polling intervals. A client request can arrive between updates and therefore receives the most recently collected values rather than triggering a fresh full system scan.

## Sensor and device availability

The current API uses numeric zero as a fallback for several unavailable readings:

- CPU temperature is zero when no matching CPU/core component or temperature value is available.
- GPU utilization is zero when the relevant NVIDIA/AMD query is unavailable, the driver interface cannot be read, or no supported path is detected.
- GPU memory and temperature are collected by the startup-time system scan. Missing GPU information is represented by the existing zero/empty defaults.
- If swap capacity is zero, the response reports zero total, zero used, and zero percent.
- Disk capacity is represented by the disks visible to the daemon; an empty `disk` array means no entries were returned by the current disk collection path.

For CPU temperature and GPU readings, zero is therefore not sufficient to distinguish a real zero reading from an unavailable sensor/device. Consumers should treat it as “zero or unavailable”, not as proof that a sensor is present. A future API revision should use explicit availability fields or nullable values.

## Alert behavior

The current notification thresholds are separate from the JSON metric units:

- Disk warnings start at 90% used, are tracked independently per mount point, and repeat every 30 minutes while still critical. Recovery or disappearance resets that mount's warning state.
- The configurable CPU warning threshold is expressed as a percentage. A separate critical notification is triggered after global CPU usage remains at or above 99% for at least 3 seconds.
- RAM warning state is activated at 80% usage and resets after usage drops below the threshold.
- Swap warnings start at 80% usage, repeat no more than once every 30 minutes while usage remains critical, and reset after usage drops below the threshold or swap capacity becomes unavailable.

## Process and network data not exposed in the snapshot

The process collector stores per-process CPU as a percentage normalized by the number of logical CPUs and memory as KiB for its internal threshold checks. It is not currently returned by the `monitor` JSON commands. It refreshes process CPU and memory without enumerating each Linux thread/task to avoid multiplying retained process entries on thread-heavy hosts.

Network monitoring is currently a reachability probe, not a latency or throughput metric. It probes `8.8.8.8` once per 60-second interval with a six-second process deadline and emits notifications when the observed state changes. It is not currently part of the JSON snapshot.
