use super::*;
use std::os::unix::fs::PermissionsExt;

fn complete() -> Facts {
    Facts {
        claude_md: ClaudeMd::WithSection,
        rules_page: true,
        guard_script: ExecState::Executable,
        settings: Settings::GuardWired,
        commit_msg_hook: ExecState::Executable,
        pre_push_hook: ExecState::Executable,
        hooks_path_problem: None,
        risk_register: true,
        chaos_readme: true,
    }
}

fn gaps(facts: &Facts) -> Vec<&'static str> {
    evaluate(facts)
        .into_iter()
        .filter(|piece| piece.gap.is_some())
        .map(|piece| piece.name)
        .collect()
}

#[test]
fn a_complete_workspace_has_no_gaps_and_eight_pieces() {
    assert_eq!(evaluate(&complete()).len(), 8);
    assert_eq!(gaps(&complete()), Vec::<&str>::new());
}

#[test]
fn an_empty_workspace_misses_every_piece_and_each_hint_names_the_template() {
    let facts = Facts {
        claude_md: ClaudeMd::Missing,
        rules_page: false,
        guard_script: ExecState::Missing,
        settings: Settings::Missing,
        commit_msg_hook: ExecState::Missing,
        pre_push_hook: ExecState::Missing,
        hooks_path_problem: Some("core.hooksPath is not set".to_string()),
        risk_register: false,
        chaos_readme: false,
    };
    let pieces = evaluate(&facts);
    assert!(pieces.iter().all(|piece| piece.gap.is_some()));
    // The hooks-path fix is a git command; every other hint points at the template.
    let pointing_at_template = pieces
        .iter()
        .filter_map(|piece| piece.gap.as_ref())
        .filter(|gap| gap.hint.contains(TEMPLATE_REPO))
        .count();
    assert_eq!(pointing_at_template, 7);
}

#[test]
fn one_missing_piece_is_reported_alone() {
    let facts = Facts {
        risk_register: false,
        ..complete()
    };
    assert_eq!(gaps(&facts), vec!["docs/risk-register.md exists"]);
    let facts = Facts {
        guard_script: ExecState::NotExecutable,
        ..complete()
    };
    let piece = &evaluate(&facts)[2];
    assert_eq!(
        piece.gap.as_ref().map(|g| g.detail.as_str()),
        Some("scripts/claude-hooks/guard.sh is not executable")
    );
}

#[test]
fn the_two_git_hooks_are_named_by_what_is_wrong_with_each() {
    assert_eq!(
        git_hooks_gap(ExecState::Missing, ExecState::NotExecutable)
            .unwrap()
            .detail,
        ".githooks: missing commit-msg; not executable pre-push"
    );
    let only_exec = git_hooks_gap(ExecState::NotExecutable, ExecState::Executable).unwrap();
    assert_eq!(only_exec.detail, ".githooks: not executable commit-msg");
    assert!(only_exec.hint.starts_with("chmod +x"));
    assert!(git_hooks_gap(ExecState::Executable, ExecState::Executable).is_none());
}

#[test]
fn the_heading_is_found_alone_or_qualified_but_not_as_a_longer_word_or_in_a_fence() {
    let with = |text: &str| claude_md_state(text);
    assert_eq!(
        with("# T\n\n## AI consistency\nrules\n"),
        ClaudeMd::WithSection
    );
    assert_eq!(
        with("## AI consistency (read first)\n"),
        ClaudeMd::WithSection
    );
    assert_eq!(with("## AI consistency  \r\n"), ClaudeMd::WithSection);
    assert_eq!(with("## AI consistent\n"), ClaudeMd::WithoutSection);
    assert_eq!(with("## AI consistencyx\n"), ClaudeMd::WithoutSection);
    assert_eq!(with("### AI consistency\n"), ClaudeMd::WithoutSection);
    assert_eq!(
        with("```\n## AI consistency\n```\n"),
        ClaudeMd::WithoutSection
    );
    assert_eq!(with(""), ClaudeMd::WithoutSection);
}

#[test]
fn settings_must_be_json_with_a_hook_command_running_guard_sh() {
    let wired = r#"{"hooks":{"PreToolUse":[{"matcher":"Edit","hooks":[{"type":"command","command":"$CLAUDE_PROJECT_DIR/scripts/claude-hooks/guard.sh"}]}]}}"#;
    assert_eq!(settings_state(wired), Settings::GuardWired);
    let other = r#"{"hooks":{"PreToolUse":[{"hooks":[{"type":"command","command":"echo hi"}]}]}}"#;
    assert_eq!(settings_state(other), Settings::WithoutGuardHook);
    // A mention outside `hooks` is not a hook.
    let outside = r#"{"note":{"command":"guard.sh"},"hooks":{}}"#;
    assert_eq!(settings_state(outside), Settings::WithoutGuardHook);
    assert_eq!(settings_state("{}"), Settings::WithoutGuardHook);
    assert!(matches!(settings_state("{not json"), Settings::NotJson(_)));
}

fn write(root: &Path, path: &str, text: &str, mode: u32) {
    let full = root.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(&full, text).unwrap();
    std::fs::set_permissions(&full, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn observing_an_empty_folder_finds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let facts = observe(dir.path());
    assert_eq!(facts.claude_md, ClaudeMd::Missing);
    assert_eq!(facts.settings, Settings::Missing);
    assert_eq!(facts.guard_script, ExecState::Missing);
    assert!(!facts.rules_page && !facts.risk_register && !facts.chaos_readme);
    assert!(facts.hooks_path_problem.is_some());
}

#[test]
fn observing_a_filled_folder_reads_modes_and_contents() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "CLAUDE.md", "## AI consistency\n", 0o644);
    write(root, "docs/agent/rules.md", "# rules\n", 0o644);
    write(root, "scripts/claude-hooks/guard.sh", "#!/bin/sh\n", 0o755);
    write(
        root,
        ".claude/settings.json",
        r#"{"hooks":{"PreToolUse":[{"hooks":[{"command":"scripts/claude-hooks/guard.sh"}]}]}}"#,
        0o644,
    );
    write(root, ".githooks/commit-msg", "#!/bin/sh\n", 0o755);
    write(root, ".githooks/pre-push", "#!/bin/sh\n", 0o644);
    let facts = observe(root);
    assert_eq!(facts.claude_md, ClaudeMd::WithSection);
    assert!(facts.rules_page);
    assert_eq!(facts.guard_script, ExecState::Executable);
    assert_eq!(facts.settings, Settings::GuardWired);
    assert_eq!(facts.commit_msg_hook, ExecState::Executable);
    assert_eq!(facts.pre_push_hook, ExecState::NotExecutable);
}
