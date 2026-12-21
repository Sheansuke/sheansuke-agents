//! Compact, content-free history of step attempts. Triggers keep the journal in the same
//! transaction as the step, including retries and recovery. Old attempts cannot be reconstructed.
use std::io;
use rusqlite::Connection;

pub(super) fn ensure(db: &Connection) -> io::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS flow_attempt_history (
          flow_id TEXT NOT NULL REFERENCES flows(id) ON DELETE CASCADE,
          position INTEGER NOT NULL, attempt INTEGER NOT NULL,
          provider TEXT, runtime TEXT, requested_model TEXT, reported_model TEXT,
          started_at TEXT, finished_at TEXT, outcome TEXT NOT NULL,
          elapsed_ms INTEGER, input_tokens INTEGER, output_tokens INTEGER,
          cache_read INTEGER, cache_write INTEGER, input_counts TEXT, derived INTEGER, limit_kind TEXT,
          PRIMARY KEY(flow_id, position, attempt)
        );").map_err(io::Error::other)?;
    let has_limit:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('flow_attempt_history') WHERE name='limit_kind')",[],|r|r.get(0)).map_err(io::Error::other)?;
    if !has_limit {
        db.execute_batch("ALTER TABLE flow_attempt_history ADD COLUMN limit_kind TEXT; DROP TRIGGER IF EXISTS flow_attempt_details;").map_err(io::Error::other)?;
    }
    db.execute_batch(r#"
        CREATE TABLE IF NOT EXISTS task_file_approval_waits (
          id TEXT PRIMARY KEY, flow_id TEXT NOT NULL REFERENCES flows(id) ON DELETE CASCADE,
          wait_ms INTEGER NOT NULL CHECK(wait_ms >= 0)
        );
        CREATE INDEX IF NOT EXISTS file_approval_waits_flow ON task_file_approval_waits(flow_id);
        CREATE TABLE IF NOT EXISTS task_outcome_groups (
          flow_id TEXT PRIMARY KEY REFERENCES flows(id) ON DELETE CASCADE,
          label TEXT NOT NULL
        );
        INSERT OR IGNORE INTO app_state(key,value) VALUES('outcome_extended_since',CURRENT_TIMESTAMP);
        CREATE TRIGGER IF NOT EXISTS flow_attempt_start AFTER UPDATE OF attempts ON flow_steps
        WHEN NEW.attempts > OLD.attempts BEGIN
          UPDATE flow_attempt_history SET outcome='interrupted'
            WHERE flow_id=NEW.flow_id AND position=NEW.position AND outcome='running';
          INSERT OR IGNORE INTO flow_attempt_history(flow_id,position,attempt,provider,started_at,outcome)
            VALUES(NEW.flow_id,NEW.position,NEW.attempts,NEW.provider,NEW.started_at,'running');
        END;
        CREATE TRIGGER IF NOT EXISTS flow_attempt_details AFTER UPDATE OF run,status ON flow_steps
        WHEN NEW.attempts > 0 BEGIN
          UPDATE flow_attempt_history SET
            provider=CASE WHEN json_valid(NEW.run) THEN COALESCE(json_extract(NEW.run,'$.provider'),provider) ELSE provider END,
            runtime=CASE WHEN json_valid(NEW.run) THEN json_extract(NEW.run,'$.runtime') ELSE runtime END,
            requested_model=CASE WHEN json_valid(NEW.run) THEN json_extract(NEW.run,'$.requestedModel') ELSE requested_model END,
            reported_model=CASE WHEN json_valid(NEW.run) THEN json_extract(NEW.run,'$.reportedModel') ELSE reported_model END,
            elapsed_ms=CASE WHEN json_valid(NEW.run) AND json_type(NEW.run,'$.elapsedMs')='integer' THEN json_extract(NEW.run,'$.elapsedMs') ELSE elapsed_ms END,
            input_tokens=CASE WHEN json_valid(NEW.run) AND json_type(NEW.run,'$.usage.input')='integer' THEN json_extract(NEW.run,'$.usage.input') ELSE input_tokens END,
            output_tokens=CASE WHEN json_valid(NEW.run) AND json_type(NEW.run,'$.usage.output')='integer' THEN json_extract(NEW.run,'$.usage.output') ELSE output_tokens END,
            cache_read=CASE WHEN json_valid(NEW.run) AND json_type(NEW.run,'$.usage.cacheRead')='integer' THEN json_extract(NEW.run,'$.usage.cacheRead') ELSE cache_read END,
            cache_write=CASE WHEN json_valid(NEW.run) AND json_type(NEW.run,'$.usage.cacheWrite')='integer' THEN json_extract(NEW.run,'$.usage.cacheWrite') ELSE cache_write END,
            input_counts=CASE WHEN json_valid(NEW.run) THEN COALESCE(json_extract(NEW.run,'$.usage.inputCounts'),input_counts) ELSE input_counts END,
            derived=CASE WHEN json_valid(NEW.run) THEN COALESCE(json_extract(NEW.run,'$.usage.derived'),derived) ELSE derived END,
            limit_kind=CASE WHEN json_valid(NEW.run) THEN COALESCE(json_extract(NEW.run,'$.limitKind'),limit_kind) ELSE limit_kind END,
            outcome=CASE WHEN OLD.status='running' AND NEW.status IN ('done','failed','stopped')
              THEN CASE WHEN NEW.error='flow.interrupted' THEN 'interrupted' ELSE NEW.status END
              WHEN OLD.status='running' AND NEW.status='pending' THEN 'interrupted' ELSE outcome END,
            finished_at=CASE WHEN OLD.status='running' AND NEW.status IN ('done','failed','stopped') AND COALESCE(NEW.error,'') <> 'flow.interrupted'
              THEN NEW.finished_at ELSE finished_at END
          WHERE flow_id=NEW.flow_id AND position=NEW.position AND attempt=NEW.attempts;
        END;
    "#).map_err(io::Error::other)
}

/// Metrics are best effort; a recording failure must never prevent an approval from taking effect.
pub(super) fn file_decision(db: &Connection, flow: &str, id: &str, approved: bool, wait_ms: i64, step: Option<i64>) {
    super::task_interventions::record_in(db, flow, if approved { "fileApproval" } else { "fileRejection" }, "human", step, None, Some(id));
    let _ = db.execute("INSERT OR IGNORE INTO task_file_approval_waits(id,flow_id,wait_ms) VALUES(?1,?2,?3)", rusqlite::params![id,flow,wait_ms]);
}
