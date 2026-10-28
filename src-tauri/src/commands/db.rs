use rusqlite::Connection;
use std::path::{Path, PathBuf};

pub fn dream_studio_db_path() -> Result<PathBuf, String> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map_err(|_| "Cannot resolve home directory".to_string())?;
    Ok(PathBuf::from(home).join(".dream-studio").join("state").join("studio.db"))
}

pub fn open_db() -> Result<Connection, String> {
    open_db_at(&dream_studio_db_path()?)
}

/// Opens a Dream Studio database read-only. Every connection the bridge makes goes
/// through here, so a write through the bridge fails at the SQLite layer.
pub fn open_db_at(path: &Path) -> Result<Connection, String> {
    if !path.exists() {
        return Err(format!("Dream Studio database not found at {}", path.display()));
    }
    let conn = Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("Failed to open Dream Studio database: {e}"))?;
    // Dream Studio writes this database while the app reads it; wait up to 10 s (rusqlite's own
    // default is 5 s) instead of failing.
    conn.busy_timeout(std::time::Duration::from_secs(10))
        .map_err(|e| format!("Failed to set the database busy timeout: {e}"))?;
    Ok(conn)
}

/// Seconds since the Unix epoch by the wall clock. The one clock every command stamps with.
pub fn now_epoch_secs() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
