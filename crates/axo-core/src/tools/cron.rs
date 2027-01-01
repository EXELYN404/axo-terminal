//! `cronjob_manage`: scheduled prompts.
//!
//! Jobs live in `~/.axo/cron.json`. The scheduler itself runs in the server
//! (`axo serve`): every minute it asks [`ToolExecutor::due_jobs`] what is due and
//! runs the prompt as a normal turn. A job that is paused, or whose schedule
//! does not match, is never returned.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{arg_str, require_str, ToolError, ToolExecutor, ToolOutcome};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CronJob {
    pub id: String,
    pub name: String,
    pub prompt: String,
    pub schedule: String,
    #[serde(default)]
    pub paused: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused_reason: Option<String>,
    #[serde(default = "default_repeat")]
    pub repeat: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deliver: Option<String>,
    #[serde(default)]
    pub last_run: i64,
}

fn default_repeat() -> String {
    "forever".to_string()
}

impl ToolExecutor {
    pub fn cron_path(&self) -> std::path::PathBuf {
        self.home.join("cron.json")
    }

    pub fn read_jobs(&self) -> Vec<CronJob> {
        std::fs::read_to_string(self.cron_path())
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<CronJob>>(&text).ok())
            .unwrap_or_default()
    }

    fn write_jobs(&self, jobs: &[CronJob]) -> Result<(), ToolError> {
        std::fs::create_dir_all(&self.home)?;
        std::fs::write(self.cron_path(), serde_json::to_string_pretty(jobs)?)
            .map_err(|err| ToolError::Failed(format!("cannot save cron jobs: {err}")))
    }

    /// Jobs whose schedule fires at `now` and that have not run in this minute.
    pub fn due_jobs(&self, now: i64) -> Vec<CronJob> {
        self.read_jobs()
            .into_iter()
            .filter(|job| {
                !job.paused && cron_matches(&job.schedule, now) && job.last_run < now - (now % 60)
            })
            .collect()
    }

    pub fn mark_ran(&self, id: &str, now: i64) -> Result<(), ToolError> {
        let mut jobs = self.read_jobs();
        if let Some(job) = jobs.iter_mut().find(|job| job.id == id) {
            job.last_run = now;
        }
        self.write_jobs(&jobs)
    }

    pub(super) async fn cronjob_manage(&self, args: &Value) -> ToolOutcome {
        let action = require_str(args, "action")?;
        let mut jobs = self.read_jobs();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        match action {
            "list" => {
                if jobs.is_empty() {
                    return Ok("no scheduled jobs".into());
                }
                let mut out = String::from("scheduled jobs:\n");
                for job in &jobs {
                    out.push_str(&format!(
                        "- {} [{}] {} · {}{}\n",
                        job.id,
                        if job.paused { "paused" } else { "active" },
                        job.name,
                        job.schedule,
                        job.paused_reason
                            .as_deref()
                            .map(|reason| format!(" ({reason})"))
                            .unwrap_or_default()
                    ));
                }
                Ok(out.trim_end().to_string())
            }
            "create" => {
                let schedule = require_str(args, "schedule")?;
                let prompt = require_str(args, "prompt")?;
                if !valid_schedule(schedule) {
                    return Err(ToolError::BadArguments(format!(
                        "'{schedule}' is not a 5-field cron expression or @hourly/@daily/@weekly"
                    )));
                }
                let id = format!("job_{:06x}", (now as u64) ^ (jobs.len() as u64) << 12);
                jobs.push(CronJob {
                    id: id.clone(),
                    name: arg_str(args, "name").unwrap_or(&id).to_string(),
                    prompt: prompt.to_string(),
                    schedule: schedule.to_string(),
                    paused: false,
                    paused_reason: None,
                    repeat: arg_str(args, "repeat").unwrap_or("forever").to_string(),
                    deliver: arg_str(args, "deliver").map(str::to_string),
                    last_run: 0,
                });
                self.write_jobs(&jobs)?;
                Ok(format!("created {id} ({schedule}); it runs while `axo serve` is up"))
            }
            "update" => {
                let id = require_str(args, "job_id")?;
                let job = jobs
                    .iter_mut()
                    .find(|job| job.id == id)
                    .ok_or_else(|| ToolError::Failed(format!("no job {id}")))?;
                if let Some(prompt) = arg_str(args, "prompt") {
                    job.prompt = prompt.to_string();
                }
                if let Some(schedule) = arg_str(args, "schedule") {
                    if !valid_schedule(schedule) {
                        return Err(ToolError::BadArguments(format!("'{schedule}' is not a cron expression")));
                    }
                    job.schedule = schedule.to_string();
                }
                if let Some(name) = arg_str(args, "name") {
                    job.name = name.to_string();
                }
                let updated = job.id.clone();
                self.write_jobs(&jobs)?;
                Ok(format!("updated {updated}"))
            }
            "pause" | "resume" => {
                let id = require_str(args, "job_id")?;
                let paused = action == "pause";
                let job = jobs
                    .iter_mut()
                    .find(|job| job.id == id)
                    .ok_or_else(|| ToolError::Failed(format!("no job {id}")))?;
                job.paused = paused;
                job.paused_reason = if paused {
                    arg_str(args, "paused_reason").map(str::to_string).or(Some("paused by agent".into()))
                } else {
                    None
                };
                self.write_jobs(&jobs)?;
                Ok(format!("{action}d {id}"))
            }
            "remove" | "cancel" => {
                let id = require_str(args, "job_id")?;
                let before = jobs.len();
                jobs.retain(|job| job.id != id);
                if jobs.len() == before {
                    return Err(ToolError::Failed(format!("no job {id}")));
                }
                self.write_jobs(&jobs)?;
                Ok(format!("removed {id}"))
            }
            "run" => {
                let id = require_str(args, "job_id")?;
                let job = jobs
                    .iter()
                    .find(|job| job.id == id)
                    .ok_or_else(|| ToolError::Failed(format!("no job {id}")))?;
                self.mark_ran(id, now)?;
                Ok(format!(
                    "job {id} marked for immediate run by the scheduler\nprompt: {}",
                    job.prompt
                ))
            }
            other => Err(ToolError::BadArguments(format!(
                "action must be create, list, update, pause, resume, remove, run or cancel (got '{other}')"
            ))),
        }
    }
}

