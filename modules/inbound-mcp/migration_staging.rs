//! Upload of a migration manifest in parts, for sources whose manifest does not fit one request (the server refuses bodies over 64 KiB).
//!
//! `migration_begin` opens a session with the announced size and hash, `migration_put_part` stores complete pieces of the manifest
//! (each part is the JSON TEXT of an object holding top-level manifest keys), `migration_commit` checks every part and the total hash,
//! assembles the manifest and hands it to `migration_preview`. Parts are plain data: they are never configuration and are never executed,
//! and they are deleted at commit or when the session expires.
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};
use std::{io, path::Path};
use super::config_batch::sha256_hex;
use super::inbound_migration as migration;
use super::inbound_store::Principal;

pub(super) const MAX_PART_BYTES: usize = 48_000;
pub(super) const MAX_TOTAL_BYTES: usize = 512 * 1024;
pub(super) const MAX_PARTS: usize = 40;
pub(super) const MAX_SESSIONS_PER_HOUR: i64 = 5;
const TTL_SECONDS: i64 = 3600;

const DDL: &str = "CREATE TABLE IF NOT EXISTS migration_staging (id TEXT PRIMARY KEY, token_id TEXT NOT NULL, total_parts INTEGER NOT NULL, total_bytes INTEGER NOT NULL, total_sha256 TEXT NOT NULL, created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL, committed INTEGER NOT NULL DEFAULT 0);
    CREATE TABLE IF NOT EXISTS migration_parts (migration_id TEXT NOT NULL REFERENCES migration_staging(id) ON DELETE CASCADE, idx INTEGER NOT NULL, sha256 TEXT NOT NULL, body TEXT NOT NULL, PRIMARY KEY(migration_id, idx));";

fn ensure(db: &Connection) -> Result<(), String> { db.execute_batch(DDL).map_err(|e| e.to_string()) }
fn err(e: rusqlite::Error) -> String { e.to_string() }

/// Expired sessions and their parts go; committed ones are kept one more day as a count only (their parts were already deleted).
fn purge(db: &Connection, now: i64) -> Result<(), String> {
    db.execute("DELETE FROM migration_parts WHERE migration_id IN (SELECT id FROM migration_staging WHERE expires_at<?1 OR committed=1)", [now]).map_err(err)?;
    db.execute("DELETE FROM migration_staging WHERE expires_at<?1 AND committed=0", [now]).map_err(err)?;
    db.execute("DELETE FROM migration_staging WHERE committed=1 AND created_at<?1", [now - 86_400]).map_err(err)?;
    Ok(())
}

