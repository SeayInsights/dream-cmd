// Tests of the file listing and reading commands (work order 5d98e365). They drive the functions the Tauri
// commands call, against real directories in the system temp directory.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use dream_command_lib::commands::fs::{list, read, FsError, FsKind, MAX_ENTRIES, MAX_FILE_BYTES};

/// A throwaway directory, removed when the test is done.
struct Dir {
    path: PathBuf,
}

static NEXT: AtomicU32 = AtomicU32::new(0);

impl Dir {
    fn new(label: &str) -> Dir {
        let path = std::env::temp_dir().join(format!("dcmd-fs-{}-{}-{}", label, std::process::id(), NEXT.fetch_add(1, Ordering::SeqCst)));
        fs::create_dir_all(&path).unwrap();
        Dir { path }
    }

    fn file(&self, rel: &str, contents: &[u8]) -> &Dir {
        let target = self.path.join(rel);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, contents).unwrap();
        self
    }

    fn dir(&self, rel: &str) -> &Dir {
        fs::create_dir_all(self.path.join(rel)).unwrap();
        self
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn names(listing: &dream_command_lib::commands::fs::FsListing) -> Vec<&str> {
    listing.entries.iter().map(|e| e.name.as_str()).collect()
}

#[test]
fn a_listing_puts_directories_first_then_names_in_order_ignoring_case() {
    let dir = Dir::new("order");
    // "Zed" sorts before "alpha" by bytes and after it by name ignoring case; "Docs" before "src" likewise.
    dir.file("b.txt", b"b").file("A.txt", b"a").file("c.txt", b"c").file("Zed.txt", b"z").file("alpha.txt", b"a").dir("src").dir("Docs");
    let listing = list(&dir.path, "", false).unwrap();
    assert_eq!(names(&listing), ["Docs", "src", "A.txt", "alpha.txt", "b.txt", "c.txt", "Zed.txt"]);
    assert_eq!(listing.entries[0].kind, FsKind::Directory);
    assert_eq!(listing.entries[2].kind, FsKind::File);
    assert!(!listing.truncated);
    assert_eq!(listing.total, 7);
}

#[test]
fn a_listing_reads_one_directory_and_not_what_is_under_it() {
    let dir = Dir::new("shallow");
    dir.file("src/deep/file.rs", b"x").file("top.txt", b"t");
    let top = list(&dir.path, "", false).unwrap();
    assert_eq!(names(&top), ["src", "top.txt"]);
    let src = list(&dir.path, "src", false).unwrap();
    assert_eq!(names(&src), ["deep"]);
    let deep = list(&dir.path, "src/deep", false).unwrap();
    assert_eq!(names(&deep), ["file.rs"]);
}

#[test]
fn a_file_lists_with_its_size() {
    let dir = Dir::new("size");
    dir.file("five.txt", b"12345");
    let listing = list(&dir.path, "", false).unwrap();
    assert_eq!(listing.entries[0].size, Some(5));
    dir.dir("folder");
    let listing = list(&dir.path, "", false).unwrap();
    let folder = listing.entries.iter().find(|e| e.name == "folder").unwrap();
    assert_eq!(folder.size, None);
}

#[test]
fn node_modules_target_and_dot_git_are_skipped_and_the_listing_says_so() {
    let dir = Dir::new("heavy");
    dir.file("node_modules/x/index.js", b"x").dir("target").dir(".git").file("keep.txt", b"k");
    let listing = list(&dir.path, "", false).unwrap();
    assert_eq!(names(&listing), ["keep.txt"]);
    assert_eq!(listing.total, 1, "the skipped folders are not counted among the entries");
    assert_eq!(listing.hidden, [".git", "node_modules", "target"]);
    assert!(listing.notices.iter().any(|n| n.contains("node_modules") && n.contains("target") && n.contains(".git")), "{:?}", listing.notices);
}

#[test]
fn asking_for_everything_shows_the_skipped_folders_and_hides_nothing() {
    let dir = Dir::new("all");
    dir.dir("node_modules").dir("target").dir(".git").file("keep.txt", b"k");
    let listing = list(&dir.path, "", true).unwrap();
    assert_eq!(names(&listing), [".git", "node_modules", "target", "keep.txt"]);
    assert!(listing.hidden.is_empty());
    assert!(listing.notices.is_empty(), "{:?}", listing.notices);
}

#[test]
fn only_the_named_folders_are_skipped_not_files_or_other_names_that_contain_them() {
    let dir = Dir::new("lookalike");
    dir.file("target", b"a file called target").dir("node_modules_old").dir("targets").file("a.txt", b"a");
    let listing = list(&dir.path, "", false).unwrap();
    assert_eq!(names(&listing), ["node_modules_old", "targets", "a.txt", "target"]);
    assert!(listing.hidden.is_empty());
}

#[test]
fn a_listing_is_cut_at_the_limit_and_says_how_many_there_were() {
    let dir = Dir::new("cut");
    for i in 0..(MAX_ENTRIES + 7) {
        fs::write(dir.path.join(format!("f{i:05}.txt")), b"").unwrap();
    }
    let listing = list(&dir.path, "", false).unwrap();
    assert_eq!(listing.entries.len(), MAX_ENTRIES);
    assert!(listing.truncated);
    assert_eq!(listing.total, MAX_ENTRIES + 7);
    assert_eq!(listing.entries[0].name, "f00000.txt", "the cut keeps the first names in order");
}

#[test]
fn a_listing_of_a_file_or_of_nothing_is_an_error_that_says_which() {
    let dir = Dir::new("notdir");
    dir.file("a.txt", b"a");
    assert!(matches!(list(&dir.path, "a.txt", false), Err(FsError::NotADirectory(_))));
    assert!(matches!(list(&dir.path, "missing", false), Err(FsError::NotFound(_))));
    assert!(matches!(list(&dir.path.join("missing-root"), "", false), Err(FsError::NotADirectory(_))));
    assert!(matches!(list(&dir.path.join("a.txt"), "", false), Err(FsError::NotADirectory(_))));
}

fn refused(result: Result<impl std::fmt::Debug, FsError>) -> String {
    match result {
        Err(FsError::PathRefused(why)) => why,
        other => panic!("expected the path to be refused, got {other:?}"),
    }
}

#[test]
fn a_path_that_leaves_the_folder_is_refused_everywhere() {
    let dir = Dir::new("escape");
    dir.file("inside.txt", b"i").dir("sub");
    let outside = Dir::new("outside");
    outside.file("secret.txt", b"secret");
    let absolute_outside = outside.path.join("secret.txt").to_string_lossy().into_owned();

    for bad in ["..", "../x", "sub/../..", "sub/../../x", "./../x", &absolute_outside] {
        refused(read(&dir.path, bad));
        refused(list(&dir.path, bad, false));
    }
    refused(read(&dir.path, ""));
    refused(read(&dir.path, "a\0b"));
    refused(list(&dir.path, "a\0b", false));
    refused(read(&dir.path, "/etc/passwd"));
    refused(read(&dir.path, "C:/Windows/win.ini"));
    refused(read(&dir.path, "C:win.ini"));
}

#[cfg(windows)]
#[test]
fn on_windows_a_backslash_is_a_separator_and_cannot_be_used_to_leave() {
    let dir = Dir::new("backslash");
    dir.file("inside.txt", b"i");
    refused(read(&dir.path, "..\\x"));
    refused(read(&dir.path, "sub\\..\\..\\x"));
    refused(read(&dir.path, "\\Windows\\win.ini"));
    refused(read(&dir.path, "\\\\server\\share\\x"));
}

#[cfg(windows)]
#[test]
fn on_windows_device_names_and_alternate_streams_are_refused() {
    let dir = Dir::new("devices");
    dir.file("a.txt", b"a");
    for bad in ["NUL", "nul.txt", "sub/CON", "COM1", "lpt9.log", "AUX.md", "a.txt:stream", "a.txt::$DATA"] {
        refused(read(&dir.path, bad));
    }
    // A name that only starts like one is an ordinary name.
    dir.file("console.txt", b"c").file("nullable.txt", b"n");
    assert_eq!(read(&dir.path, "console.txt").unwrap().text, "c");
    assert_eq!(read(&dir.path, "nullable.txt").unwrap().text, "n");
}

/// Makes `link` inside `dir` point at `target`, as a directory link that needs no special privilege where it can.
fn link_dir(dir: &Dir, link: &str, target: &Path) -> bool {
    let link_path = dir.path.join(link);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, &link_path).is_ok()
    }
    #[cfg(windows)]
    {
        // A junction needs no privilege, unlike a symbolic link, and is what Windows tools make for directories.
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link_path)
            .arg(target)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
}

