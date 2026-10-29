// Tests of the file saving command and the open, edit, save round trip (work order 5d98e365). They drive the
// functions the Tauri commands call, against real directories in the system temp directory.
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use dream_command_lib::commands::fs::{read, write, FsError, MAX_FILE_BYTES};

struct Dir {
    path: PathBuf,
}

static NEXT: AtomicU32 = AtomicU32::new(0);

impl Dir {
    fn new(label: &str) -> Dir {
        let path = std::env::temp_dir().join(format!("dcmd-rt-{}-{}-{}", label, std::process::id(), NEXT.fetch_add(1, Ordering::SeqCst)));
        fs::create_dir_all(&path).unwrap();
        Dir { path }
    }

    fn file(&self, rel: &str, contents: &[u8]) {
        let target = self.path.join(rel);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, contents).unwrap();
    }

    /// Every name in the directory, so a test can see that saving left nothing behind.
    fn names(&self) -> Vec<String> {
        let mut all: Vec<String> = fs::read_dir(&self.path).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        all.sort();
        all
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn opening_editing_and_saving_changes_the_edit_and_nothing_else() {
    let dir = Dir::new("round");
    let original = "alpha\nbeta\ngamma\n";
    dir.file("notes.txt", original.as_bytes());

    let opened = read(&dir.path, "notes.txt").unwrap();
    let edited = opened.text.replace("beta", "BETA!");
    write(&dir.path, "notes.txt", &edited, opened.bom, &opened.version).unwrap();

    assert_eq!(fs::read_to_string(dir.path.join("notes.txt")).unwrap(), "alpha\nBETA!\ngamma\n");
    let again = read(&dir.path, "notes.txt").unwrap();
    assert_eq!(again.text, edited);
}

#[test]
fn saving_what_was_opened_changes_no_byte_of_the_file() {
    let dir = Dir::new("same");
    // Windows line endings, a character outside Latin-1, a character outside the basic plane, no final newline.
    let bytes = "one\r\ntwo\r\n\u{4e2d}\u{1f600}\r\nlast".as_bytes();
    dir.file("crlf.txt", bytes);
    let opened = read(&dir.path, "crlf.txt").unwrap();
    write(&dir.path, "crlf.txt", &opened.text, opened.bom, &opened.version).unwrap();
    assert_eq!(fs::read(dir.path.join("crlf.txt")).unwrap(), bytes);
}

#[test]
fn a_byte_order_mark_is_written_back_exactly_when_the_file_had_one() {
    let dir = Dir::new("bom");
    dir.file("with.txt", b"\xEF\xBB\xBFhi");
    dir.file("without.txt", b"hi");
    let with = read(&dir.path, "with.txt").unwrap();
    write(&dir.path, "with.txt", "hello", with.bom, &with.version).unwrap();
    assert_eq!(fs::read(dir.path.join("with.txt")).unwrap(), b"\xEF\xBB\xBFhello");
    let without = read(&dir.path, "without.txt").unwrap();
    write(&dir.path, "without.txt", "hello", without.bom, &without.version).unwrap();
    assert_eq!(fs::read(dir.path.join("without.txt")).unwrap(), b"hello");
}

#[test]
fn saving_gives_the_new_version_and_the_next_save_with_it_succeeds() {
    let dir = Dir::new("chain");
    dir.file("a.txt", b"1");
    let opened = read(&dir.path, "a.txt").unwrap();
    let first = write(&dir.path, "a.txt", "22", false, &opened.version).unwrap();
    assert_ne!(first.version, opened.version, "the version is of the content on disk now");
    assert_eq!(first.version, read(&dir.path, "a.txt").unwrap().version, "what save returns is what a read would give");
    write(&dir.path, "a.txt", "333", false, &first.version).unwrap();
    assert_eq!(fs::read_to_string(dir.path.join("a.txt")).unwrap(), "333");
}

#[test]
fn saving_over_a_file_that_changed_since_it_was_read_is_refused_and_leaves_it_alone() {
    let dir = Dir::new("conflict");
    dir.file("a.txt", b"original");
    let opened = read(&dir.path, "a.txt").unwrap();
    // Someone else (a build, an agent, another editor) changes the file after it was opened.
    fs::write(dir.path.join("a.txt"), b"changed by someone else").unwrap();
    let before = dir.names();
    let result = write(&dir.path, "a.txt", "my edit", false, &opened.version);
    assert!(matches!(result, Err(FsError::Conflict(_))), "{result:?}");
    assert_eq!(fs::read_to_string(dir.path.join("a.txt")).unwrap(), "changed by someone else");
    assert_eq!(dir.names(), before, "a refused save leaves no temporary file");
}

#[test]
fn a_change_that_keeps_the_size_is_still_a_conflict() {
    let dir = Dir::new("samesize");
    dir.file("a.txt", b"abcd");
    let opened = read(&dir.path, "a.txt").unwrap();
    let target = dir.path.join("a.txt");
    fs::write(&target, b"wxyz").unwrap();
    // Even if the clock gave the new write the same time, the version must differ: push it on a second to be sure the
    // test is about the content check and not the clock's resolution.
    let file = fs::OpenOptions::new().write(true).open(&target).unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(5)).unwrap();
    drop(file);
    assert!(matches!(write(&dir.path, "a.txt", "mine", false, &opened.version), Err(FsError::Conflict(_))));
    assert_eq!(fs::read(&target).unwrap(), b"wxyz");
}

