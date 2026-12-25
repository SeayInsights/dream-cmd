//! Add a Dream Studio project by creating its folder, then registering that folder.
//!
//! Removal from the menu is a window preference. This command does not delete a project,
//! its work orders, or the folder on disk.

use std::path::{Path, PathBuf};

use super::db::{dream_studio_db_path, open_db_at};
use super::ds_write::{write_confirmed, DreamStudio, Limits};

#[derive(serde::Serialize)]
pub struct AddedProject {
    pub id: String,
    pub name: String,
    pub path: String,
}

/// The folder name created from a project name. Spaces become hyphens. A name with no
/// usable letters becomes `project`.
pub fn folder_segment(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            out.push(c);
        } else if c.is_whitespace() && !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() { "project".to_string() } else { trimmed }
}

fn norm(path: &str) -> String {
    let slashes = path.trim().trim_start_matches("\\\\?\\").replace('\\', "/");
    let slashes = slashes.trim_end_matches('/');
    if slashes.len() >= 2 && slashes.as_bytes()[1] == b':' { slashes.to_lowercase() } else { slashes.to_string() }
}

/// Create `parent/<segment>` for `name`. An existing empty folder is reused. Anything else
/// already at that path is refused, and the message says what to change.
pub fn prepare_project_folder(name: &str, parent: &str) -> Result<(String, PathBuf), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Enter a project name.".into());
    }
    if name.chars().count() > 80 {
        return Err("Use a name of 80 characters or fewer.".into());
    }
    if name.chars().any(|c| c.is_control() || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')) {
        return Err(r#"Use a name without \ / : * ? " < > |."#.into());
    }
    let parent = Path::new(parent.trim());
    if parent.as_os_str().is_empty() || !parent.is_dir() {
        return Err(format!(
            "Folder location must be an existing folder. The new project folder is created inside it. {} is not one.",
            parent.display()
        ));
    }
    let segment = folder_segment(name);
    let dest = parent.join(&segment);
    if dest.exists() {
        let empty = dest.is_dir() && std::fs::read_dir(&dest).map(|mut entries| entries.next().is_none()).unwrap_or(false);
        if !empty {
            return Err(format!(
                "A folder named {segment} already exists in {}. Choose another name or another location.",
                parent.display()
            ));
        }
    } else if let Err(error) = std::fs::create_dir(&dest) {
        return Err(format!(
            "The folder could not be created at {}. {error} Choose a location you can write to.",
            dest.display()
        ));
    }
    Ok((name.to_string(), dest))
}

fn project_at_path(database: &Path, folder: &Path) -> Result<Option<AddedProject>, String> {
    let connection = open_db_at(database)?;
    let mut statement = connection
        .prepare("SELECT project_id, name, project_path FROM business_projects WHERE project_path IS NOT NULL AND TRIM(project_path) != '' AND status NOT IN ('deleted', 'archived')")
        .map_err(|error| format!("Dream Studio projects could not be read: {error}"))?;
    let target = norm(&folder.to_string_lossy());
    let rows = statement
        .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?)))
        .map_err(|error| format!("Dream Studio projects could not be read: {error}"))?;
    for row in rows {
        let (id, name, path) = row.map_err(|error| format!("Dream Studio projects could not be read: {error}"))?;
        if norm(&path) == target {
            return Ok(Some(AddedProject { id, name, path: folder.to_string_lossy().to_string() }));
        }
    }
    Ok(None)
}

fn project_by_description(database: &Path, description: &str, folder: &Path) -> Result<Option<AddedProject>, String> {
    let connection = open_db_at(database)?;
    let mut statement = connection
        .prepare("SELECT project_id, name FROM business_projects WHERE description = ?1 AND status != 'deleted'")
        .map_err(|error| format!("The new project could not be confirmed because Dream Studio's project table could not be read: {error}"))?;
    let mut rows = statement
        .query([description])
        .map_err(|error| format!("The new project could not be confirmed: {error}"))?;
    if let Some(row) = rows.next().map_err(|error| format!("The new project could not be confirmed: {error}"))? {
        return Ok(Some(AddedProject {
            id: row.get(0).map_err(|error| error.to_string())?,
            name: row.get(1).map_err(|error| error.to_string())?,
            path: folder.to_string_lossy().to_string(),
        }));
    }
    Ok(None)
}

pub fn add_project_at(database: &Path, ds: &DreamStudio, name: &str, parent: &str) -> Result<AddedProject, String> {
    let (name, folder) = prepare_project_folder(name, parent)?;
    if let Some(existing) = project_at_path(database, &folder)? {
        return Ok(existing);
    }
    let found = std::sync::Mutex::new(None);
    let registered = write_confirmed(ds, &Limits::default(), |token| {
        vec![
            "project".into(),
            "register".into(),
            "--name".into(),
            name.clone(),
            "--path".into(),
            folder.to_string_lossy().to_string(),
            "--description".into(),
            format!("Dream Command project {}", token.as_str()),
        ]
    }, |token| {
        match project_by_description(database, &format!("Dream Command project {}", token.as_str()), &folder) {
            Ok(Some(project)) => {
                *found.lock().map_err(|_| "the new project could not be kept".to_string())? = Some(project);
                Ok(true)
            }
            Ok(None) => Ok(false),
            Err(error) => Err(error),
        }
    });
    match registered {
        Ok(_) => found.into_inner().map_err(|_| "the new project could not be kept".to_string())?.ok_or_else(|| "Dream Studio registered the project, but the new row could not be read back.".to_string()),
        Err(error) => Err(format!(
            "The folder was created at {}, but Dream Studio did not register it: {error}. An empty folder can be used again with the same name and location.",
            folder.display()
        )),
    }
}

#[tauri::command]
pub async fn project_add(name: String, parent: String) -> Result<AddedProject, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ds = DreamStudio::locate().map_err(|error| error.to_string())?;
        add_project_at(&dream_studio_db_path()?, &ds, &name, &parent)
    })
    .await
    .map_err(|error| format!("Adding the project did not finish: {error}"))?
}

#[cfg(test)]
mod tests {
    use super::{folder_segment, prepare_project_folder};

    #[test]
    fn a_name_becomes_one_folder_segment() {
        assert_eq!(folder_segment("River Notes"), "River-Notes");
        assert_eq!(folder_segment("***"), "project");
    }

    #[test]
    fn an_empty_name_says_to_enter_one() {
        let error = prepare_project_folder("  ", "C:\\").unwrap_err();
        assert!(error.contains("Enter a project name"));
    }

    #[test]
    fn a_new_project_folder_is_created_inside_the_location_and_an_occupied_name_is_refused() {
        let parent = std::env::temp_dir().join(format!("dc-project-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&parent);
        std::fs::create_dir_all(&parent).unwrap();
        let (name, path) = prepare_project_folder("River Notes", &parent.to_string_lossy()).unwrap();
        assert_eq!(name, "River Notes");
        assert!(path.ends_with("River-Notes"));
        assert!(path.is_dir());
        std::fs::write(path.join("keep.txt"), "x").unwrap();
        let error = prepare_project_folder("River Notes", &parent.to_string_lossy()).unwrap_err();
        assert!(error.contains("already exists"), "{error}");
        let missing = prepare_project_folder("Another", &parent.join("missing").to_string_lossy()).unwrap_err();
        assert!(missing.contains("existing folder"), "{missing}");
        std::fs::remove_dir_all(&parent).ok();
    }
}
