//! Which Dream Studio project a session folder is, when exactly one row says so.
//!
//! A session is not given a project id at start. The report looks the folder up in
//! `business_projects.project_path`. An edit session runs in a worktree under that
//! folder, so a folder that is not itself a project is the nearest parent that is.
//! No row, or more than one row for the same folder, means the report names no
//! project. A guess would attach the turn to the wrong project.

use std::path::{Path, PathBuf};

use rusqlite::Connection;

enum Hit {
    None,
    One(String),
    Many,
}

/// The one project whose stored folder is this session's folder, or the nearest parent that is one project.
pub fn project_id_for_folder(db: &Connection, cwd: &str) -> Option<String> {
    let mut folder = PathBuf::from(canonical(cwd)?);
    let stored = stored_projects(db)?;
    loop {
        match hit(&stored, &folder) {
            Hit::One(id) => return Some(id),
            Hit::Many => return None,
            Hit::None => {
                let Some(parent) = folder.parent() else { return None };
                if parent.as_os_str().is_empty() || parent == folder {
                    return None;
                }
                folder = parent.to_path_buf();
            }
        }
    }
}

fn stored_projects(db: &Connection) -> Option<Vec<(String, String)>> {
    let has_column: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('business_projects') WHERE name = 'project_path'",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);
    if has_column == 0 {
        return None;
    }
    let mut statement = db
        .prepare(
            "SELECT project_id, project_path FROM business_projects WHERE status != 'deleted' AND project_path IS NOT NULL AND TRIM(project_path) != ''",
        )
        .ok()?;
    let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))).ok()?;
    let mut stored = Vec::new();
    for row in rows {
        let Ok((id, path)) = row else { continue };
        let Some(folder) = canonical(&path) else { continue };
        stored.push((id, folder));
    }
    Some(stored)
}

fn hit(stored: &[(String, String)], folder: &Path) -> Hit {
    let wanted = folder.to_string_lossy();
    let mut found = None;
    for (id, path) in stored {
        if path != wanted.as_ref() {
            continue;
        }
        if found.is_some() {
            return Hit::Many;
        }
        found = Some(id.clone());
    }
    match found {
        Some(id) => Hit::One(id),
        None => Hit::None,
    }
}

fn canonical(folder: &str) -> Option<String> {
    let resolved = std::fs::canonicalize(folder).ok()?;
    if !resolved.is_dir() {
        return None;
    }
    strip_verbatim(&resolved).to_str().map(str::to_string)
}

fn strip_verbatim(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        let drive = rest.as_bytes();
        if drive.len() >= 3 && drive[0].is_ascii_alphabetic() && drive[1] == b':' && drive[2] == b'\\' {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_matching_folder_is_the_project_and_two_matches_are_not() {
        let root = std::env::temp_dir().join(format!("dc-project-match-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let one = root.join("one");
        let two = root.join("two");
        std::fs::create_dir_all(&one).unwrap();
        std::fs::create_dir_all(&two).unwrap();
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE business_projects (project_id TEXT, status TEXT, project_path TEXT);
             INSERT INTO business_projects VALUES ('p1','active', NULL), ('gone','deleted', NULL);",
        )
        .unwrap();
        assert_eq!(project_id_for_folder(&db, &one.to_string_lossy()), None);
        db.execute("UPDATE business_projects SET project_path = ?1 WHERE project_id = 'p1'", [one.to_string_lossy().to_string()]).unwrap();
        assert_eq!(project_id_for_folder(&db, &one.to_string_lossy()).as_deref(), Some("p1"));
        let nested = one.join(".dream-command").join("sessions").join("s1");
        std::fs::create_dir_all(&nested).unwrap();
        assert_eq!(project_id_for_folder(&db, &nested.to_string_lossy()).as_deref(), Some("p1"), "a worktree under the project is that project");
        assert_eq!(project_id_for_folder(&db, &two.to_string_lossy()), None);
        db.execute("INSERT INTO business_projects VALUES ('p2','active', ?1)", [one.to_string_lossy().to_string()]).unwrap();
        assert_eq!(project_id_for_folder(&db, &one.to_string_lossy()), None, "two rows for one folder is not a guess");
        let _ = std::fs::remove_dir_all(&root);
    }
}
