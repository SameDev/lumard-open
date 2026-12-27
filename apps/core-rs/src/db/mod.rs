mod migrations;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use rusqlite::Connection;

/// Mirrors createDatabase in packages/database/src/index.ts: create the data
/// dir (mode 0700), open the same SQLite file, same pragmas, run the same
/// migration set. Single connection, WAL mode — matches better-sqlite3's
/// single-writer usage, no connection pool needed for a single-user local app.
pub fn open(database_path: &Path) -> rusqlite::Result<Connection> {
    if let Some(parent) = database_path.parent() {
        fs::create_dir_all(parent).expect("failed to create data dir");
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }

    let conn = Connection::open(database_path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;

    migrations::run(&conn)?;

    Ok(conn)
}
