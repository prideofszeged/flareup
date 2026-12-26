use crate::automation::models::ScheduleConfig;
use chrono::{DateTime, Datelike, Local, LocalResult, TimeZone, Utc};
use std::time::Duration;

pub fn calculate_next_run(schedule: &ScheduleConfig) -> Option<String> {
    next_run_at(schedule).map(|dt| dt.to_rfc3339())
}

pub fn next_run_at(schedule: &ScheduleConfig) -> Option<DateTime<Utc>> {
    next_run_after(schedule, Utc::now())
}

pub fn normalize_scheduled_run(
    schedule: &ScheduleConfig,
    candidate: DateTime<Utc>,
    now_utc: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    if candidate > now_utc {
        Some(candidate)
    } else {
        next_run_after(schedule, now_utc)
    }
}

pub fn next_run_after(schedule: &ScheduleConfig, now_utc: DateTime<Utc>) -> Option<DateTime<Utc>> {
    match schedule {
        ScheduleConfig::Interval { seconds } => {
            if *seconds == 0 {
                return None;
            }
            let next = now_utc + chrono::Duration::seconds(*seconds as i64);
            Some(next)
        }
        ScheduleConfig::Daily { time } => {
            let (hour, minute) = parse_time(time)?;
            let now_local = now_utc.with_timezone(&Local);
            next_local_occurrence(now_local.date_naive(), 1, hour, minute, now_utc)
        }
        ScheduleConfig::Weekly { day_of_week, time } => {
            if *day_of_week > 6 {
                return None;
            }
            let (hour, minute) = parse_time(time)?;
            let now_local = now_utc.with_timezone(&Local);
            let current_dow = now_local.weekday().num_days_from_monday();
            let days_ahead = ((*day_of_week + 7 - current_dow) % 7) as i64;
            let candidate_date = now_local.date_naive() + chrono::Duration::days(days_ahead);
            next_local_occurrence(candidate_date, 7, hour, minute, now_utc)
        }
    }
}

pub fn duration_until(next_run: DateTime<Utc>) -> Duration {
    let delta = next_run.signed_duration_since(Utc::now());
    let millis = delta.num_milliseconds().max(0) as u64;
    Duration::from_millis(millis)
}

fn parse_time(time: &str) -> Option<(u32, u32)> {
    let parts: Vec<&str> = time.split(':').collect();
    if parts.len() != 2 {
        return None;
    }
    let hour: u32 = parts[0].parse().ok()?;
    let minute: u32 = parts[1].parse().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    Some((hour, minute))
}

fn next_local_occurrence(
    first_date: chrono::NaiveDate,
    step_days: i64,
    hour: u32,
    minute: u32,
    now_utc: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    // Resolve every occurrence in local time so the selected hour survives DST changes.
    // Skip a nonexistent spring-forward hour; choose the next valid date.
    for offset in 0..=8 {
        let date = first_date.checked_add_signed(chrono::Duration::days(offset * step_days))?;
        let local_naive = date.and_hms_opt(hour, minute, 0)?;
        let candidates = match Local.from_local_datetime(&local_naive) {
            LocalResult::Single(time) => vec![time.with_timezone(&Utc)],
            LocalResult::Ambiguous(early, late) => {
                vec![early.with_timezone(&Utc), late.with_timezone(&Utc)]
            }
            LocalResult::None => continue,
        };
        if let Some(next) = candidates
            .into_iter()
            .find(|candidate| *candidate > now_utc)
        {
            return Some(next);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Timelike;

    #[test]
    fn test_interval() {
        let sched = ScheduleConfig::Interval { seconds: 60 };
        assert!(calculate_next_run(&sched).is_some());
        assert!(next_run_at(&sched).map(duration_until).is_some());
    }

    #[test]
    fn test_daily() {
        let sched = ScheduleConfig::Daily {
            time: "23:00".into(),
        };
        assert!(calculate_next_run(&sched).is_some());
    }

    #[test]
    fn test_weekly() {
        let sched = ScheduleConfig::Weekly {
            day_of_week: 1,
            time: "10:00".into(),
        };
        assert!(calculate_next_run(&sched).is_some());
    }

    #[test]
    fn test_weekly_same_day_future_time_stays_today() {
        let now_local = Local
            .with_ymd_and_hms(2026, 5, 18, 9, 0, 0)
            .earliest()
            .expect("local time");
        let now_utc = now_local.with_timezone(&Utc);
        let sched = ScheduleConfig::Weekly {
            day_of_week: 0,
            time: "10:00".into(),
        };

        let next = next_run_after(&sched, now_utc).expect("next run");
        let next_local = next.with_timezone(&Local);

        assert_eq!(next_local.date_naive(), now_local.date_naive());
        assert_eq!(next_local.hour(), 10);
        assert_eq!(next_local.minute(), 0);
    }

    #[test]
    fn test_daily_next_run_keeps_local_wall_clock_time() {
        let now_local = Local
            .with_ymd_and_hms(2026, 3, 7, 12, 30, 0)
            .earliest()
            .expect("local time");
        let sched = ScheduleConfig::Daily {
            time: "12:00".into(),
        };

        let next = next_run_after(&sched, now_local.with_timezone(&Utc)).expect("next run");
        let next_local = next.with_timezone(&Local);
        assert_eq!(
            next_local.date_naive(),
            now_local.date_naive().succ_opt().unwrap()
        );
        assert_eq!(next_local.hour(), 12);
        assert_eq!(next_local.minute(), 0);
    }

    #[test]
    fn test_normalize_scheduled_run_skips_past_due_runs() {
        let now_utc = Utc::now();
        let sched = ScheduleConfig::Interval { seconds: 60 };
        let past_due = now_utc - chrono::Duration::minutes(5);

        let normalized = normalize_scheduled_run(&sched, past_due, now_utc).expect("normalized");

        assert!(normalized > now_utc);
    }

    #[test]
    fn test_invalid_time() {
        let sched = ScheduleConfig::Daily {
            time: "99:99".into(),
        };
        assert!(calculate_next_run(&sched).is_none());
    }
}
