//! `docs/cli-reference.md` must describe the command surface clap actually
//! parses.
//!
//! The reference is what people and agents copy commands from, so a flag or
//! subcommand that only exists in the prose is a command that fails when run.
//! These tests read the document and check it three ways:
//!
//! 1. every `metaphor …` command line it shows (inline code spans and lines in
//!    `bash` blocks) parses with [`crate::Cli`];
//! 2. every flag listed in a section's tables exists on that section's command;
//! 3. every visible top-level command has a section.
//!
//! Plugin passthrough commands take arbitrary trailing arguments, so only
//! their command name and the shared run flags are checked here; the plugin
//! owns the rest of its surface.

use clap::error::ErrorKind;
use clap::{Command, CommandFactory};

const REFERENCE: &str = include_str!("../../../docs/cli-reference.md");

/// Top-level commands that have no section in the reference yet. The list
/// may only shrink: a test fails when one of them gains a section, so the
/// entry is removed in the same change that documents it.
const UNDOCUMENTED_COMMANDS: &[&str] = &["routes", "chaos"];

/// `##` sections whose flag tables belong to a command named elsewhere. The
/// run-flag table documents the flags every passthrough command shares, so
/// it is checked against one of them.
const SECTION_COMMANDS: &[(&str, &str)] = &[
    ("Global flags", ""),
    ("Running across many projects", "lint"),
];

/// Error kinds that mean "the command exists but this line is not a complete
/// invocation" (a heading names `metaphor add <name>` without its required
/// flags, or `metaphor cache` without a subcommand). Any other error means
/// the documented surface does not exist.
const INCOMPLETE_BUT_VALID: &[ErrorKind] = &[
    ErrorKind::MissingRequiredArgument,
    ErrorKind::MissingSubcommand,
    ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand,
    ErrorKind::DisplayHelp,
    ErrorKind::DisplayVersion,
];

/// A command line found in the reference, with the line it came from.
struct DocLine {
    line: usize,
    text: String,
}

/// Inline code spans on one line of Markdown.
fn code_spans(line: &str) -> impl Iterator<Item = &str> {
    line.split('`').skip(1).step_by(2)
}

/// Every `metaphor …` invocation the reference shows: inline code spans and
/// the lines of `bash` blocks (continuation lines joined, comments dropped).
fn documented_lines() -> Vec<DocLine> {
    let mut out = Vec::new();
    let mut in_bash = false;
    let mut pending: Option<DocLine> = None;
    for (idx, raw) in REFERENCE.lines().enumerate() {
        let line = idx + 1;
        let trimmed = raw.trim();
        if let Some(lang) = trimmed.strip_prefix("```") {
            in_bash = !in_bash && lang.trim() == "bash";
            continue;
        }
        if in_bash {
            let code = trimmed.split(" #").next().unwrap_or_default().trim();
            let code = if code.starts_with('#') { "" } else { code };
            let (body, continues) = match code.strip_suffix('\\') {
                Some(body) => (body.trim(), true),
                None => (code, false),
            };
            if let Some(mut open) = pending.take() {
                open.text.push(' ');
                open.text.push_str(body);
                if continues {
                    pending = Some(open);
                } else {
                    out.push(open);
                }
            } else if body.starts_with("metaphor ") {
                let entry = DocLine {
                    line,
                    text: body.to_string(),
                };
                if continues {
                    pending = Some(entry);
                } else {
                    out.push(entry);
                }
            }
            continue;
        }
        for span in code_spans(raw) {
            if span.starts_with("metaphor ") {
                out.push(DocLine {
                    line,
                    text: span.to_string(),
                });
            }
        }
    }
    out
}

/// Turn a documented line into argv: placeholders become a value, optional
/// brackets are dropped so the optional part is checked too.
fn to_argv(text: &str) -> Vec<String> {
    let words = shell_words::split(text)
        .unwrap_or_else(|_| text.split_whitespace().map(str::to_string).collect());
    words
        .into_iter()
        .map(|word| {
            let mut plain = String::new();
            let mut in_placeholder = false;
            for ch in word.chars() {
                match ch {
                    '<' => {
                        in_placeholder = true;
                        plain.push('x');
                    }
                    '>' => in_placeholder = false,
                    '[' | ']' => {}
                    _ if in_placeholder => {}
                    _ => plain.push(ch),
                }
            }
            plain
        })
        .filter(|word| !word.is_empty() && word != "…" && word != "...")
        .collect()
}