#[test]
fn a_directory_link_that_points_outside_the_folder_is_refused_not_followed() {
    let dir = Dir::new("link");
    let outside = Dir::new("linktarget");
    outside.file("secret.txt", b"secret").dir("nested");
    assert!(link_dir(&dir, "out", &outside.path), "the test could not make a directory link, so it proves nothing");
    refused(read(&dir.path, "out/secret.txt"));
    refused(list(&dir.path, "out", false));
    refused(list(&dir.path, "out/nested", false));
}

#[test]
fn a_directory_link_that_points_inside_the_folder_is_followed() {
    let dir = Dir::new("linkin");
    dir.file("real/a.txt", b"a");
    assert!(link_dir(&dir, "alias", &dir.path.join("real")), "the test could not make a directory link, so it proves nothing");
    assert_eq!(read(&dir.path, "alias/a.txt").unwrap().text, "a");
}

#[cfg(unix)]
#[test]
fn a_file_link_that_points_outside_the_folder_is_refused_and_listed_as_a_link() {
    let dir = Dir::new("filelink");
    let outside = Dir::new("filelinktarget");
    outside.file("secret.txt", b"secret");
    std::os::unix::fs::symlink(outside.path.join("secret.txt"), dir.path.join("peek.txt")).unwrap();
    refused(read(&dir.path, "peek.txt"));
    let listing = list(&dir.path, "", false).unwrap();
    assert_eq!(listing.entries[0].kind, FsKind::Link);
}

