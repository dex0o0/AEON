use super::{
    DISK_WARNING_REPEAT_INTERVAL, DiskWarning, DiskWarningTracker, SWAP_WARNING_REPEAT_INTERVAL,
    SwapWarningTracker, cpu_critical_message,
};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn warning(mount_point: &str, usage_percent: u8) -> DiskWarning {
    DiskWarning {
        mount_point: mount_point.to_string(),
        usage_percent,
    }
}

fn unix_time(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds)
}

fn temporary_state_path() -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "aeon-disk-warning-state-{}-{unique}.json",
        std::process::id()
    ))
}

#[test]
fn disk_warning_threshold_is_ninety_percent() {
    assert!(DiskWarning::from_usage("/".into(), 100, 10).is_some());
    assert!(DiskWarning::from_usage("/".into(), 100, 11).is_none());
    assert!(DiskWarning::from_usage("/".into(), 0, 0).is_none());
}

#[test]
fn sends_a_disk_warning_the_first_time_it_becomes_critical() {
    let mut tracker = DiskWarningTracker::default();
    let now = unix_time(1_000);

    let messages = tracker.update(&[warning("/", 95)], now).unwrap();

    assert_eq!(messages, ["Low disk space: / is 95% full."]);
}

#[test]
fn repeats_disk_warning_after_twenty_four_hours_if_still_critical() {
    let mut tracker = DiskWarningTracker::default();
    let now = unix_time(1_000);
    let active = [warning("/home", 97)];

    assert_eq!(tracker.update(&active, now).unwrap().len(), 1);
    assert!(
        tracker
            .update(
                &active,
                now + DISK_WARNING_REPEAT_INTERVAL - Duration::from_secs(1)
            )
            .unwrap()
            .is_empty()
    );

    let reminders = tracker
        .update(&active, now + DISK_WARNING_REPEAT_INTERVAL)
        .unwrap();
    assert_eq!(reminders, ["Low disk space: /home is 97% full."]);
}

#[test]
fn resolved_disk_warning_notifies_again_immediately_within_the_same_day() {
    let mut tracker = DiskWarningTracker::default();
    let now = unix_time(1_000);
    let active = [warning("/", 92)];

    assert_eq!(tracker.update(&active, now).unwrap().len(), 1);
    assert!(
        tracker
            .update(&[], now + Duration::from_secs(60))
            .unwrap()
            .is_empty()
    );

    let notifications = tracker
        .update(&active, now + Duration::from_secs(120))
        .unwrap();
    assert_eq!(notifications.len(), 1);
}

#[test]
fn tracks_each_mount_point_independently() {
    let mut tracker = DiskWarningTracker::default();
    let now = unix_time(1_000);
    let both = [warning("/", 95), warning("/home", 96)];

    assert_eq!(tracker.update(&both, now).unwrap().len(), 2);
    assert!(
        tracker
            .update(&[warning("/", 95)], now + Duration::from_secs(60))
            .unwrap()
            .is_empty()
    );

    let home_returns = tracker
        .update(
            &[warning("/", 95), warning("/home", 96)],
            now + Duration::from_secs(120),
        )
        .unwrap();
    assert_eq!(home_returns, ["Low disk space: /home is 96% full."]);
}

#[test]
fn disk_warning_timestamps_survive_tracker_restart() {
    let path = temporary_state_path();
    let active = [warning("/home", 97)];
    let first_warning_time = unix_time(10_000);

    {
        let mut tracker = DiskWarningTracker::load(path.clone()).unwrap();
        assert_eq!(
            tracker.update(&active, first_warning_time).unwrap().len(),
            1
        );
    }

    {
        let mut restarted_tracker = DiskWarningTracker::load(path.clone()).unwrap();
        assert!(
            restarted_tracker
                .update(
                    &active,
                    first_warning_time + DISK_WARNING_REPEAT_INTERVAL - Duration::from_secs(1)
                )
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            restarted_tracker
                .update(&active, first_warning_time + DISK_WARNING_REPEAT_INTERVAL)
                .unwrap()
                .len(),
            1
        );
    }

    fs::remove_file(path).unwrap();
}

#[test]
fn recovered_mount_state_is_cleared_across_tracker_restart() {
    let path = temporary_state_path();
    let active = [warning("/", 92)];
    let first_warning_time = unix_time(20_000);

    {
        let mut tracker = DiskWarningTracker::load(path.clone()).unwrap();
        assert_eq!(
            tracker.update(&active, first_warning_time).unwrap().len(),
            1
        );
        assert!(
            tracker
                .update(&[], first_warning_time + Duration::from_secs(60))
                .unwrap()
                .is_empty()
        );
    }

    {
        let mut restarted_tracker = DiskWarningTracker::load(path.clone()).unwrap();
        assert_eq!(
            restarted_tracker
                .update(&active, first_warning_time + Duration::from_secs(120))
                .unwrap()
                .len(),
            1
        );
    }

    fs::remove_file(path).unwrap();
}

#[test]
fn cpu_critical_notification_is_short_and_clear() {
    assert_eq!(cpu_critical_message(100.0), "CPU usage critical: 100%.");
}

#[test]
fn swap_warning_starts_at_eighty_percent() {
    let mut tracker = SwapWarningTracker::default();
    let now = Instant::now();
    assert!(!tracker.should_notify(100, 79, now));
    assert!(tracker.should_notify(100, 80, now));
}

#[test]
fn swap_warning_repeats_only_after_the_reminder_interval() {
    let mut tracker = SwapWarningTracker::default();
    let now = Instant::now();
    assert!(tracker.should_notify(100, 90, now));
    assert!(!tracker.should_notify(
        100,
        90,
        now + SWAP_WARNING_REPEAT_INTERVAL - Duration::from_secs(1)
    ));
    assert!(tracker.should_notify(100, 90, now + SWAP_WARNING_REPEAT_INTERVAL));
}

#[test]
fn swap_warning_resets_after_usage_recovers() {
    let mut tracker = SwapWarningTracker::default();
    let now = Instant::now();
    assert!(tracker.should_notify(100, 90, now));
    assert!(!tracker.should_notify(100, 79, now + Duration::from_secs(1)));
    assert!(tracker.should_notify(100, 90, now + Duration::from_secs(2)));
}

#[test]
fn zero_swap_capacity_resets_warning_state() {
    let mut tracker = SwapWarningTracker::default();
    let now = Instant::now();
    assert!(tracker.should_notify(100, 90, now));
    assert!(!tracker.should_notify(0, 0, now + Duration::from_secs(1)));
    assert!(tracker.should_notify(100, 90, now + Duration::from_secs(2)));
}

#[test]
fn disk_warning_threshold_is_exactly_ninety_percent() {
    assert!(DiskWarning::from_usage("/".into(), 1_000, 101).is_none());
    assert_eq!(
        DiskWarning::from_usage("/".into(), 1_000, 100)
            .unwrap()
            .usage_percent,
        90
    );
}

#[test]
fn disk_usage_conversion_handles_full_and_overreported_capacity() {
    assert_eq!(
        DiskWarning::from_usage("/".into(), 1_000, 0)
            .unwrap()
            .usage_percent,
        100
    );
    assert!(DiskWarning::from_usage("/".into(), 1_000, 1_001).is_none());
    assert!(DiskWarning::from_usage("/".into(), 0, 0).is_none());
}
