//! Dashboard "Work outcomes" (read only): how long a task takes to be ACCEPTED and how many human interventions it needed.
//! Everything is derived from what the app already keeps; the one new record is `task_interventions` (tasks/interventions.rs).
//! No model is called, nothing is estimated, and nothing is stored here.
//!
//! The unit is the TASK = one flow (`flows`), reached through its plan (`flows.plan_id`) for the acceptance criteria. The cohort of a
//! request is the tasks STARTED (`flows.created_at`) in the period, optionally in one department, newest first, at most `MAX_TASKS`
//! (`truncated` says so). Every number of one answer refers to that same cohort, and every denominator travels with it.
//!
//! ## Time to acceptance
//! * Start: `flows.created_at`, when the task began to run (plan approval or the message that started it). Planning time is not included.
//! * End: the moment the task became accepted = the LATEST `reviewed_at` among the current human verdicts of its criteria, provided that
//!   ALL its criteria (at least one) are `met` by a verdict that is still valid. Valid means exactly what the Acceptance tab calls met
//!   (`task_acceptance::view_in`): same criterion version, and the same current evidence as when the user reviewed. So a criterion
//!   reworded after its acceptance, or whose evidence was retried or undone, puts the task back to "awaiting" (`reopened`). One task is
//!   one sample, however many criteria it has.
//! * A task without criteria, or without every criterion met, has no verifiable acceptance: it is excluded from the times and counted.
//! * Elapsed (wall clock) is never presented as work time. `agentMs` is the sum of the duration of the LATEST attempt of each step that
//!   ran (earlier attempts are not kept; steps run in parallel add up), and it is reported only for tasks whose steps all have it.
//! * `reviewLag` = acceptance minus the end of the flow: how long a finished task waited for the user's verdict.
//!
//! ## Human interventions
//! A decision the user took on the task, each counted once by the id of its record: approval of the plan, approval or rejection of an
//! agent command, an indication to a working agent, a choice on a paused step (retry, pass on, continue, stop), a delivery action
//! (publish, cleanup) and a verdict "not met" on a criterion. Acceptance verdicts "met" are the acceptance itself, not an intervention.
//! Excluded and counted apart: commands that ran by themselves (remembered or automatic mode), requests that expired unanswered,
//! delivery refreshes (technical queries) and the engine's own notes to an agent. The history is complete only for tasks created after
//! `task_interventions_since`; older tasks are listed as partial and are never averaged, because zero would be a guess.
//! Not covered yet: file access approvals (kept in each department's file log) and follow-ups sent by outside MCP clients.
//!
//! ## First review (experimental, counts only)
//! Among accepted tasks: `first` = no human rejection and no verdict ever replaced or invalidated; `afterRejection` = at least one human
//! "not met"; `afterRevalidation` = no rejection, but a verdict was reset by the user or ended because the criterion or its evidence
//! changed. A technical invalidation says nothing about the agent, so it is neither a success nor a failure and no rate is computed.
//!
//! ## Attribution
//! Providers are listed by PARTICIPATION (steps that ran). The acceptance of a task belongs to the task; it is never credited to the last provider.
use std::{collections::HashMap, io};
use rusqlite::{params_from_iter, types::Value as Sql, Connection, OptionalExtension};
use serde_json::{json, Map, Value};

use super::task_acceptance::{self, Observed};

/// Tasks read per request, newest started first. `truncated` tells the UI the period holds more.
pub(super) const MAX_TASKS: i64 = 5000;
/// Rows of one page of the task list.
pub(super) const MAX_PAGE: usize = 50;

fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }

// ---------------------------------------------------------------------------------------------------------------
// Dates: the database stores UTC text ("YYYY-MM-DD HH:MM:SS", sometimes with milliseconds)

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}
/// Seconds since the epoch of a stored date, whole seconds (a fraction is dropped). None when it is not a date.
pub(super) fn parse_utc(text: &str) -> Option<i64> {
    let t = text.trim();
    if t.len() < 19 || !t.is_char_boundary(19) { return None; }
    let n = |a: usize, b: usize| t.get(a..b).and_then(|s| s.parse::<i64>().ok());
    let sep = t.as_bytes()[10];
    if t.as_bytes()[4] != b'-' || t.as_bytes()[7] != b'-' || !(sep == b' ' || sep == b'T') || t.as_bytes()[13] != b':' || t.as_bytes()[16] != b':' { return None; }
    let (y, mo, d, h, mi, s) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 60 { return None; }
    Some(days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60 + s)
}
/// The stored form of an instant: "YYYY-MM-DD HH:MM:SS" (UTC).
pub(super) fn format_utc(epoch: i64) -> String {
    let (y, m, d) = civil_from_days(epoch.div_euclid(86400));
    let s = epoch.rem_euclid(86400);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
}
fn iso(at: &str) -> String { format!("{}Z", at.trim().replacen(' ', "T", 1).split('.').next().unwrap_or_default()) }

/// Where a period starts. `days` None is the whole record.
pub(super) fn since_for(days: Option<i64>, now: i64) -> Option<String> { days.filter(|d| *d > 0).map(|d| format_utc(now - d * 86400)) }

// ---------------------------------------------------------------------------------------------------------------
// The cohort

/// Which tasks: started at or after `since` (UTC text), in one department or in all.
#[derive(Debug, Clone, Default)]
pub(super) struct Query { pub since: Option<String>, pub department: Option<String> }

/// Interventions of one kind that count (the ones the user took) and the ones that are shown apart.
const COUNTED: [&str; 12] = ["planApproval", "commandApproval", "fileApproval", "deliveryAction", "commandRejection", "fileRejection", "reviewRejection", "steering", "externalFollowup", "retry", "skip", "continue"];
/// `stop` is a decision too; kept in its own constant so the list above stays the ones a paused step offers first.
const ALSO_COUNTED: [&str; 1] = ["stop"];
const EXCLUDED: [&str; 5] = ["commandAutomatic", "commandExpired", "deliveryQuery", "automaticNote", "commandWaitMs"];
fn counts(kind: &str) -> bool { COUNTED.contains(&kind) || ALSO_COUNTED.contains(&kind) }

#[derive(Debug, Clone)]
struct Task {
    flow: String, plan: Option<String>, department_id: String, department_name: Option<String>, title: String, status: String,
    created_at: String, finished_at: Option<String>,
    criteria: i64, met_now: i64, stale_reviews: i64,
    accepted_at: Option<String>, reopened: bool,
    steps_ran: i64, steps_timed: i64, agent_ms: i64,
    providers: Vec<(String, i64)>,
    kinds: HashMap<String, i64>,
    rejections: i64, invalidated: i64, changed_by_user: i64,
    complete_history: bool,
    attempts: i64, retry_steps: i64, recorded_attempts: i64,
    plan_wait_seconds: Option<i64>,
    file_wait_ms: Option<i64>, comparison_group: Option<String>,
    attempt_providers: Vec<String>,
    /// A decision of the user may be missing from this task (a write of the journal failed): never read as zero.
    lost_events: bool,
    /// The marks of lost decisions could not be read: nothing can be said about this task's history.
    unverified: bool,
}
impl Task {
    fn closed(&self) -> bool { matches!(self.status.as_str(), "done" | "stopped") }
    fn accepted(&self) -> bool { self.accepted_at.is_some() }
    fn with_criteria(&self) -> bool { self.criteria > 0 }
    fn total(&self) -> i64 { self.kinds.iter().filter(|(k, _)| counts(k)).map(|(_, n)| *n).sum() }
    fn elapsed(&self) -> Option<i64> { Some(parse_utc(self.accepted_at.as_deref()?)? - parse_utc(&self.created_at)?).filter(|s| *s >= 0) }
    /// None for a task accepted before its flow ended (the verdict came first) or one without an end.
    fn review_lag(&self) -> Option<i64> { Some(parse_utc(self.accepted_at.as_deref()?)? - parse_utc(self.finished_at.as_deref()?)?).filter(|s| *s >= 0) }
    fn agent_complete(&self) -> bool { self.steps_ran > 0 && self.steps_timed == self.steps_ran }
    /// Why the intervention history is (in)complete: "complete", "beforeJournal" (the task began before the journal) or "lostEvents".
    fn coverage(&self) -> &'static str { if self.unverified { "unknown" } else if self.lost_events { "lostEvents" } else if self.complete_history { "complete" } else { "beforeJournal" } }
    fn first_review(&self) -> Option<&'static str> {
        if !self.accepted() { return None; }
        Some(if self.rejections > 0 { "afterRejection" } else if self.invalidated > 0 || self.changed_by_user > 0 { "afterRevalidation" } else { "first" })
    }
}

struct Cohort { tasks: Vec<Task>, truncated: bool, since_marker: Option<String> }

fn cohort_cte(q: &Query) -> (String, Vec<Sql>) {
    let mut sql = String::from("cohort AS MATERIALIZED (SELECT f.id AS id, f.plan_id AS plan_id, f.department_id AS department_id, f.created_at AS created_at FROM flows f WHERE 1=1");
    let mut args: Vec<Sql> = Vec::new();
    if let Some(since) = &q.since { sql.push_str(" AND f.created_at >= ?"); args.push(Sql::Text(since.clone())); }
    if let Some(department) = &q.department { sql.push_str(" AND f.department_id = ?"); args.push(Sql::Text(department.clone())); }
    sql.push_str(" ORDER BY f.created_at DESC, f.rowid DESC LIMIT ?)");
    args.push(Sql::Integer(MAX_TASKS + 1));
    (sql, args)
}

fn one_line(text: &str, max: usize) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    let mut out: String = line.chars().filter(|c| !c.is_control()).take(max).collect();
    if line.chars().count() > max { out.push('…'); }
    out
}