#[test]
fn reading_gives_the_text_exactly_with_a_version() {
    let dir = Dir::new("read");
    let text = "line one\r\nline two\n\u{e9}\u{4e2d}\u{1f600} no final newline";
    dir.file("t.txt", text.as_bytes());
    let file = read(&dir.path, "t.txt").unwrap();
    assert_eq!(file.text, text);
    assert!(!file.bom);
    assert_eq!(file.size, text.len() as u64);
    assert!(!file.version.is_empty());
    assert_eq!(read(&dir.path, "t.txt").unwrap().version, file.version, "an unchanged file has an unchanged version");
}

#[test]
fn a_byte_order_mark_is_taken_off_the_text_and_reported() {
    let dir = Dir::new("bom");
    dir.file("bom.txt", b"\xEF\xBB\xBFhello");
    let file = read(&dir.path, "bom.txt").unwrap();
    assert_eq!(file.text, "hello");
    assert!(file.bom);
    assert_eq!(file.size, 8, "the size is the file's, mark included");
}

#[test]
fn an_empty_file_reads_as_empty_text() {
    let dir = Dir::new("empty");
    dir.file("e.txt", b"");
    let file = read(&dir.path, "e.txt").unwrap();
    assert_eq!(file.text, "");
    assert_eq!(file.size, 0);
}

#[test]
fn a_file_that_is_not_text_is_refused_not_shown_damaged() {
    let dir = Dir::new("binary");
    dir.file("zero.bin", b"abc\0def").file("latin1.txt", b"caf\xE9").file("png.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR");
    // Valid UTF-8 with a NUL byte: refused for the NUL, which the other two do not prove.
    dir.file("nul-in-utf8.txt", b"valid text\0more valid text");
    for name in ["zero.bin", "latin1.txt", "png.png", "nul-in-utf8.txt"] {
        assert!(matches!(read(&dir.path, name), Err(FsError::NotText(_))), "{name}");
    }
}

