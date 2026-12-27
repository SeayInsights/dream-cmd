// Making, renaming and deleting in the file tree (work order 17cc0d46, review item 23). Against real directories in the temp directory.
// What must hold: nothing is replaced, nothing leaves the folder, and a delete never takes the folder, a .git folder or a link's target.
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use dream_command_lib::commands::fs::FsError;
use dream_command_lib::commands::fs_ops::{create, delete, rename, NewKind};

struct Dir(PathBuf);
static NEXT: AtomicU32 = AtomicU32::new(0);
impl Dir {
    fn new() -> Dir {
        let path = std::env::temp_dir().join(format!("dcmd-fsops-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::SeqCst)));
        fs::create_dir_all(path.join("root")).unwrap();
        Dir(path)
    }
    fn root(&self) -> PathBuf {
        self.0.join("root")
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn create_makes_an_empty_file_or_a_folder_and_never_replaces_or_leaves_the_folder() {
    let d = Dir::new();
    let root = d.root();
    fs::create_dir(root.join("src")).unwrap();
    create(&root, "src/new.txt", NewKind::File).unwrap();
    create(&root, "src/sub", NewKind::Directory).unwrap();
    assert_eq!(fs::read(root.join("src/new.txt")).unwrap(), b"");
    assert!(root.join("src/sub").is_dir());
    fs::write(root.join("keep.txt"), "mine").unwrap();
    assert!(matches!(create(&root, "keep.txt", NewKind::File), Err(FsError::Conflict(_))));
    assert_eq!(fs::read_to_string(root.join("keep.txt")).unwrap(), "mine", "a taken name is not replaced");
    for bad in ["../out.txt", "src/../../out.txt", "/abs.txt", "missing/dir/f.txt", "bad.", ""] {
        assert!(create(&root, bad, NewKind::File).is_err(), "{bad:?}");
    }
    assert!(!d.0.join("out.txt").exists());
}

#[test]
fn rename_moves_inside_the_folder_and_refuses_to_overwrite_to_leave_or_to_go_into_itself() {
    let d = Dir::new();
    let root = d.root();
    fs::create_dir_all(root.join("a/inner")).unwrap();
    fs::write(root.join("a/f.txt"), "one").unwrap();
    fs::write(root.join("b.txt"), "two").unwrap();
    rename(&root, "a/f.txt", "g.txt").unwrap();
    assert_eq!(fs::read_to_string(root.join("g.txt")).unwrap(), "one");
    assert!(!root.join("a/f.txt").exists());
    assert!(matches!(rename(&root, "g.txt", "b.txt"), Err(FsError::Conflict(_))));
    assert_eq!(fs::read_to_string(root.join("b.txt")).unwrap(), "two", "the file that was there is untouched");
    assert!(rename(&root, "g.txt", "../escaped.txt").is_err());
    assert!(!d.0.join("escaped.txt").exists());
    assert!(rename(&root, "a", "a/inner/a").is_err(), "a folder into itself");
    assert!(rename(&root, "nothing.txt", "x.txt").is_err());
}

#[test]
fn delete_removes_a_file_or_a_folder_and_never_the_folder_itself_a_git_folder_or_what_a_link_points_at() {
    let d = Dir::new();
    let root = d.root();
    fs::create_dir_all(root.join("dir/deep")).unwrap();
    fs::write(root.join("dir/deep/f.txt"), "x").unwrap();
    fs::write(root.join("one.txt"), "x").unwrap();
    delete(&root, "one.txt").unwrap();
    delete(&root, "dir").unwrap();
    assert!(!root.join("one.txt").exists() && !root.join("dir").exists());
    assert!(delete(&root, "").is_err());
    assert!(delete(&root, ".").is_err());
    assert!(root.exists());
    fs::create_dir_all(root.join("sub/.git")).unwrap();
    fs::write(root.join("sub/.git/HEAD"), "ref").unwrap();
    assert!(matches!(delete(&root, "sub/.git"), Err(FsError::PathRefused(_))));
    assert!(root.join("sub/.git/HEAD").exists());
    assert!(delete(&root, "../root").is_err());
    // a link is removed and what it pointed at stays; skipped where this machine may not make links
    let outside = d.0.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("precious.txt"), "keep").unwrap();
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&outside, root.join("link")).is_ok();
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_dir(&outside, root.join("link")).is_ok();
    if linked {
        let _ = delete(&root, "link");
        assert!(outside.join("precious.txt").exists(), "the target of a link survives a delete of the link");
    }
}
