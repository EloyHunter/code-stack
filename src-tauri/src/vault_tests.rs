use super::*;
use std::fs;
use std::os::unix::fs::symlink;

fn fixture() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap().join("Vault");
    fs::create_dir_all(root.join("Projects")).unwrap();
    fs::create_dir(root.join("Factory")).unwrap();
    fs::write(root.join("Factory/Playbook.md"), "marker").unwrap();
    fs::write(root.join("Projects/_Blue Moon.md"), "no summary").unwrap();
    (dir, root)
}

#[test]
fn only_exact_hub_sections_and_source_date_leave_the_reader() {
    let (_dir, root) = fixture();
    fs::write(root.join("Projects/Blue Moon.md"), "history").unwrap();
    fs::write(root.join("Projects/_Other.md"), [0xff]).unwrap();
    fs::write(
        root.join("Projects/_Blue Moon.md"),
        "---\r\nupdated: 2026-12-18\r\n---\r\n# Hub\r\n\
         ## Where it stands now\r\nskip\r\n## Where it stands\r\n\r\nReady\r\n\
         ## History\r\nskip\r\n## Current state\r\nPending\r\n### Details\r\nMore\r\n\
         # Other\r\nskip",
    )
    .unwrap();
    fs::write(
        root.join("Factory/Waiting on you.md"),
        "## Blue Moon II\nskip\n## Blue Moon\n- Review\n## Other\nskip",
    )
    .unwrap();
    assert_eq!(hubs(&root).unwrap(), ["Blue Moon", "Other"]);
    let found = brief(&root, "Blue Moon").unwrap();
    assert_eq!(
        serde_json::to_value(found).unwrap(),
        serde_json::json!({
            "where": "Ready",
            "current": "Pending\n### Details\nMore",
            "waiting": "- Review",
            "updated": "2026-12-18"
        })
    );
}

#[test]
fn source_dates_preserve_valid_precision_and_offsets_only() {
    let (_dir, root) = fixture();
    for (value, expected) in [
        ("'2026-12-27 12:18:11'", "2026-12-27 12:18:11"),
        ("2026-12-27", "2026-12-27"),
        ("2026-12-27 12:18:11.04", "2026-12-27 12:18:11.04"),
        ("\"2026-12-27T12:18:11Z\"", "2026-12-27T12:18:11Z"),
        (
            "2026-12-27T12:18:11.563-03:30",
            "2026-12-27T12:18:11.563-03:30",
        ),
        ("2026-02-30", ""),
        ("2026-12-27 26:18:11", ""),
        ("2026-12-27 12:18:11 notes", ""),
        ("2026-12-27T12:18:11+25:00", ""),
        ("'2026-12-27\"", ""),
    ] {
        fs::write(
            root.join("Projects/_Blue Moon.md"),
            format!("---\nupdated: {value}\n---\n# Hub"),
        )
        .unwrap();
        assert_eq!(brief(&root, "Blue Moon").unwrap().updated, expected);
    }
}

#[test]
fn setext_and_malformed_headings_end_the_selected_section() {
    let (_dir, root) = fixture();
    for boundary in ["Other\nTitle\n-----", "Other\n  === ", "##Other", "#Other"] {
        fs::write(
            root.join("Factory/Waiting on you.md"),
            format!("## Blue Moon\nsafe\n\n{boundary}\nprivate"),
        )
        .unwrap();
        assert_eq!(brief(&root, "Blue Moon").unwrap().waiting, "safe");
    }
    fs::write(
        root.join("Factory/Waiting on you.md"),
        "## Blue Moon\nsafe\nOther\nTitle\n-----\nprivate",
    )
    .unwrap();
    assert!(brief(&root, "Blue Moon").unwrap().waiting.is_empty());
}

