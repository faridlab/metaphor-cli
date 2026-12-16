//! Reading one place, with the lookups passed in and files in a temporary folder.

use super::*;
use std::fs;

fn none_defined(_: &str) -> Option<String> {
    None
}

fn nothing(_: &str) -> Vec<String> {
    Vec::new()
}

fn refs() -> References {
    References::default()
}

#[test]
fn a_path_resolves_without_src_or_with_the_place_s_name() {
    let tmp = tempfile::TempDir::new().expect("tmp");
    let app = tmp.path().join("reelay-service");
    fs::create_dir_all(app.join("src/domain")).expect("dirs");
    fs::write(app.join("src/domain/gate.rs"), "").expect("file");
    for written in [
        "domain/gate.rs",
        "src/domain/gate.rs",
        "apps/reelay-service/src/domain/gate.rs",
    ] {
        assert_eq!(
            resolve_in(&app, written).as_deref(),
            Some("src/domain/gate.rs"),
            "{written}"
        );
    }
    assert_eq!(resolve_in(&app, "domain/missing.rs"), None);
}

#[test]
fn the_home_of_each_symbol_is_added_once() {
    let tmp = tempfile::TempDir::new().expect("tmp");
    let homes = |s: &str| match s {
        "onlyRoles" | "ROLE_LABEL" => Some("src/labels.ts".to_string()),
        "BARREL" => Some("src/index.ts".to_string()),
        _ => None,
    };
    let look = Lookup {
        dir: tmp.path(),
        where_defined: &homes,
        find_named: &nothing,
        find_ending: &nothing,
    };
    let refs = References {
        symbols: ["onlyRoles", "ROLE_LABEL", "missing", "BARREL"]
            .map(String::from)
            .to_vec(),
        ..refs()
    };
    let hits = named_files(&look, &refs, &[]);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].path, "src/labels.ts");
    assert!(hits[0].note.contains("onlyRoles") && hits[0].note.contains("ROLE_LABEL"));
}

#[test]
fn bare_names_resolve_and_say_when_several_share_one() {
    let tmp = tempfile::TempDir::new().expect("tmp");
    let homes = |n: &str| -> Vec<String> {
        match n {
            "metrics.test.tsx" => vec!["src/console/metrics/metrics.test.tsx".to_string()],
            "index.test.ts" => vec![
                "src/a/index.test.ts".to_string(),
                "src/b/index.test.ts".to_string(),
            ],
            _ => Vec::new(),
        }
    };
    let look = Lookup {
        dir: tmp.path(),
        where_defined: &none_defined,
        find_named: &homes,
        find_ending: &nothing,
    };
    let refs = References {
        file_names: ["metrics.test.tsx", "index.test.ts"]
            .map(String::from)
            .to_vec(),
        ..refs()
    };
    let hits = named_files(&look, &refs, &[]);
    let paths: Vec<&str> = hits.iter().map(|h| h.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "src/console/metrics/metrics.test.tsx",
            "src/a/index.test.ts",
            "src/b/index.test.ts"
        ]
    );
    assert_eq!(hits[0].note, "named by the issue");
    assert!(hits[1].note.contains("2 files have this name"));
}

#[test]
fn a_partial_path_falls_back_to_the_files_ending_with_it() {
    let tmp = tempfile::TempDir::new().expect("tmp");
    let ending = |p: &str| -> Vec<String> {
        match p {
            "orders/stages.ts" => vec!["src/reelay/orders/stages.ts".to_string()],
            "a/b.ts" => vec!["x/a/b.ts".to_string(), "y/a/b.ts".to_string()],
            "eval/rules.tsv" => vec!["crates/asisten-intent/eval/rules.tsv".to_string()],
            _ => Vec::new(),
        }
    };
    let look = Lookup {
        dir: tmp.path(),
        where_defined: &none_defined,
        find_named: &nothing,
        find_ending: &ending,
    };
    let refs = References {
        paths: ["orders/stages.ts", "a/b.ts"].map(String::from).to_vec(),
        other_paths: ["eval/rules.tsv", "src/domain"].map(String::from).to_vec(),
        ..refs()
    };
    let hits = named_files(&look, &refs, &[]);
    let paths: Vec<&str> = hits.iter().map(|h| h.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "src/reelay/orders/stages.ts",
            "x/a/b.ts",
            "y/a/b.ts",
            "crates/asisten-intent/eval/rules.tsv"
        ]
    );
    assert!(hits[1].note.contains("2 files end with `a/b.ts`"));
}