#[test]
fn a_file_over_the_limit_is_refused_by_size_before_it_is_read() {
    let dir = Dir::new("big");
    let target = dir.path.join("big.txt");
    let file = fs::File::create(&target).unwrap();
    file.set_len(MAX_FILE_BYTES + 1).unwrap();
    drop(file);
    assert!(matches!(read(&dir.path, "big.txt"), Err(FsError::TooLarge(_))));
    // At the limit exactly it is read.
    let file = fs::OpenOptions::new().write(true).open(&target).unwrap();
    file.set_len(MAX_FILE_BYTES).unwrap();
    drop(file);
    let at_limit = fs::read(&target).map(|b| b.len() as u64).unwrap();
    assert_eq!(at_limit, MAX_FILE_BYTES);
    // (all NUL bytes, so it is refused as binary rather than as too large)
    assert!(matches!(read(&dir.path, "big.txt"), Err(FsError::NotText(_))));
}

#[test]
fn reading_a_directory_or_a_missing_file_says_which() {
    let dir = Dir::new("kinds");
    dir.dir("sub");
    assert!(matches!(read(&dir.path, "sub"), Err(FsError::IsADirectory(_))));
    assert!(matches!(read(&dir.path, "nope.txt"), Err(FsError::NotFound(_))));
    assert!(matches!(read(&dir.path, "sub/nope.txt"), Err(FsError::NotFound(_))));
}

#[test]
fn an_error_names_the_path_the_caller_asked_for_not_the_machine_path() {
    let dir = Dir::new("message");
    let message = read(&dir.path, "gone.txt").unwrap_err().to_string();
    assert!(message.contains("gone.txt"), "{message}");
    assert!(!message.contains(&dir.path.to_string_lossy().into_owned()), "the message leaks the folder's full path: {message}");
}

// Not on macOS: its file system (APFS) refuses a name that is not valid UTF-8 ("Illegal byte sequence"), so the situation this
// tests cannot arise there.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn a_name_that_is_not_text_is_counted_and_reported_not_dropped_silently() {
    use std::os::unix::ffi::OsStrExt;
    let dir = Dir::new("badname");
    dir.file("ok.txt", b"o");
    fs::write(dir.path.join(std::ffi::OsStr::from_bytes(b"bad\xFFname")), b"x").unwrap();
    let listing = list(&dir.path, "", false).unwrap();
    assert_eq!(names(&listing), ["ok.txt"]);
    assert!(listing.notices.iter().any(|n| n.contains("1") && n.contains("name")), "{:?}", listing.notices);
}

#[cfg(unix)]
fn make_fifo(path: &Path) {
    let status = std::process::Command::new("mkfifo").arg(path).status().expect("mkfifo must be installed to run this test");
    assert!(status.success());
}

/// Runs `call` on another thread and fails the test, instead of hanging it, if it does not return in time.
#[cfg(unix)]
fn within_five_seconds<T: Send + 'static>(what: &str, call: impl FnOnce() -> T + Send + 'static) -> T {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(call());
    });
    receiver.recv_timeout(std::time::Duration::from_secs(5)).unwrap_or_else(|_| panic!("{what} did not return: it is waiting on a pipe"))
}

#[cfg(unix)]
#[test]
fn a_named_pipe_is_refused_at_once_not_waited_on_and_is_listed_as_something_else() {
    let dir = Dir::new("fifo");
    make_fifo(&dir.path.join("pipe"));
    dir.file("ok.txt", b"o");
    let root = dir.path.clone();
    let read_result = within_five_seconds("reading the pipe", move || read(&root, "pipe"));
    assert!(matches!(read_result, Err(FsError::PathRefused(_))), "{read_result:?}");
    let root = dir.path.clone();
    let write_result = within_five_seconds("saving to the pipe", move || dream_command_lib::commands::fs::write(&root, "pipe", "x", false, "0-0"));
    assert!(matches!(write_result, Err(FsError::PathRefused(_))), "{write_result:?}");
    let listing = list(&dir.path, "", false).unwrap();
    let pipe = listing.entries.iter().find(|e| e.name == "pipe").unwrap();
    assert_eq!(pipe.kind, FsKind::Other);
}