fn load(db: &Connection, q: &Query, observe: &mut dyn FnMut(&str, &str) -> Observed) -> io::Result<Cohort> {
    let (cte, args) = cohort_cte(q);
    let mut tasks: Vec<Task> = Vec::new();
    {
        let sql = format!("WITH {cte} SELECT f.id, f.plan_id, f.department_id, d.name, f.status, f.created_at, f.finished_at, substr(f.request, 1, 400), p.goal,
                (SELECT COUNT(*) FROM acceptance_criteria c WHERE c.plan_id = f.plan_id),
                (SELECT COUNT(*) FROM acceptance_criteria c JOIN acceptance_reviews r ON r.criterion_id = c.id AND r.verdict = 'met' AND r.criterion_version = c.version WHERE c.plan_id = f.plan_id),
                (SELECT COUNT(*) FROM acceptance_criteria c JOIN acceptance_reviews r ON r.criterion_id = c.id AND r.criterion_version <> c.version WHERE c.plan_id = f.plan_id)
            FROM cohort JOIN flows f ON f.id = cohort.id LEFT JOIN departments d ON d.id = f.department_id LEFT JOIN plans p ON p.id = f.plan_id
            ORDER BY f.created_at DESC, f.rowid DESC");
        let mut stmt = db.prepare(&sql).map_err(db_err)?;
        let rows = stmt.query_map(params_from_iter(args.iter()), |r| {
            let request: String = r.get(7)?;
            let goal: Option<String> = r.get(8)?;
            Ok(Task { flow: r.get(0)?, plan: r.get(1)?, department_id: r.get(2)?, department_name: r.get(3)?, status: r.get(4)?, created_at: r.get(5)?, finished_at: r.get(6)?,
                title: one_line(goal.as_deref().filter(|g| !g.trim().is_empty()).unwrap_or(&request), 120),
                criteria: r.get(9)?, met_now: r.get(10)?, stale_reviews: r.get(11)?, accepted_at: None, reopened: false,
                steps_ran: 0, steps_timed: 0, agent_ms: 0, providers: Vec::new(), kinds: HashMap::new(), rejections: 0, invalidated: 0, changed_by_user: 0, complete_history: false, attempts: 0, retry_steps: 0, recorded_attempts: 0, plan_wait_seconds: None, file_wait_ms: None, comparison_group: None, attempt_providers: Vec::new(), lost_events: false, unverified: false })
        }).map_err(db_err)?;
        for row in rows { tasks.push(row.map_err(db_err)?); }
    }
    let truncated = tasks.len() as i64 > MAX_TASKS;
    tasks.truncate(MAX_TASKS as usize);
    let mut at: HashMap<String, usize> = HashMap::new();
    for (i, t) in tasks.iter().enumerate() { at.insert(t.flow.clone(), i); }
    {
        let sql=format!("WITH {cte} SELECT g.flow_id,g.label FROM cohort JOIN task_outcome_groups g ON g.flow_id=cohort.id");
        let mut stmt=db.prepare(&sql).map_err(db_err)?;
        let rows=stmt.query_map(params_from_iter(args.iter()), |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).map_err(db_err)?;
        for row in rows { let (id,label)=row.map_err(db_err)?; if let Some(&i)=at.get(&id) { tasks[i].comparison_group=Some(label); } }
    }
    {
        let sql=format!("WITH {cte} SELECT w.flow_id,SUM(w.wait_ms) FROM cohort JOIN task_file_approval_waits w ON w.flow_id=cohort.id GROUP BY w.flow_id");
        let mut stmt=db.prepare(&sql).map_err(db_err)?;
        let rows=stmt.query_map(params_from_iter(args.iter()), |r| Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?))).map_err(db_err)?;
        for row in rows { let (id,ms)=row.map_err(db_err)?; if let Some(&i)=at.get(&id) { tasks[i].file_wait_ms=Some(ms); } }
    }
    // Time from the saved proposal to the user's recorded approval. No approval event means unknown.
    {
        let sql = format!("WITH {cte} SELECT cohort.id, MIN(i.created_at), p.created_at FROM cohort
          JOIN plans p ON p.id=cohort.plan_id JOIN task_interventions i ON i.flow_id=cohort.id
          WHERE i.kind='planApproval' AND i.origin='human' GROUP BY cohort.id");
        let mut stmt=db.prepare(&sql).map_err(db_err)?;
        let rows=stmt.query_map(params_from_iter(args.iter()), |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))).map_err(db_err)?;
        for row in rows { let (id,approved,created)=row.map_err(db_err)?;
            if let Some(&i)=at.get(&id) { tasks[i].plan_wait_seconds=parse_utc(&approved).zip(parse_utc(&created)).map(|(a,b)|a-b).filter(|n|*n>=0); }
        }
    }
    // Attempt counters survive retries even in old tasks. The journal only covers attempts started after installation.
    {
        let sql = format!("WITH {cte} SELECT s.flow_id, SUM(s.attempts), SUM(MAX(s.attempts-1,0)),
            (SELECT COUNT(*) FROM flow_attempt_history h WHERE h.flow_id=s.flow_id)
            FROM cohort JOIN flow_steps s ON s.flow_id=cohort.id GROUP BY s.flow_id");
        let mut stmt = db.prepare(&sql).map_err(db_err)?;
        let rows = stmt.query_map(params_from_iter(args.iter()), |r| Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?,r.get::<_,i64>(3)?))).map_err(db_err)?;
        for row in rows { let (id, attempts, retries, recorded) = row.map_err(db_err)?;
            if let Some(&i) = at.get(&id) { tasks[i].attempts=attempts; tasks[i].retry_steps=retries; tasks[i].recorded_attempts=recorded; }
        }
    }
    {
        let sql=format!("WITH {cte} SELECT DISTINCT h.flow_id, CASE WHEN h.runtime='ollama' THEN 'ollama' ELSE h.provider END
          FROM cohort JOIN flow_attempt_history h ON h.flow_id=cohort.id ORDER BY 1,2");
        let mut stmt=db.prepare(&sql).map_err(db_err)?;
        let rows=stmt.query_map(params_from_iter(args.iter()), |r| Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?))).map_err(db_err)?;
        for row in rows { let (id,p)=row.map_err(db_err)?; if let (Some(&i),Some(p))=(at.get(&id),p) { tasks[i].attempt_providers.push(p); } }
    }

    // Steps that ran: how many, how many have a duration, the sum of those durations, and the providers that took part.
    {
        let sql = format!("WITH {cte} SELECT cohort.id, CASE WHEN json_valid(s.run) AND json_extract(s.run, '$.runtime') = 'ollama' THEN 'ollama' ELSE s.provider END, COUNT(*),
                SUM(json_valid(s.run) AND json_extract(s.run, '$.elapsedMs') IS NOT NULL),
                SUM(CASE WHEN json_valid(s.run) THEN CAST(COALESCE(json_extract(s.run, '$.elapsedMs'), 0) AS INTEGER) ELSE 0 END)
            FROM cohort JOIN flow_steps s ON s.flow_id = cohort.id WHERE s.status IN ('done', 'failed') GROUP BY cohort.id, 2");
        let mut stmt = db.prepare(&sql).map_err(db_err)?;
        let rows = stmt.query_map(params_from_iter(args.iter()), |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?))).map_err(db_err)?;
        for row in rows {
            let (flow, provider, ran, timed, ms) = row.map_err(db_err)?;
            if let Some(&i) = at.get(&flow) { let t = &mut tasks[i]; t.steps_ran += ran; t.steps_timed += timed; t.agent_ms += ms; t.providers.push((provider, ran)); }
        }
    }
    // Decisions of the user, from the records that already exist plus the journal of tasks/interventions.rs.
    {
        let sql = format!("WITH {cte}
            SELECT cohort.id, 'commandApproval', COUNT(*) FROM cohort JOIN command_audit a ON a.department_id = cohort.department_id AND a.flow_id = cohort.id WHERE a.source = 'human' AND a.decision = 'approved' GROUP BY cohort.id
            UNION ALL SELECT cohort.id, 'commandRejection', COUNT(*) FROM cohort JOIN command_audit a ON a.department_id = cohort.department_id AND a.flow_id = cohort.id WHERE a.source = 'human' AND a.decision = 'rejected' GROUP BY cohort.id
            UNION ALL SELECT cohort.id, 'commandExpired', COUNT(*) FROM cohort JOIN command_audit a ON a.department_id = cohort.department_id AND a.flow_id = cohort.id WHERE a.decision = 'expired' GROUP BY cohort.id
            UNION ALL SELECT cohort.id, 'commandAutomatic', COUNT(*) FROM cohort JOIN command_audit a ON a.department_id = cohort.department_id AND a.flow_id = cohort.id WHERE a.source = 'automatic' GROUP BY cohort.id
            UNION ALL SELECT cohort.id, 'commandWaitMs', COALESCE(SUM(a.wait_ms), 0) FROM cohort JOIN command_audit a ON a.department_id = cohort.department_id AND a.flow_id = cohort.id WHERE a.source = 'human' AND a.decision IN ('approved', 'rejected') AND a.wait_ms IS NOT NULL GROUP BY cohort.id
            UNION ALL SELECT cohort.id, 'deliveryAction', COUNT(*) FROM cohort JOIN task_delivery_events e ON e.flow_id = cohort.id WHERE e.action IN ('publish', 'cleanup') GROUP BY cohort.id
            UNION ALL SELECT cohort.id, 'deliveryQuery', COUNT(*) FROM cohort JOIN task_delivery_events e ON e.flow_id = cohort.id WHERE e.action = 'refresh' GROUP BY cohort.id
            UNION ALL SELECT cohort.id, 'reviewRejection', COUNT(*) FROM cohort JOIN acceptance_criteria c ON c.plan_id = cohort.plan_id JOIN acceptance_reviews r ON r.criterion_id = c.id WHERE r.verdict = 'notMet' GROUP BY cohort.id
            UNION ALL SELECT cohort.id, 'reviewRejection', COUNT(*) FROM cohort JOIN acceptance_criteria c ON c.plan_id = cohort.plan_id JOIN acceptance_review_history h ON h.criterion_id = c.id WHERE h.verdict = 'notMet' GROUP BY cohort.id
            UNION ALL SELECT cohort.id, '~invalidated', COUNT(*) FROM cohort JOIN acceptance_criteria c ON c.plan_id = cohort.plan_id JOIN acceptance_review_history h ON h.criterion_id = c.id WHERE h.ended_reason IN ('criterionChanged', 'evidenceChanged') GROUP BY cohort.id
            UNION ALL SELECT cohort.id, '~changedByUser', COUNT(*) FROM cohort JOIN acceptance_criteria c ON c.plan_id = cohort.plan_id JOIN acceptance_review_history h ON h.criterion_id = c.id WHERE h.ended_reason IN ('replaced', 'reset') GROUP BY cohort.id
            UNION ALL SELECT cohort.id, CASE i.origin WHEN 'human' THEN i.kind ELSE 'automaticNote' END, COUNT(*) FROM cohort JOIN task_interventions i ON i.flow_id = cohort.id GROUP BY cohort.id, 2");
        let mut stmt = db.prepare(&sql).map_err(db_err)?;
        let rows = stmt.query_map(params_from_iter(args.iter()), |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))).map_err(db_err)?;
        for row in rows {
            let (flow, kind, n) = row.map_err(db_err)?;
            let Some(&i) = at.get(&flow) else { continue };
            let t = &mut tasks[i];
            match kind.as_str() {
                "~invalidated" => t.invalidated += n,
                "~changedByUser" => t.changed_by_user += n,
                _ => { if kind == "reviewRejection" { t.rejections += n; } *t.kinds.entry(kind).or_insert(0) += n; }
            }
        }
    }
    // Is a task accepted? A cheap count first (every criterion has a review of its current wording that says met), then the exact check
    // of the Acceptance tab for only those, so evidence changes are honoured without reading every task's evidence.
    for t in tasks.iter_mut() {
        t.reopened = t.stale_reviews > 0;
        let Some(plan) = t.plan.clone() else { continue };
        if t.criteria == 0 || t.met_now != t.criteria { continue; }
        let (attempts, agents) = steps_of(db, &t.flow)?;
        let has_facts: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM acceptance_evidence e JOIN acceptance_criteria c ON c.id = e.criterion_id WHERE c.plan_id = ?1 AND e.kind = 'automatic')", [&plan], |r| r.get(0)).map_err(db_err)?;
        let seen = if has_facts { observe(&t.department_id, &t.flow) } else { Observed::default() };
        let view = task_acceptance::view_in(db, &plan, &seen, &attempts, &agents)?;
        let list = view["criteria"].as_array().cloned().unwrap_or_default();
        if !list.is_empty() && list.iter().all(|c| c["status"] == "met") {
            t.accepted_at = list.iter().filter_map(|c| c["review"]["reviewedAt"].as_str()).max().map(str::to_owned);
        } else if list.iter().any(|c| c["review"]["stale"] == true) { t.reopened = true; }
    }
    let extended_since:Option<String>=db.query_row("SELECT value FROM app_state WHERE key='outcome_extended_since'",[],|r|r.get(0)).optional().map_err(db_err)?;
    let since_marker = match (super::task_interventions::since_in(db),extended_since) {
        (Some(a),Some(b))=>Some(a.max(b)), _=>None,
    };
    // Complete only when the journal existed when the task began AND no write of it is known to have failed since.
    // If the marks cannot be read the answer is "unknown", never "none": every history is then unverified and out of the averages.
    let gaps = super::task_interventions::gaps_in(db);
    for t in tasks.iter_mut() {
        t.unverified = gaps.is_none();
        t.lost_events = gaps.as_ref().is_some_and(|g| g.contains(&t.flow));
        t.complete_history = !t.lost_events && !t.unverified && since_marker.as_deref().is_some_and(|s| t.created_at.as_str() >= s);
    }
    Ok(Cohort { tasks, truncated, since_marker })
}

