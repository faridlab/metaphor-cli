use super::*;

fn rules() -> Rules {
    Rules::compile().unwrap()
}

fn kinds(message: &str) -> Vec<&'static str> {
    check_message(&rules(), message)
        .into_iter()
        .map(|f| f.rule)
        .collect()
}

#[test]
fn every_pattern_compiles() {
    assert!(Rules::compile().is_ok());
}

#[test]
fn plain_messages_pass() {
    for message in [
        "Refuse a second payment for a paid order\n\nA retry after success charged the buyer twice; the order state now blocks it.\n",
        "Merge pull request #124 from faridlab/chore/sync-lock\n\nPin the modules at the releases the service takes\n",
        "Merge branch 'feat/w3-cart' into main\n",
        "Pin the modules\n\n# Please enter the commit message for your changes. Lines starting\n# with # are ignored. Pass 2 of the rebase.\n",
        "Use the P-256 curve for signing and keep 1/2 of the width\n",
        "Raise the retry delay when the service passes 24 hours\n",
        "Report PASS 30 of 30 and the E-164 number\n",
    ] {
        assert_eq!(kinds(message), Vec::<&str>::new(), "{message}");
    }
}

#[test]
fn each_planted_message_fires_its_rule() {
    for (message, rule) in [
        (
            "Pin the modules\n\nCo-Authored-By: Someone <someone@example.com>\n",
            "co-authored-by",
        ),
        (
            "Pin the modules\n\nGenerated with [Claude Code](https://claude.com/claude-code)\n",
            "attribution",
        ),
        ("Pin the modules \u{1F916}\n", "attribution"),
        (
            "Pin the modules\n\nClaude-Session: https://claude.ai/code/session_x\n",
            "attribution",
        ),
        ("Close W2 P3 of the backlog\n", "wave-or-pass-label"),
        ("Merge the fixes of wave 4\n", "wave-or-pass-label"),
        ("Finish pass 2 of the cleanup\n", "wave-or-pass-label"),
        ("Console phase 2: moderation depth\n", "phase-name"),
        ("Hide the store until verified (H-7)\n", "spec-id"),
        ("All checks green, 44/44 matrix\n", "matrix-count"),
        ("Checks: 12/14 passing\n", "matrix-count"),
        ("Apply the council findings\n", "council"),
        ("3.2: add the guard\n", "plan-item-number"),
        ("Add the guard from plan item 3.2\n", "plan-item-number"),
    ] {
        assert_eq!(kinds(message), vec![rule], "{message}");
    }
}

#[test]
fn findings_carry_the_line_and_the_trimmed_match() {
    let found = check_message(&rules(), "Tidy\n\nClose  wave 4 \n");
    assert_eq!(
        found,
        vec![Finding {
            place: "line 3".into(),
            rule: "wave-or-pass-label",
            matched: "wave 4".into()
        }]
    );
}

#[test]
fn nothing_below_the_scissors_line_is_read() {
    let message = "Tidy the cart\n# ------------------------ >8 ------------------------\nwave 4\n";
    assert_eq!(kinds(message), Vec::<&str>::new());
}

#[test]
fn a_comment_id_after_a_sentence_is_a_pointer_but_alone_is_a_label() {
    let rules = rules();
    let rules_of = |text: &str| -> Vec<&str> {
        scan_text(&rules, text, true, false)
            .into_iter()
            .map(|(rule, _)| rule)
            .collect()
    };
    assert_eq!(
        rules_of("// A paid order cannot be paid twice (rule R13)."),
        Vec::<&str>::new()
    );
    assert_eq!(rules_of("H-7"), vec!["spec-id"]);
    assert_eq!(rules_of("H-7 QM-3"), Vec::<&str>::new());
    // In a commit message an id never stands, sentence or not.
    assert_eq!(
        kinds("Hide the store until it is verified, see H-7\n"),
        vec!["spec-id"]
    );
}

