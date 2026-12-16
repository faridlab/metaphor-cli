//! The pure parts of `metaphor done`: the map file, what counts as a screen or a risky change,
//! reading git's output and PNG headers, and the page it prints. `cmd_done` runs git, the checks
//! and `dit` and puts the findings together.

use crate::linked_users::{is_test_file, SOURCE_SUFFIXES};
use serde::Deserialize;
use std::collections::BTreeMap;

/// The default map file, beside `metaphor.yaml`.
pub const MAP_FILE: &str = "metaphor.done.json";
/// The default risk register, relative to the workspace root.
pub const RISK_REGISTER: &str = "docs/risk-register.md";

/// What one repository runs: argument lists run in its checkout, with `{changed_sources}`
/// replaced by the changed source files and `{task}` by a name for this run.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RepoChecks {
    #[serde(default)]
    pub run: Vec<Vec<String>>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub after: Vec<Vec<String>>,
}

/// The map file: what `metaphor done` runs and looks for.
#[derive(Debug, Clone, Deserialize)]
pub struct DoneMap {
    pub repos: BTreeMap<String, RepoChecks>,
    #[serde(default)]
    pub linked_user_checks: Vec<Vec<String>>,
    #[serde(default)]
    pub risk_paths: Vec<String>,
    #[serde(default)]
    pub risk_repos: Vec<String>,
    /// The repositories that draw screens.
    #[serde(default)]
    pub screen_apps: Vec<String>,
    #[serde(default)]
    pub screen_suffixes: Vec<String>,
    #[serde(default)]
    pub screen_path_words: Vec<String>,
    pub phone_max_width: u32,
    pub desktop_min_width: u32,
}

/// The state of one check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Pass,
    Missing,
    NotNeeded,
}

/// One line of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub check: String,
    pub state: State,
    pub detail: String,
}

impl Finding {
    #[must_use]
    pub fn new(check: impl Into<String>, state: State, detail: impl Into<String>) -> Self {
        Self {
            check: check.into(),
            state,
            detail: detail.into(),
        }
    }
}

/// `git@github.com:faridlab/reelay-seller.git` gives `reelay-seller`.
#[must_use]
pub fn repo_name_from_remote(url: &str) -> String {
    let url = url.trim().trim_end_matches('/');
    let tail = url.rsplit('/').next().unwrap_or("");
    let tail = tail.rsplit(':').next().unwrap_or("");
    tail.strip_suffix(".git").unwrap_or(tail).to_string()
}

/// The paths `git status --porcelain` lists (a rename gives the new path).
#[must_use]
pub fn porcelain_paths(text: &str) -> Vec<String> {
    crate::commit_guard::split_lines(text)
        .into_iter()
        .filter(|line| line.chars().count() > 3)
        .map(|line| {
            let path: String = line.chars().skip(3).collect();
            path.split_once(" -> ")
                .map_or(path.as_str(), |(_, new)| new)
                .to_string()
        })
        .collect()
}

/// Width and height from the first 24 bytes of a PNG; `None` when it is not one.
#[must_use]
pub fn png_size(head: &[u8]) -> Option<(u32, u32)> {
    if head.len() < 24 || &head[..8] != b"\x89PNG\r\n\x1a\n" || &head[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(head[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(head[20..24].try_into().ok()?);
    Some((width, height))
}

/// `phone`, `desktop`, or neither for a width between them.
#[must_use]
pub fn classify_width(width: u32, phone_max: u32, desktop_min: u32) -> Option<&'static str> {
    if width <= phone_max {
        Some("phone")
    } else if width >= desktop_min {
        Some("desktop")
    } else {
        None
    }
}

/// A TypeScript, JavaScript or Rust source file.
#[must_use]
pub fn is_source(path: &str) -> bool {
    SOURCE_SUFFIXES.iter().any(|s| path.ends_with(s))
        || std::path::Path::new(path)
            .extension()
            .is_some_and(|e| e == "rs")
}

/// The changed files that change what a screen shows: components, styles, message catalogues.
#[must_use]
pub fn screen_changes(changed: &[String], suffixes: &[String], words: &[String]) -> Vec<String> {
    changed
        .iter()
        .filter(|path| !is_test_file(path))
        .filter(|path| {
            let lowered = path.to_lowercase();
            suffixes.iter().any(|s| lowered.ends_with(s.as_str()))
                || words
                    .iter()
                    .any(|w| lowered.contains(&format!("/{w}")) || lowered.starts_with(w.as_str()))
        })
        .cloned()
        .collect()
}

/// The changed files whose path names money, auth, permissions, order, payment or privacy.
#[must_use]
pub fn risk_changes(changed: &[String], patterns: &[String]) -> Vec<String> {
    changed
        .iter()
        .filter(|path| {
            !is_test_file(path) && {
                let lowered = path.to_lowercase();
                patterns.iter().any(|p| lowered.contains(p.as_str()))
            }
        })
        .cloned()
        .collect()
}

/// Whether a risk-register table row names the issue (`#382`, also as `reelay-dit #382`).
#[must_use]
pub fn register_names(text: &str, issue: &str) -> bool {
    let needle = format!("#{}", issue.trim_start_matches('#'));
    crate::commit_guard::split_lines(text)
        .into_iter()
        .filter(|line| line.starts_with('|'))
        .any(|line| {
            line.match_indices(&needle).any(|(at, _)| {
                !line[at + needle.len()..]
                    .chars()
                    .next()
                    .is_some_and(char::is_numeric)
            })
        })
}

/// Expand `{changed_sources}` / `{users}` into files and `{task}` into the run's name; `None`
/// when a file-list placeholder has no files, so the command is skipped.
#[must_use]
pub fn fill(argv: &[String], values: &[(&str, &[String])], task: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for arg in argv {
        let named = arg
            .strip_prefix('{')
            .and_then(|a| a.strip_suffix('}'))
            .and_then(|key| values.iter().find(|(k, _)| *k == key));
        match named {
            Some((_, [])) => return None,
            Some((_, files)) => out.extend(files.iter().cloned()),
            None => out.push(arg.replace("{task}", task)),
        }
    }
    Some(out)
}

/// A command as a reader wants it: a file-list placeholder named, not expanded.
#[must_use]
pub fn shown(argv: &[String]) -> String {
    argv.iter()
        .map(|a| match a.as_str() {
            "{changed_sources}" => "<changed files>",
            "{users}" => "<the importing files>",
            other => other,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The page: a head line saying done or how much is missing, then one line per check.
#[must_use]
pub fn render(issue: &str, findings: &[Finding]) -> String {
    let missing = findings
        .iter()
        .filter(|f| f.state == State::Missing)
        .count();
    let head = if missing > 0 {
        format!("# Done check for {issue}: not done, {missing} missing")
    } else {
        format!("# Done check for {issue}: done")
    };
    let mut lines = vec![head, String::new()];
    for f in findings {
        let mark = match f.state {
            State::Pass => "✅",
            State::Missing => "❌",
            State::NotNeeded => "➖",
        };
        let detail = if f.detail.is_empty() {
            String::new()
        } else {
            format!(": {}", f.detail)
        };
        lines.push(format!("- {mark} **{}**{detail}", f.check));
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
#[path = "done_check_tests.rs"]
pub(crate) mod tests;
