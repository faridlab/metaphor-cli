//! `metaphor rust baseline` on throwaway repositories: `main` published as origin/main, then a
//! `work` branch. Every git call drops the GIT_* variables a hook sets, so a run under a pre-push
//! hook never touches the repository being pushed.

use assert_cmd::Command;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

const CONFIG: &str = "see: docs/ratchets.md#guard
guarded:
  - {path: scripts/rows.baseline, format: rows, fix: clear the new finding, see: docs/r.md#rows}
  - {path: schema/rules.baseline.yaml, format: lists, fix: enforce the rule, see: docs/r.md#rules}
  - {path: deny.toml, format: deny, fix: drop the exception, see: docs/r.md#deny}
  - {path: Cargo.toml, format: cargo-lints, fix: restore the lint, see: docs/r.md#lints}
gate_files:
  - metaphor\\.baseline\\.yaml
  - scripts/gate\\.sh
";
const BASE: [(&str, &str); 4] = [
    ("scripts/rows.baseline", "src/domain\tunwrap_used\t1\n"),
    (
        "schema/rules.baseline.yaml",
        "warnings: 1\nbypassable_rules: []\n",
    ),
    ("deny.toml", "[advisories]\nignore = []\n"),
    ("Cargo.toml", "[lints.clippy]\nunwrap_used = \"deny\"\n"),
];
const RAISED: [(&str, &str); 4] = [
    ("scripts/rows.baseline", "src/domain\tunwrap_used\t2\n"),
    (
        "schema/rules.baseline.yaml",
        "warnings: 2\nbypassable_rules: []\n",
    ),
    (
        "deny.toml",
        "[advisories]\nignore = [\"RUSTSEC-2020-0001\"]\n",
    ),
    ("Cargo.toml", "[lints.clippy]\nunwrap_used = \"warn\"\n"),
];
const REASON: &str = "the old queue is drained next sprint";

struct Repo {
    dir: TempDir,
}

impl Repo {
    fn new() -> Repo {
        let repo = Repo {
            dir: TempDir::new().expect("temp dir"),
        };
        repo.git(&["init", "-q", "-b", "main"]);
        repo.git(&["config", "user.email", "t@example.invalid"]);
        repo.git(&["config", "user.name", "t"]);
        repo.git(&["config", "commit.gpgsign", "false"]);
        repo.write("metaphor.baseline.yaml", CONFIG);
        for (path, text) in BASE {
            repo.write(path, text);
        }
        repo.commit("base");
        repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        repo.git(&["checkout", "-qb", "work"]);
        repo
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn git(&self, args: &[&str]) {
        let mut command = std::process::Command::new("git");
        command.arg("-C").arg(self.path()).args(args);
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                command.env_remove(key);
            }
        }
        let out = command.output().expect("git");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn write(&self, path: &str, text: &str) {
        let full = self.path().join(path);
        fs::create_dir_all(full.parent().expect("parent")).expect("dir");
        fs::write(full, text).expect("write");
    }

    fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", message]);
    }

    /// Exit code, stdout, stderr.
    fn guard(&self, args: &[&str]) -> (i32, String, String) {
        let mut command = Command::cargo_bin("metaphor").expect("binary");
        command
            .current_dir(self.path())
            .args(["rust", "baseline"])
            .args(args);
        let out = command.output().expect("run");
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }
}

#[test]
fn an_unchanged_branch_and_a_lowered_count_pass_without_fix_lines() {
    let repo = Repo::new();
    let (code, out, err) = repo.guard(&[]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.starts_with(
            "ok   baseline guard: no ratchet rose in the working tree against origin/main"
        ),
        "{out}"
    );
    repo.write("scripts/rows.baseline", "");
    repo.commit("lower");
    let (code, out, err) = repo.guard(&[]);
    assert_eq!(code, 0, "{err}");
    assert!(!(out + &err).contains("fix:"));
}

#[test]
fn every_guarded_file_fails_when_it_rises_with_its_own_fix() {
    let fixes = [
        "clear the new finding",
        "enforce the rule",
        "drop the exception",
        "restore the lint",
    ];
    for ((path, text), fix) in RAISED.into_iter().zip(fixes) {
        let repo = Repo::new();
        repo.write(path, text);
        repo.commit("raise");
        let (code, out, err) = repo.guard(&[]);
        assert_eq!(code, 1, "{path}: {err}");
        assert!(
            err.contains(&format!("FAIL baseline guard: {path}")),
            "{err}"
        );
        assert!(err.contains(&format!("  fix: {fix}\n")), "{err}");
        assert_eq!(err.matches("  fix: ").count(), 1, "{err}");
        assert!(!out.contains("ok   "), "{out}");
    }
}

#[test]
fn a_branch_that_is_only_behind_main_is_not_blamed() {
    let repo = Repo::new();
    repo.git(&["checkout", "-q", "main"]);
    repo.write("scripts/rows.baseline", "");
    repo.commit("main lowers");
    repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    repo.git(&["checkout", "-q", "work"]);
    assert_eq!(repo.guard(&[]).0, 0);
}

#[test]
fn a_trailer_passes_its_file_with_a_banner_and_not_another_file() {
    let repo = Repo::new();
    let (path, text) = RAISED[1];
    repo.write(path, text);
    repo.commit(&format!("raise\n\nBaseline-Raise: {path}: {REASON}"));
    let (code, out, err) = repo.guard(&[]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains(&"!".repeat(96)));
    assert!(err.contains(&format!(
        "!!! BASELINE RAISED with an explicit Baseline-Raise trailer: {path}"
    )));
    assert!(err.contains(REASON));
    assert!(
        !err.contains("fix:"),
        "a raise carried by a trailer is not a failure"
    );
    assert!(
        out.contains(&format!(
            "against origin/main: RAISED with a trailer: {path}"
        )),
        "{out}"
    );

    let other = Repo::new();
    other.write(RAISED[3].0, RAISED[3].1);
    other.commit(&format!("raise\n\nBaseline-Raise: deny.toml: {REASON}"));
    let (code, out, err) = other.guard(&[]);
    assert_eq!(code, 1);
    assert!(err.contains("FAIL baseline guard: Cargo.toml"), "{err}");
    assert!(
        out.contains("note baseline guard: unused Baseline-Raise trailer"),
        "{out}"
    );
}

#[test]
fn a_deleted_file_a_bad_trailer_and_a_missing_base_each_say_what_to_do() {
    let repo = Repo::new();
    repo.git(&["rm", "-q", "deny.toml", "Cargo.toml"]);
    repo.commit("delete both");
    let (code, _, err) = repo.guard(&[]);
    assert_eq!(code, 1);
    assert!(
        err.contains("deny.toml: deleted, while origin/main holds it"),
        "{err}"
    );
    assert_eq!(
        err.matches("  fix: restore the deleted file").count(),
        1,
        "{err}"
    );
    assert_eq!(
        err.matches("  see: docs/ratchets.md#guard").count(),
        1,
        "{err}"
    );

    let repo = Repo::new();
    repo.commit(&format!(
        "t\n\nBaseline-Raise: scripts/nothing.baseline: {REASON}\nBaseline-Raise: deny.toml: short"
    ));
    let (code, _, err) = repo.guard(&[]);
    assert_eq!(code, 1);
    assert!(err.contains("names no guarded file"), "{err}");
    assert!(
        err.contains("needs a reason of at least 15 characters"),
        "{err}"
    );
    assert_eq!(
        err.matches("  fix: write the trailer as").count(),
        1,
        "{err}"
    );

    repo.git(&["update-ref", "-d", "refs/remotes/origin/main"]);
    let (code, _, err) = repo.guard(&[]);
    assert_eq!(code, 2);
    assert!(
        err.contains("  fix: run `git fetch origin` so origin/main exists"),
        "{err}"
    );
}

#[test]
fn an_unreadable_file_a_failing_git_call_and_a_bad_candidate_stop_with_exit_2() {
    let repo = Repo::new();
    repo.write("deny.toml", "[advisories\nignore = [");
    repo.commit("broken");
    let (code, _, err) = repo.guard(&[]);
    assert_eq!(code, 2);
    assert!(
        err.contains("cannot read deny.toml: ") && err.contains("(at line 1, column"),
        "{err}"
    );
    let (code, _, err) = repo.guard(&["--rev", "0123456789abcdef0123456789abcdef01234567"]);
    assert_eq!(code, 2);
    assert!(err.contains("FAIL baseline guard: git merge-base"), "{err}");
    let (code, _, err) = repo.guard(&["--candidate", "nothing=somewhere"]);
    assert_eq!(code, 2);
    assert!(
        err.contains("--candidate needs <guarded path>=<file>"),
        "{err}"
    );
}

#[test]
fn a_candidate_is_checked_alone_and_written_only_when_nothing_rose() {
    let repo = Repo::new();
    let header = "# hand-written header\nwarnings: 1\nbypassable_rules: []\n";
    repo.write("schema/rules.baseline.yaml", header);
    repo.commit("header");
    let cand = repo.path().join("cand.yaml");
    fs::write(&cand, "# generated\nwarnings: 2\n").expect("cand");
    let given = format!("schema/rules.baseline.yaml={}", cand.display());
    let (code, _, err) = repo.guard(&["--candidate", &given, "--write"]);
    assert_eq!(code, 1, "{err}");
    assert!(
        err.contains("--write refused; schema/rules.baseline.yaml unchanged"),
        "{err}"
    );
    fs::write(&cand, "# generated\nwarnings: 0\n").expect("cand");
    let (code, out, err) = repo.guard(&["--candidate", &given, "--write"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("(schema/rules.baseline.yaml)"), "{out}");
    let written = fs::read_to_string(repo.path().join("schema/rules.baseline.yaml")).expect("read");
    assert_eq!(written, "# hand-written header\nwarnings: 0\n");
}

#[test]
fn a_change_to_the_gate_itself_is_named() {
    let repo = Repo::new();
    repo.write("scripts/gate.sh", "#!/bin/sh\n");
    repo.commit("gate");
    let (code, out, _) = repo.guard(&["--rev", "HEAD"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("note baseline guard: this branch changes the gate itself (scripts/gate.sh)"),
        "{out}"
    );
    assert!(out.contains("no ratchet rose in commit HEAD"), "{out}");
}

#[test]
fn a_missing_config_says_what_to_write() {
    let repo = Repo::new();
    repo.git(&["rm", "-q", "metaphor.baseline.yaml"]);
    let (code, _, err) = repo.guard(&[]);
    assert_eq!(code, 2);
    assert!(err.contains("metaphor.baseline.yaml"), "{err}");
    assert!(err.contains("  fix: list the ratchet files"), "{err}");
}

#[test]
fn under_a_hook_the_git_variables_do_not_point_it_at_another_repository() {
    let repo = Repo::new();
    repo.write(RAISED[0].0, RAISED[0].1);
    repo.commit("raise");
    let decoy = Repo::new();
    let mut command = Command::cargo_bin("metaphor").expect("binary");
    command
        .current_dir(repo.path())
        .args(["rust", "baseline", "--root"])
        .arg(repo.path())
        .env("GIT_DIR", decoy.path().join(".git"))
        .env("GIT_WORK_TREE", decoy.path());
    let out = command.output().expect("run");
    assert_eq!(
        out.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
