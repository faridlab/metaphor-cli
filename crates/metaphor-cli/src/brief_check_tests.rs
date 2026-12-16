//! The map check and stale pointers.

use super::*;
use crate::brief_map::parse;

const MAP: &str = r#"{
  "apps": {"a": {"kind": "rust", "checks": ["x"]}, "b": {"kind": "go", "checks": []}},
  "aliases": {"bee": "b", "nope": "c"},
  "rules": {"split_section": "2", "split_marker": "**TS**",
            "rows_of": {"rust": ["Rust file under"], "ts": ["Missing row", "Twice"]},
            "general_sections": ["4", "9"]},
  "tests": {"rust": "t", "ts": "t"},
  "notes": [{"text": "n", "kinds": ["python"]}]
}"#;

const RULES: &str = "## 2. Arch\n\n**TS** ts\n\n| Rust file under 300 | r |\n| Twice | a |\n| Twice | b |\n\n## 4. Safety\n";

#[test]
fn file_paths_are_relative_paths_with_a_suffix() {
    let text = "`scripts/scaffold-guard.py` (in `rust-gate.sh`), [`docs/a.md`](../code-style.md), \
                https://github.com/x/y.md, ~/.local/bin/cargo-gate, `src/domain`, schema/models/<entity>.model.yaml.";
    assert_eq!(
        file_paths_in(text),
        ["scripts/scaffold-guard.py", "docs/a.md"]
    );
}

#[test]
fn a_path_no_checkout_has_is_missing() {
    let tmp = tempfile::TempDir::new().expect("tmp");
    std::fs::create_dir_all(tmp.path().join("scripts")).expect("dir");
    std::fs::write(tmp.path().join("scripts/rust-gate.sh"), "").expect("file");
    let texts = ["run `scripts/rust-gate.sh` and `scripts/scaffold-guard.py`".to_string()];
    assert_eq!(
        missing_paths(&texts, &[tmp.path().to_path_buf()]),
        ["scripts/scaffold-guard.py"]
    );
}

#[test]
fn rows_must_match_one_table_row_and_sections_must_exist() {
    let problems = rules_problems(&parse(MAP).expect("map"), RULES);
    assert_eq!(
        problems,
        [
            "ts: 'Missing row' matches 0 rows of the rules page",
            "ts: 'Twice' matches 2 rows of the rules page",
            "the rules page has no section 9",
        ]
    );
}

#[test]
fn the_split_marker_must_be_in_its_section() {
    let mut map = parse(MAP).expect("map");
    map.rules.rows_of.clear();
    map.rules.general_sections.clear();
    map.rules.split_marker = "**Gone**".to_string();
    assert_eq!(
        rules_problems(&map, RULES),
        ["the split marker '**Gone**' is not in rules section 2"]
    );
}

#[test]
fn aliases_kinds_checks_and_note_kinds_are_held() {
    let problems = shape_problems(&parse(MAP).expect("map"));
    assert_eq!(
        problems,
        [
            "alias nope names c, which is no app of the map",
            "b: its kind needs rows_of and tests entries",
            "b: no checks",
            "a practical note names the unknown kind python",
        ]
    );
}

#[test]
fn a_folded_hook_field_and_an_unseen_machine_are_problems() {
    let tmp = tempfile::TempDir::new().expect("tmp");
    let hooks = tmp.path().join("schema/hooks");
    std::fs::create_dir_all(&hooks).expect("dir");
    std::fs::create_dir_all(tmp.path().join("src")).expect("dir");
    std::fs::write(
        hooks.join("n.hook.yaml"),
        "rules:\n  - id: R1\n    assert: >\n      folded\nstate_machines:\n  - entity: Order\n    field: status\n    transitions: []\n",
    )
    .expect("hook");
    std::fs::write(
        tmp.path().join("src/a_tests.rs"),
        r#"Machine::load("n.hook.yaml", "Order", "status"); Machine::load("n.hook.yaml", "Ghost", "x");"#,
    )
    .expect("test");
    assert_eq!(
        hook_problems(tmp.path()),
        [
            "n.hook.yaml:3 spans lines; the brief reads one line per field",
            "src/a_tests.rs loads n.hook.yaml Ghost, which the parser does not see",
        ]
    );
}
