//! Scheduled backups: with `backup_schedule` set (library setting), a background pass
//! queues an ordinary `backup` job, submitted by [`USER`], once the latest scheduled
//! moment has passed without a scheduled backup made after it. Times are in UTC.
//! Scheduled backups are named `…_auto.7z`; after one, the oldest beyond
//! `backup_keep` are deleted ([`prune`]). Backups made by hand are never deleted.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::Library;
use crate::jobs::{JobInfo, JobRequest, JobState};
use crate::library_settings::LibrarySettings;

/// Who scheduled backups are from.
pub const USER: &str = "schedule";
const TICK: Duration = Duration::from_secs(60);
/// The end of a scheduled backup's name.
const SUFFIX: &str = "_auto.7z";
const DAY: i64 = 86_400;

/// When backups are due.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Every {
    Day,
    /// The day of the week: 0 is Monday.
    Week(u32),
}

/// The schedule in `settings`, if backups are scheduled: how often, and the hour (UTC).
pub fn schedule(settings: &LibrarySettings) -> Option<(Every, u32)> {
    let every = match settings.backup_schedule().as_str() {
        "daily" => Every::Day,
        "weekly" => Every::Week(settings.backup_weekday()),
        _ => return None,
    };
    Some((every, settings.backup_hour()))
}

/// The latest scheduled moment at or before `now` (seconds since 1970, UTC).
pub fn last_slot(every: Every, hour: u32, now: i64) -> i64 {
    let today = now.div_euclid(DAY) * DAY;
    let at = |day_start: i64| day_start + i64::from(hour) * 3600;
    match every {
        Every::Day => {
            let t = at(today);
            if t > now { t - DAY } else { t }
        }
        Every::Week(weekday) => {
            // 1970-01-01 was a Thursday (weekday 3).
            let today_weekday = (now.div_euclid(DAY) + 3).rem_euclid(7);
            let t = at(today - (today_weekday - i64::from(weekday)).rem_euclid(7) * DAY);
            if t > now { t - 7 * DAY } else { t }
        }
    }
}

/// A backup is due when no scheduled backup was made since the latest scheduled moment.
pub fn due(every: Every, hour: u32, now: i64, last_backup: Option<i64>) -> bool {
    last_backup.is_none_or(|t| t < last_slot(every, hour, now))
}

/// The name of a scheduled backup made now.
pub fn scheduled_name() -> String {
    crate::api::backups::new_name().replace(".7z", SUFFIX)
}

/// The scheduled backups in `dir`, oldest first (their names carry their time).
fn scheduled(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(SUFFIX) && crate::api::backups::valid(n))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// Of the scheduled backups `names` (oldest first), those beyond the `keep` newest.
pub fn beyond(names: &[String], keep: usize) -> &[String] {
    &names[..names.len().saturating_sub(keep)]
}

/// Delete the scheduled backups in `dir` beyond the `keep` newest; returns their names.
pub fn prune(dir: &Path, keep: usize) -> Vec<String> {
    let names = scheduled(dir);
    let mut deleted = Vec::new();
    for name in beyond(&names, keep.max(1)) {
        match std::fs::remove_file(dir.join(name)) {
            Ok(()) => deleted.push(name.clone()),
            Err(e) => tracing::warn!(backup = %name, "could not delete an old scheduled backup: {e}"),
        }
    }
    deleted
}

/// When the newest scheduled backup in `dir` was made (seconds since 1970), by its name.
fn last_backup(dir: &Path) -> Option<i64> {
    scheduled(dir).iter().rev().find_map(|n| made_at(n))
}

