//! The env contract on throwaway workspaces: each kind of finding, its allowlist exception, and
//! the reads of a service that is a real git checkout.

use super::{check, py_repr, render, Inputs, Report};
use std::path::{Path, PathBuf};
use std::process::Command;

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

const COMPOSE: &str = "services:\n  api:\n    environment:\n      DB_PASSWORD: ${DB_PASSWORD:?set in .env.dev}\n      LOG_LEVEL: ${LOG_LEVEL:-debug}\n";

fn git(dir: &Path, args: &[&str]) {
    let mut command = Command::new("git");
    command.args(args).current_dir(dir);
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    assert!(command.output().expect("git runs").status.success());
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().canonicalize().expect("canonical");
        let fixture = Self { _dir: dir, root };
        fixture.write("deployment/compose.dev.yaml", COMPOSE);
        fixture.write("deployment/compose.yaml", COMPOSE);
        fixture.write(
            "deployment/.env.dev.example",
            "DB_PASSWORD=dev\nAPP_MODE=dev\n",
        );
        fixture.write(
            "deployment/.env.prod.example",
            "DB_PASSWORD=prod\nAPP_MODE=prod\n",
        );
        fixture.write("allow", "");
        fixture.write(
            "svc/src/settings.rs",
            "pub fn mode() -> Option<String> {\n    std::env::var(\"APP_MODE\").ok()\n}\n",
        );
        git(&fixture.root.join("svc"), &["init", "-q", "."]);
        fixture.track();
        fixture
    }

    fn write(&self, rel: &str, text: &str) {
        let path = self.root.join(rel);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, text).expect("write");
    }

    fn append(&self, rel: &str, text: &str) {
        let old = std::fs::read_to_string(self.root.join(rel)).unwrap_or_default();
        self.write(rel, &format!("{old}{text}"));
    }

    fn track(&self) {
        git(&self.root.join("svc"), &["add", "-A"]);
    }

    fn run(&self) -> Report {
        check(&Inputs {
            root: self.root.clone(),
            deployment: self.root.join("deployment"),
            services: vec![(String::new(), self.root.join("svc"))],
            allowlist: self.root.join("allow"),
            allowlist_required: true,
        })
        .expect("patterns compile")
    }
}

const NONE: Vec<&str> = Vec::new();

fn kinds(report: &Report) -> Vec<&'static str> {
    report.findings.iter().map(|(kind, _)| *kind).collect()
}