pub(super) fn begin(db: &Connection, who: &Principal, args: &Value, now: i64) -> Result<String, String> {
    ensure(db)?; purge(db, now)?;
    let n = |k: &str| args.get(k).and_then(Value::as_u64).ok_or_else(|| format!("inbound.invalidRequest: {k} is required (a number)"));
    let (parts, bytes) = (n("totalParts")?, n("totalBytes")?);
    let sha = args.get("totalSha256").and_then(Value::as_str).filter(|s| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())).ok_or("inbound.invalidRequest: totalSha256 is required (64 hex characters)")?.to_ascii_lowercase();
    if parts == 0 || bytes == 0 { return Err("inbound.invalidRequest: totalParts and totalBytes must be at least 1".into()); }
    if bytes as usize > MAX_TOTAL_BYTES || parts as usize > MAX_PARTS {
        return Err(format!("migration.tooBig: {bytes} bytes in {parts} parts is over the limit ({MAX_TOTAL_BYTES} bytes, {MAX_PARTS} parts). Split the source by department: one migration each. Never shorten texts silently."));
    }
    if (bytes as usize).div_ceil(MAX_PART_BYTES) > parts as usize { return Err(format!("migration.tooBig: {bytes} bytes need at least {} parts of at most {MAX_PART_BYTES} bytes", (bytes as usize).div_ceil(MAX_PART_BYTES))); }
    let open: i64 = db.query_row("SELECT COUNT(*) FROM migration_staging WHERE token_id=?1 AND committed=0", [&who.token_id], |r| r.get(0)).map_err(err)?;
    if open > 0 { return Err("migration.sessionOpen: this token already has an upload in progress; commit it or wait for it to expire (1 hour)".into()); }
    let hour: i64 = db.query_row("SELECT COUNT(*) FROM migration_staging WHERE token_id=?1 AND created_at>?2", params![who.token_id, now - 3600], |r| r.get(0)).map_err(err)?;
    if hour >= MAX_SESSIONS_PER_HOUR { return Err("migration.tooManySessions: at most 5 uploads per hour for this token".into()); }
    let id = format!("stg-{}", &sha256_hex(&format!("{}|{}|{}", who.token_id, sha, now))[..16]);
    db.execute("INSERT INTO migration_staging(id, token_id, total_parts, total_bytes, total_sha256, created_at, expires_at) VALUES (?1,?2,?3,?4,?5,?6,?7)", params![id, who.token_id, parts as i64, bytes as i64, sha, now, now + TTL_SECONDS]).map_err(err)?;
    Ok(serde_json::to_string_pretty(&json!({"migrationId": id, "maxPartBytes": MAX_PART_BYTES, "expiresAt": now + TTL_SECONDS,
        "note": "Send each part with migration_put_part (index 0.. totalParts-1; part = the JSON text of an object with whole manifest keys, e.g. {\"agents\": [...]}); never split one agent or Skill. totalSha256 is the SHA-256 of all part texts joined in index order. Then call migration_commit."})).unwrap_or_default())
}