#[test]
fn a_same_size_rewrite_with_the_old_modified_time_restored_is_still_a_conflict() {
    // Another program changes the file and puts its old modified time back, as `rsync -t`, `cp -p` and `touch -r`
    // can: the size and the time are as they were, and only the content says the file is not the one that was read.
    let dir = Dir::new("samemtime");
    dir.file("a.txt", b"abcd");
    let target = dir.path.join("a.txt");
    let opened = read(&dir.path, "a.txt").unwrap();
    let original_time = fs::metadata(&target).unwrap().modified().unwrap();
    fs::write(&target, b"wxyz").unwrap();
    let file = fs::OpenOptions::new().write(true).open(&target).unwrap();
    file.set_modified(original_time).unwrap();
    drop(file);
    assert_eq!(fs::metadata(&target).unwrap().modified().unwrap(), original_time, "the control: the time was put back");
    assert_eq!(fs::metadata(&target).unwrap().len(), 4, "the control: the size is the same");

    let result = write(&dir.path, "a.txt", "mine", false, &opened.version);
    assert!(matches!(result, Err(FsError::Conflict(_))), "{result:?}");
    assert_eq!(fs::read(&target).unwrap(), b"wxyz", "the other program's text was overwritten");
    assert_eq!(dir.names(), ["a.txt"]);
}

#[test]
fn the_version_changes_with_the_content_and_not_with_a_read() {
    let dir = Dir::new("versions");
    dir.file("a.txt", b"abcd");
    let first = read(&dir.path, "a.txt").unwrap().version;
    assert_eq!(read(&dir.path, "a.txt").unwrap().version, first, "reading does not change the version");
    // the same size and the same time, different content
    let target = dir.path.join("a.txt");
    let time = fs::metadata(&target).unwrap().modified().unwrap();
    fs::write(&target, b"abce").unwrap();
    fs::OpenOptions::new().write(true).open(&target).unwrap().set_modified(time).unwrap();
    assert_ne!(read(&dir.path, "a.txt").unwrap().version, first);
    // and back again: the same bytes give the same version, which is what lets a save be told from a change
    fs::write(&target, b"abcd").unwrap();
    fs::OpenOptions::new().write(true).open(&target).unwrap().set_modified(time).unwrap();
    assert_eq!(read(&dir.path, "a.txt").unwrap().version, first);
}

#[test]
fn a_file_deleted_since_it_was_read_is_not_made_again() {
    let dir = Dir::new("deleted");
    dir.file("a.txt", b"x");
    let opened = read(&dir.path, "a.txt").unwrap();
    fs::remove_file(dir.path.join("a.txt")).unwrap();
    assert!(matches!(write(&dir.path, "a.txt", "back", false, &opened.version), Err(FsError::NotFound(_))));
    assert!(dir.names().is_empty(), "{:?}", dir.names());
}

