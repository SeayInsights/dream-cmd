use super::*;

fn put(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn every_way_a_script_names_another_file_is_found_with_its_line() {
    let text = r#"
import a from "./a";
import type { B } from './b';
import "./side-effect";
// import hidden from "./comment";
/* import hidden2 from "./block"; */
import {
  c,
  d
} from "./multi";
export { e } from "./e";
export * from "./star";
export const x = 1;
const f = require("./req");
const g = await import("./dyn");
import pkg from "react";
"#;
    let found = js_specs(text);
    assert_eq!(
        found,
        [(2, "./a"), (3, "./b"), (4, "./side-effect"), (7, "./multi"), (11, "./e"), (12, "./star"), (14, "./req"), (15, "./dyn"), (16, "react")]
            .map(|(line, spec)| (line, spec.to_string()))
    );
}

#[test]
fn a_folder_of_scripts_becomes_files_links_between_layers_and_rows() {
    let dir = std::env::temp_dir().join(format!("dc-imports-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // TypeScript: a relative path, the .js a TypeScript import writes for a .ts file, an index file, a package
    put(&dir, "app/main.ts", "import { run } from \"../lib/core.js\";\nimport ui from \"../ui\";\nimport React from \"react\";\n");
    put(&dir, "lib/core.ts", "export const run = 1;\n");
    put(&dir, "ui/index.tsx", "import { run } from \"../lib/core\";\n");
    // Rust: mod, use crate, use super
    put(&dir, "src-tauri/src/lib.rs", "mod commands;\nuse std::fmt;\n");
    put(&dir, "src-tauri/src/commands.rs", "pub mod fs;\n");
    put(&dir, "src-tauri/src/commands/fs.rs", "use crate::commands::git::{status};\nuse super::git;\n");
    put(&dir, "src-tauri/src/commands/git.rs", "// nothing\n");
    // Python: absolute, relative
    put(&dir, "tools/run.py", "import helpers.text\nfrom . import util\nfrom .util import thing\nimport os\n");
    put(&dir, "tools/util.py", "");
    put(&dir, "helpers/text.py", "");
    put(&dir, "notes.md", "# not source\n");

    let map = map_imports_in(&dir).unwrap();
    assert_eq!(map.parsed, 10);
    let edge = |from: &str, to: &str| {
        map.links.iter().flat_map(|l| l.examples.iter()).find(|e| e.from == from && e.to == to).map(|e| e.line)
    };
    assert_eq!(edge("app/main.ts", "lib/core.ts"), Some(1), "the .js an import writes is the .ts on disk");
    assert_eq!(edge("app/main.ts", "ui/index.tsx"), Some(2), "a folder is its index file");
    assert_eq!(edge("ui/index.tsx", "lib/core.ts"), Some(1));
    assert_eq!(edge("tools/run.py", "helpers/text.py"), Some(1));
    // `from . import util` and `from .util import thing` both land on util.py (one file, in the same layer, so no link): run.py imports two files
    let run = map.files.iter().find(|f| f.path == "tools/run.py").unwrap();
    assert_eq!(run.imports, 2);
    // a package is not a file of the folder: nothing was made of `react`, `std` or `os`
    assert!(map.links.iter().flat_map(|l| l.examples.iter()).all(|e| !e.to.contains("react") && !e.to.contains("std")));
    // layers are folders; what imports the most and is imported by nothing is in the top row, what only others import in the bottom
    let rank = |name: &str| map.layers.iter().find(|l| l.name == name).unwrap().rank;
    assert_eq!(rank("app"), 0);
    assert!(rank("ui") > rank("app") && rank("lib") > rank("ui"));
    let core = map.files.iter().find(|f| f.path == "lib/core.ts").unwrap();
    assert_eq!((core.imports, core.imported_by), (0, 2));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rust_modules_resolve_through_mod_use_crate_and_super() {
    let dir = std::env::temp_dir().join(format!("dc-imports-rs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    put(&dir, "src/lib.rs", "mod commands;\n");
    put(&dir, "src/commands.rs", "pub mod fs;\npub mod git;\n");
    put(&dir, "src/commands/fs.rs", "use crate::commands::git::{status};\nuse super::git;\n");
    put(&dir, "src/commands/git.rs", "");
    let map = map_imports_in(&dir).unwrap();
    // these files are all one layer, so no link is drawn between them; the files still say who imports whom
    let counts = |path: &str| {
        let file = map.files.iter().find(|f| f.path == path).unwrap();
        (file.imports, file.imported_by)
    };
    assert_eq!(counts("src/lib.rs"), (1, 0), "mod commands;");
    assert_eq!(counts("src/commands.rs"), (2, 1), "pub mod fs; pub mod git;");
    assert_eq!(counts("src/commands/fs.rs"), (1, 1), "use crate::commands::git and use super::git both name git.rs: one import");
    assert_eq!(counts("src/commands/git.rs"), (0, 2));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn layers_that_import_each_other_still_get_a_row_each() {
    let names: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
    let mut links = BTreeMap::new();
    links.insert(("a".to_string(), "b".to_string()), 1);
    links.insert(("b".to_string(), "c".to_string()), 1);
    links.insert(("c".to_string(), "a".to_string()), 1);
    let rank = rank_layers(&names, &links);
    assert_eq!(rank.len(), 3);
    let mut rows: Vec<usize> = rank.values().copied().collect();
    rows.sort();
    assert_eq!(rows, [0, 1, 2]);
}