/// Departments that started tasks in the period (whatever department the answer is narrowed to), so the choice does not vanish once made.
fn departments_in(db: &Connection, since: Option<&str>) -> io::Result<Vec<Value>> {
    let mut q = db.prepare("SELECT f.department_id, d.name, COUNT(*) FROM flows f LEFT JOIN departments d ON d.id = f.department_id WHERE (?1 IS NULL OR f.created_at >= ?1) GROUP BY f.department_id ORDER BY COUNT(*) DESC, d.name LIMIT 100").map_err(db_err)?;
    let rows = q.query_map([since], |r| Ok(json!({"id": r.get::<_, String>(0)?, "name": r.get::<_, Option<String>>(1)?, "tasks": r.get::<_, i64>(2)?}))).map_err(db_err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_err)
}

fn steps_of(db: &Connection, flow: &str) -> io::Result<(HashMap<i64, i64>, HashMap<i64, String>)> {
    let mut q = db.prepare("SELECT position, attempts, agent_name FROM flow_steps WHERE flow_id = ?1").map_err(db_err)?;
    let rows = q.query_map([flow], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))).map_err(db_err)?;
    let (mut attempts, mut agents) = (HashMap::new(), HashMap::new());
    for row in rows { let (p, a, n) = row.map_err(db_err)?; attempts.insert(p, a); agents.insert(p, n); }
    Ok((attempts, agents))
}

// ---------------------------------------------------------------------------------------------------------------
// Statistics and the answer

/// n, min, median, nearest-rank p90 and max of whole seconds / milliseconds; null when there are no samples.
fn stats(mut values: Vec<i64>) -> Value {
    if values.is_empty() { return Value::Null; }
    values.sort_unstable();
    let n = values.len();
    let median = if n % 2 == 1 { values[n / 2] } else { (values[n / 2 - 1] + values[n / 2] + 1) / 2 };
    let p90 = values[((n as f64 * 0.9).ceil() as usize).clamp(1, n) - 1];
    json!({"n": n, "min": values[0], "median": median, "p90": p90, "max": values[n - 1]})
}

fn kinds_json(kinds: &HashMap<String, i64>, which: &[&str]) -> Value {
    Value::Object(which.iter().map(|k| ((*k).to_owned(), json!(kinds.get(*k).copied().unwrap_or(0)))).collect::<Map<_, _>>())
}
fn counted_kinds(kinds: &HashMap<String, i64>) -> Value {
    let all: Vec<&str> = COUNTED.iter().chain(ALSO_COUNTED.iter()).copied().collect();
    kinds_json(kinds, &all)
}

