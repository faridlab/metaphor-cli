//! `metaphor brief --check` against a throwaway workspace: a map that holds, one that drifted from
//! the rules page, and the command line it refuses.

use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::TempDir;

const MANIFEST: &str =
    "version: 1\nprojects:\n  - name: app-one\n    type: backend-service\n    path: apps/app-one\n";

const RULES: &str = "# Rules

## 1. Scaffold

| Writing | Start from |
|---|---|
| Rust: flow, value object | `metaphor make` |

## 2. Architecture

rust text

**TypeScript apps** ts text

## 4. Safety

Enforced by `scripts/guard.sh`.
";

const MAP: &str = r#"{
  "apps": {"app-one": {"kind": "rust", "checks": ["cargo test"]}},
  "rules": {"split_section": "2", "split_marker": "**TypeScript apps**",
            "rows_of": {"rust": ["Rust: flow, value object"]}, "general_sections": ["4"]},
  "tests": {"rust": "the sibling tests"}
}"#;

fn workspace(rules: &str) -> TempDir {
    let tmp = TempDir::new().expect("temp dir");
    let root = tmp.path();
    fs::write(root.join("metaphor.yaml"), MANIFEST).expect("manifest");
    fs::write(root.join("metaphor.brief.json"), MAP).expect("map");
    fs::create_dir_all(root.join("docs/agent")).expect("docs");
    fs::write(root.join("docs/agent/rules.md"), rules).expect("rules");
    fs::create_dir_all(root.join("scripts")).expect("scripts");
    fs::write(root.join("scripts/guard.sh"), "").expect("guard");
    fs::create_dir_all(root.join("apps/app-one")).expect("app");
    tmp
}

fn metaphor() -> Command {
    let mut command = Command::cargo_bin("metaphor").expect("binary");
    command.env_remove("BRIEF_UPSTREAM_ROOT");
    command
}

#[test]
fn a_map_that_matches_the_rules_page_holds() {
    let tmp = workspace(RULES);
    metaphor()
        .args(["brief", "--check"])
        .current_dir(tmp.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("the map holds (1 apps)"));
}

#[test]
fn a_renamed_row_and_a_gone_path_fail_the_check() {
    let drifted = RULES
        .replace("Rust: flow, value object", "Rust: a flow")
        .replace("scripts/guard.sh", "scripts/guard.py");
    let tmp = workspace(&drifted);
    metaphor()
        .args(["brief", "--check"])
        .current_dir(tmp.path())
        .assert()
        .code(1)
        .stderr(predicate::str::contains(
            "'Rust: flow, value object' matches 0 rows",
        ))
        .stderr(predicate::str::contains(
            "names scripts/guard.py, which no checkout here has",
        ));
}

#[test]
fn a_brief_needs_an_issue_and_a_known_map() {
    let tmp = workspace(RULES);
    metaphor()
        .arg("brief")
        .current_dir(tmp.path())
        .assert()
        .code(2)
        .stderr(predicate::str::contains("<ISSUE>"));
    metaphor()
        .args(["brief", "--check", "--map", "missing.json"])
        .current_dir(tmp.path())
        .assert()
        .code(2)
        .stderr(predicate::str::contains("cannot read"));
}
