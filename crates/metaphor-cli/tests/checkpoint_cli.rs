//! `metaphor checkpoint` against a throwaway git repository holding one page.

use assert_cmd::Command;
use std::fs;
use std::path::Path;
use std::process::Command as Std;
use tempfile::TempDir;

const PAGE: &str = "docs/checkpoints/388-checkpoint-file.md";
const TEMPLATE_PAGE: &str = "---
kind: checkpoint
title: 388 Checkpoint file
---
# 388 Checkpoint file

## Goal

*One line: what finished looks like.*

## Next step

## Done

## Decisions

## Open questions

## Where the work is

## Notes for the next agent
";

fn git(dir: &Path, args: &[&str]) -> String {
    let mut command = Std::new("git");
    command.args(args).current_dir(dir);
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    let out = command.output().expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A DIT checkout with one page and a file someone else staged.
fn dit_repo() -> TempDir {
    let tmp = TempDir::new().expect("temp dir");
    let dir = tmp.path();
    git(dir, &["init", "-q"]);
    git(dir, &["config", "user.email", "test@example.invalid"]);
    git(dir, &["config", "user.name", "test"]);
    fs::create_dir_all(dir.join("docs/checkpoints")).expect("mkdir");
    fs::write(dir.join(PAGE), TEMPLATE_PAGE).expect("page");
    fs::write(dir.join("other.md"), "staged by someone else\n").expect("other");
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", "start"]);
    fs::write(dir.join("other.md"), "changed by someone else\n").expect("other");
    git(dir, &["add", "other.md"]);
    tmp
}

fn checkpoint(dir: &Path, args: &[&str]) -> assert_cmd::assert::Assert {
    let mut command = Command::cargo_bin("metaphor").expect("binary");
    command
        .arg("checkpoint")
        .arg("--dit")
        .arg(dir)
        .args(args)
        .current_dir(dir);
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    command.assert()
}

#[test]
fn writes_commit_the_page_alone() {
    let tmp = dit_repo();
    let dir = tmp.path();
    for args in [
        &[
            "step",
            "#388",
            "Wrote the template",
            "--proof",
            "dit docs templates",
            "--next",
            "Write the script",
        ][..],
        &["decide", "#388", "Lives in reelay-dit", "--why", "owner"],
        &["ask", "#388", "Push after every step?"],
        &["answer", "#388", "1", "No"],
        &["where", "#388", "reelay-workspace", "/tmp/a", "feat/x"],
        &["where", "#388", "reelay-workspace", "/tmp/b", "feat/y"],
    ] {
        checkpoint(dir, args).success().stdout(format!("{PAGE}\n"));
    }
    let page = fs::read_to_string(dir.join(PAGE)).expect("page");
    assert!(page.contains("## Next step\n\nWrite the script\n"));
    assert!(page.contains(" Wrote the template (dit docs templates)\n"));
    assert!(page.contains("- [x] Push after every step? → No\n"));
    assert!(page.contains("## Where the work is\n\n- reelay-workspace: /tmp/b on feat/y\n\n"));
    let log = git(dir, &["log", "--format=%s", "-7"]);
    let subjects: Vec<&str> = log.lines().collect();
    assert_eq!(subjects.len(), 7);
    assert!(subjects[..6].iter().all(|s| s.contains("#388")));
    assert_eq!(
        subjects[0],
        "Record where the work is in the checkpoint for #388"
    );
    assert_eq!(git(dir, &["diff", "--cached", "--name-only"]), "other.md\n");
}

#[test]
fn show_prints_the_summary_and_the_whole_page() {
    let tmp = dit_repo();
    let dir = tmp.path();
    checkpoint(dir, &["next", "#388", "Port the done check"]).success();
    checkpoint(dir, &["show", "#388"])
        .success()
        .stdout(predicates::str::contains(
            "# Where #388 stands (docs/checkpoints/388-checkpoint-file.md)",
        ))
        .stdout(predicates::str::contains(
            "- **Next step:** Port the done check",
        ));
    checkpoint(dir, &["show", "#388", "--full"])
        .success()
        .stdout(predicates::str::starts_with("---\nkind: checkpoint\n"));
    checkpoint(dir, &["show", "#999"])
        .code(1)
        .stdout("#999 has no checkpoint.\n");
}

#[test]
fn writes_inside_a_git_hook_leave_the_pushing_repository_alone() {
    let tmp = dit_repo();
    let dir = tmp.path();
    let decoy = TempDir::new().expect("decoy");
    git(decoy.path(), &["init", "-q"]);
    git(
        decoy.path(),
        &[
            "-c",
            "user.name=d",
            "-c",
            "user.email=d@example.invalid",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "decoy",
        ],
    );
    let config_before = fs::read_to_string(decoy.path().join(".git/config")).expect("config");
    let mut command = Command::cargo_bin("metaphor").expect("binary");
    command
        .args(["checkpoint", "--dit"])
        .arg(dir)
        .args(["note", "#388", "written from inside a hook"])
        .env("GIT_DIR", decoy.path().join(".git"))
        .env("GIT_INDEX_FILE", decoy.path().join(".git/index"));
    command.assert().success();
    assert_eq!(
        fs::read_to_string(decoy.path().join(".git/config")).expect("config"),
        config_before
    );
    assert_eq!(git(decoy.path(), &["log", "--format=%s"]), "decoy\n");
    let page = fs::read_to_string(dir.join(PAGE)).expect("page");
    assert!(page.contains("- written from inside a hook\n"));
}

#[test]
fn refusals_leave_the_page_alone() {
    let tmp = dit_repo();
    let dir = tmp.path();
    checkpoint(dir, &["answer", "#388", "3", "x"])
        .code(1)
        .stderr("checkpoint: there is no question 3 (0 recorded)\n");
    checkpoint(dir, &["note", "#999", "x"])
        .code(1)
        .stderr("checkpoint: #999 has no checkpoint yet; run `start '#999'`\n");
    checkpoint(dir, &["note", "nope", "x"])
        .code(1)
        .stderr("checkpoint: 'nope' is not an issue number such as '#388'\n");
    assert_eq!(
        fs::read_to_string(dir.join(PAGE)).expect("page"),
        TEMPLATE_PAGE
    );
}

#[test]
fn start_refuses_an_issue_dit_does_not_show() {
    let tmp = dit_repo();
    let dir = tmp.path();
    checkpoint(
        dir,
        &[
            "--dit-workspace",
            "no-such-dit-workspace-for-tests",
            "start",
            "#389",
        ],
    )
    .code(1)
    .stderr(predicates::str::contains("DIT shows no issue #389"));
    let names: Vec<String> = fs::read_dir(dir.join("docs/checkpoints"))
        .expect("folder")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["388-checkpoint-file.md"]);
}
