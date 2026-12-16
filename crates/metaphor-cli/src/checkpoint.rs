//! A checkpoint page: where one long task stands, in a fixed shape a machine reads and writes.
//!
//! The page is the `checkpoint` document kind of a DIT workspace, at
//! `docs/checkpoints/<n>-<title>.md`. This module parses it and writes it back; `cmd_checkpoint`
//! finds the page, changes it and commits it.

use fancy_regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// The folder of a DIT workspace that holds the checkpoint pages.
pub const FOLDER: &str = "docs/checkpoints";
/// The DIT document kind of a checkpoint page.
pub const KIND: &str = "checkpoint";
const SHOWN_DONE: usize = 8;
const PAGE_WORDS: usize = 6;

/// An open question, or an answered one with its answer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Question {
    pub text: String,
    pub answer: String,
}

impl Question {
    #[must_use]
    pub fn open(text: &str) -> Self {
        Self {
            text: text.to_string(),
            answer: String::new(),
        }
    }
}

/// One checkpoint page, read into its sections.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Checkpoint {
    pub issue: String,
    pub title: String,
    pub front: String,
    pub lead: String,
    pub goal: String,
    pub next_step: String,
    pub done: Vec<String>,
    pub decisions: Vec<String>,
    pub questions: Vec<Question>,
    pub where_: Vec<String>,
    pub notes: Vec<String>,
}

impl Checkpoint {
    /// The questions still open, each with its number as the page counts it (from 1).
    #[must_use]
    pub fn open_questions(&self) -> Vec<(usize, &Question)> {
        self.questions
            .iter()
            .enumerate()
            .filter(|(_, q)| q.answer.is_empty())
            .map(|(i, q)| (i + 1, q))
            .collect()
    }
}

/// A template's italic prompt line (`*One line: …*`), which stands for an empty section.
#[must_use]
pub fn is_prompt(line: &str) -> bool {
    let stripped = line.trim();
    stripped.chars().count() > 2 && stripped.starts_with('*') && stripped.ends_with('*')
}

/// The sections of a page body, in order; a heading seen twice adds to the first.
pub type Sections = Vec<(String, Vec<String>)>;

/// The text before the first `## ` heading, and each section's non-empty, non-prompt lines.
#[must_use]
pub fn split_sections(body: &str) -> (String, Sections) {
    let mut lead: Vec<&str> = Vec::new();
    let mut sections: Sections = Vec::new();
    let mut current: Option<usize> = None;
    for line in crate::commit_guard::split_lines(body) {
        if let Some(name) = line.strip_prefix("## ") {
            let name = name.trim();
            let at = sections
                .iter()
                .position(|(n, _)| n == name)
                .unwrap_or_else(|| {
                    sections.push((name.to_string(), Vec::new()));
                    sections.len() - 1
                });
            current = Some(at);
        } else if let Some(at) = current {
            if !line.trim().is_empty() && !is_prompt(line) {
                sections[at].1.push(line.trim_end().to_string());
            }
        } else {
            lead.push(line);
        }
    }
    (lead.join("\n").trim().to_string(), sections)
}

fn section<'a>(sections: &'a Sections, name: &str) -> &'a [String] {
    sections
        .iter()
        .find(|(n, _)| n == name)
        .map_or(&[], |(_, lines)| lines.as_slice())
}

/// List items (`- x`), a wrapped line joined to the item above it.
#[must_use]
pub fn items(lines: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in lines {
        if let Some(item) = line.strip_prefix("- ") {
            out.push(item.trim().to_string());
        } else if let Some(last) = out.last_mut() {
            last.push(' ');
            last.push_str(line.trim());
        } else {
            out.push(line.trim().to_string());
        }
    }
    out
}

static QUESTION: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^\[(?P<mark>[ xX])\]\s*(?P<text>.*?)(?:\s+→\s+(?P<answer>.*))?$").ok()
});
static TITLE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?m)^title:\s*(.+)$").ok());
static NOT_WORD: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"[^\w\s-]").ok());

/// A question item: `[ ] text` open, `[x] text → answer` answered.
#[must_use]
pub fn parse_question(item: &str) -> Question {
    let Some(caps) = QUESTION
        .as_ref()
        .and_then(|re| re.captures(item).ok().flatten())
    else {
        return Question::open(item);
    };
    let group = |name: &str| caps.name(name).map_or("", |m| m.as_str());
    let mut answer = group("answer").trim().to_string();
    if group("mark").eq_ignore_ascii_case("x") && answer.is_empty() {
        answer = "(answered)".to_string();
    }
    Question {
        text: group("text").trim().to_string(),
        answer,
    }
}

/// Read a page; `issue` is the `#N` it belongs to.
#[must_use]
pub fn parse(text: &str, issue: &str) -> Checkpoint {
    let (front, body) = match text.strip_prefix("---\n") {
        Some(after) => match after.find("\n---\n") {
            Some(end) => (&after[..end], &after[end + 5..]),
            None => ("", text),
        },
        None => ("", text),
    };
    let title = TITLE
        .as_ref()
        .and_then(|re| re.captures(front).ok().flatten())
        .and_then(|caps| caps.get(1).map(|m| m.as_str().trim().to_string()))
        .unwrap_or_else(|| issue.to_string());
    let (lead, sections) = split_sections(body);
    let lead = lead
        .split('\n')
        .filter(|line| !line.starts_with("# "))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string();
    let joined = |name: &str| section(&sections, name).join(" ").trim().to_string();
    Checkpoint {
        issue: issue.to_string(),
        title,
        front: front.to_string(),
        lead,
        goal: joined("Goal"),
        next_step: joined("Next step"),
        done: items(section(&sections, "Done")),
        decisions: items(section(&sections, "Decisions")),
        questions: items(section(&sections, "Open questions"))
            .iter()
            .map(|i| parse_question(i))
            .collect(),
        where_: items(section(&sections, "Where the work is")),
        notes: items(section(&sections, "Notes for the next agent")),
    }
}

