use std::{io, path::Path};
use rusqlite::Connection;

/// Opens the SQLite database at `path` with the app's one connection configuration. Startup (migrations) and every
/// module that opens the app database go through here so the settings can never drift apart.
pub fn open_at(path: &Path) -> io::Result<Connection> {
    let mut db = Connection::open(path).map_err(io::Error::other)?;
    db.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;").map_err(io::Error::other)?;
    // Several departments can run flows at once, each writing from its own connection. WAL lets readers and the writer
    // work together, and IMMEDIATE transactions take the write lock when they begin: a transaction that reads and then
    // writes (create a flow, save a step) waits its turn (busy_timeout) instead of failing at once with "database is
    // locked", which is what DEFERRED transactions do when two of them try to upgrade to writers.
    let _: String = db.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0)).map_err(io::Error::other)?;
    db.set_transaction_behavior(rusqlite::TransactionBehavior::Immediate);
    Ok(db)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// What the concurrency guarantees rest on: every connection is WAL, waits 5 s for the lock, and its transactions take
    /// the write lock when they begin (so a read-then-write transaction waits its turn instead of failing with
    /// SQLITE_BUSY_SNAPSHOT, which ignores busy_timeout).
    #[test]
    fn app_connections_are_wal_wait_for_the_lock_and_take_it_when_a_transaction_begins() {
        let path = std::env::temp_dir().join(format!("sheansuke-open-at-{}.db", uuid::Uuid::new_v4()));
        let mut a = open_at(&path).unwrap();
        let mut b = open_at(&path).unwrap();
        assert_eq!(a.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0)).unwrap(), "wal");
        assert_eq!(a.query_row("PRAGMA busy_timeout", [], |r| r.get::<_, i64>(0)).unwrap(), 5000);
        a.execute_batch("CREATE TABLE t(v INTEGER); INSERT INTO t VALUES(0);").unwrap();
        b.busy_timeout(Duration::ZERO).unwrap();
        let held = a.transaction().unwrap();
        // A has only begun (no statement yet), and B already cannot start a write: the lock was taken by BEGIN.
        let refused = b.transaction().err().expect("a second writer must wait while the first transaction is open");
        assert!(matches!(refused, rusqlite::Error::SqliteFailure(e, _) if e.code == rusqlite::ErrorCode::DatabaseBusy));
        // Readers are not blocked meanwhile (WAL).
        assert_eq!(b.query_row("SELECT v FROM t", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        held.commit().unwrap();
        b.transaction().unwrap().commit().unwrap();
        drop((a, b));
        for suffix in ["", "-wal", "-shm"] { let _ = std::fs::remove_file(format!("{}{suffix}", path.display())); }
    }
}
