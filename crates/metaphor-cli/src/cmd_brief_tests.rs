//! Choosing the places a brief shows, and the workspace's own section.

use super::*;
use crate::brief_map;
use std::fs;
use std::path::Path;

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_string()).collect()
}

fn all() -> Vec<String> {
    names(&["reelay-service", "reelay-ui", "reelay-seller"])
}

#[test]
fn app_work_keeps_the_apps_it_names_else_those_it_references_else_every_app() {
    let named = Signals {
        named: names(&["reelay-seller"]),
        referenced: names(&["reelay-ui"]),
        ..Signals::default()
    };
    assert_eq!(choose(&all(), &named).apps, ["reelay-seller"]);
    let referenced = Signals {
        referenced: names(&["reelay-ui"]),
        ..Signals::default()
    };
    assert_eq!(choose(&all(), &referenced).apps, ["reelay-ui"]);
    let nothing = choose(&all(), &Signals::default());
    assert_eq!(nothing.apps, all());
    assert!(!nothing.narrowed);
}

#[test]
fn an_app_named_only_by_an_alias_is_shown_beside_the_apps_holding_the_named_files() {
    // #387: 'the console gate' in the title, while every file and rule it names is the service's.
    let alias_only = Signals {
        named: names(&["reelay-seller"]),
        aliased: names(&["reelay-seller"]),
        referenced: names(&["reelay-service"]),
        ..Signals::default()
    };
    let choice = choose(&all(), &alias_only);
    assert_eq!(choice.apps, ["reelay-service", "reelay-seller"]);
    assert!(choice.narrowed && choice.named_elsewhere.is_empty());
}

#[test]
fn an_app_named_in_full_or_by_an_alias_alone_keeps_the_brief_to_itself() {
    let full = Signals {
        named: names(&["reelay-seller"]),
        referenced: names(&["reelay-service"]),
        ..Signals::default()
    };
    assert_eq!(choose(&all(), &full).apps, ["reelay-seller"]);
    let alone = Signals {
        named: names(&["reelay-seller"]),
        aliased: names(&["reelay-seller"]),
        ..Signals::default()
    };
    assert_eq!(choose(&all(), &alone).apps, ["reelay-seller"]);
}

#[test]
fn work_outside_the_apps_shows_only_apps_holding_a_named_file() {
    // #409: names reelay-service in passing, and deployment/media-worker/app.py.
    let outside = Signals {
        named: names(&["reelay-service"]),
        outside: true,
        workspace: true,
        ..Signals::default()
    };
    let choice = choose(&all(), &outside);
    assert!(choice.apps.is_empty() && choice.workspace && choice.narrowed);
    assert_eq!(choice.named_elsewhere, ["reelay-service"]);
    let both = Signals {
        referenced: names(&["reelay-service"]),
        ..outside
    };
    let choice = choose(&all(), &both);
    assert_eq!(choice.apps, ["reelay-service"]);
    assert_eq!(choice.named_elsewhere, Vec::<String>::new());
}

#[test]
fn a_framework_repo_alone_shows_no_app_and_context_docs_do_not_narrow() {
    let upstream = Signals {
        upstream: names(&["metaphor-plugin-schema"]),
        ..Signals::default()
    };
    let choice = choose(&all(), &upstream);
    assert!(choice.apps.is_empty() && choice.narrowed);
    let context = Signals {
        workspace: true,
        ..Signals::default()
    };
    let choice = choose(&all(), &context);
    assert_eq!(choice.apps, all());
    assert!(choice.workspace && !choice.narrowed);
}

const MAP: &str = r#"{
  "apps": {"reelay-service": {"kind": "rust", "checks": ["scripts/rust-gate.sh --changed"]}},
  "rules": {"split_section": "2", "split_marker": "**TS**", "rows_of": {"rust": []}},
  "tests": {"rust": "t"},
  "workspace": {
    "checks": ["the pre-push hook runs on push"],
    "context": ["docs/**/*.md"],
    "areas": {
      "tools/reelay-tools": {"kind": "rust", "phrases": ["reelay-tools"], "checks": ["cargo test in tools/reelay-tools"]},
      "deployment": {"checks": ["metaphor env contract"]}
    }
  }
}"#;

fn workspace(root: &Path) -> Workspace {
    Workspace {
        root: root.to_path_buf(),
        main: root.to_path_buf(),
        name: "reelay-workspace".to_string(),
        map: brief_map::parse(MAP).expect("map"),
        rules_text: String::new(),
        apps: Vec::new(),
        linking: Vec::new(),
        project_tops: names(&["apps", "modules"]),
    }
}

fn tree() -> tempfile::TempDir {
    let tmp = tempfile::TempDir::new().expect("tmp");
    for file in [
        "deployment/media-worker/app.py",
        "deployment/media-worker/test_app.py",
        "tools/reelay-tools/src/main.rs",
        "docs/agent/rules.md",
        "apps/reelay-service/scripts/weekly-mutants.sh",
    ] {
        let path = tmp.path().join(file);
        fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        fs::write(path, "").expect("file");
    }
    tmp
}

#[test]
fn files_the_issue_names_outside_the_apps_are_found_with_their_tests_and_checks() {
    let tmp = tree();
    let ws = workspace(tmp.path());
    let refs = references_in("deployment/media-worker/app.py is Python.");
    let part = workspace_part(&ws, &refs, "Move the media worker", "").expect("a workspace part");
    assert_eq!(part.kind, PartKind::Workspace);
    assert_eq!(part.hits[0].path, "deployment/media-worker/app.py");
    assert_eq!(part.tests, ["deployment/media-worker/test_app.py"]);
    assert_eq!(
        part.place.checks,
        ["the pre-push hook runs on push", "metaphor env contract"]
    );
    assert_eq!(part.place.kind, None);
}

#[test]
fn an_area_named_by_a_phrase_joins_with_its_kind_and_checks() {
    let tmp = tree();
    let ws = workspace(tmp.path());
    let text = "`reelay-tools catalog features` fails";
    let part = workspace_part(&ws, &references_in(text), text, "").expect("a workspace part");
    assert_eq!(part.hits[0].path, "tools/reelay-tools");
    assert_eq!(
        part.hits[0].note,
        "folder named by the issue as `reelay-tools`"
    );
    assert_eq!(part.place.kind.as_deref(), Some("rust"));
    assert!(part
        .place
        .checks
        .contains(&"cargo test in tools/reelay-tools".to_string()));
}

#[test]
fn docs_alone_are_context_and_app_paths_are_not_the_workspace_s() {
    let tmp = tree();
    let ws = workspace(tmp.path());
    let docs = references_in("see docs/agent/rules.md");
    assert_eq!(
        workspace_part(&ws, &docs, "", "").expect("part").kind,
        PartKind::Context
    );
    let app = references_in("apps/reelay-service/scripts/weekly-mutants.sh and gone/file.py");
    assert!(workspace_part(&ws, &app, "", "").is_none());
}