#[test]
fn migrations_and_cited_rules_name_their_files() {
    let tmp = tempfile::TempDir::new().expect("tmp");
    fs::create_dir_all(tmp.path().join("migrations")).expect("dirs");
    fs::create_dir_all(tmp.path().join("src")).expect("dirs");
    fs::write(
        tmp.path().join("migrations/20261215600100_guard.up.sql"),
        "",
    )
    .expect("up");
    fs::write(tmp.path().join("src/x.rs"), "").expect("x");
    let rule = SpecRule {
        id: "R779".to_string(),
        error_code: "moderation_action_transition".to_string(),
        enforced_by: vec!["src/x.rs".to_string(), "src/gone.rs".to_string()],
        ..SpecRule::default()
    };
    let look = Lookup {
        dir: tmp.path(),
        where_defined: &none_defined,
        find_named: &nothing,
        find_ending: &nothing,
    };
    let refs = References {
        migrations: vec!["20261215600100".to_string()],
        codes: vec!["moderation_action_transition".to_string()],
        ..refs()
    };
    let hits = named_files(&look, &refs, &[rule]);
    assert_eq!(hits[0].path, "migrations/20261215600100_guard.up.sql");
    assert_eq!(hits[0].note, "migration named by the issue");
    assert_eq!(hits[1].path, "src/x.rs");
    assert_eq!(
        hits[1].note,
        "enforces R779, whose code `moderation_action_transition` the issue names"
    );
    assert_eq!(hits.len(), 2);
}

#[test]
fn files_under_skip_dependencies_builds_and_the_named_top_folders() {
    let tmp = tempfile::TempDir::new().expect("tmp");
    for file in [
        "a.ts",
        "node_modules/x/y.ts",
        "deep/target/z.rs",
        "apps/app/b.ts",
        "src/apps/c.ts",
    ] {
        let path = tmp.path().join(file);
        fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        fs::write(path, "").expect("file");
    }
    assert_eq!(
        files_under(tmp.path(), &["apps".to_string()]),
        ["a.ts", "src/apps/c.ts"]
    );
}

#[test]
fn landmarks_list_only_what_the_place_has() {
    let tmp = tempfile::TempDir::new().expect("tmp");
    fs::write(tmp.path().join("vitest.config.ts"), "").expect("file");
    fs::create_dir(tmp.path().join("messages")).expect("dir");
    let wanted = ["vitest.config.ts", "rules.config.json", "messages/"].map(String::from);
    assert_eq!(
        landmarks_in(tmp.path(), &wanted),
        ["vitest.config.ts", "messages/"]
    );
}

#[test]
fn a_workspace_path_is_a_file_or_folder_outside_the_app_checkouts() {
    let tmp = tempfile::TempDir::new().expect("tmp");
    for file in [
        "deployment/media-worker/app.py",
        "apps/reelay-service/src/a.rs",
    ] {
        let path = tmp.path().join(file);
        fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        fs::write(path, "").expect("file");
    }
    let skip = ["apps".to_string(), "modules".to_string()];
    let file = workspace_hit(tmp.path(), "deployment/media-worker/app.py", &skip).expect("file");
    assert_eq!(file.note, "named by the issue");
    let folder = workspace_hit(tmp.path(), "deployment/media-worker/", &skip).expect("folder");
    assert_eq!(
        (folder.path.as_str(), folder.note.as_str()),
        ("deployment/media-worker", "folder named by the issue")
    );
    assert!(workspace_hit(tmp.path(), "apps/reelay-service/src/a.rs", &skip).is_none());
    assert!(workspace_hit(tmp.path(), "deployment/gone.py", &skip).is_none());
    assert!(workspace_hit(tmp.path(), "deployment/../apps", &skip).is_none());
}

#[test]
fn spec_files_are_named_by_a_search_word() {
    let tmp = tempfile::TempDir::new().expect("tmp");
    fs::create_dir_all(tmp.path().join("schema/hooks")).expect("dirs");
    fs::create_dir_all(tmp.path().join("schema/workflows")).expect("dirs");
    fs::write(tmp.path().join("schema/hooks/media-review.hook.yaml"), "").expect("hook");
    fs::write(tmp.path().join("schema/hooks/order.hook.yaml"), "").expect("hook");
    fs::write(
        tmp.path()
            .join("schema/workflows/media-upload.workflow.yaml"),
        "",
    )
    .expect("flow");
    assert_eq!(
        spec_files_named(tmp.path(), &["media".to_string()]),
        [
            "schema/hooks/media-review.hook.yaml",
            "schema/workflows/media-upload.workflow.yaml"
        ]
    );
}
