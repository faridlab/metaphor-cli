//! The text checks of shell hygiene: classification, strict mode, loopback, disable reasons and
//! the baseline file.

use super::{
    baseline_text, classify, disable_findings, localhost_findings, loopback_scanned,
    parse_baseline, render, set_options, strict_finding, Patterns, ShellKind,
};
use std::collections::BTreeMap;

fn patterns() -> Patterns {
    Patterns::compile().expect("patterns compile")
}

#[test]
fn files_are_classified_by_shebang_then_extension() {
    let p = patterns();
    assert_eq!(
        classify(&p, "a", "#!/usr/bin/env bash\n"),
        Some(ShellKind::Bash)
    );
    assert_eq!(classify(&p, "a", "#!/bin/zsh\n"), Some(ShellKind::Bash));
    assert_eq!(classify(&p, "a", "#! /bin/sh -e\n"), Some(ShellKind::Sh));
    assert_eq!(
        classify(&p, "a", "#!/usr/bin/env dash\n"),
        Some(ShellKind::Sh)
    );
    assert_eq!(
        classify(&p, "lib.sh", "f() { :; }\n"),
        Some(ShellKind::Fragment)
    );
    assert_eq!(classify(&p, "x.py", "#!/usr/bin/env python3\n"), None);
    assert_eq!(classify(&p, "a", "#!/usr/bin/env bashful\n"), None);
}

#[test]
fn set_lines_turn_on_errexit_and_pipefail() {
    let p = patterns();
    assert_eq!(set_options(&p, "set -euo pipefail\n"), (true, true));
    assert_eq!(set_options(&p, "set -e\nset -o pipefail\n"), (true, true));
    assert_eq!(
        set_options(&p, "set -o errexit -o pipefail\n"),
        (true, true)
    );
    assert_eq!(
        set_options(&p, "  set -u # -e is off on purpose\n"),
        (false, false)
    );
    assert_eq!(set_options(&p, "# set -euo pipefail\n"), (false, false));
    assert_eq!(set_options(&p, "setx -e\n"), (false, false));
}

#[test]
fn strict_mode_is_required_unless_reasoned() {
    let p = patterns();
    let bash =
        strict_finding(&p, "a.sh", ShellKind::Bash, "#!/bin/bash\nset -e\n").expect("finding");
    assert_eq!(bash.1, "a.sh: bash script does not set -o pipefail; add `set -euo pipefail`, or `# strict-mode-ok: <reason>` in the first 40 lines when it must keep going");
    let both = strict_finding(&p, "a.sh", ShellKind::Bash, "#!/bin/bash\n").expect("finding");
    assert!(both.1.contains("does not set -e and -o pipefail"));
    assert!(strict_finding(&p, "b", ShellKind::Sh, "#!/bin/sh\nset -eu\n").is_none());
    assert!(strict_finding(&p, "b", ShellKind::Sh, "#!/bin/sh\n").is_some());
    let reasoned = "#!/bin/bash\n# strict-mode-ok: runs every step and reports each failure\n";
    assert!(strict_finding(&p, "c", ShellKind::Bash, reasoned).is_none());
    let late = format!(
        "#!/bin/bash\n{}# strict-mode-ok: too late to count here\n",
        "\n".repeat(40)
    );
    assert!(strict_finding(&p, "c", ShellKind::Bash, &late).is_some());
    assert!(strict_finding(&p, "f.sh", ShellKind::Fragment, "").is_none());
}

#[test]
fn localhost_in_a_probe_or_url_is_flagged() {
    let p = patterns();
    let text = "curl -fsS http://localhost:9000/health\n\
                DATABASE_URL=postgres://u:p@localhost:5432/db\n\
                open http://api.reelay.localhost/\n\
                # curl localhost in a comment\n\
                curl http://localhost:1/x # localhost-ok: the planted case for this test\n\
                echo localhost\n\
                pg_isready -h localhost\n\
                echo hi # curl localhost\n";
    let found = localhost_findings(&p, "s.sh", text);
    let lines: Vec<&str> = found
        .iter()
        .map(|(_, t)| t.split(':').nth(1).unwrap_or_default())
        .collect();
    assert_eq!(lines, ["1", "2", "7"]);
    assert!(found[0].1.ends_with(
        "use 127.0.0.1 (or add `localhost-ok: <reason>`): curl -fsS http://localhost:9000/health"
    ));
}

#[test]
fn compose_files_and_env_examples_are_scanned_for_loopback() {
    let p = patterns();
    assert!(loopback_scanned(&p, "deployment/compose.dev.yaml", false));
    assert!(loopback_scanned(&p, "docker-compose.yml", false));
    assert!(loopback_scanned(&p, "deployment/.env.prod.example", false));
    assert!(!loopback_scanned(&p, "deployment/.env.prod", false));
    assert!(!loopback_scanned(&p, "README.md", false));
    assert!(loopback_scanned(&p, "anything", true));
}

#[test]
fn a_disable_needs_a_reason_above_or_after_it() {
    let p = patterns();
    let text = "#!/bin/bash\nx\n# shellcheck disable=SC2086\nx\n# word splitting is wanted here\n# shellcheck disable=SC2086\ny\n# shellcheck disable=SC2034 -- set for the sourcing script\n# shellcheck source=lib.sh\n# shellcheck disable=SC1091\n";
    let found = disable_findings(&p, "a.sh", text);
    let lines: Vec<&str> = found
        .iter()
        .map(|(_, t)| t.split(':').nth(1).unwrap_or_default())
        .collect();
    assert_eq!(lines, ["3", "10"]);
    assert!(found[0]
        .1
        .contains("`shellcheck disable=SC2086` has no reason"));
}

#[test]
fn the_baseline_round_trips_and_refuses_bad_rows() {
    let counts: BTreeMap<String, u64> = [("b.sh".to_string(), 2), ("a.sh".to_string(), 0)].into();
    let text = baseline_text(&counts);
    assert!(text.ends_with("# file\tkind\tcount\nb.sh\tshellcheck\t2\n"));
    let parsed = parse_baseline(&text).expect("readable");
    assert_eq!(
        parsed.into_iter().collect::<Vec<_>>(),
        [("b.sh".to_string(), 2)]
    );
    assert_eq!(
        parse_baseline("a.sh\tlint\t1\n"),
        Err("a.sh\tlint\t1".to_string())
    );
    assert_eq!(
        parse_baseline("a.sh\tshellcheck\tx\n"),
        Err("a.sh\tshellcheck\tx".to_string())
    );
}

#[test]
fn findings_render_grouped_with_one_fix_and_see_per_kind() {
    let findings = [
        ("strict-mode", "a".to_string()),
        ("shellcheck-findings", "b\n    detail".to_string()),
        ("strict-mode", "c".to_string()),
    ];
    let lines = render(&findings, "base.txt", "SEE");
    assert_eq!(lines[..2], ["  a".to_string(), "  c".to_string()]);
    assert_eq!(lines[3], "  see: SEE");
    assert_eq!(lines[4], "  b\n    detail");
    assert!(lines[5].contains("only a count already in base.txt is held"));
}
