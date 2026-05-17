use rusqlite::Connection;
use std::path::PathBuf;

pub fn dream_studio_db_path() -> Result<PathBuf, String> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map_err(|_| "Cannot resolve home directory".to_string())?;
    Ok(PathBuf::from(home).join(".dream-studio").join("state").join("studio.db"))
}

pub fn open_db() -> Result<Connection, String> {
    let path = dream_studio_db_path()?;
    if !path.exists() {
        return Err(format!("Dream Studio database not found at {}", path.display()));
    }
    Connection::open_with_flags(
        &path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("Failed to open Dream Studio database: {e}"))
}