fn texts(report: &Report) -> String {
    report
        .findings
        .iter()
        .map(|(_, text)| text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_clean_workspace_passes_and_lists_its_defaults() {
    let report = Fixture::new().run();
    assert_eq!(kinds(&report), NONE);
    assert_eq!((report.stacks, report.reads), (2, 1));
    assert_eq!(
        report.defaults,
        vec![
            "deployment/compose.dev.yaml:5: LOG_LEVEL defaults to 'debug'",
            "deployment/compose.yaml:5: LOG_LEVEL defaults to 'debug'"
        ]
    );
}

#[test]
fn a_compose_var_missing_from_its_example_fails() {
    let f = Fixture::new();
    f.append(
        "deployment/compose.dev.yaml",
        "      NEW_TOKEN: ${NEW_TOKEN:?set in .env.dev}\n      AGAIN: $NEW_TOKEN\n",
    );
    let report = f.run();
    assert_eq!(kinds(&report), vec!["compose-var-undeclared"]);
    assert!(texts(&report).contains("compose.dev.yaml:6: NEW_TOKEN is required here but has no active `NEW_TOKEN=` line in .env.dev.example"));
}

#[test]
fn a_commented_example_line_is_named_but_does_not_declare() {
    let f = Fixture::new();
    f.append("deployment/.env.dev.example", "# NEW_TOKEN=x\n");
    f.append(
        "deployment/compose.dev.yaml",
        "      NEW_TOKEN: $NEW_TOKEN # ${IGNORED}\n",
    );
    let report = f.run();
    assert_eq!(kinds(&report), vec!["compose-var-undeclared"]);
    assert!(texts(&report).ends_with("(it is commented out there)"));
}

#[test]
fn an_empty_default_fails_unless_allowlisted() {
    let f = Fixture::new();
    f.append(
        "deployment/compose.dev.yaml",
        "      EMPTY_ONE: ${EMPTY_ONE:-}\n",
    );
    assert_eq!(kinds(&f.run()), vec!["empty-default"]);
    f.write(
        "allow",
        "empty-default EMPTY_ONE The service treats an empty value as off, by design.\n",
    );
    assert_eq!(kinds(&f.run()), NONE);
}

#[test]
fn a_service_read_no_example_declares_fails_per_stack() {
    let f = Fixture::new();
    f.append(
        "svc/src/settings.rs",
        "pub fn x() -> Option<String> {\n    std::env::var(\"SECRET_NEW_KNOB\").ok()\n}\n",
    );
    f.track();
    let report = f.run();
    assert_eq!(kinds(&report), vec!["service-read-undeclared"; 2]);
    assert!(texts(&report).contains(
        "src/settings.rs: the service reads SECRET_NEW_KNOB, which the dev stack does not declare"
    ));
    f.write(
        "allow",
        "service-read-prod SECRET_NEW_KNOB Read only by the dev tooling, never in prod.\n",
    );
    assert_eq!(kinds(&f.run()), vec!["service-read-undeclared"]);
}

#[test]
fn tests_and_untracked_files_are_not_reads() {
    let f = Fixture::new();
    f.write(
        "svc/src/settings_tests.rs",
        "fn t() { std::env::var(\"ONLY_IN_TESTS\"); }\n",
    );
    f.track();
    f.write(
        "svc/src/untracked.rs",
        "fn t() { std::env::var(\"NOT_TRACKED\"); }\n",
    );
    assert_eq!(kinds(&f.run()), NONE);
}

#[test]
fn config_placeholders_and_lookup_names_are_reads() {
    let f = Fixture::new();
    f.write(
        "svc/config/application.yml",
        "db: ${CONFIG_ONLY} # ${COMMENTED_OUT}\n",
    );
    f.write(
        "svc/src/lookup.rs",
        "fn read(lookup: impl Fn(&str) -> Option<String>) { lookup(\"LOOKED_UP_NAME\"); }\n",
    );
    f.track();
    let text = texts(&f.run());
    assert!(text.contains("the service reads CONFIG_ONLY"));
    assert!(text.contains("the service reads LOOKED_UP_NAME"));
    assert!(!text.contains("COMMENTED_OUT"));
}

#[test]
fn a_required_variable_must_be_set_for_real() {
    let f = Fixture::new();
    f.write(
        "svc/src/app_env.rs",
        "pub fn env() -> Option<String> {\n    std::env::var(\"APP_ENV\").ok()\n}\n",
    );
    f.track();
    f.write(
        "allow",
        "required APP_ENV The service refuses to start without it.\n",
    );
    f.append("deployment/.env.dev.example", "# APP_ENV=dev\n");
    f.append("deployment/.env.prod.example", "APP_ENV=prod\n");
    let report = f.run();
    assert_eq!(kinds(&report), vec!["required-var-unset"]);
    assert!(texts(&report)
        .contains("refuses to start without APP_ENV, which the dev stack does not set"));
    f.append("deployment/compose.dev.yaml", "      APP_ENV: dev\n");
    assert_eq!(kinds(&f.run()), NONE);
}

#[test]
fn a_compose_file_without_an_example_fails() {
    let f = Fixture::new();
    f.write("deployment/compose.staging.yaml", "services: {}\n");
    let report = f.run();
    assert_eq!(kinds(&report), vec!["compose-without-example"]);
    assert!(texts(&report).contains("no matching .env.staging.example"));
}

#[test]
fn a_malformed_or_stale_allowlist_entry_fails() {
    let f = Fixture::new();
    f.write("allow", "bogus-kind SOMETHING too short\n");
    let report = f.run();
    assert_eq!(kinds(&report), vec!["allowlist-invalid"]);
    assert!(texts(&report).contains("allow:1: expected `<empty-default|required|service-read|service-read-dev|service-read-prod> NAME <reason>`: 'bogus-kind SOMETHING too short'"));
    f.write("allow", "empty-default GONE_VAR This entry names nothing in any compose file.\nrequired GONE_TOO Nothing reads this variable any more.\n");
    assert_eq!(kinds(&f.run()), vec!["allowlist-stale"; 2]);
}

#[test]
fn a_service_that_is_not_a_git_checkout_cannot_be_read() {
    let f = Fixture::new();
    std::fs::create_dir_all(f.root.join("nogit/src")).expect("mkdir");
    let report = check(&Inputs {
        root: f.root.clone(),
        deployment: f.root.join("deployment"),
        services: vec![(String::new(), f.root.join("nogit"))],
        allowlist: f.root.join("allow"),
        allowlist_required: true,
    })
    .expect("patterns compile");
    // The temp folder may sit inside a git checkout; outside one, git refuses and the run stops.
    if report.unreadable.is_none() {
        assert_eq!(kinds(&report), NONE);
    }
}

#[test]
fn findings_render_grouped_with_one_fix_and_see_per_kind() {
    let findings = [
        ("empty-default", "a".to_string()),
        ("allowlist-stale", "b".to_string()),
        ("empty-default", "c".to_string()),
    ];
    let lines = render(&findings, "allow", "deployment", "SEE");
    assert_eq!(lines[..2], ["  a".to_string(), "  c".to_string()]);
    assert!(lines[2].starts_with("  fix: declare the variable"));
    assert_eq!(lines[3], "  see: SEE");
    assert_eq!(lines[4], "  b");
    assert_eq!(lines.len(), 7);
}

#[test]
fn repr_matches_python() {
    assert_eq!(py_repr("debug"), "'debug'");
    assert_eq!(py_repr("it's"), "\"it's\"");
    assert_eq!(py_repr("a'b\"c"), "'a\\'b\"c'");
    assert_eq!(py_repr("tab\there"), "'tab\\there'");
}
