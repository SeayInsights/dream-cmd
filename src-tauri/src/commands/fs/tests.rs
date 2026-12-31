use super::*;

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dcmd-fs-unit-{label}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_folder_with_more_entries_than_the_scan_limit_is_cut_and_says_so() {
    let dir = temp_dir("scan");
    for i in 0..10 {
        fs::write(dir.join(format!("f{i}.txt")), b"").unwrap();
    }
    let listing = list_limited(&dir, "", false, 4).unwrap();
    assert_eq!(listing.entries.len(), 4);
    assert!(listing.truncated);
    assert!(listing.notices.iter().any(|n| n.contains("more than 4 entries")), "{:?}", listing.notices);
    let whole = list_limited(&dir, "", false, 10).unwrap();
    assert_eq!(whole.entries.len(), 10, "a folder of exactly the limit is read whole");
    assert!(!whole.truncated);
    assert!(whole.notices.is_empty(), "{:?}", whole.notices);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_device_name_is_told_from_a_name_that_only_starts_like_one() {
    for device in ["NUL", "nul", "Nul.txt", "CON", "con.tar.gz", "PRN", "AUX", "COM1", "com9.log", "LPT1", "lpt9", "CONIN$", "CLOCK$", "NUL ", "nul .txt", "COM0", "lpt0", "COM\u{b9}", "com\u{b2}.txt", "LPT\u{b3}"] {
        assert!(is_windows_device(device), "{device}");
    }
    for ordinary in ["console", "nullable.txt", "COM10", "LPT", "COM", "auxiliary", "a.nul", "", "com1x", "COM\u{b9}\u{b9}", "clock"] {
        assert!(!is_windows_device(ordinary), "{ordinary}");
    }
}

#[test]
fn an_error_goes_to_the_webview_with_a_kind_it_can_match_on() {
    let cases = [
        (FsError::NotADirectory("a".into()), "notADirectory"),
        (FsError::NotFound("a".into()), "notFound"),
        (FsError::IsADirectory("a".into()), "isADirectory"),
        (FsError::PathRefused("a".into()), "pathRefused"),
        (FsError::TooLarge("a".into()), "tooLarge"),
        (FsError::NotText("a".into()), "notText"),
        (FsError::Conflict("a".into()), "conflict"),
        (FsError::ReadOnly("a".into()), "readOnly"),
        (FsError::Io("a".into()), "io"),
    ];
    for (error, kind) in cases {
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!(json["kind"], kind);
        assert_eq!(json["message"], error.to_string());
        assert_eq!(json.as_object().unwrap().len(), 2, "{json}");
    }
    let refused = serde_json::to_value(FsError::PathRefused("it is empty".into())).unwrap();
    assert_eq!(refused["message"], "that path is not allowed: it is empty");
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

#[test]
fn a_save_that_fails_after_its_temporary_file_is_made_leaves_none_behind() {
    let dir = temp_dir("failafter");
    fs::write(dir.join("a.txt"), b"original").unwrap();
    let opened = read(&dir, "a.txt").unwrap();
    // Another program writes the file at the last moment, after the new text is on disk beside it.
    let result = write_with(&dir, "a.txt", "mine", false, &opened.version, &|| fs::write(dir.join("a.txt"), b"theirs, and longer").unwrap());
    assert!(matches!(result, Err(FsError::Conflict(_))), "{result:?}");
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "theirs, and longer");
    assert_eq!(names_in(&dir), ["a.txt"], "the temporary file was left behind");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_temporary_file_is_made_beside_the_file_it_replaces_with_a_short_name() {
    let dir = temp_dir("tempbeside");
    let long = format!("{}.txt", "n".repeat(200));
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(dir.join("sub").join(&long), b"x").unwrap();
    let opened = read(&dir, &format!("sub/{long}")).unwrap();
    let seen = std::cell::RefCell::new(Vec::new());
    write_with(&dir, &format!("sub/{long}"), "y", false, &opened.version, &|| *seen.borrow_mut() = names_in(&dir.join("sub"))).unwrap();
    let seen = seen.into_inner();
    let temporary: Vec<&String> = seen.iter().filter(|n| n.ends_with(".tmp")).collect();
    assert_eq!(temporary.len(), 1, "one temporary file beside the target while it is being replaced: {seen:?}");
    assert!(temporary[0].starts_with(".dcmd-") && temporary[0].len() < 64, "{}", temporary[0]);
    assert_eq!(names_in(&dir.join("sub")), std::slice::from_ref(&long));
    assert_eq!(fs::read_to_string(dir.join("sub").join(&long)).unwrap(), "y");
    assert!(names_in(&dir).iter().all(|n| !n.ends_with(".tmp")), "nothing in the folder's top level");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_picture_is_read_as_a_data_url_by_its_first_bytes_and_anything_else_is_refused() {
    let dir = temp_dir("image");
    // the smallest PNG signature is enough: the kind comes from the first bytes, not from the name
    fs::write(dir.join("a.png"), b"\x89PNG\r\n\x1a\nxyz").unwrap();
    fs::write(dir.join("fake.png"), b"just words").unwrap();
    let ok = read_image(&dir, "a.png").unwrap();
    assert_eq!(ok.mime, "image/png");
    assert_eq!(ok.data_url, "data:image/png;base64,iVBORw0KGgp4eXo=");
    assert!(matches!(read_image(&dir, "fake.png"), Err(FsError::NotText(_))), "a name that says png does not make it one");
    assert!(matches!(read_image(&dir, "../outside.png"), Err(FsError::PathRefused(_))));
    assert_eq!(base64(b"ab"), "YWI=");
    assert_eq!(base64(b"abc"), "YWJj");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_pdf_is_read_as_base64_only_when_it_begins_with_the_pdf_mark() {
    let dir = temp_dir("pdf");
    fs::write(dir.join("a.pdf"), b"%PDF-1.4\n").unwrap();
    fs::write(dir.join("fake.pdf"), b"just words").unwrap();
    let ok = read_pdf(&dir, "a.pdf").unwrap();
    assert_eq!(ok.base64, "JVBERi0xLjQK");
    assert!(matches!(read_pdf(&dir, "fake.pdf"), Err(FsError::NotText(_))), "a name that says pdf does not make it one");
    assert!(matches!(read_pdf(&dir, "../outside.pdf"), Err(FsError::PathRefused(_))));
    let _ = fs::remove_dir_all(&dir);
}