fn block(out: &mut Vec<String>, name: &str, lines: Vec<String>) {
    out.push(format!("## {name}"));
    out.push(String::new());
    if lines.is_empty() {
        out.push("*None yet.*".to_string());
    } else {
        out.extend(lines);
    }
    out.push(String::new());
}

fn bullets(list: &[String]) -> Vec<String> {
    list.iter().map(|item| format!("- {item}")).collect()
}

/// Write a page back in the fixed shape.
#[must_use]
pub fn render(cp: &Checkpoint) -> String {
    let front = match cp.front.trim() {
        "" => format!("kind: {KIND}\ntitle: {}", cp.title),
        kept => kept.to_string(),
    };
    let mut out = vec![
        "---".to_string(),
        front,
        "---".to_string(),
        format!("# {}", cp.title),
        String::new(),
    ];
    if !cp.lead.is_empty() {
        out.push(cp.lead.clone());
        out.push(String::new());
    }
    let one = |text: &str| {
        if text.is_empty() {
            Vec::new()
        } else {
            vec![text.to_string()]
        }
    };
    let questions = cp
        .questions
        .iter()
        .map(|q| {
            if q.answer.is_empty() {
                format!("- [ ] {}", q.text)
            } else {
                format!("- [x] {} → {}", q.text, q.answer)
            }
        })
        .collect();
    block(&mut out, "Goal", one(&cp.goal));
    block(&mut out, "Next step", one(&cp.next_step));
    block(&mut out, "Done", bullets(&cp.done));
    block(&mut out, "Decisions", bullets(&cp.decisions));
    block(&mut out, "Open questions", questions);
    block(&mut out, "Where the work is", bullets(&cp.where_));
    block(&mut out, "Notes for the next agent", bullets(&cp.notes));
    let mut page = out.join("\n").trim_end().to_string();
    page.push('\n');
    page
}

fn or_unset(text: &str) -> &str {
    if text.is_empty() {
        "(not set)"
    } else {
        text
    }
}

/// What the next agent reads first: the goal, the next step, open questions, recent steps.
#[must_use]
pub fn summary(cp: &Checkpoint, path: &str) -> String {
    let mut lines = vec![
        format!("# Where {} stands ({path})", cp.issue),
        String::new(),
        format!("- **Goal:** {}", or_unset(&cp.goal)),
        format!("- **Next step:** {}", or_unset(&cp.next_step)),
    ];
    let open = cp.open_questions();
    if !open.is_empty() {
        let listed: Vec<String> = open
            .iter()
            .map(|(i, q)| format!("{i}. {}", q.text))
            .collect();
        lines.push(format!("- **Open questions:** {}", listed.join("; ")));
    }
    if !cp.where_.is_empty() {
        lines.push(format!("- **Where the work is:** {}", cp.where_.join("; ")));
    }
    if !cp.decisions.is_empty() {
        lines.extend([String::new(), "Decisions:".to_string()]);
        lines.extend(bullets(&cp.decisions));
    }
    if !cp.done.is_empty() {
        let shown = &cp.done[cp.done.len().saturating_sub(SHOWN_DONE)..];
        let more = if cp.done.len() > shown.len() {
            format!(", the last {}", shown.len())
        } else {
            String::new()
        };
        lines.extend([
            String::new(),
            format!("Done ({} steps{more}):", cp.done.len()),
        ]);
        lines.extend(bullets(shown));
    }
    if !cp.notes.is_empty() {
        lines.extend([String::new(), "Notes:".to_string()]);
        lines.extend(bullets(&cp.notes));
    }
    lines.join("\n") + "\n"
}

/// Text on one line, its runs of white space made single spaces.
#[must_use]
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The number of an issue written `#388` or `388`.
///
/// # Errors
/// A message when it is not a number.
pub fn number_of(issue: &str) -> Result<String, String> {
    let number = issue.trim().trim_start_matches('#');
    if !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()) {
        Ok(number.to_string())
    } else {
        Err(format!("'{issue}' is not an issue number such as '#388'"))
    }
}

/// `388` and `Checkpoint file: a resumable …` give `388 Checkpoint file`: DIT makes the file name
/// from it and refuses a long one, so only the part before a colon, at most six words.
#[must_use]
pub fn page_name(number: &str, title: &str) -> String {
    let head = title.split([':', '(']).next().unwrap_or_default();
    let cleaned = NOT_WORD.as_ref().map_or_else(
        || head.to_string(),
        |re| re.replace_all(head, " ").into_owned(),
    );
    std::iter::once(number)
        .chain(cleaned.split_whitespace().take(PAGE_WORDS))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The checkpoint page of an issue in a DIT checkout, when it has one.
#[must_use]
pub fn find_page(dit_dir: &Path, number: &str) -> Option<PathBuf> {
    let prefix = format!("{number}-");
    let mut found: Vec<String> = std::fs::read_dir(dit_dir.join(FOLDER))
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| {
            name.starts_with(&prefix) && Path::new(name).extension().is_some_and(|e| e == "md")
        })
        .collect();
    found.sort();
    found.first().map(|name| dit_dir.join(FOLDER).join(name))
}

#[cfg(test)]
#[path = "checkpoint_tests.rs"]
mod tests;
