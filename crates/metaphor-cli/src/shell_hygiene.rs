//! Shell hygiene: the checks that read file text and need no process.
//!
//! - Strict mode: a bash script sets `-e` and `pipefail`, a POSIX sh script sets `-e`. A script
//!   that must keep going past a failed command says `# strict-mode-ok: <reason>` in its first 40
//!   lines. A shell file with no shebang is a fragment sourced by a script that sets the mode.
//! - Loopback: `localhost` as the host of a database URL or a health check or probe must be
//!   127.0.0.1. On a dual-stack machine `localhost` resolves to `::1` first while a dev stack
//!   often binds IPv4 only, so the probe reports a false pass or fail. `*.localhost` names are
//!   fine, and a line that must keep it says `localhost-ok: <reason>`.
//! - Disables say why: a `# shellcheck disable=SCnnnn` line has a comment line directly above it
//!   or trailing text after the codes.
//! - The shellcheck ratchet's baseline file: `<file> TAB shellcheck TAB <count>` rows.
//!
//! `cmd_shell` runs git and shellcheck and prints the report.

use crate::commit_guard::split_lines;
use fancy_regex::Regex;
use std::collections::BTreeMap;

/// One finding: its kind and its text (detail lines follow the first line, indented).
pub type Finding = (&'static str, String);

/// How a file counts: a bash script, a POSIX sh script, or a sourced fragment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellKind {
    Bash,
    Sh,
    Fragment,
}

pub struct Patterns {
    shebang: Regex,
    loopback_files: Regex,
    localhost: Regex,
    localhost_context: Regex,
    mark_strict: Regex,
    mark_localhost: Regex,
    comment: Regex,
    trailing_comment: Regex,
    set_line: Regex,
    flag_cluster: Regex,
    disable: Regex,
    shellcheck_comment: Regex,
}

fn compiled(pattern: &str) -> Result<Regex, Box<fancy_regex::Error>> {
    Regex::new(pattern).map_err(Box::new)
}

impl Patterns {
    /// # Errors
    /// A pattern that does not compile, which is a bug in this file.
    pub fn compile() -> Result<Self, Box<fancy_regex::Error>> {
        Ok(Self {
            shebang: compiled(r"^#!\s*(?:/usr/bin/env\s+)?(?:\S*/)?(bash|sh|dash|zsh|ksh)\b")?,
            loopback_files: compiled(
                r"(^|/)(compose[^/]*\.ya?ml|docker-compose[^/]*\.ya?ml|\.env[^/]*\.example)$",
            )?,
            localhost: compiled(r"(?<![\w.\-])localhost(?![\w\-]|\.\w)")?,
            localhost_context: compiled(concat!(
                r"(?i)(postgres(ql)?|redis|rediss|mysql|mongodb|amqp)://",
                r#"|\bPGHOST\s*=|\bhost=|-h\s*['"]?localhost"#,
                r"|\b(curl|wget|nc|ncat|pg_isready|redis-cli|psql|healthcheck|probe|netcat)\b",
                r"|/(health|healthz|ready|readyz|livez|ping)\b",
            ))?,
            mark_strict: compiled(r"strict-mode-ok:\s*(\S.{8,})")?,
            mark_localhost: compiled(r"localhost-ok:\s*(\S.{8,})")?,
            comment: compiled(r"(^|\s)#.*$")?,
            trailing_comment: compiled(r"(^|\s)#\s.*$")?,
            set_line: compiled(r"^set\s")?,
            flag_cluster: compiled(r"^-[A-Za-z]+$")?,
            disable: compiled(r"^\s*#\s*shellcheck\s+disable=([A-Za-z0-9,]+)\s*(.*)$")?,
            shellcheck_comment: compiled(r"^#\s*shellcheck\b")?,
        })
    }
}

fn found(regex: &Regex, text: &str) -> bool {
    regex.is_match(text).unwrap_or(false)
}

/// The kind of a file from its first line and name, or `None` when it is not a shell file.
#[must_use]
pub fn classify(p: &Patterns, rel: &str, text: &str) -> Option<ShellKind> {
    let first = text.split('\n').next().unwrap_or_default();
    if let Ok(Some(caps)) = p.shebang.captures(first) {
        let shell = caps.get(1).map_or("", |m| m.as_str());
        return Some(if matches!(shell, "bash" | "zsh" | "ksh") {
            ShellKind::Bash
        } else {
            ShellKind::Sh
        });
    }
    if std::path::Path::new(rel)
        .extension()
        .is_some_and(|ext| ext == "sh" || ext == "bash")
    {
        return Some(ShellKind::Fragment);
    }
    None
}