/// Provider usage is kept in its original counting convention. In particular, cached input may
/// already be included in input; adding the two would double count it for some providers.
fn attempt_usage(db: &Connection, q: &Query, tasks: &[Task]) -> io::Result<Vec<Value>> {
    let (cte, args) = cohort_cte(q);
    let allowed: std::collections::HashSet<&str> = tasks.iter().map(|t| t.flow.as_str()).collect();
    let sql = format!("WITH {cte} SELECT h.flow_id, h.provider, h.runtime, h.reported_model, h.input_counts,
      COUNT(*), COUNT(h.elapsed_ms), SUM(h.elapsed_ms), COUNT(h.input_tokens), SUM(h.input_tokens),
      COUNT(h.output_tokens), SUM(h.output_tokens), COUNT(h.cache_read), SUM(h.cache_read),
      COUNT(h.cache_write), SUM(h.cache_write), SUM(COALESCE(h.derived,0)),
      SUM(CASE WHEN h.limit_kind='quota' THEN 1 ELSE 0 END), SUM(CASE WHEN h.limit_kind='rate' THEN 1 ELSE 0 END)
      FROM cohort JOIN flow_attempt_history h ON h.flow_id=cohort.id
      GROUP BY h.flow_id,h.provider,h.runtime,h.reported_model,h.input_counts");
    let mut stmt=db.prepare(&sql).map_err(db_err)?;
    let rows=stmt.query_map(params_from_iter(args.iter()), |r| Ok((r.get::<_,String>(0)?,
        (r.get::<_,Option<String>>(1)?,r.get::<_,Option<String>>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,Option<String>>(4)?),
        (5..19).map(|i| r.get::<_,Option<i64>>(i)).collect::<rusqlite::Result<Vec<_>>>()?))).map_err(db_err)?;
    type Key=(Option<String>,Option<String>,Option<String>,Option<String>);
    let mut groups: HashMap<Key,Vec<Option<i64>>> = HashMap::new();
    for row in rows {
        let (flow,key,values)=row.map_err(db_err)?;
        if !allowed.contains(flow.as_str()) { continue; }
        let acc=groups.entry(key).or_insert_with(|| vec![None;14]);
        for (a,v) in acc.iter_mut().zip(values) { if let Some(n)=v { *a=Some(a.unwrap_or(0)+n); } }
    }
    let mut out:Vec<Value>=groups.into_iter().map(|((provider,runtime,model,input_counts),v)| json!({
        "provider":provider,"runtime":runtime,"model":model,"inputCounts":input_counts,
        "attempts":v[0],"timed":v[1],"elapsedMs":v[2],
        "input":{"samples":v[3],"tokens":v[4]},"output":{"samples":v[5],"tokens":v[6]},
        "cacheRead":{"samples":v[7],"tokens":v[8]},"cacheWrite":{"samples":v[9],"tokens":v[10]},"derived":v[11],"quotaSignals":v[12],"rateSignals":v[13]
    })).collect();
    out.sort_by(|a,b| a["provider"].as_str().cmp(&b["provider"].as_str()).then_with(|| a["model"].as_str().cmp(&b["model"].as_str())));
    Ok(out)
}

/// Comparisons are opt-in. Only closed tasks with a complete attempt journal and exactly one
/// provider can be attributed to a provider. Group labels describe comparable work, not quality.
fn comparisons(tasks: &[Task]) -> Value {
    let mut groups: std::collections::BTreeMap<String, Vec<&Task>>=Default::default();
    for t in tasks { if let Some(label)=&t.comparison_group { groups.entry(label.to_lowercase()).or_default().push(t); } }
    let total=groups.len();
    let groups:Vec<Value>=groups.into_iter().take(50).map(|(label, members)| {
        let mut providers:std::collections::BTreeMap<String,Vec<&Task>>=Default::default();
        for t in &members {
            if t.closed() && t.attempts>0 && t.recorded_attempts==t.attempts && t.attempt_providers.len()==1 {
                providers.entry(t.attempt_providers[0].clone()).or_default().push(t);
            }
        }
        let included:usize=providers.values().map(Vec::len).sum();
        let rows:Vec<Value>=providers.into_iter().map(|(provider,ts)| {
            let accepted=ts.iter().filter(|t|t.accepted()).count();
            json!({"provider":provider,"tasks":ts.len(),"withCriteria":ts.iter().filter(|t|t.with_criteria()).count(),
              "accepted":accepted,"acceptanceSeconds":stats(ts.iter().filter_map(|t|t.elapsed()).collect()),
              "retries":ts.iter().map(|t|t.retry_steps).sum::<i64>(),
              "interventionTasks":ts.iter().filter(|t|t.complete_history).count(),
              "interventions":ts.iter().filter(|t|t.complete_history).map(|t|t.total()).sum::<i64>()})
        }).collect();
        json!({"label":label,"tasks":members.len(),"excluded":members.len()-included,"providers":rows})
    }).collect();
    json!({"groups":groups,"totalGroups":total,"ungrouped":tasks.iter().filter(|t|t.comparison_group.is_none()).count()})
}

pub(super) fn outcomes_in(db: &Connection, q: &Query, observe: &mut dyn FnMut(&str, &str) -> Observed) -> io::Result<Value> {
    let c = load(db, q, observe)?;
    let tasks = &c.tasks;
    let accepted: Vec<&Task> = tasks.iter().filter(|t| t.accepted()).collect();
    let with_criteria = tasks.iter().filter(|t| t.with_criteria()).count();
    let awaiting: Vec<&Task> = tasks.iter().filter(|t| t.with_criteria() && !t.accepted()).collect();
    let elapsed: Vec<i64> = accepted.iter().filter_map(|t| t.elapsed()).collect();
    let lag: Vec<i64> = accepted.iter().filter_map(|t| t.review_lag()).collect();
    let agent: Vec<i64> = accepted.iter().filter(|t| t.agent_complete()).map(|t| t.agent_ms).collect();
    let mut first = (0, 0, 0);
    for t in &accepted { match t.first_review() { Some("first") => first.0 += 1, Some("afterRejection") => first.1 += 1, Some("afterRevalidation") => first.2 += 1, _ => {} } }

    let closed: Vec<&Task> = tasks.iter().filter(|t| t.closed()).collect();
    let counted: Vec<&&Task> = closed.iter().filter(|t| t.complete_history).collect();
    let mut by_kind: HashMap<String, i64> = HashMap::new();
    let mut excluded: HashMap<String, i64> = HashMap::new();
    let (mut wait_total, mut wait_tasks) = (0i64, 0usize);
    for t in &counted {
        for (k, n) in &t.kinds {
            if counts(k) { *by_kind.entry(k.clone()).or_insert(0) += n; }
            else if k == "commandWaitMs" { wait_total += n; if *n > 0 { wait_tasks += 1; } }
            else { *excluded.entry(k.clone()).or_insert(0) += n; }
        }
    }
    let per_task: Vec<i64> = counted.iter().map(|t| t.total()).collect();
    let total: i64 = per_task.iter().sum();
    let perf = if per_task.is_empty() { Value::Null } else {
        let mut s = per_task.clone(); s.sort_unstable();
        let median = if s.len() % 2 == 1 { s[s.len() / 2] as f64 } else { (s[s.len() / 2 - 1] + s[s.len() / 2]) as f64 / 2.0 };
        json!({"mean": total as f64 / per_task.len() as f64, "median": median, "max": s[s.len() - 1], "withNone": per_task.iter().filter(|n| **n == 0).count()})
    };

    let mut providers: HashMap<String, (i64, i64, i64)> = HashMap::new();
    let mut multi = 0;
    for t in tasks {
        if t.providers.len() > 1 { multi += 1; }
        for (p, steps) in &t.providers { let e = providers.entry(p.clone()).or_insert((0, 0, 0)); e.0 += 1; if t.accepted() { e.1 += 1; } e.2 += steps; }
    }
    let mut providers: Vec<Value> = providers.into_iter().map(|(p, (n, acc, steps))| json!({"provider": p, "tasks": n, "accepted": acc, "steps": steps})).collect();
    providers.sort_by(|a, b| b["tasks"].as_i64().cmp(&a["tasks"].as_i64()).then_with(|| a["provider"].as_str().cmp(&b["provider"].as_str())));

    Ok(json!({
        "since": q.since.as_deref().map(iso), "department": q.department, "limit": MAX_TASKS, "truncated": c.truncated,
        "tasks": {"started": tasks.len(), "withCriteria": with_criteria, "withoutCriteria": tasks.len() - with_criteria, "accepted": accepted.len(),
            "awaiting": awaiting.len(), "awaitingFinished": awaiting.iter().filter(|t| t.closed()).count(), "reopened": tasks.iter().filter(|t| t.reopened && !t.accepted()).count(), "closed": closed.len()},
        "acceptance": {
            "elapsedSeconds": stats(elapsed.clone()), "reviewLagSeconds": stats(lag.clone()), "agentMs": stats(agent.clone()),
            "excluded": {"withoutCriteria": tasks.len() - with_criteria, "awaiting": awaiting.len(), "inconsistentDates": accepted.len() - elapsed.len()},
            "acceptedBeforeFlowEnd": accepted.iter().filter(|t| t.finished_at.is_some() && t.review_lag().is_none()).count(),
            "agentTimeMissing": accepted.len() - agent.len()},
        "firstReview": {"accepted": accepted.len(), "first": first.0, "afterRejection": first.1, "afterRevalidation": first.2, "experimental": true},
        "interventions": {"since": c.since_marker.as_deref().map(iso), "closedTasks": closed.len(), "counted": counted.len(), "partialHistory": closed.len() - counted.len(), "lostEvents": closed.iter().filter(|t| t.lost_events).count(), "unverified": closed.iter().filter(|t| t.unverified).count(),
            "stillOpen": tasks.len() - closed.len(), "total": total, "perTask": perf, "byKind": counted_kinds(&by_kind), "excluded": kinds_json(&excluded, &["commandAutomatic", "commandExpired", "deliveryQuery", "automaticNote"]),
            "commandWait": {"tasks": wait_tasks, "ms": wait_total}},
        "providers": providers, "multiProvider": multi, "departments": departments_in(db, q.since.as_deref())?,
        "attemptHistory": {"expected":tasks.iter().map(|t|t.attempts).sum::<i64>(),
            "recorded":tasks.iter().map(|t|t.recorded_attempts).sum::<i64>(),
            "retries":tasks.iter().map(|t|t.retry_steps).sum::<i64>(),
            "tasksRetried":tasks.iter().filter(|t|t.retry_steps>0).count(),
            "usage":attempt_usage(db,q,tasks)?},
        "planApprovalWaitSeconds":stats(tasks.iter().filter_map(|t|t.plan_wait_seconds).collect()),
        "fileApprovalWait": {"tasks":tasks.iter().filter(|t|t.file_wait_ms.is_some()).count(),"ms":tasks.iter().filter_map(|t|t.file_wait_ms).sum::<i64>()},
        "comparisons": comparisons(tasks),
    }))
}

/// The task list behind an indicator, `filter` being one of: accepted (slowest first), awaiting (oldest first), withoutCriteria,
/// interventions (most first, complete history only), partial (tasks whose history is incomplete), all.
pub(super) fn tasks_in(db: &Connection, q: &Query, filter: &str, offset: usize, limit: usize, observe: &mut dyn FnMut(&str, &str) -> Observed) -> io::Result<Value> {
    let c = load(db, q, observe)?;
    let mut list: Vec<&Task> = c.tasks.iter().filter(|t| match filter {
        "accepted" => t.accepted(),
        "awaiting" => t.with_criteria() && !t.accepted(),
        "retried" => t.retry_steps > 0,
        "withoutCriteria" => !t.with_criteria(),
        "interventions" => t.closed() && t.complete_history && t.total() > 0,
        "partial" => t.closed() && !t.complete_history,
        _ => true,
    }).collect();
    match filter {
        "accepted" => list.sort_by(|a, b| b.elapsed().cmp(&a.elapsed()).then_with(|| b.created_at.cmp(&a.created_at))),
        "awaiting" => list.sort_by(|a, b| a.created_at.cmp(&b.created_at)),
        "interventions" => list.sort_by(|a, b| b.total().cmp(&a.total()).then_with(|| b.created_at.cmp(&a.created_at))),
        _ => {}
    }
    let total = list.len();
    let limit = limit.clamp(1, MAX_PAGE);
    let items: Vec<Value> = list.into_iter().skip(offset).take(limit).map(|t| json!({
        "id": t.plan.clone().unwrap_or_else(|| t.flow.clone()), "flowId": t.flow, "departmentId": t.department_id, "departmentName": t.department_name,
        "title": t.title, "status": t.status, "createdAt": iso(&t.created_at), "finishedAt": t.finished_at.as_deref().map(iso), "acceptedAt": t.accepted_at.as_deref().map(iso),
        "criteria": t.criteria, "reopened": t.reopened && !t.accepted(),
        "elapsedSeconds": t.elapsed(), "reviewLagSeconds": t.review_lag(), "agentMs": if t.agent_complete() { json!(t.agent_ms) } else { Value::Null },
        "steps": {"ran": t.steps_ran, "timed": t.steps_timed},
        "attempts": {"total":t.attempts,"retries":t.retry_steps,"recorded":t.recorded_attempts},
        "planApprovalWaitSeconds":t.plan_wait_seconds,
        "fileApprovalWaitMs":t.file_wait_ms,"comparisonGroup":t.comparison_group,
        "providers": t.providers.iter().map(|(p, n)| json!({"provider": p, "steps": n})).collect::<Vec<_>>(),
        "interventions": {"total": t.total(), "byKind": counted_kinds(&t.kinds), "complete": t.complete_history, "coverage": t.coverage()},
        "firstReview": t.first_review(),
    })).collect();
    Ok(json!({"items": items, "total": total, "offset": offset, "limit": limit, "hasMore": offset + items.len() < total, "truncated": c.truncated, "filter": filter}))
}

/// The filters `tasks_in` understands; anything else from outside is read as "all".
const FILTERS: [&str; 7] = ["retried", "all", "accepted", "awaiting", "withoutCriteria", "interventions", "partial"];
/// The period and department as they arrive from the UI or the local web API (a trust boundary): at most ten years, a bounded department id.
fn query_from(days: Option<i64>, department: Option<String>) -> Query {
    Query { since: since_for(days.map(|d| d.min(3650)), now()), department: department.map(|d| d.trim().to_owned()).filter(|d| !d.is_empty() && d.chars().count() <= 100) }
}
pub(super) fn outcomes(days: Option<i64>, department: Option<String>) -> io::Result<Value> {
    let db = super::chat_storage::open()?;
    outcomes_in(&db, &query_from(days, department), &mut |d, f| task_acceptance::observed(d, f))
}
pub(super) fn tasks(days: Option<i64>, department: Option<String>, filter: &str, offset: usize, limit: usize) -> io::Result<Value> {
    let db = super::chat_storage::open()?;
    let filter = if FILTERS.contains(&filter) { filter } else { "all" };
    tasks_in(&db, &query_from(days, department), filter, offset.min(MAX_TASKS as usize), limit, &mut |d, f| task_acceptance::observed(d, f))
}
/// An optional user-chosen label for comparable tasks. Empty removes it. Never inferred from prompts.
pub(super) fn set_group(flow: &str, label: Option<&str>) -> io::Result<()> {
    let label=label.map(str::trim).filter(|s|!s.is_empty());
    if flow.is_empty() || flow.len()>100 || label.is_some_and(|s|s.chars().count()>64 || s.chars().any(char::is_control)) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput,"dashboard.invalidGroup"));
    }
    let db=super::chat_storage::open()?;
    let exists:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM flows WHERE id=?1)",[flow],|r|r.get(0)).map_err(db_err)?;
    if !exists { return Err(io::Error::new(io::ErrorKind::NotFound,"dashboard.taskNotFound")); }
    match label {
        Some(label)=>{db.execute("INSERT INTO task_outcome_groups(flow_id,label) VALUES(?1,?2) ON CONFLICT(flow_id) DO UPDATE SET label=excluded.label",rusqlite::params![flow,label]).map_err(db_err)?;}
        None=>{db.execute("DELETE FROM task_outcome_groups WHERE flow_id=?1",[flow]).map_err(db_err)?;}
    }
    Ok(())
}
fn now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) }