#[test]
fn comments_cannot_select_a_hidden_heading_or_expose_hidden_body_text() {
    let (_dir, root) = fixture();
    for (source, expected) in [
        (
            "<!--\n## Blue Moon\nprivate\n-->\n## Blue Moon\nsafe",
            "safe",
        ),
        ("<!-- one --> <!--\n## Blue Moon\nprivate", ""),
        ("## Blue Moon\nsafe\n<!-- private -->", "safe"),
        ("## Blue Moon\nsafe\n<!--\nprivate", "safe"),
        ("## Blue Moon\n## Other <!-- title -->\nprivate", ""),
    ] {
        fs::write(root.join("Factory/Waiting on you.md"), source).unwrap();
        assert_eq!(brief(&root, "Blue Moon").unwrap().waiting, expected);
    }
}

#[test]
fn missing_sections_are_empty_and_never_fall_back_to_another_hub() {
    let (_dir, root) = fixture();
    let empty = serde_json::json!({"where":"","current":"","waiting":"","updated":""});
    let read = || serde_json::to_value(brief(&root, "Blue Moon").unwrap()).unwrap();
    assert_eq!(read(), empty);
    fs::write(root.join("Factory/Waiting on you.md"), "## Blue\nskip").unwrap();
    assert_eq!(read(), empty);
    for name in ["", "blue moon", "Blue", "../Other", "A\\B", "a\0b", ".."] {
        assert!(brief(&root, name).is_err());
    }
    assert!(hubs(std::path::Path::new("Vault")).is_err());
    assert!(hubs(&root.join("../Vault")).is_err());
    fs::remove_file(root.join("Factory/Playbook.md")).unwrap();
    assert!(hubs(&root).is_err());
    assert!(brief(&root, "Blue Moon").is_err());
}

#[test]
fn headings_in_examples_do_not_select_sections_and_indented_headings_end_them() {
    let (_dir, root) = fixture();
    fs::write(
        root.join("Factory/Waiting on you.md"),
        "~~~md\n## Blue Moon\nskip\n~~~\n## Blue Moon\nRead\n  ##\tOther\nskip",
    )
    .unwrap();
    assert_eq!(brief(&root, "Blue Moon").unwrap().waiting, "Read");
}

#[test]
fn reject_linked_ancestors_directories_and_sources() {
    let (_dir, root) = fixture();
    let parent = root.parent().unwrap();
    symlink(parent, parent.join("alias")).unwrap();
    assert!(hubs(&parent.join("alias/Vault")).is_err());
    for path in [
        "Projects",
        "Factory",
        "Factory/Playbook.md",
        "Projects/_Blue Moon.md",
        "Factory/Waiting on you.md",
    ] {
        let source = root.join(path);
        if !source.exists() {
            fs::write(&source, "## Blue Moon\nskip").unwrap();
        }
        let moved = parent.join("moved");
        fs::rename(&source, &moved).unwrap();
        symlink(&moved, &source).unwrap();
        assert!(brief(&root, "Blue Moon").is_err(), "{path}");
        fs::remove_file(&source).unwrap();
        fs::rename(&moved, &source).unwrap();
    }
    fs::hard_link(root.join("Projects/_Blue Moon.md"), parent.join("copy")).unwrap();
    assert!(brief(&root, "Blue Moon").is_err());
}

#[test]
fn bound_reads_and_refuse_special_files() {
    let (_dir, root) = fixture();
    let source = root.join("Projects/_Blue Moon.md");
    fs::write(&source, vec![b'x'; 2 * 1024 * 1024]).unwrap();
    assert!(brief(&root, "Blue Moon").is_err());
    fs::remove_file(&source).unwrap();
    let path = std::ffi::CString::new(source.as_os_str().as_encoded_bytes()).unwrap();
    // SAFETY: the path is a live, null-terminated string in the temporary fixture.
    assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
    assert!(brief(&root, "Blue Moon").is_err());
}

#[test]
fn profile_must_be_verified_and_stable_across_the_read() {
    let none = [None, None];
    let active = [Some("one".to_string()), None];
    let scope = crate::store::scope_key(&active);
    let absent = crate::store::scope_key(&none);
    assert!(guarded(&absent, || none.clone(), || Ok(())).is_err());
    assert!(guarded(&scope, || active.clone(), || Ok(())).is_ok());
    let mut profiles = [active, none].into_iter();
    assert!(guarded(&scope, || profiles.next().unwrap(), || Ok(())).is_err());
}