/// The time in a backup's name (`…_YYYYmmdd_HHMMSS….7z`, UTC), in seconds since 1970.
pub fn made_at(name: &str) -> Option<i64> {
    let stamp = name.strip_prefix("stlLibrary_backup_")?.get(..15)?;
    let (date, time) = stamp.split_once('_')?;
    let num = |s: &str| s.parse::<i64>().ok().filter(|_| s.bytes().all(|b| b.is_ascii_digit()));
    let (y, m, d) = (num(date.get(..4)?)?, num(date.get(4..6)?)?, num(date.get(6..8)?)?);
    let (h, min, s) = (num(time.get(..2)?)?, num(time.get(2..4)?)?, num(time.get(4..6)?)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some(days_from_civil(y, m, d) * DAY + h * 3600 + min * 60 + s)
}

/// Days since 1970-01-01 of a civil date (H. Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// A backup is already waiting or running.
fn busy(jobs: &[JobInfo]) -> bool {
    jobs.iter().any(|j| matches!(j.state, JobState::Queued | JobState::Running) && matches!(&*j.request, JobRequest::Backup { .. }))
}

/// Queue a scheduled backup when one is due (at `now`). Returns the job queued.
pub fn check_at(lib: &Arc<Library>, now: i64) -> Option<JobInfo> {
    if lib.jobs.is_closed() {
        return None; // the server is stopping
    }
    let (every, hour) = schedule(&LibrarySettings::load(&lib.config.data_dir))?;
    let dir = crate::api::backups::dir(&lib.config.data_dir);
    if !due(every, hour, now, last_backup(&dir)) || busy(&lib.jobs.list()) {
        return None;
    }
    tracing::info!("a scheduled backup is due");
    Some(lib.submit_job(JobRequest::Backup { scheduled: true }, USER))
}

/// Look for due backups in the background for the server's lifetime.
pub fn start(lib: &Arc<Library>) {
    start_every(lib, TICK);
}

/// [`start`], looking every `tick` (tests use a short one); as `monitor::start_every`,
/// within the tokio runtime.
pub fn start_every(lib: &Arc<Library>, tick: Duration) {
    let weak = Arc::downgrade(lib);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(tick).await;
            let Some(lib) = weak.upgrade() else { return };
            if tokio::task::spawn_blocking(move || check_at(&lib, now())).await.is_err() {
                tracing::error!("the check for scheduled backups failed");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-24 (a Thursday) at `h:m` UTC.
    fn thu(h: i64, m: i64) -> i64 {
        // 2026-12-24 is day 20811 since 1970-01-01.
        20_811 * DAY + h * 3600 + m * 60
    }

    #[test]
    fn the_last_slot_is_today_or_yesterday_and_on_the_weekday() {
        assert_eq!((20_811 + 3) % 7, 3, "a Thursday");
        assert_eq!(last_slot(Every::Day, 3, thu(10, 0)), thu(3, 0));
        assert_eq!(last_slot(Every::Day, 3, thu(3, 0)), thu(3, 0));
        assert_eq!(last_slot(Every::Day, 3, thu(2, 59)), thu(3, 0) - DAY);
        assert_eq!(last_slot(Every::Week(3), 3, thu(10, 0)), thu(3, 0), "Thursday, later that day");
        assert_eq!(last_slot(Every::Week(3), 12, thu(10, 0)), thu(12, 0) - 7 * DAY, "Thursday, before the hour");
        assert_eq!(last_slot(Every::Week(0), 3, thu(10, 0)), thu(3, 0) - 3 * DAY, "the Monday before");
        assert_eq!(last_slot(Every::Week(6), 3, thu(10, 0)), thu(3, 0) - 4 * DAY, "the Sunday before");
    }

    #[test]
    fn due_once_per_slot() {
        assert!(due(Every::Day, 3, thu(10, 0), None), "never backed up");
        assert!(due(Every::Day, 3, thu(10, 0), Some(thu(2, 0))), "the last one is before today's slot");
        assert!(!due(Every::Day, 3, thu(10, 0), Some(thu(3, 5))), "made after today's slot");
        assert!(!due(Every::Week(6), 3, thu(10, 0), Some(thu(3, 0) - 4 * DAY + 60)), "made after Sunday's");
    }

    #[test]
    fn reads_the_time_in_a_name() {
        assert_eq!(made_at("stlLibrary_backup_20261224_031500_auto.7z"), Some(thu(3, 15)));
        assert_eq!(made_at("stlLibrary_backup_19700101_000000.7z"), Some(0));
        assert_eq!(made_at("stlLibrary_backup_2026122_031500.7z"), None);
        assert_eq!(made_at("other.7z"), None);
    }

    #[test]
    fn keeps_the_newest() {
        let names: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
        assert_eq!(beyond(&names, 2), ["a", "b"]);
        assert!(beyond(&names, 7).is_empty());
    }

    #[test]
    fn prunes_only_scheduled_backups() {
        let dir = tempfile::tempdir().unwrap();
        for n in [
            "stlLibrary_backup_20261201_030000_auto.7z",
            "stlLibrary_backup_20261202_030000_auto.7z",
            "stlLibrary_backup_20261203_030000_auto.7z",
            "stlLibrary_backup_20261130_120000.7z",
        ] {
            std::fs::write(dir.path().join(n), b"x").unwrap();
        }
        assert_eq!(prune(dir.path(), 2), ["stlLibrary_backup_20261201_030000_auto.7z"]);
        let mut left: Vec<String> = std::fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["stlLibrary_backup_20261130_120000.7z", "stlLibrary_backup_20261202_030000_auto.7z", "stlLibrary_backup_20261203_030000_auto.7z"]);
        assert_eq!(scheduled_name().len(), "stlLibrary_backup_20261203_030000_auto.7z".len());
    }
}