/// Whether the file's `set` lines (outside comments) turn on errexit and pipefail.
#[must_use]
pub fn set_options(p: &Patterns, text: &str) -> (bool, bool) {
    let (mut errexit, mut pipefail) = (false, false);
    for raw in split_lines(text) {
        let stripped = p.comment.replace_all(raw, "");
        let line = stripped.trim();
        if !found(&p.set_line, line) {
            continue;
        }
        let tokens: Vec<&str> = line.split_whitespace().skip(1).collect();
        let mut i = 0;
        while i < tokens.len() {
            let token = tokens[i];
            if found(&p.flag_cluster, token) {
                if token.contains('e') {
                    errexit = true;
                }
                if token.ends_with('o') && i + 1 < tokens.len() {
                    pipefail = pipefail || tokens[i + 1] == "pipefail";
                    errexit = errexit || tokens[i + 1] == "errexit";
                    i += 1;
                }
            }
            i += 1;
        }
    }
    (errexit, pipefail)
}

/// Strict-mode findings for one script.
#[must_use]
pub fn strict_finding(p: &Patterns, rel: &str, kind: ShellKind, text: &str) -> Option<Finding> {
    if kind == ShellKind::Fragment {
        return None;
    }
    let head = split_lines(text)
        .into_iter()
        .take(40)
        .collect::<Vec<_>>()
        .join("\n");
    if found(&p.mark_strict, &head) {
        return None;
    }
    let (errexit, pipefail) = set_options(p, text);
    match kind {
        ShellKind::Bash if !(errexit && pipefail) => {
            let missing = [("-e", errexit), ("-o pipefail", pipefail)]
                .iter()
                .filter(|(_, ok)| !ok)
                .map(|(name, _)| *name)
                .collect::<Vec<_>>()
                .join(" and ");
            Some(("strict-mode", format!("{rel}: bash script does not set {missing}; add `set -euo pipefail`, or `# strict-mode-ok: <reason>` in the first 40 lines when it must keep going")))
        }
        ShellKind::Sh if !errexit => Some((
            "strict-mode",
            format!(
                "{rel}: sh script does not set -e; add `set -eu`, or `# strict-mode-ok: <reason>`"
            ),
        )),
        _ => None,
    }
}

/// Whether the loopback check reads this file: a shell file, a compose file or a `.env` example.
#[must_use]
pub fn loopback_scanned(p: &Patterns, rel: &str, is_shell: bool) -> bool {
    is_shell || found(&p.loopback_files, rel)
}

/// Bare-localhost findings for one file.
#[must_use]
pub fn localhost_findings(p: &Patterns, rel: &str, text: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    for (index, line) in split_lines(text).into_iter().enumerate() {
        if line.trim_start().starts_with('#') || !found(&p.localhost, line) {
            continue;
        }
        if found(&p.mark_localhost, line) {
            continue;
        }
        let body = p.trailing_comment.replace_all(line, "");
        if found(&p.localhost, &body) && found(&p.localhost_context, &body) {
            let shown: String = line.trim().chars().take(110).collect();
            out.push((
                "bare-localhost",
                format!("{rel}:{}: bare `localhost` in a database URL or health check; use 127.0.0.1 (or add `localhost-ok: <reason>`): {shown}", index + 1),
            ));
        }
    }
    out
}

/// Findings for `shellcheck disable` lines with no reason, in one script.
#[must_use]
pub fn disable_findings(p: &Patterns, rel: &str, text: &str) -> Vec<Finding> {
    let lines = split_lines(text);
    let mut out = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let Ok(Some(caps)) = p.disable.captures(line) else {
            continue;
        };
        let codes = caps.get(1).map_or("", |m| m.as_str());
        let rest = caps.get(2).map_or("", |m| m.as_str());
        if !rest.trim_start_matches(['#', '-', ' ']).trim().is_empty() {
            continue;
        }
        let above = if index > 0 {
            lines[index - 1].trim()
        } else {
            ""
        };
        if above.starts_with('#') && !found(&p.shellcheck_comment, above) {
            continue;
        }
        out.push((
            "disable-without-reason",
            format!("{rel}:{}: `shellcheck disable={codes}` has no reason; put a comment line directly above it saying why the finding is a false alarm", index + 1),
        ));
    }
    out
}

