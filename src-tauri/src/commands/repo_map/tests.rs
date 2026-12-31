use super::*;

fn put(root: &Path, rel: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "x").unwrap();
}

#[test]
fn it_counts_files_by_folder_and_by_type_and_leaves_out_what_a_walk_leaves_out() {
    let dir = std::env::temp_dir().join(format!("dc-map-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for rel in ["README.md", "LICENSE", ".gitignore", "src/a.ts", "src/b.TS", "src/deep/c.rs", "src/deep/d.rs", "docs/x.md", "ignored/y.js", "node_modules/z.js", ".git/HEAD"] {
        put(&dir, rel);
    }
    std::fs::write(dir.join(".gitignore"), "ignored/\n").unwrap();

    let map = map_files_in(&dir).unwrap();
    // .gitignore, README.md, LICENSE, src (4), docs (1); not ignored/, node_modules/ or .git/
    assert_eq!(map.total, 8);
    let layers: Vec<(&str, usize)> = map.layers.iter().map(|l| (l.name.as_str(), l.files)).collect();
    assert_eq!(layers, [("src", 4), ("", 3), ("docs", 1)]);
    let src = &map.layers[0];
    assert_eq!(src.inside.iter().map(|c| (c.name.as_str(), c.files)).collect::<Vec<_>>(), [("deep", 2)]);
    // the extension is lower-cased, and a file with none (or a name that only starts with a dot) is "(none)"
    let types: Vec<(&str, usize)> = map.types.iter().map(|t| (t.name.as_str(), t.files)).collect();
    assert_eq!(types, [("(none)", 2), ("md", 2), ("rs", 2), ("ts", 2)]);
    assert!(!map.truncated);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_picture_is_saved_only_when_it_is_base64_of_a_png_within_the_limit() {
    // the eight bytes every PNG begins with, then two more
    let png = [0x89u8, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', 1, 2];
    let encoded = "iVBORw0KGgoBAg==";
    assert_eq!(png_bytes(encoded).unwrap(), png);
    // line breaks are ignored, padding is optional
    assert_eq!(png_bytes("iVBORw0K\nGgoBAg").unwrap(), png);
    assert!(png_bytes("SGVsbG8gd29ybGQ=").unwrap_err().contains("not a PNG"), "valid base64 of other bytes");
    assert!(png_bytes("not base64!!").unwrap_err().contains("not valid base64"));
    assert!(png_bytes(&"A".repeat(MAX_PNG_BYTES * 2)).unwrap_err().contains("too large"));
}

#[test]
fn a_path_that_is_not_a_folder_is_refused() {
    assert!(map_files_in(Path::new("Z:/definitely/not/here")).is_err());
}
