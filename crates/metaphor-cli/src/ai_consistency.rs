//! Which pieces of the AI-consistency setup a workspace is missing.
//!
//! An AI agent works the same way in every workspace only when the workspace carries the same
//! pieces: the rules in `CLAUDE.md`, the one-page rules, the guard hook, the git hooks, the risk
//! register and the chaos gate. A workspace made before those pieces existed carries none of
//! them, and nothing says so. `metaphor doctor` reports each piece as present or missing.
//!
//! The judging is a pure function over [`Facts`], what was observed at the workspace root;
//! [`observe`] is the one place that touches the file system and git.

use crate::git_hooks;
use std::path::Path;

/// The repository the missing pieces are copied from.
pub const TEMPLATE_REPO: &str = "faridlab/metaphor-workspace";

/// The heading `CLAUDE.md` carries when it holds the AI-consistency rules.
const SECTION_HEADING: &str = "## AI consistency";

/// What was found about a file that must exist and be executable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecState {
    Missing,
    NotExecutable,
    Executable,
}

/// What was found about `CLAUDE.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaudeMd {
    Missing,
    Unreadable(String),
    WithoutSection,
    WithSection,
}

/// What was found about `.claude/settings.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Settings {
    Missing,
    Unreadable(String),
    NotJson(String),
    /// Valid JSON, but no hook command runs `guard.sh`.
    WithoutGuardHook,
    GuardWired,
}

/// Everything observed at a workspace root that the judging needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub claude_md: ClaudeMd,
    pub rules_page: bool,
    pub guard_script: ExecState,
    pub settings: Settings,
    pub commit_msg_hook: ExecState,
    pub pre_push_hook: ExecState,
    /// Why `core.hooksPath` is not `.githooks`; `None` when it is.
    pub hooks_path_problem: Option<String>,
    pub risk_register: bool,
    pub chaos_readme: bool,
}

/// What is wrong with one piece, and what fixes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gap {
    pub detail: String,
    pub hint: String,
}

/// One piece of the setup: its name, and the gap when it is missing or broken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub name: &'static str,
    pub gap: Option<Gap>,
}

/// Whether `text` holds a line that is the AI-consistency heading, alone or followed by a
/// qualifier such as `(read first)`. Lines inside a code fence do not count.
#[must_use]
pub fn claude_md_state(text: &str) -> ClaudeMd {
    let mut in_fence = false;
    for line in text.lines() {
        let line = line.trim_end();
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        let is_heading = !in_fence
            && line
                .strip_prefix(SECTION_HEADING)
                .is_some_and(|rest| rest.chars().next().is_none_or(|c| !c.is_alphanumeric()));
        if is_heading {
            return ClaudeMd::WithSection;
        }
    }
    ClaudeMd::WithoutSection
}

/// Whether `text` is JSON with a hook command that runs `guard.sh`.
#[must_use]
pub fn settings_state(text: &str) -> Settings {
    match serde_json::from_str::<serde_json::Value>(text) {
        Err(e) => Settings::NotJson(e.to_string()),
        Ok(doc) => {
            if doc.get("hooks").is_some_and(runs_guard) {
                Settings::GuardWired
            } else {
                Settings::WithoutGuardHook
            }
        }
    }
}

/// Whether any `command` string under `value` mentions `guard.sh`.
fn runs_guard(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(map) => map.iter().any(|(key, inner)| {
            if key == "command" {
                inner.as_str().is_some_and(|c| c.contains("guard.sh"))
            } else {
                runs_guard(inner)
            }
        }),
        serde_json::Value::Array(items) => items.iter().any(runs_guard),
        _ => false,
    }
}

fn gap(detail: impl Into<String>, hint: impl Into<String>) -> Gap {
    Gap {
        detail: detail.into(),
        hint: hint.into(),
    }
}

fn file_piece(name: &'static str, present: bool, path: &str, purpose: &str) -> Piece {
    Piece {
        name,
        gap: (!present).then(|| Gap {
            detail: format!("{path} is missing: {purpose}"),
            hint: format!("copy {path} from {TEMPLATE_REPO}"),
        }),
    }
}

fn exec_gap(state: ExecState, path: &str, purpose: &str) -> Option<Gap> {
    match state {
        ExecState::Executable => None,
        ExecState::Missing => Some(gap(
            format!("{path} is missing: {purpose}"),
            format!("copy {path} from {TEMPLATE_REPO}, then chmod +x it"),
        )),
        ExecState::NotExecutable => Some(gap(
            format!("{path} is not executable"),
            format!("chmod +x {path} (and commit the mode)"),
        )),
    }
}

fn claude_md_gap(state: &ClaudeMd) -> Option<Gap> {
    match state {
        ClaudeMd::WithSection => None,
        ClaudeMd::Missing => Some(gap(
            "CLAUDE.md is missing, so an agent gets none of the rules",
            format!("copy CLAUDE.md from {TEMPLATE_REPO}, then fit it to this workspace"),
        )),
        ClaudeMd::Unreadable(why) => Some(gap(
            format!("CLAUDE.md cannot be read: {why}"),
            "fix the file's permissions",
        )),
        ClaudeMd::WithoutSection => Some(gap(
            "CLAUDE.md has no `## AI consistency` section",
            format!("copy the `## AI consistency` section of CLAUDE.md from {TEMPLATE_REPO}"),
        )),
    }
}