/// The rows of a baseline file, or the first row that cannot be read.
///
/// # Errors
/// The text of a row that is not `<file> TAB shellcheck TAB <count>`.
pub fn parse_baseline(text: &str) -> Result<BTreeMap<String, u64>, String> {
    let mut rows = BTreeMap::new();
    for line in split_lines(text) {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        let count = parts.get(2).map(|c| c.trim()).unwrap_or_default();
        let digits = !count.is_empty() && count.chars().all(|c| c.is_ascii_digit());
        if parts.len() != 3 || parts[1] != "shellcheck" || !digits {
            return Err(line.to_string());
        }
        rows.insert(
            parts[0].to_string(),
            count.parse().map_err(|_| line.to_string())?,
        );
    }
    Ok(rows)
}

/// The baseline file's text for these counts: a header, then one row per file that has findings.
#[must_use]
pub fn baseline_text(counts: &BTreeMap<String, u64>) -> String {
    let mut text = String::from(
        "# shellcheck ratchet: findings per script at shellcheck's default severity. A count may only go\n\
         # down; a script with no row is clean and must stay clean. Rewrite with\n\
         # `metaphor shell update` (it refuses a rise).\n\
         # file\tkind\tcount\n",
    );
    for (file, count) in counts {
        if *count > 0 {
            text.push_str(file);
            text.push_str("\tshellcheck\t");
            text.push_str(&count.to_string());
            text.push('\n');
        }
    }
    text
}

/// What to change, per kind of failure.
#[must_use]
pub fn fix_for(kind: &str, baseline: &str) -> String {
    match kind {
        "strict-mode" => "add `set -euo pipefail` (bash) or `set -eu` (sh) near the top of the script; a script that must keep going past a failed command says `# strict-mode-ok: <reason>` in its first 40 lines".to_string(),
        "bare-localhost" => "write 127.0.0.1 instead of `localhost` in the database URL or health check (api.reelay.localhost Caddy names are fine); a line that must keep it says `localhost-ok: <reason>`".to_string(),
        "disable-without-reason" => "put a comment line directly above the `# shellcheck disable=SCnnnn` line saying why the finding is a false alarm, or fix the code instead of silencing it".to_string(),
        "shellcheck-findings" => format!("fix the shellcheck findings listed under the file (run `shellcheck <file>`); only a count already in {baseline} is held, and it may go down, never up"),
        "baseline-rise-update" => "fix the new shellcheck findings of that file instead of raising the baseline; `metaphor shell update` only writes counts that are lower than the recorded ones".to_string(),
        "baseline-rise-guard" => format!("lower that file's count in {baseline} to what origin/main holds or below, by fixing its shellcheck findings; counts may only go down"),
        "origin-main-unknown" => "run `git fetch origin` so origin/main exists here, then run the check again".to_string(),
        "shellcheck-missing" => "install shellcheck (`brew install shellcheck`) and run the check again".to_string(),
        "shellcheck-failed" => "run `shellcheck -f json1 <file>` on the files named to see why it fails, fix its input or install a working shellcheck, then run the check again".to_string(),
        "not-a-git-checkout" => "run the check from a git checkout, or pass --root <dir> with the checkout whose scripts to check".to_string(),
        _ => "restore each row of the baseline file to `<file> TAB shellcheck TAB <count>`, or rewrite it with `metaphor shell update`".to_string(),
    }
}

/// The `fix:` and `see:` lines of one kind.
#[must_use]
pub fn fix_lines(kind: &str, baseline: &str, see: &str) -> [String; 2] {
    [
        format!("  fix: {}", fix_for(kind, baseline)),
        format!("  see: {see}"),
    ]
}

/// Finding lines grouped by kind; after each kind's hits, its `fix:` and `see:` once.
#[must_use]
pub fn render(findings: &[Finding], baseline: &str, see: &str) -> Vec<String> {
    let mut order: Vec<&str> = Vec::new();
    for (kind, _) in findings {
        if !order.contains(kind) {
            order.push(kind);
        }
    }
    let mut lines = Vec::new();
    for kind in order {
        lines.extend(
            findings
                .iter()
                .filter(|(k, _)| *k == kind)
                .map(|(_, text)| format!("  {text}")),
        );
        lines.extend(fix_lines(kind, baseline, see));
    }
    lines
}

#[cfg(test)]
#[path = "shell_hygiene_tests.rs"]
mod tests;