#[test]
fn a_successful_save_leaves_no_temporary_file() {
    let dir = Dir::new("tmp");
    dir.file("a.txt", b"x");
    let before = dir.names();
    let opened = read(&dir.path, "a.txt").unwrap();
    write(&dir.path, "a.txt", "y", false, &opened.version).unwrap();
    assert_eq!(dir.names(), before);
}

#[test]
fn a_save_outside_the_folder_or_of_a_directory_or_a_device_is_refused() {
    let dir = Dir::new("refuse");
    let outside = Dir::new("refuse-outside");
    outside.file("target.txt", b"untouched");
    dir.file("sub/x.txt", b"x");
    let absolute = outside.path.join("target.txt").to_string_lossy().into_owned();
    for bad in ["../x.txt", "sub/../../x.txt", absolute.as_str(), "", "a\0b"] {
        assert!(matches!(write(&dir.path, bad, "pwned", false, "0-0"), Err(FsError::PathRefused(_))), "{bad:?}");
    }
    assert_eq!(fs::read_to_string(outside.path.join("target.txt")).unwrap(), "untouched");
    assert!(matches!(write(&dir.path, "sub", "text", false, "0-0"), Err(FsError::IsADirectory(_))));
    #[cfg(windows)]
    {
        assert!(matches!(write(&dir.path, "NUL", "text", false, "0-0"), Err(FsError::PathRefused(_))));
        assert!(matches!(write(&dir.path, "sub/x.txt:stream", "text", false, "0-0"), Err(FsError::PathRefused(_))));
    }
}

#[test]
fn a_save_through_a_link_that_leaves_the_folder_is_refused() {
    let dir = Dir::new("savelink");
    let outside = Dir::new("savelink-outside");
    outside.file("target.txt", b"untouched");
    let link = dir.path.join("out");
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&outside.path, &link).is_ok();
    #[cfg(windows)]
    let made = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(&link).arg(&outside.path).output().map(|o| o.status.success()).unwrap_or(false);
    assert!(made, "the test could not make a directory link, so it proves nothing");
    let result = write(&dir.path, "out/target.txt", "pwned", false, "0-0");
    assert!(matches!(result, Err(FsError::PathRefused(_))), "{result:?}");
    assert_eq!(fs::read_to_string(outside.path.join("target.txt")).unwrap(), "untouched");
}

#[cfg(unix)]
#[test]
fn a_file_that_is_itself_a_link_is_not_replaced_by_a_save() {
    let dir = Dir::new("filelink");
    dir.file("real.txt", b"real");
    std::os::unix::fs::symlink(dir.path.join("real.txt"), dir.path.join("alias.txt")).unwrap();
    let opened = read(&dir.path, "alias.txt").unwrap();
    let result = write(&dir.path, "alias.txt", "new", false, &opened.version);
    assert!(matches!(result, Err(FsError::PathRefused(_))), "{result:?}");
    assert!(fs::symlink_metadata(dir.path.join("alias.txt")).unwrap().file_type().is_symlink(), "the link was replaced by a file");
    assert_eq!(fs::read_to_string(dir.path.join("real.txt")).unwrap(), "real");
}

#[test]
fn a_read_only_file_is_refused_and_unchanged() {
    let dir = Dir::new("readonly");
    dir.file("ro.txt", b"locked");
    let target = dir.path.join("ro.txt");
    let opened = read(&dir.path, "ro.txt").unwrap();
    let mut permissions = fs::metadata(&target).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&target, permissions).unwrap();
    let result = write(&dir.path, "ro.txt", "unlocked", false, &opened.version);
    assert!(matches!(result, Err(FsError::ReadOnly(_))), "{result:?}");
    assert_eq!(fs::read_to_string(&target).unwrap(), "locked");
    let mut permissions = fs::metadata(&target).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    fs::set_permissions(&target, permissions).unwrap();
    assert_eq!(dir.names(), ["ro.txt"]);
}

#[cfg(unix)]
#[test]
fn a_save_keeps_the_files_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Dir::new("mode");
    dir.file("run.sh", b"#!/bin/sh\n");
    let target = dir.path.join("run.sh");
    fs::set_permissions(&target, fs::Permissions::from_mode(0o750)).unwrap();
    let opened = read(&dir.path, "run.sh").unwrap();
    write(&dir.path, "run.sh", "#!/bin/sh\necho hi\n", false, &opened.version).unwrap();
    assert_eq!(fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o750);
}

