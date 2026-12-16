//! `metaphor rust inline-tests` on files in a temporary folder.

use assert_cmd::Command;
use predicates::str::contains;
use std::fs;
use tempfile::TempDir;

const INLINE: &str = "pub fn f() {}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n";
const SIBLING: &str = "pub fn f() {}\n\n#[cfg(test)]\n#[path = \"x_tests.rs\"]\nmod tests;\n";

fn guard() -> Command {
    let mut command = Command::cargo_bin("metaphor").expect("binary");
    command.args(["rust", "inline-tests", "--see", "docs/x.md#tests"]);
    command
}

#[test]
fn an_inline_module_fails_with_its_line_and_one_fix() {
    let tmp = TempDir::new().expect("temp dir");
    let a = tmp.path().join("a.rs");
    let b = tmp.path().join("b.rs");
    fs::write(&a, INLINE).expect("a");
    fs::write(&b, INLINE).expect("b");
    let out = guard().arg(&a).arg(&b).assert().code(1).stdout("");
    let stderr = String::from_utf8_lossy(&out.get_output().stderr).into_owned();
    assert!(stderr.contains(&format!("{}:4: mod tests {{ ... }}", a.display())));
    assert_eq!(stderr.matches("  fix: ").count(), 1, "{stderr}");
    assert_eq!(
        stderr.matches("  see: docs/x.md#tests").count(),
        1,
        "{stderr}"
    );
}

#[test]
fn a_clean_run_counts_the_files_and_prints_no_fix() {
    let tmp = TempDir::new().expect("temp dir");
    let file = tmp.path().join("x.rs");
    fs::write(&file, SIBLING).expect("x");
    guard()
        .arg(&file)
        .assert()
        .success()
        .stdout("ok   inline test modules: none in 1 hand-written files\n")
        .stderr("");
}

#[test]
fn a_missing_file_says_what_to_do() {
    let tmp = TempDir::new().expect("temp dir");
    let gone = tmp.path().join("gone.rs");
    guard()
        .arg(&gone)
        .assert()
        .code(2)
        .stderr(contains(format!(
            "FAIL inline test guard: cannot read {}: No such file or directory\n",
            gone.display()
        )))
        .stderr(contains(
            "  fix: pass the paths of existing hand-written .rs files",
        ));
}
