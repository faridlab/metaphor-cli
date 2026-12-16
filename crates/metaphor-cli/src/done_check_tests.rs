//! The pure parts of the done check.

use super::{
    classify_width, fill, png_size, porcelain_paths, register_names, render, repo_name_from_remote,
    risk_changes, screen_changes, DoneMap, Finding, State,
};

pub(crate) fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend(13_u32.to_be_bytes());
    bytes.extend(b"IHDR");
    bytes.extend(width.to_be_bytes());
    bytes.extend(height.to_be_bytes());
    bytes
}

pub(crate) fn map() -> DoneMap {
    serde_json::from_str(
        r#"{
        "_about": "a test map",
        "repos": {"app": {"run": [["true"]]}, "svc": {"run": [["true"]]}},
        "risk_paths": ["pay", "refund", "auth", "migrations/"],
        "risk_repos": ["svc"],
        "screen_apps": ["app"],
        "screen_suffixes": [".tsx", ".css"],
        "screen_path_words": ["messages", "i18n"],
        "phone_max_width": 480,
        "desktop_min_width": 1024
    }"#,
    )
    .expect("the test map parses")
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn the_repo_name_comes_from_the_remote() {
    assert_eq!(
        repo_name_from_remote("git@github.com:faridlab/reelay-seller.git"),
        "reelay-seller"
    );
    assert_eq!(
        repo_name_from_remote("https://github.com/faridlab/reelay-ui/"),
        "reelay-ui"
    );
    assert_eq!(repo_name_from_remote(""), "");
}

#[test]
fn porcelain_paths_take_the_new_name_of_a_rename() {
    let text = " M src/a.ts\n?? notes.md\nR  old.ts -> new.ts\n";
    assert_eq!(porcelain_paths(text), ["src/a.ts", "notes.md", "new.ts"]);
}

#[test]
fn png_size_reads_the_header_and_refuses_other_files() {
    assert_eq!(png_size(&png_bytes(375, 812)), Some((375, 812)));
    let mut gif = b"GIF89a".to_vec();
    gif.extend([0_u8; 18]);
    assert_eq!(png_size(&gif), None);
    assert_eq!(png_size(&png_bytes(1, 1)[..20]), None);
}

#[test]
fn widths_are_phone_desktop_or_neither() {
    assert_eq!(classify_width(375, 480, 1024), Some("phone"));
    assert_eq!(classify_width(1440, 480, 1024), Some("desktop"));
    assert_eq!(classify_width(768, 480, 1024), None);
}

#[test]
fn screen_changes_leave_tests_and_logic_out() {
    let m = map();
    let changed = strings(&[
        "src/orders/Card.tsx",
        "src/orders/Card.test.tsx",
        "src/lib/money.ts",
        "src/messages/en.ts",
        "src/app.css",
    ]);
    assert_eq!(
        screen_changes(&changed, &m.screen_suffixes, &m.screen_path_words),
        ["src/orders/Card.tsx", "src/messages/en.ts", "src/app.css"]
    );
}

#[test]
fn risk_changes_match_path_words_and_skip_tests() {
    let changed = strings(&[
        "src/application/services/payment_refund_service.rs",
        "tests/payment_refund_acceptance.rs",
        "migrations/2026_x.sql",
        "README.md",
    ]);
    assert_eq!(
        risk_changes(&changed, &map().risk_paths),
        [
            "src/application/services/payment_refund_service.rs",
            "migrations/2026_x.sql"
        ]
    );
}

#[test]
fn the_register_names_the_issue_only_in_a_table_row() {
    let text = "Mentions #382 in prose.\n| 2026-12-15 | Roles (reelay-dit #3820) | x | Open |\n";
    assert!(!register_names(text, "#382"));
    let more = format!("{text}| 2026-12-15 | (reelay-dit #382) | x | Open |\n");
    assert!(register_names(&more, "#382"));
    assert!(register_names("| a | #382 |", "382"));
}

#[test]
fn fill_expands_files_and_skips_an_empty_list() {
    let argv = strings(&[
        "pnpm",
        "exec",
        "vitest",
        "related",
        "--run",
        "{changed_sources}",
    ]);
    let files = strings(&["a.ts", "b.ts"]);
    assert_eq!(
        fill(&argv, &[("changed_sources", &files)], "t"),
        Some(strings(&[
            "pnpm", "exec", "vitest", "related", "--run", "a.ts", "b.ts"
        ]))
    );
    assert_eq!(fill(&argv, &[("changed_sources", &[])], "t"), None);
    assert_eq!(
        fill(
            &strings(&["cargo-gate", "--done", "{task}"]),
            &[],
            "done390"
        ),
        Some(strings(&["cargo-gate", "--done", "done390"]))
    );
}

#[test]
fn the_page_counts_what_is_missing() {
    let page = render(
        "#1",
        &[
            Finding::new("a", State::Pass, ""),
            Finding::new("b", State::Missing, "x"),
            Finding::new("c", State::NotNeeded, "y"),
        ],
    );
    assert_eq!(
        page,
        "# Done check for #1: not done, 1 missing\n\n- ✅ **a**\n- ❌ **b**: x\n- ➖ **c**: y\n"
    );
    assert_eq!(render("#2", &[]), "# Done check for #2: done\n\n");
}