pub fn valid_schedule(expression: &str) -> bool {
    let expression = expression.trim();
    if matches!(expression, "@hourly" | "@daily" | "@weekly" | "@midnight") {
        return true;
    }
    let fields: Vec<&str> = expression.split_whitespace().collect();
    fields.len() == 5
        && fields.iter().enumerate().all(|(index, field)| {
            let (low, high) = match index {
                0 => (0, 59),
                1 => (0, 23),
                2 => (1, 31),
                3 => (1, 12),
                _ => (0, 7),
            };
            field.split(',').all(|part| {
                if part == "*" {
                    return true;
                }
                if let Some(step) = part.strip_prefix("*/") {
                    return step.parse::<u32>().map(|n| n > 0).unwrap_or(false);
                }
                if let Some((start, end)) = part.split_once('-') {
                    return matches!(start.parse::<u32>(), Ok(v) if v >= low && v <= high)
                        && matches!(end.parse::<u32>(), Ok(v) if v >= low && v <= high);
                }
                matches!(part.parse::<u32>(), Ok(value) if value >= low && value <= high)
            })
        })
}

/// Minimal 5-field matcher, in UTC. Supports `*`, `*/n`, `a-b`, `a,b` and a
/// literal. Enough for the schedules an agent creates for itself.
pub fn cron_matches(expression: &str, unix: i64) -> bool {
    let expression = expression.trim();
    let alias = match expression {
        "@hourly" => "0 * * * *",
        "@daily" | "@midnight" => "0 0 * * *",
        "@weekly" => "0 0 * * 0",
        other => other,
    };
    let fields: Vec<&str> = alias.split_whitespace().collect();
    if fields.len() != 5 {
        return false;
    }
    let minute = ((unix / 60) % 60) as u32;
    let hour = ((unix / 3_600) % 24) as u32;
    let days = unix / 86_400;
    let (_year, month, day) = civil_from_days(days);
    let weekday = ((days + 4) % 7) as u32; // 1970-01-01 was a Thursday
    let values = [minute, hour, day as u32, month as u32, weekday];
    fields
        .iter()
        .zip(values)
        .all(|(field, value)| field_matches(field, value))
}

fn field_matches(field: &str, value: u32) -> bool {
    field.split(',').any(|part| {
        if part == "*" {
            return true;
        }
        if let Some(step) = part.strip_prefix("*/") {
            return step
                .parse::<u32>()
                .map(|n| n > 0 && value % n == 0)
                .unwrap_or(false);
        }
        if let Some((start, end)) = part.split_once('-') {
            return match (start.parse::<u32>(), end.parse::<u32>()) {
                (Ok(start), Ok(end)) => value >= start && value <= end,
                _ => false,
            };
        }
        part.parse::<u32>() == Ok(value)
    })
}

/// Days since the epoch to a civil date (Howard Hinnant's algorithm).
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn executor(tag: &str) -> (ToolExecutor, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("axo-cron-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        (ToolExecutor::with_home(&dir, dir.join(".axo")), dir)
    }

    #[tokio::test]
    async fn create_list_pause_and_remove() {
        let (executor, dir) = executor("crud");
        let created = executor
            .execute(
                "cronjob_manage",
                r#"{"action":"create","name":"digest","schedule":"0 7 * * *","prompt":"summarise the repo"}"#,
            )
            .await;
        assert!(created.ok, "{}", created.content);
        let id = created
            .content
            .split_whitespace()
            .nth(1)
            .unwrap()
            .to_string();

        let listed = executor
            .execute("cronjob_manage", r#"{"action":"list"}"#)
            .await;
        assert!(listed.content.contains(&id));
        assert!(listed.content.contains("0 7 * * *"));

        let paused = executor
            .execute(
                "cronjob_manage",
                &format!(r#"{{"action":"pause","job_id":"{id}"}}"#),
            )
            .await;
        assert!(paused.ok, "{}", paused.content);
        assert!(executor.read_jobs()[0].paused);

        let removed = executor
            .execute(
                "cronjob_manage",
                &format!(r#"{{"action":"remove","job_id":"{id}"}}"#),
            )
            .await;
        assert!(removed.ok, "{}", removed.content);
        assert!(executor.read_jobs().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn schedules_are_validated_and_matched() {
        assert!(valid_schedule("0 7 * * *"));
        assert!(valid_schedule("*/15 * * * *"));
        assert!(valid_schedule("@daily"));
        assert!(!valid_schedule("every morning"));
        assert!(!valid_schedule("0 7 * *"));

        // 2027-01-01T07:00:00Z
        let seven_am = 1_798_786_800;
        assert!(cron_matches("0 7 * * *", seven_am));
        assert!(!cron_matches("0 8 * * *", seven_am));
        assert!(cron_matches("*/15 * * * *", seven_am));
        assert!(cron_matches("@hourly", seven_am));
    }

    #[test]
    fn civil_dates_are_correct() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_454), (2026, 1, 1));
    }
}
