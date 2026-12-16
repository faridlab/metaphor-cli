//! The page `metaphor brief` prints: the issue, one section per place the work is in, the practical
//! notes, the `metaphor done` line and the rules that apply. Every workspace-specific line comes
//! from the map or the rules page; this module only arranges them.

use crate::brief_map::BriefMap;
use crate::brief_part::{section, ticked};
pub use crate::brief_part::{Part, PartKind};
use crate::brief_spec::rules_for_kinds;
use crate::dit_tracker::Issue;

const MAX_COMMENTS: usize = 3;
const MAX_COMMENT_CHARS: usize = 700;

/// What the page says besides the parts.
#[derive(Debug, Clone, Default)]
pub struct PageContext {
    pub date: String,
    /// The tracker's name, as `dit -W` knows it.
    pub tracker: String,
    /// The rules page, relative to the workspace root.
    pub rules_file: String,
    pub rules_text: String,
    /// False when the issue named no place and every app is shown.
    pub narrowed: bool,
    /// The checkpoint summary, when an agent has worked on the issue before.
    pub standing: String,
    /// Apps the issue names by name whose sections were left out: the work is elsewhere.
    pub named_elsewhere: Vec<String>,
    /// Paths the shown text names that no checkout here has.
    pub stale: Vec<String>,
}
fn shortened(text: &str) -> String {
    if text.chars().count() <= MAX_COMMENT_CHARS {
        return text.to_string();
    }
    let cut: String = text.chars().take(MAX_COMMENT_CHARS).collect();
    format!("{cut} …")
}

/// The status line: read as the page was built, with the step to take when work has not started.
#[must_use]
pub fn status_line(status: &str, tracking_section: Option<&str>) -> String {
    let rules = tracking_section.map(|s| format!("rules section {s}"));
    if matches!(status, "backlog" | "todo") {
        let how = rules.map_or_else(String::new, |r| format!(", as {r} says"));
        return format!(
            "Status: `{status}` when this page was built. Move it to `in_progress` before the \
             first edit{how}."
        );
    }
    let how = rules.map_or_else(String::new, |r| format!(" Track it as {r} says."));
    format!("Status: `{status}`.{how}")
}

fn header(issue: &Issue, ctx: &PageContext) -> Vec<String> {
    let note = if ctx.narrowed {
        String::new()
    } else {
        "\n\n**The issue names no app, so every app is shown.** Build the brief again with \
         `--app <name>` once you know where the work is."
            .to_string()
    };
    let elsewhere = if ctx.named_elsewhere.is_empty() {
        String::new()
    } else {
        format!(
            "\n\nThe issue also names {}, but the files it names are elsewhere, so that section \
             is left out; build the brief again with `--app <name>` if the work reaches it.",
            ticked(&ctx.named_elsewhere)
        )
    };
    let mut out = vec![
        format!("# Brief: {} {}", issue.number, issue.title),
        String::new(),
        format!(
            "_Built {} by `metaphor brief` from {}, the code map and `{}`. Read this page first. \
             It is sure of what the issue names exactly; everything else, find yourself._{note}{elsewhere}",
            ctx.date, ctx.tracker, ctx.rules_file
        ),
        String::new(),
    ];
    if !ctx.standing.is_empty() {
        out.extend([ctx.standing.trim_end().to_string(), String::new()]);
    }
    out
}

fn task(issue: &Issue, map: &BriefMap) -> Vec<String> {
    let mut out = vec![
        "## The task".to_string(),
        String::new(),
        status_line(&issue.status, map.rules.tracking_section.as_deref()),
        String::new(),
        if issue.body.is_empty() {
            "_(no body)_".to_string()
        } else {
            issue.body.clone()
        },
    ];
    if !issue.comments.is_empty() {
        out.extend([
            String::new(),
            "### Latest comments".to_string(),
            String::new(),
        ]);
        let from = issue.comments.len().saturating_sub(MAX_COMMENTS);
        out.extend(
            issue.comments[from..]
                .iter()
                .map(|c| format!("- {}", shortened(c))),
        );
    }
    out
}
/// The kinds of the parts, sorted, each once.
#[must_use]
pub fn kinds_of(parts: &[Part]) -> Vec<String> {
    let mut kinds: Vec<String> = parts.iter().filter_map(|p| p.place.kind.clone()).collect();
    kinds.sort();
    kinds.dedup();
    kinds
}

