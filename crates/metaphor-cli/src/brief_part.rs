//! One section of the page `metaphor brief` prints: an app, the workspace's own folders, or a
//! framework repo, with the files the issue names there, their spec rules, users and tests, how to
//! start and the checks before merge.

use crate::brief_map::{fill_check, BriefMap, Place};
use crate::brief_spec::SpecRule;
use crate::brief_text::Hit;
use std::collections::BTreeMap;

const MAX_SPEC_RULES: usize = 20;
const MAX_LINKED_SHOWN: usize = 4;

/// What kind of place a part is: it decides the notes under its heading and whether it is a
/// repository `metaphor done` checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKind {
    App,
    /// The workspace's own folders, where the work is.
    Workspace,
    /// Workspace files the issue names only for context (docs): listed, nothing to check.
    Context,
    Upstream,
}

/// One section of the page: an app, the workspace's own folders, or a framework repo.
#[derive(Debug, Clone)]
pub struct Part {
    pub name: String,
    pub kind: PartKind,
    /// The map's entry, or for the workspace the merged entry of the folders the work is in.
    pub place: Place,
    pub hits: Vec<Hit>,
    pub users: Vec<(String, Vec<String>)>,
    pub tests: Vec<String>,
    pub named_rules: Vec<SpecRule>,
    pub spec_rules: Vec<SpecRule>,
    pub spec_files: Vec<String>,
    /// Per named file, per linking app, the files that import it.
    pub linked_users: Vec<(String, BTreeMap<String, Vec<String>>)>,
    /// Per linking app, the test files beside those users.
    pub linked_tests: Vec<(String, Vec<String>)>,
    pub guesses: Vec<Hit>,
    pub links: Vec<String>,
    pub landmarks: Vec<String>,
}

impl Part {
    #[must_use]
    pub fn new(name: impl Into<String>, kind: PartKind, place: Place) -> Self {
        Self {
            name: name.into(),
            kind,
            place,
            hits: Vec::new(),
            users: Vec::new(),
            tests: Vec::new(),
            named_rules: Vec::new(),
            spec_rules: Vec::new(),
            spec_files: Vec::new(),
            linked_users: Vec::new(),
            linked_tests: Vec::new(),
            guesses: Vec::new(),
            links: Vec::new(),
            landmarks: Vec::new(),
        }
    }
}

/// A list of names, each in backticks.
#[must_use]
pub fn ticked(items: &[String]) -> String {
    items
        .iter()
        .map(|i| format!("`{i}`"))
        .collect::<Vec<_>>()
        .join(", ")
}
/// The section of one part: its lines after the heading.
#[must_use]
pub fn section(part: &Part, map: &BriefMap) -> Vec<String> {
    let mut out = files(part);
    out.extend(spec(part));
    out.extend(users(part));
    if part.kind != PartKind::Context {
        out.extend(start_from(part, map));
        out.extend(checks(part, map));
    }
    out
}

fn files(part: &Part) -> Vec<String> {
    let mut out = Vec::new();
    if !part.hits.is_empty() {
        out.extend(["### Files the issue names".to_string(), String::new()]);
        out.extend(
            part.hits
                .iter()
                .map(|h| format!("- `{}`: {}", h.path, h.note)),
        );
    }
    if !part.guesses.is_empty() {
        out.extend([
            String::new(),
            "### Guesses from the title's words".to_string(),
            String::new(),
            "Ranked by name matches, not meaning: check each before reading it.".to_string(),
            String::new(),
        ]);
        out.extend(
            part.guesses
                .iter()
                .map(|h| format!("- `{}:{}`: {}", h.path, h.line, h.note)),
        );
    }
    if part.hits.is_empty() && part.guesses.is_empty() {
        out.push(
            "_The issue names no file or code name here. Start from the places below, search the \
             app, or build the brief again with `--guesses`._"
                .to_string(),
        );
    }
    if part.kind == PartKind::Context {
        out.extend([
            String::new(),
            "_Named for context: read them; a change here is not expected unless the task says \
             so._"
                .to_string(),
        ]);
    }
    if part.kind == PartKind::Upstream {
        out.extend([
            String::new(),
            "_A framework repo outside this workspace: read its own `CLAUDE.md` first; its rules \
             win here._"
                .to_string(),
        ]);
    }
    if !part.landmarks.is_empty() {
        out.extend([
            String::new(),
            "### Where things live".to_string(),
            String::new(),
            ticked(&part.landmarks),
        ]);
    }
    out
}

