//! The map: its order, its optional fields, and the helpers the page uses.

use super::*;

const MAP: &str = r#"{
  "_about": "a comment",
  "apps": {
    "zeta": {"kind": "rust", "checks": ["a"], "start_from": ["always"]},
    "alpha": {"kind": "ts", "ui": true, "checks": ["b {tests}"],
              "start_from": [{"text": "screens", "covers": ["src/**/*.tsx"]}]}
  },
  "rules": {"split_section": "2", "split_marker": "**TS**", "rows_of": {"rust": [], "ts": []}},
  "tests": {"rust": "rust tests", "ts": "ts tests"}
}"#;

#[test]
fn apps_keep_the_order_the_file_writes_and_comments_are_left_out() {
    let map = parse(MAP).expect("map");
    assert_eq!(map.apps.keys().collect::<Vec<_>>(), ["zeta", "alpha"]);
    assert!(map.apps.get("alpha").is_some_and(|a| a.ui));
    assert_eq!(map.rules.file(), RULES_FILE);
    assert!(map.workspace.is_none() && map.notes.is_empty() && map.screen_check.is_none());
}

#[test]
fn a_start_from_line_with_covers_applies_only_to_matching_files() {
    let map = parse(MAP).expect("map");
    let always = &map.apps.get("zeta").expect("zeta").start_from[0];
    let screens = &map.apps.get("alpha").expect("alpha").start_from[0];
    assert!(always.applies(&[]));
    assert!(screens.applies(&["src/reelay/orders/OrderList.tsx"]));
    assert!(!screens.applies(&["src/lib/format.ts"]));
    assert!(!screens.applies(&[]));
    assert_eq!(screens.text(), "screens");
}

#[test]
fn globs_match_one_folder_with_a_star_and_any_with_two() {
    assert!(glob_match("src/**/*.rs", "src/a.rs"));
    assert!(glob_match("src/**/*.rs", "src/domain/entities/a.rs"));
    assert!(!glob_match("src/**/*.rs", "tests/a.rs"));
    assert!(glob_match("src/api/*.ts", "src/api/wishlist.ts"));
    assert!(!glob_match("src/api/*.ts", "src/api/deep/wishlist.ts"));
    assert!(glob_match(
        "src/**/use*.ts",
        "src/reelay/orders/useOrders.ts"
    ));
    assert!(!glob_match(
        "src/**/use*.ts",
        "src/reelay/orders/OrderList.ts"
    ));
    assert!(glob_match("migrations/**", "migrations/2026_a.up.sql"));
    assert!(glob_match("docs/**/*.md", "docs/agent/rules.md"));
}

#[test]
fn a_check_naming_the_tests_is_left_out_when_none_were_found() {
    assert_eq!(fill_check("pnpm gate", &[]).as_deref(), Some("pnpm gate"));
    assert_eq!(fill_check("run {tests}", &[]), None);
    assert_eq!(
        fill_check(
            "run {tests}",
            &["a_tests.rs".to_string(), "b.test.ts".to_string()]
        )
        .as_deref(),
        Some("run `a_tests.rs`, `b.test.ts`")
    );
}

#[test]
fn the_test_line_is_the_place_s_own_else_the_kind_s() {
    let map = parse(MAP).expect("map");
    let zeta = map.apps.get("zeta").expect("zeta");
    assert_eq!(map.tests_line(zeta), Some("rust tests"));
    let own = Place {
        tests: Some("own".to_string()),
        ..zeta.clone()
    };
    assert_eq!(map.tests_line(&own), Some("own"));
    assert_eq!(map.tests_line(&Place::default()), None);
}