#[test]
fn every_documented_command_line_parses() {
    let lines = documented_lines();
    assert!(
        lines.len() > 40,
        "found only {} command lines; is the extractor broken?",
        lines.len()
    );
    let mut failures = Vec::new();
    for doc in &lines {
        let argv = to_argv(&doc.text);
        if let Err(err) = crate::Cli::command().try_get_matches_from(&argv) {
            if !INCOMPLETE_BUT_VALID.contains(&err.kind()) {
                failures.push(format!(
                    "docs/cli-reference.md:{}: `{}` ({:?}): {}",
                    doc.line,
                    doc.text,
                    err.kind(),
                    err.to_string().lines().next().unwrap_or_default()
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "documented commands clap rejects:\n{}",
        failures.join("\n")
    );
}

/// The subcommand path a section heading names: the heading for
/// `metaphor show project [<name>]` names `show project`.
fn heading_command(heading: &str) -> Option<String> {
    let span = code_spans(heading).next()?;
    let rest = span.strip_prefix("metaphor ")?;
    let path: Vec<&str> = rest
        .split_whitespace()
        .take_while(|w| w.chars().all(|c| c.is_ascii_lowercase() || c == '-'))
        .collect();
    Some(path.join(" "))
}

fn find_command(path: &str) -> Option<Command> {
    let mut cmd = crate::Cli::command();
    cmd.build();
    for name in path.split_whitespace() {
        cmd = cmd.find_subcommand(name)?.clone();
    }
    Some(cmd)
}

fn has_flag(cmd: &Command, flag: &str) -> bool {
    if matches!(flag, "--help" | "-h" | "--version" | "-V") {
        return true;
    }
    cmd.get_arguments()
        .any(|arg| match flag.strip_prefix("--") {
            Some(long) => arg.get_long() == Some(long),
            None => flag.strip_prefix('-').and_then(|s| s.chars().next()) == arg.get_short(),
        })
}

#[test]
fn every_flag_in_a_section_table_exists_on_its_command() {
    let mut current: Option<String> = None;
    let mut failures = Vec::new();
    let mut checked = 0;
    for (idx, raw) in REFERENCE.lines().enumerate() {
        let line = idx + 1;
        if let Some(title) = raw.strip_prefix("## ") {
            current = SECTION_COMMANDS
                .iter()
                .find(|(section, _)| *section == title.trim())
                .map(|(_, command)| (*command).to_string());
            continue;
        }
        if raw.starts_with("###") {
            current = heading_command(raw);
            continue;
        }
        let Some(path) = current.as_deref() else {
            continue;
        };
        let Some(first_cell) = raw.strip_prefix('|').and_then(|r| r.split('|').next()) else {
            continue;
        };
        for span in code_spans(first_cell) {
            if !span.starts_with('-') {
                continue;
            }
            let flag = span.split([' ', '=']).next().unwrap_or_default();
            let Some(cmd) = find_command(path) else {
                failures.push(format!(
                    "docs/cli-reference.md:{line}: no command `metaphor {path}`"
                ));
                continue;
            };
            checked += 1;
            if !has_flag(&cmd, flag) {
                failures.push(format!(
                    "docs/cli-reference.md:{line}: `metaphor {path}` has no flag {flag}"
                ));
            }
        }
    }
    assert!(
        checked > 40,
        "checked only {checked} flags; is the table reader broken?"
    );
    assert!(
        failures.is_empty(),
        "documented flags clap does not define:\n{}",
        failures.join("\n")
    );
}

#[test]
fn every_top_level_command_has_a_section() {
    let documented: Vec<String> = REFERENCE
        .lines()
        .filter(|l| l.starts_with("###"))
        .flat_map(|l| code_spans(l).map(str::to_string).collect::<Vec<_>>())
        .filter_map(|span| {
            span.strip_prefix("metaphor ")
                .and_then(|rest| rest.split_whitespace().next())
                .map(str::to_string)
        })
        .collect();
    let cli = crate::Cli::command();
    let mut missing = Vec::new();
    let mut stale_allowance = Vec::new();
    for sub in cli.get_subcommands().filter(|s| !s.is_hide_set()) {
        let name = sub.get_name();
        let has_section = documented.iter().any(|d| d == name);
        let allowed = UNDOCUMENTED_COMMANDS.contains(&name);
        if !has_section && !allowed {
            missing.push(name.to_string());
        }
        if has_section && allowed {
            stale_allowance.push(name.to_string());
        }
    }
    assert!(
        missing.is_empty(),
        "commands with no section in docs/cli-reference.md: {missing:?}"
    );
    assert!(
        stale_allowance.is_empty(),
        "now documented, remove from UNDOCUMENTED_COMMANDS: {stale_allowance:?}"
    );
}