fn session(db: &Connection, who: &Principal, id: &str, now: i64) -> Result<(i64, i64, String), String> {
    let row: Option<(String, i64, i64, String, i64, i64)> = db.query_row("SELECT token_id, total_parts, total_bytes, total_sha256, expires_at, committed FROM migration_staging WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))).optional().map_err(err)?;
    match row {
        Some((t, parts, bytes, sha, exp, committed)) if t == who.token_id => {
            if committed == 1 { return Err("migration.sessionClosed: this upload was already committed".into()); }
            if exp < now { return Err("migration.sessionExpired: this upload expired; start again with migration_begin".into()); }
            Ok((parts, bytes, sha))
        }
        _ => Err("inbound.notFound".into()),
    }
}

pub(super) fn put_part(db: &Connection, who: &Principal, args: &Value, now: i64) -> Result<String, String> {
    ensure(db)?;
    let id = args.get("migrationId").and_then(Value::as_str).ok_or("inbound.invalidRequest: migrationId is required")?;
    let (total_parts, total_bytes, _) = session(db, who, id, now)?;
    let index = args.get("index").and_then(Value::as_u64).ok_or("inbound.invalidRequest: index is required (a number)")? as i64;
    let sha = args.get("sha256").and_then(Value::as_str).ok_or("inbound.invalidRequest: sha256 is required")?.to_ascii_lowercase();
    let part = args.get("part").and_then(Value::as_str).ok_or("inbound.invalidRequest: part is required (the JSON text of an object)")?;
    if index < 0 || index >= total_parts { return Err(format!("migration.badIndex: index must be between 0 and {}", total_parts - 1)); }
    if part.len() > MAX_PART_BYTES { return Err(format!("migration.partTooBig: a part has {} bytes; the limit is {MAX_PART_BYTES}. Split it between whole agents or Skills.", part.len())); }
    if sha256_hex(part) != sha { return Err("migration.hashMismatch: the sha256 does not match the part text (it is computed over the exact UTF-8 text sent)".into()); }
    if !serde_json::from_str::<Value>(part).is_ok_and(|v| v.is_object()) { return Err("migration.invalidPart: a part must be the JSON text of an object".into()); }
    let same: Option<String> = db.query_row("SELECT sha256 FROM migration_parts WHERE migration_id=?1 AND idx=?2", params![id, index], |r| r.get(0)).optional().map_err(err)?;
    match same {
        Some(s) if s == sha => {}
        Some(_) => return Err(format!("migration.partConflict: part {index} was already stored with different content")),
        None => {
            let used: i64 = db.query_row("SELECT COALESCE(SUM(LENGTH(CAST(body AS BLOB))),0) FROM migration_parts WHERE migration_id=?1", [id], |r| r.get(0)).map_err(err)?;
            if used + part.len() as i64 > total_bytes { return Err("migration.tooBig: the parts add up to more than the totalBytes announced in migration_begin".into()); }
            db.execute("INSERT INTO migration_parts(migration_id, idx, sha256, body) VALUES (?1,?2,?3,?4)", params![id, index, sha, part]).map_err(err)?;
        }
    }
    let stored: i64 = db.query_row("SELECT COUNT(*) FROM migration_parts WHERE migration_id=?1", [id], |r| r.get(0)).map_err(err)?;
    Ok(serde_json::to_string_pretty(&json!({"migrationId": id, "index": index, "stored": stored, "totalParts": total_parts})).unwrap_or_default())
}

/// Parts are merged by top-level key: arrays are joined in index order, any other key may appear in one part only.
fn assemble(parts: &[String]) -> Result<Value, String> {
    let mut out = Map::new();
    for text in parts {
        let Value::Object(o) = serde_json::from_str::<Value>(text).map_err(|e| e.to_string())? else { return Err("migration.invalidPart".into()) };
        for (k, v) in o {
            match (out.get_mut(&k), v) {
                (Some(Value::Array(a)), Value::Array(b)) => a.extend(b),
                (Some(_), _) => return Err(format!("migration.partConflict: the key \"{k}\" is in more than one part and is not a list")),
                (None, v) => { out.insert(k, v); }
            }
        }
    }
    Ok(Value::Object(out))
}

pub(super) fn commit(db: &Connection, root: &Path, who: &Principal, args: &Value, now: i64) -> Result<String, String> {
    ensure(db)?;
    let id = args.get("migrationId").and_then(Value::as_str).ok_or("inbound.invalidRequest: migrationId is required")?;
    let (total_parts, _, total_sha) = session(db, who, id, now)?;
    let mut q = db.prepare("SELECT idx, body FROM migration_parts WHERE migration_id=?1 ORDER BY idx").map_err(err)?;
    let rows: Vec<(i64, String)> = q.query_map([id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?.collect::<rusqlite::Result<_>>().map_err(err)?;
    let missing: Vec<i64> = (0..total_parts).filter(|i| !rows.iter().any(|(j, _)| j == i)).collect();
    if !missing.is_empty() { return Ok(serde_json::to_string_pretty(&json!({"migrationId": id, "committed": false, "missing": missing, "note": "Send only the missing parts, then call migration_commit again."})).unwrap_or_default()); }
    let texts: Vec<String> = rows.into_iter().map(|(_, b)| b).collect();
    if sha256_hex(&texts.concat()) != total_sha { return Err("migration.hashMismatch: the parts joined in index order do not match totalSha256".into()); }
    let manifest = assemble(&texts)?;
    let preview = migration::preview(db, root, who, &json!({"manifest": manifest}), now)?;
    db.execute("UPDATE migration_staging SET committed=1 WHERE id=?1", [id]).map_err(err)?;
    db.execute("DELETE FROM migration_parts WHERE migration_id=?1", [id]).map_err(err)?;
    Ok(preview)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::inbound_store::{Config, Limits, Scope};
    use super::super::{chat_storage, migration_manifest as manifest};

    fn who(id: &str) -> Principal { Principal { token_id: id.into(), name: format!("tool-{id}"), scope: Scope::All, config: Config::Read, limits: Limits::default(), auto: None } }
    fn app_db() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        chat_storage::prepare(&mut db).unwrap();
        db.execute_batch("UPDATE providers SET enabled=0; UPDATE providers SET enabled=1 WHERE id IN ('claude','codex');").unwrap();
        db
    }
    fn root() -> std::path::PathBuf { let p = std::env::temp_dir().join(format!("migstg-{}", uuid::Uuid::new_v4())); std::fs::create_dir_all(&p).unwrap(); p }
    /// The example split in whole elements: head (everything but agents), one part per agent.
    fn parts_of(m: &Value) -> Vec<String> {
        let mut head = m.as_object().unwrap().clone();
        let agents = head.remove("agents").unwrap();
        let mut out = vec![Value::Object(head).to_string()];
        for a in agents.as_array().unwrap() { out.push(json!({"agents": [a]}).to_string()); }
        out
    }
    fn open(d: &Connection, t: &Principal, parts: &[String], now: i64) -> String {
        let total: usize = parts.iter().map(String::len).sum();
        let out: Value = serde_json::from_str(&begin(d, t, &json!({"totalParts": parts.len(), "totalBytes": total, "totalSha256": sha256_hex(&parts.concat())}), now).unwrap()).unwrap();
        out["migrationId"].as_str().unwrap().to_owned()
    }
    fn put(d: &Connection, t: &Principal, id: &str, i: usize, p: &str, now: i64) -> Result<String, String> { put_part(d, t, &json!({"migrationId": id, "index": i, "sha256": sha256_hex(p), "part": p}), now) }

    #[test]
    fn a_manifest_sent_in_parts_out_of_order_gives_the_same_preview_as_one_request() {
        let (d, r, t) = (app_db(), root(), who("t1"));
        let m = manifest::example();
        let whole: Value = serde_json::from_str(&migration::preview(&d, &r, &who("t2"), &json!({"manifest": m.clone()}), 1).unwrap()).unwrap();
        let parts = parts_of(&m);
        let id = open(&d, &t, &parts, 10);
        for i in [2usize, 0, 1] { put(&d, &t, &id, i, &parts[i], 11).unwrap(); }
        put(&d, &t, &id, 1, &parts[1], 12).expect("the same part again is a no-op");
        let done: Value = serde_json::from_str(&commit(&d, &r, &t, &json!({"migrationId": id}), 13).unwrap()).unwrap();
        assert_eq!(done["planHash"], whole["planHash"], "same content, same plan");
        assert_eq!(d.query_row::<i64, _, _>("SELECT COUNT(*) FROM migration_parts", [], |r| r.get(0)).unwrap(), 0, "parts are deleted at commit");
        assert!(commit(&d, &r, &t, &json!({"migrationId": id}), 14).unwrap_err().starts_with("migration.sessionClosed"));
    }

    #[test]
    fn the_checks_refuse_what_does_not_match_and_name_what_is_missing() {
        let (d, r, t) = (app_db(), root(), who("t1"));
        let parts = parts_of(&manifest::example());
        let id = open(&d, &t, &parts, 10);
        put(&d, &t, &id, 0, &parts[0], 11).unwrap();
        assert!(put(&d, &t, &id, 0, &parts[1], 11).unwrap_err().starts_with("migration.partConflict"), "same index, other content");
        assert!(put_part(&d, &t, &json!({"migrationId": id, "index": 1, "sha256": sha256_hex("x"), "part": parts[1]}), 11).unwrap_err().starts_with("migration.hashMismatch"));
        assert!(put(&d, &t, &id, 9, &parts[1], 11).unwrap_err().starts_with("migration.badIndex"));
        assert!(put(&d, &t, &id, 1, "[1]", 11).unwrap_err().starts_with("migration.invalidPart"));
        let missing: Value = serde_json::from_str(&commit(&d, &r, &t, &json!({"migrationId": id}), 12).unwrap()).unwrap();
        assert_eq!((missing["committed"].clone(), missing["missing"].clone()), (json!(false), json!([1, 2])));
        // Every part is valid on its own but their text differs from what the total hash announced.
        let t3 = who("t3");
        let id2 = open(&d, &t3, &parts, 20);
        for (i, p) in parts.iter().enumerate() { put(&d, &t3, &id2, i, p, 21).unwrap(); }
        d.execute("UPDATE migration_staging SET total_sha256=?2 WHERE id=?1", params![id2, sha256_hex("else")]).unwrap();
        assert!(commit(&d, &r, &t3, &json!({"migrationId": id2}), 22).unwrap_err().starts_with("migration.hashMismatch"));
        // Another token cannot touch it.
        assert_eq!(put(&d, &who("t9"), &id2, 0, &parts[0], 22).unwrap_err(), "inbound.notFound");
    }

    #[test]
    fn limits_sizes_in_bytes_expiry_and_one_open_session() {
        let (d, t) = (app_db(), who("t1"));
        let sha = sha256_hex("x");
        assert!(begin(&d, &t, &json!({"totalParts": 41, "totalBytes": 100, "totalSha256": sha}), 1).unwrap_err().starts_with("migration.tooBig"));
        assert!(begin(&d, &t, &json!({"totalParts": 2, "totalBytes": 512 * 1024 + 1, "totalSha256": sha}), 1).unwrap_err().starts_with("migration.tooBig"));
        assert!(begin(&d, &t, &json!({"totalParts": 1, "totalBytes": 100_000, "totalSha256": sha}), 1).unwrap_err().starts_with("migration.tooBig"), "100 KB cannot fit one 48 KB part");
        let id = begin(&d, &t, &json!({"totalParts": 2, "totalBytes": 60_000, "totalSha256": sha}), 1).unwrap();
        let id: String = serde_json::from_str::<Value>(&id).unwrap()["migrationId"].as_str().unwrap().to_owned();
        assert!(begin(&d, &t, &json!({"totalParts": 2, "totalBytes": 60_000, "totalSha256": sha}), 2).unwrap_err().starts_with("migration.sessionOpen"));
        // A part over 48,000 BYTES is refused although it has fewer characters (4-byte characters count as 4).
        let wide = json!({"a": "😀".repeat(12_001)}).to_string();
        assert!(wide.chars().count() < MAX_PART_BYTES && wide.len() > MAX_PART_BYTES);
        assert!(put(&d, &t, &id, 0, &wide, 3).unwrap_err().starts_with("migration.partTooBig"));
        // The announced total is a ceiling.
        let a = json!({"k": "x".repeat(30_000)}).to_string();
        let b = json!({"j": "y".repeat(30_000)}).to_string();
        put(&d, &t, &id, 0, &a, 3).unwrap();
        assert!(put(&d, &t, &id, 1, &b, 3).unwrap_err().starts_with("migration.tooBig"));
        // After an hour the session is gone and a new one can start.
        assert!(put(&d, &t, &id, 1, &a, 3 + TTL_SECONDS + 1).unwrap_err().starts_with("migration.sessionExpired"));
        assert!(begin(&d, &t, &json!({"totalParts": 1, "totalBytes": 10, "totalSha256": sha}), 3 + TTL_SECONDS + 2).is_ok());
    }

    #[test]
    fn a_manifest_in_eight_parts_commits_and_a_repeated_scalar_key_is_a_conflict() {
        let (d, r, t) = (app_db(), root(), who("t1"));
        let m = manifest::example();
        let mut parts = parts_of(&m);
        // Eight parts: the head, two agents and five extra assumption lists (joined with the head's own).
        for i in 0..5 { parts.push(json!({"assumptions": [{"about": format!("n{i}"), "what": "y".repeat(40)}]}).to_string()); }
        let id = open(&d, &t, &parts, 5);
        for (i, p) in parts.iter().enumerate() { put(&d, &t, &id, i, p, 6).unwrap(); }
        assert!(commit(&d, &r, &t, &json!({"migrationId": id}), 7).is_ok());
        // A scalar key repeated in two parts is a conflict, not a silent overwrite.
        assert!(assemble(&[json!({"objective": "a"}).to_string(), json!({"objective": "b"}).to_string()]).unwrap_err().starts_with("migration.partConflict"));
    }
}