/// The map's practical notes that apply to work of these kinds.
#[must_use]
pub fn notes_for(map: &BriefMap, kinds: &[String]) -> Vec<String> {
    map.notes
        .iter()
        .filter(|n| n.kinds.is_empty() || n.kinds.iter().any(|k| kinds.contains(k)))
        .map(|n| format!("- {}", n.text))
        .collect()
}

/// The part of the rules page the page shows: its label, how it was cut, and the text. With no
/// part, all of it; with parts of no language, the map's general sections.
#[must_use]
pub fn rules_excerpt(
    parts: &[Part],
    map: &BriefMap,
    rules_text: &str,
) -> (String, &'static str, String) {
    let kinds = kinds_of(parts);
    if parts.is_empty() {
        return (
            "all".to_string(),
            "with the other language's rules left out",
            rules_text.to_string(),
        );
    }
    if kinds.is_empty() {
        return (
            "general".to_string(),
            "the sections for any change, since the work has no language",
            rules_for_kinds(rules_text, &kinds, &map.rules),
        );
    }
    (
        kinds.join(", "),
        "with the other language's rules left out",
        rules_for_kinds(rules_text, &kinds, &map.rules),
    )
}

fn closing(issue: &Issue, parts: &[Part], map: &BriefMap, ctx: &PageContext) -> Vec<String> {
    let kinds = kinds_of(parts);
    let mut out = Vec::new();
    let notes = notes_for(map, &kinds);
    if !notes.is_empty() {
        out.extend([
            String::new(),
            "## Practical notes".to_string(),
            String::new(),
        ]);
        out.extend(notes);
    }
    let repos: Vec<String> = parts
        .iter()
        .filter(|p| matches!(p.kind, PartKind::App | PartKind::Workspace))
        .map(|p| format!("--repo <your {} checkout>", p.name))
        .collect();
    if !repos.is_empty() {
        out.extend([
            String::new(),
            "## Before you say it is done".to_string(),
            String::new(),
            format!(
                "Run `metaphor done '{}' {}` (add `--shots <folder>` for a screen change) and \
                 report what it prints. It runs the checks above itself; a line it marks missing \
                 is not done.",
                issue.number,
                repos.join(" ")
            ),
        ]);
    }
    let (label, intro, text) = rules_excerpt(parts, map, &ctx.rules_text);
    out.extend([
        String::new(),
        format!("## The rules that apply ({label})"),
        String::new(),
        format!("From `{}`, {intro}.", ctx.rules_file),
        String::new(),
        text,
    ]);
    if !ctx.stale.is_empty() {
        out.extend([
            String::new(),
            format!(
                "**Stale pointers:** this page names {}, which no checkout here has. Find what \
                 replaced each before relying on it.",
                ticked(&ctx.stale)
            ),
        ]);
    }
    out
}

/// The whole page.
#[must_use]
pub fn render(issue: &Issue, parts: &[Part], map: &BriefMap, ctx: &PageContext) -> String {
    let mut out = header(issue, ctx);
    out.extend(task(issue, map));
    for part in parts {
        out.extend([String::new(), format!("## {}", part.name), String::new()]);
        out.extend(section(part, map));
    }
    out.extend(closing(issue, parts, map, ctx));
    out.join("\n").trim_end().to_string() + "\n"
}

#[cfg(test)]
#[path = "brief_page_tests.rs"]
mod tests;
