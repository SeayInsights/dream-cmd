// Quick open and search (work order dbc4abd3, review items 26 and 27), against real directories in the temp directory.
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use dream_command_lib::commands::fs_search::{find, search, MAX_SEARCH_FILE};

struct Dir(PathBuf);
static NEXT: AtomicU32 = AtomicU32::new(0);
impl Dir {
    fn new() -> Dir {
        let path = std::env::temp_dir().join(format!("dcmd-fssearch-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::SeqCst)));
        fs::create_dir_all(&path).unwrap();
        Dir(path)
    }
    fn file(&self, rel: &str, text: impl AsRef<[u8]>) {
        let target = self.0.join(rel);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, text).unwrap();
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn find_ranks_a_name_before_a_path_before_scattered_letters_and_leaves_out_skipped_and_ignored_files() {
    let d = Dir::new();
    d.file("src/app/Main.tsx", "x");
    d.file("src/main_helpers.ts", "x");
    d.file("docs/maintenance/notes.md", "x");
    d.file("src/a/m/a/i/n.txt", "x");
    d.file("node_modules/main/index.js", "x");
    d.file(".git/main", "x");
    d.file("target/main.rs", "x");
    d.file("dist/main.js", "x");
    d.file("logs/run.log", "x");
    d.file("src/keep.log.ts", "x");
    d.file(".gitignore", "# build output\ndist/\n*.log\n");
    let found = find(&d.0, "main").unwrap();
    assert_eq!(found.paths[0], "src/app/Main.tsx", "a piece of the file's own name, shortest first: {:?}", found.paths);
    assert_eq!(found.paths[1], "src/main_helpers.ts");
    assert!(found.paths.contains(&"docs/maintenance/notes.md".to_string()));
    assert_eq!(found.paths.last().unwrap(), "src/a/m/a/i/n.txt", "scattered letters last");
    for left_out in ["node_modules/main/index.js", ".git/main", "target/main.rs", "dist/main.js"] {
        assert!(!found.paths.iter().any(|p| p == left_out), "{left_out} is left out: {:?}", found.paths);
    }
    assert!(find(&d.0, "run").unwrap().paths.is_empty(), "a *.log rule leaves run.log out");
    assert!(find(&d.0, "keep").unwrap().paths.contains(&"src/keep.log.ts".to_string()), "a rule is a whole name, not a piece of one");
}

#[test]
fn search_finds_lines_with_their_numbers_and_reads_neither_binary_nor_huge_files() {
    let d = Dir::new();
    d.file("a.txt", "one\nTwo NEEDLE here\nthree\n");
    d.file("sub/b.rs", "fn main() {}\n// needle too\n");
    d.file("bin.dat", [0u8, 1, 2, b'n', b'e', b'e', b'd', b'l', b'e']);
    d.file("big.txt", format!("needle {}", "x".repeat(MAX_SEARCH_FILE as usize)));
    d.file("node_modules/dep.js", "needle");
    let found = search(&d.0, "needle").unwrap();
    let rows: Vec<(String, usize)> = found.hits.iter().map(|h| (h.path.clone(), h.line)).collect();
    assert_eq!(rows, vec![("a.txt".to_string(), 2), ("sub/b.rs".to_string(), 2)]);
    assert_eq!(found.hits[0].text, "Two NEEDLE here");
    assert!(found.notices.iter().any(|n| n.contains("over") && n.contains("not read")), "{:?}", found.notices);
    assert!(search(&d.0, "   ").unwrap().hits.is_empty());
}

#[test]
fn search_stops_at_its_cap_and_says_so() {
    let d = Dir::new();
    for i in 0..30 {
        d.file(&format!("f{i}.txt"), "hit\n".repeat(10));
    }
    let found = search(&d.0, "hit").unwrap();
    assert_eq!(found.hits.len(), 200);
    assert!(found.truncated);
}
