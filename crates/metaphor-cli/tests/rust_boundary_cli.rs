//! `metaphor rust boundary` on a throwaway tree: generated and test files, the check against both
//! baselines, `--write` and the failures that stop it.

use assert_cmd::Command;
use std::fs;
use tempfile::TempDir;

const SWALLOW: &str = "async fn f() { let m = repo.find(id).await.ok(); }\n";
const APP: &str = "src/application/services/x_service.rs";

struct Tree(TempDir);

impl Tree {
    fn new(files: &[(&str, &str, &str, &str)]) -> Tree {
        let tree = Tree(TempDir::new().expect("temp dir"));
        let mut rows = String::new();
        for (path, kind, folder, text) in files {
            tree.write(path, text);
            rows.extend(format!("{path}\t{kind}\t{folder}\n").chars());
        }
        tree.write("files.tsv", &rows);
        tree.baselines("", "");
        tree
    }

    fn write(&self, path: &str, text: &str) {
        let full = self.0.path().join(path);
        fs::create_dir_all(full.parent().expect("parent")).expect("dir");
        fs::write(full, text).expect("write");
    }

    fn baselines(&self, core: &str, rules: &str) {
        self.write(
            "scripts/boundary-guard.baseline",
            &format!("# core\n{core}"),
        );
        self.write(
            "scripts/boundary-guard.rules.baseline",
            &format!("# rules\n{rules}"),
        );
    }

    fn run(&self, args: &[&str]) -> (i32, String, String) {
        let out = Command::cargo_bin("metaphor")
            .expect("binary")
            .current_dir(self.0.path())
            .args([
                "rust",
                "boundary",
                "--files",
                "files.tsv",
                "--see",
                "docs/x.md#boundary",
            ])
            .args(args)
            .output()
            .expect("run");
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }
}

#[test]
fn generated_and_test_files_are_not_ratcheted_but_generated_ones_are_shown() {
    let big = format!("{SWALLOW}{}", "x\n".repeat(600));
    let tree = Tree::new(&[
        (
            "src/application/service/gen_service.rs",
            "generated",
            "src/application",
            &big,
        ),
        (
            "src/application/services/x_service_tests.rs",
            "hand",
            "src/application",
            &big,
        ),
        (APP, "hand", "src/application", SWALLOW),
    ]);
    tree.baselines("", "src/application\tswallowed\t1\n");
    let (code, out, err) = tree.run(&[]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("1 hand-written hits and 0 files over 500 lines"),
        "{out}"
    );
    assert!(
        out.contains("generated files, not ratcheted: src/application swallowed 1"),
        "{out}"
    );
    assert!(!(out + &err).contains("fix:"));
}

#[test]
fn a_rise_fails_with_its_places_and_one_fix_per_kind() {
    let src = "use sqlx::PgPool;\nfn f() { let _ = Utc::now(); }\n";
    let tree = Tree::new(&[
        (APP, "hand", "src/application", src),
        (
            "src/application/services/y_service.rs",
            "hand",
            "src/application",
            src,
        ),
    ]);
    let (code, _, err) = tree.run(&[]);
    assert_eq!(code, 1);
    assert!(
        err.contains("FAIL boundary guard: src/application sqlx: 2 (baseline 0)"),
        "{err}"
    );
    assert!(err.contains(&format!("    {APP}:1\n")), "{err}");
    assert_eq!(err.matches("  fix: ").count(), 2, "{err}");
    assert_eq!(err.matches("  see: docs/x.md#boundary").count(), 2, "{err}");
}

#[test]
fn a_listed_file_may_shrink_not_grow_and_a_lower_count_is_reported() {
    let path = "src/infrastructure/big.rs";
    let tree = Tree::new(&[(
        path,
        "hand",
        "src/infrastructure",
        &"fn f() {}\n".repeat(600),
    )]);
    tree.baselines("", &format!("{path}\tlines\t650\n"));
    let (code, out, _) = tree.run(&[]);
    assert_eq!(code, 0);
    assert!(
        out.contains(&format!("       {path} lines: 650 -> 600")),
        "{out}"
    );
    tree.baselines("", &format!("{path}\tlines\t550\n"));
    let (code, _, err) = tree.run(&[]);
    assert_eq!(code, 1);
    assert!(
        err.contains(&format!("{path} lines: 600 (baseline 550)")),
        "{err}"
    );
    assert!(
        err.contains("  fix: split the file below 500 lines"),
        "{err}"
    );
}

#[test]
fn write_splits_the_rows_between_the_two_baselines() {
    let src = "use sqlx::PgPool;\nfn f() -> anyhow::Result<()> { Ok(()) }\n";
    let tree = Tree::new(&[(APP, "hand", "src/application", src)]);
    let (code, _, err) = tree.run(&["--write", "core.out", "--write-rules", "rules.out"]);
    assert_eq!(code, 0, "{err}");
    let ns06 = fs::read_to_string(tree.0.path().join("core.out")).expect("core");
    let ratchets = fs::read_to_string(tree.0.path().join("rules.out")).expect("rules");
    assert!(
        ns06.starts_with("# NS06") && ns06.ends_with("src/application\tsqlx\t1\n"),
        "{ns06}"
    );
    assert!(
        ratchets.ends_with("src/application\tanyhow\t1\n"),
        "{ratchets}"
    );
}

#[test]
fn a_missing_baseline_or_file_stops_with_exit_2() {
    let tree = Tree::new(&[(APP, "hand", "src/application", "fn f() {}\n")]);
    fs::remove_file(tree.0.path().join("scripts/boundary-guard.rules.baseline")).expect("rm");
    let (code, _, err) = tree.run(&[]);
    assert_eq!(code, 2);
    assert!(
        err.contains("scripts/boundary-guard.rules.baseline is missing"),
        "{err}"
    );
    tree.write("files.tsv", "src/gone.rs\thand\tsrc\n");
    let (code, _, err) = tree.run(&[]);
    assert_eq!(code, 2);
    assert!(err.contains("cannot read src/gone.rs"), "{err}");
}

#[test]
fn report_lists_every_finding_and_the_totals() {
    let tree = Tree::new(&[(APP, "hand", "src/application", SWALLOW)]);
    let (code, out, _) = tree.run(&["--report"]);
    assert_eq!(code, 0);
    assert!(
        out.contains(&format!("src/application\tswallowed\t{APP}:1\n")),
        "{out}"
    );
    assert!(
        out.contains("hand-written: src/application swallowed 1\n"),
        "{out}"
    );
    assert!(out.contains("generated (not ratcheted): none\n"), "{out}");
}