fn settings_gap(state: &Settings) -> Option<Gap> {
    match state {
        Settings::GuardWired => None,
        Settings::Missing => Some(gap(
            ".claude/settings.json is missing, so Claude Code runs no guard hook",
            format!("copy .claude/settings.json from {TEMPLATE_REPO}"),
        )),
        Settings::Unreadable(why) => Some(gap(
            format!(".claude/settings.json cannot be read: {why}"),
            "fix the file's permissions",
        )),
        Settings::NotJson(why) => Some(gap(
            format!(".claude/settings.json is not valid JSON: {why}"),
            "fix the JSON syntax",
        )),
        Settings::WithoutGuardHook => Some(gap(
            "no hook in .claude/settings.json runs guard.sh",
            format!("add the PreToolUse hook that runs guard.sh, as in {TEMPLATE_REPO}"),
        )),
    }
}

/// The git hooks pair is judged as one piece: the line names each hook that is not ready.
fn git_hooks_gap(commit_msg: ExecState, pre_push: ExecState) -> Option<Gap> {
    let mut missing = Vec::new();
    let mut not_executable = Vec::new();
    for (name, state) in [("commit-msg", commit_msg), ("pre-push", pre_push)] {
        match state {
            ExecState::Executable => {}
            ExecState::Missing => missing.push(name),
            ExecState::NotExecutable => not_executable.push(name),
        }
    }
    if missing.is_empty() && not_executable.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    if !missing.is_empty() {
        parts.push(format!("missing {}", missing.join(", ")));
    }
    if !not_executable.is_empty() {
        parts.push(format!("not executable {}", not_executable.join(", ")));
    }
    let hint = if missing.is_empty() {
        "chmod +x each hook in .githooks (and commit the mode)".to_string()
    } else {
        format!("copy the hooks from .githooks in {TEMPLATE_REPO}, then chmod +x them")
    };
    Some(gap(format!(".githooks: {}", parts.join("; ")), hint))
}

/// Judge the observed facts: one [`Piece`] per item of the setup, in a fixed order.
#[must_use]
pub fn evaluate(facts: &Facts) -> Vec<Piece> {
    vec![
        Piece {
            name: "CLAUDE.md has an `## AI consistency` section",
            gap: claude_md_gap(&facts.claude_md),
        },
        file_piece(
            "docs/agent/rules.md exists",
            facts.rules_page,
            "docs/agent/rules.md",
            "the one-page rules every agent brief links",
        ),
        Piece {
            name: "scripts/claude-hooks/guard.sh is executable",
            gap: exec_gap(
                facts.guard_script,
                "scripts/claude-hooks/guard.sh",
                "the guard that refuses edits to read-only and generated files",
            ),
        },
        Piece {
            name: ".claude/settings.json runs guard.sh as a hook",
            gap: settings_gap(&facts.settings),
        },
        Piece {
            name: ".githooks/commit-msg and .githooks/pre-push are executable",
            gap: git_hooks_gap(facts.commit_msg_hook, facts.pre_push_hook),
        },
        Piece {
            name: "core.hooksPath is .githooks",
            gap: facts.hooks_path_problem.as_ref().map(|problem| Gap {
                detail: problem.clone(),
                hint: "git config core.hooksPath .githooks".to_string(),
            }),
        },
        file_piece(
            "docs/risk-register.md exists",
            facts.risk_register,
            "docs/risk-register.md",
            "the register of changes that touch money, auth or shared contracts",
        ),
        file_piece(
            "docs/chaos/README.md exists",
            facts.chaos_readme,
            "docs/chaos/README.md",
            "the chaos gate's criteria and how to run it",
        ),
    ]
}

fn exec_state(path: &Path) -> ExecState {
    if !path.is_file() {
        ExecState::Missing
    } else if git_hooks::is_executable(path) {
        ExecState::Executable
    } else {
        ExecState::NotExecutable
    }
}

/// Read what the judging needs from the workspace at `root`.
#[must_use]
pub fn observe(root: &Path) -> Facts {
    let claude_md = match std::fs::read_to_string(root.join("CLAUDE.md")) {
        Ok(text) => claude_md_state(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => ClaudeMd::Missing,
        Err(e) => ClaudeMd::Unreadable(e.to_string()),
    };
    let settings = match std::fs::read_to_string(root.join(".claude/settings.json")) {
        Ok(text) => settings_state(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Settings::Missing,
        Err(e) => Settings::Unreadable(e.to_string()),
    };
    let configured = git_hooks::configured_hooks_path(root);
    Facts {
        claude_md,
        rules_page: root.join("docs/agent/rules.md").is_file(),
        guard_script: exec_state(&root.join("scripts/claude-hooks/guard.sh")),
        settings,
        commit_msg_hook: exec_state(&root.join(".githooks/commit-msg")),
        pre_push_hook: exec_state(&root.join(".githooks/pre-push")),
        hooks_path_problem: git_hooks::hooks_path_problem(root, configured.as_deref()),
        risk_register: root.join("docs/risk-register.md").is_file(),
        chaos_readme: root.join("docs/chaos/README.md").is_file(),
    }
}

#[cfg(test)]
#[path = "ai_consistency_tests.rs"]
mod tests;