#[test]
fn split_lines_cuts_like_python() {
    assert_eq!(split_lines("a\r\nb\rc\nd"), vec!["a", "b", "c", "d"]);
    assert_eq!(split_lines("a\n\nb\n"), vec!["a", "", "b"]);
    assert_eq!(split_lines("a\u{2028}b"), vec!["a", "b"]);
    assert_eq!(split_lines(""), Vec::<&str>::new());
}

#[test]
fn comment_text_by_language() {
    let rules = rules();
    let text = |path: &str, line: &'static str| comment_text(&rules, path, line);
    assert_eq!(text("a.rs", "    // why"), Some("// why"));
    assert_eq!(text("a.rs", "let x = 1; // why"), Some("why"));
    assert_eq!(text("a.rs", r#"let u = "https://x.io/a"; // why"#), None);
    assert_eq!(text("a.rs", "let x = 1;"), None);
    assert_eq!(text("a.sh", "# why"), Some("# why"));
    assert_eq!(text("a.sh", "#!/bin/sh"), None);
    assert_eq!(text("a.sh", "echo hi # why"), Some("why"));
    assert_eq!(text("a.sql", "-- why"), Some("-- why"));
    assert_eq!(text("a.html", "<p></p> <!-- why -->"), Some("<!-- why -->"));
    assert_eq!(text("Dockerfile", "# why"), Some("# why"));
    assert_eq!(text("a.md", "# heading"), None);
}

#[test]
fn only_source_files_outside_skipped_folders_are_scanned() {
    let rules = rules();
    assert!(is_scanned(&rules, "src/a.rs"));
    assert!(is_scanned(&rules, "Dockerfile"));
    for path in [
        "docs/plan.rs",
        "src/generated/a.rs",
        "Cargo.lock",
        "pnpm-lock.yaml",
        "scripts/commit-guard.py",
        "notes.md",
        "app.min.js",
    ] {
        assert!(!is_scanned(&rules, path), "{path}");
    }
}

#[test]
fn added_lines_follow_files_and_hunks() {
    let diff = "diff --git a/x.rs b/x.rs\n--- a/x.rs\n+++ b/x.rs\n@@ -1,0 +4,2 @@\n+// one\n+fn a() {}\n--- a/gone.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n";
    let found = added_lines(&rules(), diff);
    assert_eq!(
        found,
        vec![
            AddedLine {
                path: "x.rs",
                number: 4,
                text: "// one"
            },
            AddedLine {
                path: "x.rs",
                number: 5,
                text: "fn a() {}"
            },
        ]
    );
}

#[test]
fn added_comments_honour_the_allow_marker() {
    let diff = "+++ b/a.rs\n@@ -0,0 +1,3 @@\n+// Settled in wave 3.\n+// pass 2 of the compiler needs this order. commit-guard:allow real compiler pass\n+// A sentence with a pointer (D-111).\n";
    let found = check_added_comments(&rules(), diff);
    assert_eq!(
        found,
        vec![Finding {
            place: "a.rs:1".into(),
            rule: "wave-or-pass-label",
            matched: "wave 3".into()
        }]
    );
}

#[test]
fn render_explains_each_rule_once_after_its_hits() {
    let found = check_message(
        &rules(),
        "Close W2 P3 of the backlog\n\nAnd wave 4 as well\n",
    );
    let lines = render(&found, "https://example.test/page");
    assert_eq!(
        lines,
        vec![
            "  line 1: wave-or-pass-label: W2 P3".to_string(),
            "  line 3: wave-or-pass-label: wave 4".to_string(),
            format!("  fix: {}", fix_for("wave-or-pass-label")),
            "  see: https://example.test/page".to_string(),
        ]
    );
}

#[test]
fn every_reportable_rule_has_its_own_fix() {
    let mut reportable = reportable_rules();
    let mut explained = explained_rules();
    reportable.sort_unstable();
    explained.sort_unstable();
    assert_eq!(reportable, explained);
}
