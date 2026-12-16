//! Which files a mutation run takes, and how its report reads.

use super::{glob_pattern, report, user_owned_globs, ReportOptions};
use regex::Regex;
use serde_json::{json, Value};

fn matches(glob: &str, path: &str) -> bool {
    Regex::new(&glob_pattern(glob))
        .expect("pattern")
        .is_match(path)
}

#[test]
fn the_user_owned_list_is_read_item_by_item_until_the_next_key() {
    let yaml = "version: 1\nuser_owned:\n  - \"src/a/**\"  # quoted\n  - 'src/b.rs'\n  - src/c.rs # bare\n  nested: no\n  - src/d.rs\nother:\n  - src/e.rs\n";
    let globs = user_owned_globs(yaml).expect("globs");
    assert_eq!(globs, ["src/a/**", "src/b.rs", "src/c.rs", "src/d.rs"]);
}

#[test]
fn a_glob_star_crosses_folders_and_a_double_star_slash_may_match_nothing() {
    assert!(matches("src/domain/**/*.rs", "src/domain/a.rs"));
    assert!(matches("src/domain/**/*.rs", "src/domain/x/y/a.rs"));
    assert!(matches("src/*.rs", "src/x/y.rs"));
    assert!(matches("src/app/**", "src/app/z.rs"));
    assert!(!matches("src/domain/*.rs", "src/domainx/a.rs"));
}

#[test]
fn question_marks_classes_and_regex_characters_keep_their_glob_meaning() {
    assert!(matches("src/fil?.rs", "src/file.rs"));
    assert!(!matches("src/fil?.rs", "src/filee.rs"));
    assert!(matches("src/[ab]c.rs", "src/ac.rs"));
    assert!(!matches("src/[ab]c.rs", "src/cc.rs"));
    assert!(matches("src/odd[.rs", "src/odd[.rs"));
    assert!(matches("src/p+q.rs", "src/p+q.rs"));
    assert!(!matches("src/p+q.rs", "src/ppq.rs"));
}

fn mutant(file: &str, line: i64, name: &str, summary: &str) -> Value {
    json!({"scenario": {"Mutant": {"file": file, "name": name, "span": {"start": {"line": line}}}},
           "summary": summary})
}

fn options(top: usize) -> ReportOptions<'static> {
    ReportOptions {
        title: "Run",
        elapsed: "",
        top,
    }
}

#[test]
fn the_report_counts_each_outcome_and_ranks_files_by_survivors() {
    let outcomes = json!({"outcomes": [
        {"scenario": "Baseline", "summary": "Success"},
        mutant("b.rs", 9, "replace g", "MissedMutant"),
        mutant("b.rs", 3, "replace f", "MissedMutant"),
        mutant("a.rs", 1, "replace h", "MissedMutant"),
        mutant("a.rs", 2, "replace i", "CaughtMutant"),
        mutant("c.rs", 5, "replace j", "Timeout"),
        mutant("c.rs", 6, "replace k", "Unviable"),
    ]});
    let text = report(&outcomes, &options(10)).expect("report");
    assert!(text.contains("| 6 | 1 | 3 | 1 | 1 | 20.0% |"), "{text}");
    assert!(
        text.contains("| 2 | 2 | `b.rs` |\n| 1 | 2 | `a.rs` |\n"),
        "{text}"
    );
    assert!(
        text.contains("### `b.rs` (2)\n\n- line 3: replace f\n- line 9: replace g\n"),
        "{text}"
    );
    assert!(text.ends_with("- line 1: replace h\n"), "{text}");
}

#[test]
fn equal_survivor_counts_rank_by_path_and_top_cuts_the_ranking_only() {
    let outcomes = json!({"outcomes": [
        mutant("z.rs", 1, "m", "MissedMutant"),
        mutant("a.rs", 1, "m", "MissedMutant"),
    ]});
    let text = report(&outcomes, &options(1)).expect("report");
    assert!(text.contains("## The 1 files with the most survivors\n\n| Survivors | Mutants | File |\n|---|---|---|\n| 1 | 1 | `a.rs` |\n\n"), "{text}");
    assert!(text.contains("### `z.rs` (1)"), "{text}");
}

#[test]
fn a_run_with_nothing_tested_has_no_share_and_the_run_time_is_optional() {
    let outcomes = json!({"outcomes": [mutant("a.rs", 1, "m", "Unviable")]});
    let text = report(&outcomes, &options(10)).expect("report");
    assert!(text.contains("| 1 | 0 | 0 | 0 | 1 | n/a |"), "{text}");
    assert!(!text.contains("Run time"));
    let timed = ReportOptions {
        title: "Run",
        elapsed: "1h 2m",
        top: 10,
    };
    assert!(report(&outcomes, &timed)
        .expect("report")
        .contains("\n\nRun time: 1h 2m.\n"));
}

#[test]
fn outcomes_in_another_shape_are_refused() {
    assert!(report(&json!({"results": []}), &options(10)).is_err());
    assert!(report(
        &json!({"outcomes": [{"scenario": {"Mutant": {}}, "summary": "MissedMutant"}]}),
        &options(10)
    )
    .is_err());
}