#[test]
fn text_over_the_limit_is_refused_and_the_file_is_unchanged() {
    let dir = Dir::new("toolarge");
    dir.file("a.txt", b"small");
    let opened = read(&dir.path, "a.txt").unwrap();
    let too_big = "x".repeat(MAX_FILE_BYTES as usize + 1);
    assert!(matches!(write(&dir.path, "a.txt", &too_big, false, &opened.version), Err(FsError::TooLarge(_))));
    assert_eq!(fs::read_to_string(dir.path.join("a.txt")).unwrap(), "small");
    assert_eq!(dir.names(), ["a.txt"]);
}

#[test]
fn a_save_of_nothing_makes_an_empty_file() {
    let dir = Dir::new("emptied");
    dir.file("a.txt", b"something");
    let opened = read(&dir.path, "a.txt").unwrap();
    write(&dir.path, "a.txt", "", false, &opened.version).unwrap();
    assert_eq!(fs::read(dir.path.join("a.txt")).unwrap(), b"");
}

#[test]
fn a_save_to_a_name_with_spaces_and_unicode_works() {
    let dir = Dir::new("names");
    dir.file("my notes \u{e9}.md", b"a");
    let opened = read(&dir.path, "my notes \u{e9}.md").unwrap();
    write(&dir.path, "my notes \u{e9}.md", "b", false, &opened.version).unwrap();
    assert_eq!(fs::read_to_string(dir.path.join("my notes \u{e9}.md")).unwrap(), "b");
}

#[test]
fn a_file_with_a_long_name_can_be_saved() {
    let dir = Dir::new("longname");
    // Long enough that a temporary name built from it would pass the 255-byte limit of a name on most file systems.
    let name = format!("{}.txt", "n".repeat(230));
    dir.file(&name, b"before");
    let opened = read(&dir.path, &name).unwrap();
    write(&dir.path, &name, "after", false, &opened.version).unwrap();
    assert_eq!(fs::read_to_string(dir.path.join(&name)).unwrap(), "after");
    assert_eq!(dir.names(), [name]);
}

#[test]
fn a_same_size_rewrite_that_differs_only_late_in_the_file_is_still_a_conflict() {
    // The whole content is hashed, not its start: a change at byte 150 of a 300-byte file, same size, same time.
    let dir = Dir::new("latebyte");
    let original: Vec<u8> = (0..300u32).map(|i| b'a' + (i % 26) as u8).collect();
    dir.file("a.txt", &original);
    let target = dir.path.join("a.txt");
    let opened = read(&dir.path, "a.txt").unwrap();
    let time = fs::metadata(&target).unwrap().modified().unwrap();
    let mut changed = original.clone();
    changed[150] = b'#';
    fs::write(&target, &changed).unwrap();
    fs::OpenOptions::new().write(true).open(&target).unwrap().set_modified(time).unwrap();
    let result = write(&dir.path, "a.txt", "mine", false, &opened.version);
    assert!(matches!(result, Err(FsError::Conflict(_))), "{result:?}");
    assert_eq!(fs::read(&target).unwrap(), changed);
}

#[test]
fn a_file_with_a_byte_order_mark_can_be_saved_twice_in_a_row() {
    // The version a save returns is of the bytes it wrote, mark included, so the next save is not a conflict.
    let dir = Dir::new("bomtwice");
    dir.file("bom.txt", b"\xEF\xBB\xBFfirst");
    let opened = read(&dir.path, "bom.txt").unwrap();
    assert!(opened.bom);
    let one = write(&dir.path, "bom.txt", "second", true, &opened.version).unwrap();
    assert_eq!(one.version, read(&dir.path, "bom.txt").unwrap().version, "what save returns is what a read gives, mark included");
    write(&dir.path, "bom.txt", "third", true, &one.version).expect("a second save with the version the first gave back");
    assert_eq!(fs::read(dir.path.join("bom.txt")).unwrap(), b"\xEF\xBB\xBFthird");
}