fn spec(part: &Part) -> Vec<String> {
    let mut out = Vec::new();
    if !part.named_rules.is_empty() {
        out.extend([
            String::new(),
            "### Spec rules the issue cites".to_string(),
            String::new(),
        ]);
        for rule in &part.named_rules {
            let code = if rule.error_code.is_empty() {
                String::new()
            } else {
                format!(", refused as `{}`", rule.error_code)
            };
            out.push(format!(
                "- **{}** {} (`schema/hooks/{}`{code}): {}",
                rule.id, rule.name, rule.hook_file, rule.assertion
            ));
            out.push(format!("  Enforced by: {}", ticked(&rule.enforced_by)));
        }
    }
    // When the issue cites rules, the others on the same files are background: fewer of them.
    let cap = if part.named_rules.is_empty() {
        MAX_SPEC_RULES
    } else {
        MAX_SPEC_RULES / 2
    };
    if !part.spec_rules.is_empty() || !part.spec_files.is_empty() {
        out.extend([
            String::new(),
            "### Other spec rules on these files".to_string(),
            String::new(),
        ]);
        for rule in part.spec_rules.iter().take(cap) {
            let code = if rule.error_code.is_empty() {
                String::new()
            } else {
                format!(" `{}`", rule.error_code)
            };
            out.push(format!(
                "- {}{code} {} (`schema/hooks/{}`)",
                rule.id, rule.name, rule.hook_file
            ));
        }
        if part.spec_rules.len() > cap {
            out.push(format!(
                "- … and {} more rules naming these files",
                part.spec_rules.len() - cap
            ));
        }
        if !part.spec_files.is_empty() {
            out.push(format!(
                "- Spec files named like the task: {}",
                ticked(&part.spec_files)
            ));
        }
        out.push("- A behaviour change updates the spec in the same change.".to_string());
    }
    out
}

fn more(total: usize, shown: usize) -> String {
    if total > shown {
        format!(" and {} more", total - shown)
    } else {
        String::new()
    }
}

fn users(part: &Part) -> Vec<String> {
    let mut out = Vec::new();
    if !part.users.is_empty() {
        out.extend([
            String::new(),
            "### Who uses them (one step out)".to_string(),
            String::new(),
        ]);
        out.extend(
            part.users
                .iter()
                .map(|(path, users)| format!("- `{path}` is used by {}", ticked(users))),
        );
    }
    if !part.linked_users.is_empty() {
        out.extend([
            String::new(),
            format!("### Users in the apps that link {}", part.name),
            String::new(),
            "These apps import the files above. A changed export must keep giving these callers \
             what they get today, or change them in the same piece of work."
                .to_string(),
            String::new(),
        ]);
        for (path, by_app) in &part.linked_users {
            let listed: Vec<String> = by_app
                .iter()
                .map(|(consumer, files)| {
                    let shown: Vec<String> = files.iter().take(MAX_LINKED_SHOWN).cloned().collect();
                    format!(
                        "{consumer} ({}): {}{}",
                        files.len(),
                        ticked(&shown),
                        more(files.len(), MAX_LINKED_SHOWN)
                    )
                })
                .collect();
            out.push(format!("- `{path}`: {}", listed.join("; ")));
        }
    }
    if !part.links.is_empty() {
        out.extend([
            String::new(),
            "### Linked packages".to_string(),
            String::new(),
            format!(
                "{} links {} as `link:../<name>`. Put your worktrees of them side by side under \
                 those folder names, or this app reads the main checkouts instead of your change.",
                part.name,
                ticked(&part.links)
            ),
        ]);
    }
    out
}

/// The named files a part's "Start from" is judged by: not tests, not folders.
fn start_from(part: &Part, map: &BriefMap) -> Vec<String> {
    let named: Vec<&str> = part
        .hits
        .iter()
        .map(|h| h.path.as_str())
        .filter(|p| !crate::brief_text::is_test_file(p))
        .collect();
    let lines: Vec<&str> = part
        .place
        .start_from
        .iter()
        .filter(|line| line.applies(&named))
        .map(crate::brief_map::StartFrom::text)
        .collect();
    if lines.is_empty() {
        return Vec::new();
    }
    let section = map
        .rules
        .scaffold_section
        .as_deref()
        .map_or_else(String::new, |s| format!(" (rules section {s})"));
    let mut out = vec![
        String::new(),
        "### Start from".to_string(),
        String::new(),
        format!(
            "New code starts from the scaffold and copies the shape of a worked example{section}:"
        ),
        String::new(),
    ];
    out.extend(lines.iter().map(|l| format!("- {l}")));
    out
}

fn checks(part: &Part, map: &BriefMap) -> Vec<String> {
    let mut out = vec![
        String::new(),
        "### Checks before merge".to_string(),
        String::new(),
    ];
    out.extend(
        part.place
            .checks
            .iter()
            .filter_map(|c| fill_check(c, &part.tests))
            .map(|c| format!("- {c}")),
    );
    if let Some(line) = map.tests_line(&part.place) {
        out.push(format!("- Tests: {line}"));
    }
    if !part.tests.is_empty() {
        out.push(format!(
            "- Tests beside the files the issue names and their users: {}",
            ticked(&part.tests)
        ));
    }
    for (consumer, tests) in &part.linked_tests {
        let shown: Vec<String> = tests.iter().take(MAX_LINKED_SHOWN * 2).cloned().collect();
        out.push(format!(
            "- In {consumer}, the tests of the users above when an export changes (add a worktree \
             of {consumer} beside yours to run them): {}{}",
            ticked(&shown),
            more(tests.len(), MAX_LINKED_SHOWN * 2)
        ));
    }
    if part.place.ui {
        if let Some(line) = &map.screen_check {
            out.push(format!("- {line}"));
        }
    }
    if out.len() == 3 {
        return Vec::new();
    }
    out
}
