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
    for device in ["NUL", "nul", "Nul.txt", "CON", "con.tar.gz", "PRN", "AUX", "COM1", "com9.log", "LPT1", "lpt9", "CONIN$", "NUL ", "nul .txt"] {
        assert!(is_windows_device(device), "{device}");
    }
    for ordinary in ["console", "nullable.txt", "COM0", "COM10", "LPT", "COM", "auxiliary", "a.nul", "", "com1x"] {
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
