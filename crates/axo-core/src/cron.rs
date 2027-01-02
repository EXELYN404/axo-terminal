//! Scheduled turns, shared by the Settings page and the agent's
//! `cronjob_manage` tool. One store, so a job created from a Telegram chat
//! shows up in the UI and fires from the same scheduler.
//!
//! Schedule forms AXO accepts: a bare interval (`30m`, `every 2h`,
//! `every hour`), a one-shot delay (`in 45m`), or an ISO timestamp
//! (`2027-01-02T09:00:00`). Everything else — cron syntax, weekday names,
//! `9am` — is refused with a message that says so, because silently accepting
//! it would fire at the wrong moment.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::store::Store;

/// Key in the session store's kv table. Shared with the Settings page so both
/// surfaces read the same list.
pub const STORE_KEY: &str = "cron";

/// Shortest interval a job may have; below this the agent would spend the day
/// re-answering the same prompt.
pub const MIN_INTERVAL_MINUTES: u64 = 1;
pub const MAX_INTERVAL_MINUTES: u64 = 60 * 24 * 7;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Job {
    pub id: String,
    pub name: String,
    pub prompt: String,
    #[serde(default)]
    pub every_minutes: u64,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub next_run: u64,
    #[serde(default)]
    pub last_run: Option<u64>,
    #[serde(default)]
    pub last_status: Option<String>,
    #[serde(default)]
    pub last_output: Option<String>,
    #[serde(default)]
    pub runs: u64,
    /// Set for a one-shot job: the moment it fires, then the job completes.
    #[serde(default)]
    pub once_at: Option<u64>,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Schedule {
    Every { minutes: u64 },
    Once { at: u64 },
}

impl Job {
    pub fn is_once(&self) -> bool {
        self.once_at.is_some()
    }

    /// A job is due when it is enabled and its moment has arrived.
    pub fn due(&self, now: u64) -> bool {
        self.enabled && self.next_run <= now
    }

    /// Move the job past the run that just finished. A one-shot job completes;
    /// a recurring one moves one interval ahead of *now*, so a phone that slept
    /// through two intervals does not fire a burst of catch-up turns.
    pub fn advance(&mut self, now: u64) {
        self.runs += 1;
        self.last_run = Some(now);
        if self.is_once() {
            self.enabled = false;
            self.next_run = u64::MAX;
            return;
        }
        let step = self.every_minutes.max(MIN_INTERVAL_MINUTES) * 60;
        self.next_run = now + step;
    }

    /// Record the outcome of a run and move the schedule forward.
    pub fn record(&mut self, outcome: &Result<String, String>, now: u64) {
        match outcome {
            Ok(text) => {
                self.last_status = Some("ok".to_string());
                self.last_output = Some(crate::llm::snippet(text, 4000));
            }
            Err(error) => {
                self.last_status = Some("error".to_string());
                self.last_output = Some(crate::llm::snippet(error, 4000));
            }
        }
        self.advance(now);
    }
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or_default()
}

pub fn load(store: &Store) -> Vec<Job> {
    store
        .kv_get(STORE_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<Job>>(&raw).ok())
        .unwrap_or_default()
}

pub fn save(store: &Store, jobs: &[Job]) -> Result<()> {
    let raw = serde_json::to_string(jobs)?;
    store.kv_set(STORE_KEY, &raw).context("save cron jobs")
}

/// Read the job list through a short-lived connection, for callers that do not
/// already hold the store.
pub fn load_file(database: &std::path::Path) -> Vec<Job> {
    Store::open(database).map(|store| load(&store)).unwrap_or_default()
}

pub fn save_file(database: &std::path::Path, jobs: &[Job]) {
    if let Ok(store) = Store::open(database) {
        let _ = save(&store, jobs);
    }
}

/// Record one completed run through its own connection, so a job fired on a
/// background thread does not fight the agent's store handle.
pub fn fire(database: &std::path::Path, id: &str, outcome: Result<String, String>) -> Option<Job> {
    let mut jobs = load_file(database);
    let now = now_secs();
    let index = jobs.iter().position(|job| job.id == id)?;
    jobs[index].record(&outcome, now);
    save_file(database, &jobs);
    jobs.get(index).cloned()
}

pub fn new_id(now: u64) -> String {
    format!("job-{now}-{}", std::process::id() % 1000)
}

fn unit_minutes(unit: &str) -> Option<u64> {
    match unit {
        "m" | "min" | "mins" | "minute" | "minutes" => Some(1),
        "h" | "hr" | "hrs" | "hour" | "hours" => Some(60),
        "d" | "day" | "days" => Some(60 * 24),
        "w" | "week" | "weeks" => Some(60 * 24 * 7),
        _ => None,
    }
}

fn amount(text: &str) -> Option<u64> {
    let digits: String = text.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

/// `30m`, `2h`, `1d`, `45 minutes` -> minutes.
fn interval_minutes(text: &str) -> Option<u64> {
    let text = text.trim().to_ascii_lowercase();
    let value = amount(&text)?;
    if value == 0 {
        return None;
    }
    let unit: String = text.chars().skip_while(|c| c.is_ascii_digit()).collect();
    let unit = unit.trim();
    let unit = if unit.is_empty() { "m" } else { unit };
    unit_minutes(unit).map(|per| value * per)
}

/// Parse a `schedule` argument. The error text is written for the model: it
/// names the forms that do work.
pub fn parse_schedule(raw: &str, now: u64) -> Result<Schedule, String> {
    let text = raw.trim();
    if text.is_empty() {
        return Err("schedule is required: '30m', 'every 2h', 'in 45m' or an ISO time".to_string());
    }
    let lowered = text.to_ascii_lowercase();
    let unsupported = |what: &str| {
        Err(format!(
            "{what} is not supported by AXO AGENT. Use an interval ('30m', 'every 2h'), a delay ('in 45m') or an ISO time ('2027-01-02T09:00:00')."
        ))
    };

    if lowered.contains('*') || lowered.split_whitespace().filter(|part| *part != "").count() == 5 {
        return unsupported("cron syntax");
    }
    for day in [
        "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "weekday", "weekend",
    ] {
        if lowered.contains(day) {
            return unsupported("a weekday schedule");
        }
    }
    if lowered.contains("am") || lowered.contains("pm") {
        return unsupported("a clock time like '9am'");
    }

    let body = lowered
        .strip_prefix("every ")
        .or_else(|| lowered.strip_prefix("every"))
        .unwrap_or(&lowered);

    if let Some(rest) = lowered.strip_prefix("in ") {
        let minutes = interval_minutes(rest)
            .ok_or_else(|| format!("'{text}' is not a delay I understand; write 'in 30m' or 'in 2h'"))?;
        return Ok(Schedule::Once { at: now + minutes * 60 });
    }

    if let Ok(moment) = chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S") {
        let at = moment.and_utc().timestamp().max(0) as u64;
        if at <= now {
            return Err(format!("'{text}' is in the past; give a future time"));
        }
        return Ok(Schedule::Once { at });
    }

    if lowered == "every hour" || lowered == "hourly" {
        return Ok(Schedule::Every { minutes: 60 });
    }

    match interval_minutes(body) {
        Some(minutes) if (MIN_INTERVAL_MINUTES..=MAX_INTERVAL_MINUTES).contains(&minutes) => {
            Ok(Schedule::Every { minutes })
        }
        Some(minutes) if minutes > MAX_INTERVAL_MINUTES => Err(format!(
            "an interval of {minutes} minutes is longer than {MAX_INTERVAL_MINUTES}; use an ISO time for a distant one-shot"
        )),
        _ => Err(format!(
            "'{text}' is not a schedule I understand. Use '30m', 'every 2h', 'in 45m' or '2027-01-02T09:00:00'."
        )),
    }
}

/// Build a job from a parsed schedule.
pub fn build(name: &str, prompt: &str, schedule: Schedule, now: u64, enabled: bool) -> Job {
    let (every_minutes, once_at, next_run) = match schedule {
        Schedule::Every { minutes } => (minutes, None, now + minutes * 60),
        Schedule::Once { at } => (0, Some(at), at),
    };
    Job {
        id: new_id(now),
        name: if name.trim().is_empty() { "Scheduled turn".to_string() } else { name.trim().to_string() },
        prompt: prompt.trim().to_string(),
        every_minutes,
        enabled,
        created_at: now,
        next_run,
        last_run: None,
        last_status: None,
        last_output: None,
        runs: 0,
        once_at,
    }
}

/// Human-readable one line per job, for the tool's reply.
pub fn describe(job: &Job, now: u64) -> String {
    let when = if !job.enabled {
        "paused".to_string()
    } else if job.is_once() {
        match job.once_at {
            Some(at) => format!("once at {}", stamp(at)),
            None => "once".to_string(),
        }
    } else {
        format!("every {}m, next {}", job.every_minutes, stamp(job.next_run))
    };
    let _ = now;
    format!(
        "{} — {} ({}){}",
        job.id,
        job.name,
        when,
        job.last_status
            .as_deref()
            .map(|status| format!(", last run {status}"))
            .unwrap_or_default()
    )
}

/// WIB clock, matching the rest of the UI.
pub fn stamp(epoch: u64) -> String {
    use chrono::TimeZone;
    let offset = chrono::FixedOffset::east_opt(7 * 3600).unwrap_or_else(|| chrono::FixedOffset::east_opt(0).unwrap());
    match offset.timestamp_opt(epoch as i64, 0) {
        chrono::LocalResult::Single(moment) => moment.format("%Y-%m-%d %H:%M WIB").to_string(),
        _ => epoch.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    #[test]
    fn intervals_and_delays_parse_into_a_schedule() {
        assert_eq!(parse_schedule("30m", NOW), Ok(Schedule::Every { minutes: 30 }));
        assert_eq!(parse_schedule("every 2h", NOW), Ok(Schedule::Every { minutes: 120 }));
        assert_eq!(parse_schedule("every hour", NOW), Ok(Schedule::Every { minutes: 60 }));
        assert_eq!(parse_schedule("1d", NOW), Ok(Schedule::Every { minutes: 1440 }));
        assert_eq!(parse_schedule("in 45m", NOW), Ok(Schedule::Once { at: NOW + 2700 }));
    }

    #[test]
    fn unsupported_forms_are_refused_with_a_usable_message() {
        for raw in ["0 9 * * *", "every monday 9am", "weekdays at 9am", "9am"] {
            let error = parse_schedule(raw, NOW).unwrap_err();
            assert!(error.contains("not supported") || error.contains("not a schedule"), "{raw}: {error}");
        }
        let error = parse_schedule("0 9 * * *", NOW).unwrap_err();
        assert!(error.contains("'30m'"), "the message must name a working form: {error}");
    }

    #[test]
    fn a_one_shot_completes_and_a_recurring_job_moves_one_interval_ahead() {
        let mut once = build("reminder", "minum air", Schedule::Once { at: NOW + 600 }, NOW, true);
        assert!(once.due(NOW + 600));
        once.record(&Ok("done".to_string()), NOW + 601);
        assert!(!once.enabled);
        assert!(!once.due(NOW + 100_000), "a completed one-shot must never fire again");
        assert_eq!(once.last_status.as_deref(), Some("ok"));

        let mut every = build("cek", "cek harga", Schedule::Every { minutes: 30 }, NOW, true);
        every.record(&Err("boom".to_string()), NOW + 1800);
        assert!(every.enabled);
        assert_eq!(every.next_run, NOW + 1800 + 1800);
        assert_eq!(every.last_status.as_deref(), Some("error"));
        assert_eq!(every.runs, 1);
    }

    #[test]
    fn jobs_round_trip_through_the_store() {
        let store = Store::open_in_memory().unwrap();
        let job = build("pagi", "ringkas agenda", Schedule::Every { minutes: 60 }, NOW, true);
        save(&store, std::slice::from_ref(&job)).unwrap();
        assert_eq!(load(&store), vec![job]);
    }
}
