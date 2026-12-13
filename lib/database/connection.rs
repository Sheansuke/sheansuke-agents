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