#[cfg(test)]
mod tests {
    use super::*;

    // ---- Fixtures on the real schema (the same one the app creates) ----
    fn db() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        db.execute_batch("INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES('c','default','general',NULL,'c');
            UPDATE app_state SET value='2026-01-01 00:00:00' WHERE key IN ('task_interventions_since','outcome_extended_since');").unwrap();
        db
    }
    fn nothing(_: &str, _: &str) -> Observed { Observed::default() }
    fn all() -> Query { Query::default() }
    fn summary(db: &Connection) -> Value { outcomes_in(db, &all(), &mut nothing).unwrap() }

    /// A task: plan with `criteria` texts and its flow, started at `created`.
    fn task(db: &Connection, id: &str, created: &str, status: &str, criteria: &[&str]) -> Vec<String> {
        db.execute("INSERT INTO plans(id,department_id,conversation_id,status,request,goal,mode,language,flow_id) VALUES(?1,'default','c','running','req','meta ' || ?1,'live','es',?1)", [id]).unwrap();
        db.execute("INSERT INTO flows(id,department_id,conversation_id,mode,language,request,status,plan_id,created_at,updated_at,finished_at) VALUES(?1,'default','c','live','es','req',?2,?1,?3,?3,CASE WHEN ?2='done' THEN ?3 END)", rusqlite::params![id, status, created]).unwrap();
        criteria.iter().enumerate().map(|(i, text)| {
            let cid = format!("{id}-c{i}");
            db.execute("INSERT INTO acceptance_criteria(id,plan_id,position,text) VALUES(?1,?2,?3,?4)", rusqlite::params![cid, id, i as i64 + 1, text]).unwrap();
            cid
        }).collect()
    }
    fn finish(db: &Connection, id: &str, at: &str) { db.execute("UPDATE flows SET finished_at=?2, status='done' WHERE id=?1", [id, at]).unwrap(); }
    fn step(db: &Connection, flow: &str, pos: i64, provider: &str, ms: Option<i64>) {
        let run = ms.map(|m| format!(r#"{{"provider":"{provider}","ok":true,"elapsedMs":{m}}}"#));
        db.execute("INSERT INTO flow_steps(flow_id,position,agent_id,agent_name,provider,status,run,attempts) VALUES(?1,?2,'a','A',?3,'done',?4,1)", rusqlite::params![flow, pos, provider, run]).unwrap();
    }
    /// A human verdict on a criterion, stored the way `review_in` stores it.
    fn review(db: &Connection, criterion: &str, verdict: &str, at: &str) {
        let version: i64 = db.query_row("SELECT version FROM acceptance_criteria WHERE id=?1", [criterion], |r| r.get(0)).unwrap();
        db.execute("INSERT OR REPLACE INTO acceptance_reviews(criterion_id,verdict,criterion_version,evidence_fingerprint,reviewed_at) VALUES(?1,?2,?3,?4,?5)", rusqlite::params![criterion, verdict, version, fingerprint(db, criterion), at]).unwrap();
    }
    /// The fingerprint the engine would compute now (so the stored review reads as valid).
    fn fingerprint(db: &Connection, criterion: &str) -> String {
        let plan: String = db.query_row("SELECT plan_id FROM acceptance_criteria WHERE id=?1", [criterion], |r| r.get(0)).unwrap();
        task_acceptance::fingerprint_in(db, &plan, criterion, &Observed::default()).unwrap()
    }
    fn history(db: &Connection, criterion: &str, verdict: &str, reason: &str, at: &str) {
        db.execute("INSERT INTO acceptance_review_history(criterion_id,verdict,criterion_version,reviewed_at,ended_at,ended_reason) VALUES(?1,?2,1,?3,?3,?4)", rusqlite::params![criterion, verdict, at, reason]).unwrap();
    }
    fn n(v: &Value) -> i64 { v.as_i64().unwrap() }

    #[test]
    fn attempts_survive_retry_and_usage_keeps_coverage_and_cache_semantics() {
        let mut db=db();
        task(&db,"history","2026-03-01 10:00:00","done",&[]);
        db.execute("INSERT INTO flow_steps(flow_id,position,agent_id,agent_name,provider,status,attempts) VALUES('history',1,'a','A','codex','pending',0)",[]).unwrap();
        super::super::flow_store::step_started_in(&db,"history",1,&json!({})).unwrap();
        super::super::flow_store::step_run_in(&db,"history",1,r#"{"provider":"codex","reportedModel":"m","elapsedMs":100,"limitKind":"rate","usage":{"input":20,"output":3,"cacheRead":10,"inputCounts":"includesCache"}}"#).unwrap();
        super::super::flow_store::step_failed_in(&db,"history",1,"failed").unwrap();
        super::super::flow_store::step_started_in(&db,"history",1,&json!({})).unwrap();
        super::super::flow_store::step_run_in(&db,"history",1,r#"{"provider":"codex","reportedModel":"m","elapsedMs":200,"usage":{"input":30,"output":4,"inputCounts":"includesCache"}}"#).unwrap();
        super::super::flow_store::step_done_in(&mut db,"history",1,"done",None).unwrap();
        let s=summary(&db);
        assert_eq!(s["attemptHistory"]["expected"],2);
        assert_eq!(s["attemptHistory"]["recorded"],2);
        assert_eq!(s["attemptHistory"]["retries"],1);
        let u=&s["attemptHistory"]["usage"][0];
        assert_eq!(u["elapsedMs"],300); assert_eq!(u["input"]["tokens"],50);
        assert_eq!(u["cacheRead"]["samples"],1); assert_eq!(u["inputCounts"],"includesCache");
        assert_eq!(u["rateSignals"],1);
        let states:Vec<String>=db.prepare("SELECT outcome FROM flow_attempt_history WHERE flow_id='history' ORDER BY attempt").unwrap()
            .query_map([],|r|r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(states,vec!["failed","done"]);
    }

    #[test]
    fn comparison_excludes_legacy_and_mixed_provider_tasks() {
        let db=db();
        task(&db,"legacy","2026-03-01 10:00:00","done",&[]);
        step(&db,"legacy",1,"claude",Some(10));
        db.execute("INSERT INTO task_outcome_groups(flow_id,label) VALUES('legacy','Fix tests')",[]).unwrap();
        let s=summary(&db);
        assert_eq!(s["attemptHistory"]["expected"],1);
        assert_eq!(s["attemptHistory"]["recorded"],0);
        assert_eq!(s["comparisons"]["groups"][0]["excluded"],1);
        assert_eq!(s["comparisons"]["groups"][0]["providers"].as_array().unwrap().len(),0);
    }

    #[test]
    fn comparison_keeps_single_provider_tasks_and_excludes_mixed_attempts() {
        let db=db();
        for id in ["single","mixed"] {
            task(&db,id,"2026-03-01 10:00:00","done",&[]);
            db.execute("INSERT INTO task_outcome_groups(flow_id,label) VALUES(?1,'Fix tests')",[id]).unwrap();
            db.execute("INSERT INTO flow_steps(flow_id,position,agent_id,agent_name,provider,status,attempts) VALUES(?1,1,'a','A','claude','done',2)",[id]).unwrap();
            for attempt in 1..=2 {
                let provider=if id=="mixed" && attempt==2 {"codex"} else {"claude"};
                db.execute("INSERT INTO flow_attempt_history(flow_id,position,attempt,provider,outcome) VALUES(?1,1,?2,?3,'done')",rusqlite::params![id,attempt,provider]).unwrap();
            }
        }
        super::super::attempt_history::file_decision(&db,"single","file-1",true,1200,Some(1));
        let s=summary(&db);
        assert_eq!(s["comparisons"]["groups"][0]["excluded"],1);
        assert_eq!(s["comparisons"]["groups"][0]["providers"][0]["tasks"],1);
        assert_eq!(s["fileApprovalWait"]["ms"],1200);
        assert_eq!(s["interventions"]["byKind"]["fileApproval"],1);
    }

    #[test]
    fn malformed_run_details_do_not_break_step_state_changes() {
        let db=db();
        task(&db,"bad","2026-03-01 10:00:00","running",&[]);
        db.execute("INSERT INTO flow_steps(flow_id,position,agent_id,agent_name,provider,status,attempts) VALUES('bad',1,'a','A','codex','pending',0)",[]).unwrap();
        super::super::flow_store::step_started_in(&db,"bad",1,&json!({})).unwrap();
        super::super::flow_store::step_run_in(&db,"bad",1,"invalid json").unwrap();
        super::super::flow_store::step_failed_in(&db,"bad",1,"error").unwrap();
        let outcome:String=db.query_row("SELECT outcome FROM flow_attempt_history WHERE flow_id='bad'",[],|r|r.get(0)).unwrap();
        assert_eq!(outcome,"failed");
    }

    // ---- Time to acceptance ----

    #[test]
    fn a_task_with_several_criteria_is_one_sample_that_ends_at_its_last_valid_verdict() {
        let db = db();
        let c = task(&db, "t1", "2026-03-01 10:00:00", "done", &["a", "b", "c"]);
        review(&db, &c[0], "met", "2026-03-01 10:30:00");
        review(&db, &c[1], "met", "2026-03-01 12:00:00");
        review(&db, &c[2], "met", "2026-03-01 11:00:00");
        finish(&db, "t1", "2026-03-01 10:20:00");
        let s = summary(&db);
        assert_eq!((n(&s["tasks"]["accepted"]), n(&s["acceptance"]["elapsedSeconds"]["n"])), (1, 1), "one task, one sample, not three");
        assert_eq!(n(&s["acceptance"]["elapsedSeconds"]["median"]), 2 * 3600, "it ends at the LATEST of the verdicts: the task was accepted when the last criterion was");
        assert_eq!(n(&s["acceptance"]["reviewLagSeconds"]["median"]), 100 * 60, "from the end of the flow to the acceptance");
    }

    #[test]
    fn a_task_without_criteria_or_with_one_still_pending_has_no_verifiable_acceptance_and_is_counted() {
        let db = db();
        task(&db, "none", "2026-03-01 10:00:00", "done", &[]);
        let c = task(&db, "half", "2026-03-01 10:00:00", "done", &["a", "b"]);
        review(&db, &c[0], "met", "2026-03-01 11:00:00");
        let c = task(&db, "ok", "2026-03-01 10:00:00", "done", &["a"]);
        review(&db, &c[0], "met", "2026-03-01 10:10:00");
        let s = summary(&db);
        assert_eq!((n(&s["tasks"]["started"]), n(&s["tasks"]["accepted"]), n(&s["tasks"]["awaiting"]), n(&s["tasks"]["withoutCriteria"])), (3, 1, 1, 1));
        assert_eq!((n(&s["acceptance"]["excluded"]["withoutCriteria"]), n(&s["acceptance"]["excluded"]["awaiting"])), (1, 1), "the exclusions are shown, not dropped from the denominator");
        assert_eq!(n(&s["acceptance"]["elapsedSeconds"]["median"]), 600, "only the accepted task is timed");
        // Nothing accepted at all: unknown, not zero.
        let none = outcomes_in(&self::db(), &all(), &mut nothing).unwrap();
        assert!(none["acceptance"]["elapsedSeconds"].is_null() && none["interventions"]["perTask"].is_null(), "no samples means null, never 0");
    }

    #[test]
    fn a_criterion_reworded_after_its_acceptance_reopens_the_task() {
        let db = db();
        let c = task(&db, "t", "2026-03-01 10:00:00", "done", &["a", "b"]);
        review(&db, &c[0], "met", "2026-03-01 10:10:00");
        review(&db, &c[1], "met", "2026-03-01 10:20:00");
        assert_eq!(n(&summary(&db)["tasks"]["accepted"]), 1);
        db.execute("UPDATE acceptance_criteria SET text='b mejor', version=2 WHERE id=?1", [&c[1]]).unwrap();
        let s = summary(&db);
        assert_eq!((n(&s["tasks"]["accepted"]), n(&s["tasks"]["awaiting"]), n(&s["tasks"]["reopened"])), (0, 1, 1), "the old verdict judged other words: the task is awaiting again, and it says it was reopened");
        assert!(s["acceptance"]["elapsedSeconds"].is_null());
    }

    #[test]
    fn evidence_invalidated_by_a_retry_reopens_the_task_without_counting_as_a_rejection() {
        let db = db();
        let c = task(&db, "t", "2026-03-01 10:00:00", "done", &["a"]);
        step(&db, "t", 1, "claude", Some(1000));
        db.execute("INSERT INTO acceptance_evidence(id,criterion_id,flow_id,step,attempt,criterion_version,kind,claim) VALUES('e',?1,'t',1,1,1,'agentClaim','met')", [&c[0]]).unwrap();
        review(&db, &c[0], "met", "2026-03-01 10:30:00");
        assert_eq!(n(&summary(&db)["tasks"]["accepted"]), 1, "the review matches the evidence the user saw");
        db.execute("UPDATE flow_steps SET attempts=2 WHERE flow_id='t'", []).unwrap();
        let s = summary(&db);
        assert_eq!((n(&s["tasks"]["accepted"]), n(&s["tasks"]["reopened"])), (0, 1), "a retry discards the old claim: the review is stale");
        assert_eq!(n(&s["interventions"]["byKind"]["reviewRejection"]), 0, "an invalidation is not a human rejection");
    }

    #[test]
    fn a_rejection_followed_by_an_acceptance_times_the_acceptance_and_counts_the_rejection() {
        let db = db();
        let c = task(&db, "t", "2026-03-01 10:00:00", "done", &["a"]);
        history(&db, &c[0], "notMet", "replaced", "2026-03-01 10:30:00");
        review(&db, &c[0], "met", "2026-03-01 14:00:00");
        let s = summary(&db);
        assert_eq!(n(&s["acceptance"]["elapsedSeconds"]["median"]), 4 * 3600, "the time runs to the accepting verdict, after the rework");
        assert_eq!((n(&s["firstReview"]["afterRejection"]), n(&s["firstReview"]["first"])), (1, 0));
        let list = tasks_in(&db, &all(), "accepted", 0, 10, &mut nothing).unwrap();
        assert_eq!(n(&list["items"][0]["interventions"]["byKind"]["reviewRejection"]), 1);
    }

    #[test]
    fn a_file_undone_after_the_acceptance_reopens_the_task_using_the_engines_own_check() {
        let db = db();
        let c = task(&db, "t", "2026-03-01 10:00:00", "done", &["a"]);
        db.execute("INSERT INTO acceptance_evidence(id,criterion_id,flow_id,step,attempt,criterion_version,kind,claim) VALUES('claim',?1,'t',1,1,1,'agentClaim','met')", [&c[0]]).unwrap();
        db.execute("INSERT INTO acceptance_evidence(id,criterion_id,flow_id,step,attempt,criterion_version,kind,claim_id,ref_type,ref_id,subject) VALUES('fact',?1,'t',1,1,1,'automatic','claim','file','e1','out.md')", [&c[0]]).unwrap();
        step(&db, "t", 1, "claude", Some(10));
        let file = |undone: bool| Observed { files: vec![task_acceptance::ObservedFile { entry_id: "e1".into(), step: Some(1), path: "out.md".into(), kind: "created".into(), undone }], commands: vec![] };
        let fp = task_acceptance::fingerprint_in(&db, "t", &c[0], &file(false)).unwrap();
        db.execute("INSERT INTO acceptance_reviews(criterion_id,verdict,criterion_version,evidence_fingerprint,reviewed_at) VALUES(?1,'met',1,?2,'2026-03-01 10:30:00')", rusqlite::params![c[0], fp]).unwrap();
        let mut seen = 0;
        let kept = outcomes_in(&db, &all(), &mut |_, _| { seen += 1; file(false) }).unwrap();
        assert_eq!((n(&kept["tasks"]["accepted"]), seen), (1, 1), "evidence is read only for a task whose criteria were all met and have linked facts");
        let undone = outcomes_in(&db, &all(), &mut |_, _| file(true)).unwrap();
        assert_eq!((n(&undone["tasks"]["accepted"]), n(&undone["tasks"]["reopened"])), (0, 1), "undoing the file after the verdict makes the old verdict stale");
    }

    // ---- First review ----

    #[test]
    fn first_review_separates_a_clean_acceptance_a_human_rejection_and_a_technical_revalidation() {
        let db = db();
        let c = task(&db, "clean", "2026-03-01 10:00:00", "done", &["a"]);
        review(&db, &c[0], "met", "2026-03-01 10:10:00");
        let c = task(&db, "rejected", "2026-03-01 10:00:00", "done", &["a"]);
        history(&db, &c[0], "notMet", "replaced", "2026-03-01 10:10:00");
        review(&db, &c[0], "met", "2026-03-01 10:20:00");
        let c = task(&db, "technical", "2026-03-01 10:00:00", "done", &["a"]);
        history(&db, &c[0], "met", "evidenceChanged", "2026-03-01 10:10:00");
        review(&db, &c[0], "met", "2026-03-01 10:20:00");
        let c = task(&db, "reset", "2026-03-01 10:00:00", "done", &["a"]);
        history(&db, &c[0], "met", "reset", "2026-03-01 10:10:00");
        review(&db, &c[0], "met", "2026-03-01 10:20:00");
        task(&db, "never", "2026-03-01 10:00:00", "done", &["a"]);
        let f = summary(&db)["firstReview"].clone();
        assert_eq!((n(&f["accepted"]), n(&f["first"]), n(&f["afterRejection"]), n(&f["afterRevalidation"])), (4, 1, 1, 2), "an invalidated or reset verdict is neither a success nor a failure of the agent; a task never reviewed is not in it");
        assert_eq!(f["experimental"], true);
    }

    // ---- Human interventions ----

    fn audit(db: &Connection, id: &str, flow: &str, source: &str, decision: Option<&str>, wait: Option<i64>) {
        db.execute("INSERT INTO command_audit(id,department_id,flow_id,source,decision,status,wait_ms) VALUES(?1,'default',?2,?3,?4,'closed',?5)", rusqlite::params![id, flow, source, decision, wait]).unwrap();
    }

    #[test]
    fn a_human_decision_counts_and_an_automatic_action_a_query_or_an_expired_request_does_not() {
        let db = db();
        task(&db, "t", "2026-03-01 10:00:00", "done", &[]);
        audit(&db, "a1", "t", "human", Some("approved"), Some(4000));
        audit(&db, "a2", "t", "human", Some("rejected"), Some(1000));
        audit(&db, "a3", "t", "automatic", None, None);
        audit(&db, "a4", "t", "human", Some("expired"), Some(60000));
        audit(&db, "a5", "t", "human", None, None);
        db.execute("INSERT INTO task_delivery_events(id,flow_id,action,phase,status) VALUES('d1','t','refresh','review','done'),('d2','t','publish','done','done'),('d3','t','cleanup','done','failed')", []).unwrap();
        let r = |kind: &str, origin: &str| { super::super::task_interventions::record_in(&db, "t", kind, origin, None, None, None); };
        r("steering", "human"); r("steering", "human"); r("retry", "human"); r("steering", "automatic");
        let s = summary(&db);
        let i = &s["interventions"];
        assert_eq!(n(&i["total"]), 1 + 1 + 2 + 2 + 1, "approval, rejection, two delivery actions, two indications, one retry");
        assert_eq!((n(&i["byKind"]["commandApproval"]), n(&i["byKind"]["commandRejection"]), n(&i["byKind"]["deliveryAction"]), n(&i["byKind"]["steering"]), n(&i["byKind"]["retry"])), (1, 1, 2, 2, 1));
        assert_eq!((n(&i["excluded"]["commandAutomatic"]), n(&i["excluded"]["commandExpired"]), n(&i["excluded"]["deliveryQuery"]), n(&i["excluded"]["automaticNote"])), (1, 1, 1, 1), "what is left out is shown, so the total can be checked");
        assert_eq!((n(&i["commandWait"]["ms"]), n(&i["commandWait"]["tasks"])), (5000, 1), "only answered requests have a wait; the unanswered one adds none");
    }

    #[test]
    fn a_task_with_nothing_to_count_is_zero_and_an_unfinished_or_old_one_is_not_averaged() {
        let db = db();
        task(&db, "quiet", "2026-03-01 10:00:00", "done", &[]);
        task(&db, "busy", "2026-03-02 10:00:00", "done", &[]);
        audit(&db, "a1", "busy", "human", Some("approved"), Some(1));
        audit(&db, "a2", "busy", "human", Some("approved"), Some(1));
        task(&db, "running", "2026-03-03 10:00:00", "running", &[]);
        audit(&db, "a3", "running", "human", Some("approved"), Some(1));
        task(&db, "old", "2025-06-01 10:00:00", "done", &[]);
        audit(&db, "a4", "old", "human", Some("approved"), Some(1));
        let i = summary(&db)["interventions"].clone();
        assert_eq!((n(&i["closedTasks"]), n(&i["counted"]), n(&i["partialHistory"]), n(&i["stillOpen"])), (3, 2, 1, 1));
        assert_eq!((n(&i["total"]), n(&i["perTask"]["withNone"]), n(&i["perTask"]["max"])), (2, 1, 2), "a quiet task is a real zero, the busy one two; the running one and the old one are left out of the average");
        assert_eq!(i["perTask"]["mean"].as_f64(), Some(1.0));
        // The partial task is still listed, as a lower bound.
        let list = tasks_in(&db, &all(), "partial", 0, 10, &mut nothing).unwrap();
        assert_eq!((n(&list["total"]), list["items"][0]["interventions"]["complete"].as_bool(), n(&list["items"][0]["interventions"]["total"])), (1, Some(false), 1));
    }

    #[test]
    fn a_database_without_the_journal_start_marks_every_history_incomplete() {
        let db = db();
        db.execute("DELETE FROM app_state WHERE key='task_interventions_since'", []).unwrap();
        task(&db, "t", "2026-03-01 10:00:00", "done", &[]);
        let i = summary(&db)["interventions"].clone();
        assert_eq!((n(&i["counted"]), n(&i["partialHistory"])), (0, 1));
        assert!(i["perTask"].is_null() && i["since"].is_null());
    }

    #[test]
    fn a_lost_journal_write_makes_the_task_partial_unknown_and_out_of_the_averages_never_zero() {
        let db = db();
        task(&db, "ok", "2026-03-01 10:00:00", "done", &[]);
        task(&db, "lost", "2026-03-02 10:00:00", "done", &[]);
        audit(&db, "a1", "ok", "human", Some("approved"), Some(1));
        db.execute_batch("CREATE TRIGGER no_journal BEFORE INSERT ON task_interventions BEGIN SELECT RAISE(ABORT, 'disk full'); END;").unwrap();
        let attempt = super::super::task_interventions::record_in(&db, "lost", "steering", "human", Some(1), None, None);
        assert_eq!(attempt, super::super::task_interventions::Recorded::Failed);
        db.execute_batch("DROP TRIGGER no_journal;").unwrap();
        let s = summary(&db);
        let i = &s["interventions"];
        assert_eq!((n(&i["closedTasks"]), n(&i["counted"]), n(&i["partialHistory"]), n(&i["lostEvents"])), (2, 1, 1, 1), "created after the journal began, yet not complete");
        assert_eq!((n(&i["total"]), i["perTask"]["mean"].as_f64()), (1, Some(1.0)), "the average is over the complete task only: a 0 for the lost one would hide a decision");
        let list = tasks_in(&db, &all(), "partial", 0, 10, &mut nothing).unwrap();
        assert_eq!((n(&list["total"]), list["items"][0]["flowId"].as_str(), list["items"][0]["interventions"]["coverage"].as_str(), list["items"][0]["interventions"]["complete"].as_bool()), (1, Some("lost"), Some("lostEvents"), Some(false)));
        // With nothing else complete, there is no average at all.
        db.execute("DELETE FROM flows WHERE id='ok'", []).unwrap();
        assert!(summary(&db)["interventions"]["perTask"].is_null());
    }

    #[test]
    fn unreadable_loss_marks_make_every_history_unverified_never_complete() {
        let db = db();
        task(&db, "a", "2026-03-01 10:00:00", "done", &[]);
        audit(&db, "a1", "a", "human", Some("approved"), Some(1));
        assert_eq!(n(&summary(&db)["interventions"]["counted"]), 1);
        db.execute_batch("DROP TABLE task_intervention_gaps;").unwrap();
        let s = summary(&db);
        let i = &s["interventions"];
        assert_eq!((n(&i["counted"]), n(&i["partialHistory"]), n(&i["unverified"]), n(&i["lostEvents"])), (0, 1, 1, 0), "a failed read of the marks is not 'no gaps'");
        assert!(i["perTask"].is_null(), "no average from histories nobody can vouch for");
        let item = tasks_in(&db, &all(), "partial", 0, 10, &mut nothing).unwrap()["items"][0].clone();
        assert_eq!((item["interventions"]["coverage"].as_str(), item["interventions"]["complete"].as_bool()), (Some("unknown"), Some(false)));
    }

    #[test]
    fn repeated_or_restarted_records_are_not_counted_twice() {
        let mut db = db();
        task(&db, "t", "2026-03-01 10:00:00", "done", &[]);
        let r = |db: &Connection| super::super::task_interventions::record_in(db, "t", "planApproval", "human", None, None, Some("plan:t")) == super::super::task_interventions::Recorded::Added;
        assert!(r(&db));
        assert!(!r(&db), "the same approval reported again");
        audit(&db, "a1", "t", "human", Some("approved"), Some(1));
        db.execute("INSERT INTO command_audit(id,department_id,flow_id,source,status) VALUES('w','default','t','human','waiting')", []).unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        let s = summary(&db);
        assert_eq!((n(&s["interventions"]["total"]), n(&s["interventions"]["byKind"]["planApproval"])), (2, 1), "a restart interrupts the pending request (no decision) and adds nothing");
    }

    // ---- Providers ----

    #[test]
    fn several_providers_share_a_task_and_none_is_credited_with_the_acceptance() {
        let db = db();
        let c = task(&db, "shared", "2026-03-01 10:00:00", "done", &["a"]);
        step(&db, "shared", 1, "codex", Some(1000));
        step(&db, "shared", 2, "claude", Some(2000));
        review(&db, &c[0], "met", "2026-03-01 10:10:00");
        task(&db, "solo", "2026-03-01 10:00:00", "done", &[]);
        step(&db, "solo", 1, "claude", Some(500));
        let s = summary(&db);
        let p = |name: &str| s["providers"].as_array().unwrap().iter().find(|p| p["provider"] == name).cloned().unwrap();
        assert_eq!((n(&p("claude")["tasks"]), n(&p("claude")["accepted"]), n(&p("codex")["tasks"]), n(&p("codex")["accepted"])), (2, 1, 1, 1), "both took part in the accepted task; each is listed by participation");
        assert_eq!(n(&s["multiProvider"]), 1);
        let item = tasks_in(&db, &all(), "accepted", 0, 10, &mut nothing).unwrap()["items"][0].clone();
        assert_eq!(item["providers"].as_array().unwrap().len(), 2, "the task shows who took part, not one winner");
        assert_eq!(n(&item["agentMs"]), 3000, "agent time adds the latest attempt of each step");
    }

    #[test]
    fn agent_time_is_reported_only_when_every_step_has_a_duration() {
        let db = db();
        let c = task(&db, "t", "2026-03-01 10:00:00", "done", &["a"]);
        step(&db, "t", 1, "codex", Some(1000));
        step(&db, "t", 2, "codex", None);
        review(&db, &c[0], "met", "2026-03-01 10:10:00");
        let s = summary(&db);
        assert!(s["acceptance"]["agentMs"].is_null(), "a step without details is unknown, not zero milliseconds");
        assert_eq!(n(&s["acceptance"]["agentTimeMissing"]), 1);
        let item = tasks_in(&db, &all(), "accepted", 0, 10, &mut nothing).unwrap()["items"][0].clone();
        assert!(item["agentMs"].is_null() && n(&item["steps"]["ran"]) == 2 && n(&item["steps"]["timed"]) == 1);
    }

    // ---- Dates, limits and listing ----

    #[test]
    fn the_period_includes_its_first_second_and_a_department_narrows_the_cohort() {
        let db = db();
        db.execute("INSERT INTO departments(id,name) VALUES('other','Other')", []).unwrap();
        task(&db, "before", "2026-03-01 09:59:59", "done", &[]);
        task(&db, "edge", "2026-03-01 10:00:00", "done", &[]);
        task(&db, "after", "2026-03-01 10:00:01", "done", &[]);
        db.execute("UPDATE flows SET department_id='other' WHERE id='after'", []).unwrap();
        db.execute("UPDATE plans SET department_id='other' WHERE id='after'", []).unwrap();
        let q = |since: Option<&str>, dept: Option<&str>| Query { since: since.map(str::to_owned), department: dept.map(str::to_owned) };
        let started = |q: Query| n(&outcomes_in(&db, &q, &mut nothing).unwrap()["tasks"]["started"]);
        assert_eq!(started(q(Some("2026-03-01 10:00:00"), None)), 2, "the boundary second is in, one second before is out");
        assert_eq!(started(q(None, None)), 3);
        assert_eq!(started(q(Some("2026-03-01 10:00:00"), Some("other"))), 1);
        assert_eq!(started(q(Some("2030-01-01 00:00:00"), None)), 0);
    }

    #[test]
    fn the_department_choices_cover_the_period_even_when_the_answer_is_narrowed() {
        let db = db();
        db.execute("INSERT INTO departments(id,name) VALUES('other','Other')", []).unwrap();
        task(&db, "a", "2026-03-01 10:00:00", "done", &[]);
        task(&db, "b", "2026-03-01 10:00:00", "done", &[]);
        db.execute("UPDATE flows SET department_id='other' WHERE id='b'", []).unwrap();
        let s = outcomes_in(&db, &Query { since: None, department: Some("other".into()) }, &mut nothing).unwrap();
        assert_eq!((n(&s["tasks"]["started"]), s["departments"].as_array().unwrap().len()), (1, 2), "narrowed to one department, both are still offered");
    }

    #[test]
    fn dates_round_trip_and_bad_ones_are_unknown() {
        for text in ["1970-01-01 00:00:00", "2026-02-28 23:59:59", "2024-02-29 12:00:00", "2000-03-01 00:00:01"] { assert_eq!(format_utc(parse_utc(text).unwrap()), text); }
        assert_eq!(parse_utc("2026-03-01 10:00:00.250"), parse_utc("2026-03-01T10:00:00"), "milliseconds and the T form read the same");
        assert_eq!(parse_utc("2026-03-01 10:00:00").unwrap() - parse_utc("2026-03-01 09:00:00").unwrap(), 3600);
        for bad in ["", "yesterday", "2026-13-01 00:00:00", "2026-03-01"] { assert!(parse_utc(bad).is_none(), "{bad}"); }
        assert_eq!(since_for(Some(7), parse_utc("2026-03-08 00:00:00").unwrap()).as_deref(), Some("2026-03-01 00:00:00"));
        assert_eq!(since_for(None, 0), None);
    }

    #[test]
    fn an_acceptance_dated_before_its_task_is_reported_as_inconsistent_not_as_negative_time() {
        let db = db();
        let c = task(&db, "t", "2026-03-01 10:00:00", "done", &["a"]);
        review(&db, &c[0], "met", "2026-03-01 09:00:00");
        let s = summary(&db);
        assert_eq!((n(&s["tasks"]["accepted"]), n(&s["acceptance"]["excluded"]["inconsistentDates"])), (1, 1));
        assert!(s["acceptance"]["elapsedSeconds"].is_null());
    }

    #[test]
    fn the_list_is_paged_filtered_and_opens_a_task_by_its_plan() {
        let db = db();
        for i in 0..5 {
            let c = task(&db, &format!("t{i}"), "2026-03-01 10:00:00", "done", &["a"]);
            review(&db, &c[0], "met", &format!("2026-03-01 1{}:00:00", i + 1));
        }
        task(&db, "wait", "2026-03-01 10:00:00", "done", &["a"]);
        db.execute("INSERT INTO flow_steps(flow_id,position,agent_id,agent_name,provider,status,attempts) VALUES('wait',1,'a','A','claude','done',2)", []).unwrap();
        let retries = tasks_in(&db, &all(), "retried", 0, 10, &mut nothing).unwrap();
        assert_eq!(retries["total"], 1);
        assert_eq!(retries["items"][0]["id"], "wait");
        let page = tasks_in(&db, &all(), "accepted", 0, 2, &mut nothing).unwrap();
        assert_eq!((n(&page["total"]), page["items"].as_array().unwrap().len(), page["hasMore"].as_bool()), (5, 2, Some(true)));
        assert_eq!(page["items"][0]["id"], "t4", "slowest first, identified by its plan (what the Tasks screen opens)");
        let last = tasks_in(&db, &all(), "accepted", 4, 2, &mut nothing).unwrap();
        assert_eq!((last["items"].as_array().unwrap().len(), last["hasMore"].as_bool()), (1, Some(false)));
        assert_eq!(n(&tasks_in(&db, &all(), "awaiting", 0, 10, &mut nothing).unwrap()["total"]), 1);
        assert_eq!(tasks_in(&db, &all(), "accepted", 0, 9999, &mut nothing).unwrap()["limit"], MAX_PAGE);
    }

    // ---- Storage ----

    #[test]
    fn a_new_database_and_a_database_from_before_the_journal_both_work_and_restarts_change_nothing() {
        let mut fresh = db();
        let version = |db: &Connection| -> i64 { db.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap() };
        let before = version(&fresh);
        super::super::chat_storage::prepare(&mut fresh).unwrap();
        assert_eq!(version(&fresh), before, "no schema version is used");
        // An older database: the journal table does not exist yet.
        let mut old = db();
        task(&old, "t", "2026-03-01 10:00:00", "done", &["a"]);
        old.execute_batch("DROP TABLE task_interventions; DELETE FROM app_state WHERE key='task_interventions_since';").unwrap();
        super::super::chat_storage::prepare(&mut old).unwrap();
        assert!(super::super::task_interventions::since_in(&old).is_some() && summary(&old)["tasks"]["started"] == 1, "the journal is created at the first start and the existing task is kept");
        assert_eq!(n(&summary(&old)["interventions"]["partialHistory"]), 1, "the task finished before the journal existed: its history is partial from now on, never invented");
    }

    /// Measurement, not a check: `cargo test -- --ignored outcomes_benchmark --nocapture`. Synthetic data only, an on-disk database in the
    /// temp folder, the SQLite bundled with the app. Results are printed; the caller keeps them in benchmarks/ (ignored by Git).
    #[test]
    #[ignore]
    fn outcomes_benchmark() {
        let flows: i64 = std::env::var("OUTCOMES_BENCH_FLOWS").ok().and_then(|v| v.parse().ok()).unwrap_or(20000);
        let path = std::env::temp_dir().join(format!("sheansuke-outcomes-bench-{}.db", uuid::Uuid::new_v4()));
        let mut db = super::super::database::open_at(&path).unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        db.execute_batch("INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES('c','default','general',NULL,'c');").unwrap();
        let base = parse_utc("2026-01-01 00:00:00").unwrap();
        let size = |db: &Connection| -> i64 { db.query_row("SELECT page_count*page_size FROM pragma_page_count(), pragma_page_size()", [], |r| r.get(0)).unwrap() };
        {
            let tx = db.transaction().unwrap();
            for i in 0..flows {
                let created = format_utc(base + i * 600);
                let id = format!("f{i}");
                tx.execute("INSERT INTO plans(id,department_id,conversation_id,status,request,goal,mode,language,flow_id) VALUES(?1,'default','c','done','req','goal','live','es',?1)", [&id]).unwrap();
                tx.execute("INSERT INTO flows(id,department_id,conversation_id,mode,language,request,status,plan_id,created_at,updated_at,finished_at) VALUES(?1,'default','c','live','es','request text','done',?1,?2,?2,?2)", rusqlite::params![id, created]).unwrap();
                for p in 1..=3 {
                    tx.execute("INSERT INTO flow_steps(flow_id,position,agent_id,agent_name,provider,status,run,attempts,started_at,finished_at) VALUES(?1,?2,'a','A',?3,'done',?4,1,?5,?5)",
                        rusqlite::params![id, p, if p % 2 == 0 { "codex" } else { "claude" }, format!(r#"{{"provider":"claude","ok":true,"elapsedMs":{}}}"#, 1000 + p * 10), created]).unwrap();
                }
                if i % 10 < 8 {
                    for k in 0..2 {
                        let cid = format!("{id}-c{k}");
                        tx.execute("INSERT INTO acceptance_criteria(id,plan_id,position,text) VALUES(?1,?2,?3,'criterion')", rusqlite::params![cid, id, k + 1]).unwrap();
                        if i % 10 < 6 { tx.execute("INSERT INTO acceptance_reviews(criterion_id,verdict,criterion_version,evidence_fingerprint,reviewed_at) VALUES(?1,'met',1,'',?2)", rusqlite::params![cid, format_utc(base + i * 600 + 3600)]).unwrap(); }
                    }
                }
                for k in 0..2 { tx.execute("INSERT INTO command_audit(id,department_id,flow_id,source,decision,status,wait_ms) VALUES(?1,'default',?2,'human','approved','done',500)", rusqlite::params![format!("a{i}-{k}"), id]).unwrap(); }
                if i % 5 == 0 { super::super::task_interventions::record_in(&tx, &id, "steering", "human", Some(1), None, None); }
            }
            tx.commit().unwrap();
        }
        db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); ANALYZE;").unwrap();
        let mut time = |label: &str, q: Query| {
            let mut best = u128::MAX;
            for _ in 0..3 { let t = std::time::Instant::now(); let v = outcomes_in(&db, &q, &mut nothing).unwrap(); best = best.min(t.elapsed().as_millis()); std::hint::black_box(&v); }
            println!("BENCH flows={flows} summary[{label}] best-of-3 = {best} ms");
        };
        time("whole record (capped at 5000 newest)", Query::default());
        time("last 30 days", Query { since: Some(format_utc(base + (flows - 4300) * 600)), department: None });
        time("one department", Query { since: None, department: Some("default".into()) });
        let t = std::time::Instant::now();
        let page = tasks_in(&db, &Query::default(), "accepted", 0, 10, &mut nothing).unwrap();
        println!("BENCH flows={flows} task list page = {} ms ({} items of {})", t.elapsed().as_millis(), page["items"].as_array().unwrap().len(), page["total"]);
        let t = std::time::Instant::now();
        for k in 0..500 { super::super::task_interventions::record_in(&db, "f1", "steering", "human", Some(1), None, Some(&format!("bench:{k}"))); }
        println!("BENCH record_in (autocommit, WAL, includes the pending-gap check) = {:.3} ms per event over 500", t.elapsed().as_secs_f64() * 1000.0 / 500.0);
        println!("BENCH sqlite={} database size = {} KiB; task_interventions rows = {}", rusqlite::version(), size(&db) / 1024, db.query_row("SELECT COUNT(*) FROM task_interventions", [], |r| r.get::<_, i64>(0)).unwrap());
        drop(db);
        for suffix in ["", "-wal", "-shm"] { let _ = std::fs::remove_file(format!("{}{suffix}", path.display())); }
    }

    #[test]
    fn the_planner_serves_the_cohort_and_the_decision_queries_from_indexes() {
        let db = db();
        let (cte, _) = cohort_cte(&Query { since: Some("2026-01-01 00:00:00".into()), department: Some("default".into()) });
        let plan = |sql: String, n: usize| -> String { let mut q = db.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap(); let args: Vec<Sql> = vec![Sql::Text("2026-01-01 00:00:00".into()), Sql::Text("default".into()), Sql::Integer(10)].into_iter().take(n).collect(); q.query_map(params_from_iter(args.iter()), |r| r.get::<_, String>(3)).unwrap().map(|x| x.unwrap()).collect::<Vec<_>>().join(" | ") };
        let cohort = plan(format!("WITH {cte} SELECT * FROM cohort"), 3);
        assert!(cohort.contains("flows_by_department"), "{cohort}");
        let audit = plan(format!("WITH {cte} SELECT cohort.id, COUNT(*) FROM cohort JOIN command_audit a ON a.department_id = cohort.department_id AND a.flow_id = cohort.id GROUP BY cohort.id"), 3);
        assert!(audit.contains("command_audit_flow"), "{audit}");
    }
}
