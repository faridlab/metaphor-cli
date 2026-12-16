//! The spec side of `metaphor brief`: the rules and state machines of `schema/hooks/*.hook.yaml`,
//! read line by line (every field the workspaces write sits on one line, which `--check` holds),
//! and the rules page cut to the parts one task needs.

use crate::brief_map::RulesMap;
use crate::commit_guard::split_lines;
use fancy_regex::Regex;
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// A rule's error code shared by more rules than this says nothing about one issue.
pub const MAX_RULES_PER_CODE: usize = 3;

fn compile(pattern: &str) -> Option<Regex> {
    Regex::new(pattern).ok()
}

fn groups(re: Option<&Regex>, line: &str) -> Option<Vec<String>> {
    let caps = re?.captures(line).ok()??;
    Some(
        (1..caps.len())
            .map(|i| caps.get(i).map_or("", |m| m.as_str()).to_string())
            .collect(),
    )
}

static RULE_START: LazyLock<Option<Regex>> = LazyLock::new(|| compile(r"^\s*-\s+id:\s*(\S+)"));
static RULE_FIELD: LazyLock<Option<Regex>> =
    LazyLock::new(|| compile(r"^\s+(name|error_code|enforced_by|assert):\s*(.*)$"));
static ITEM_START: LazyLock<Option<Regex>> = LazyLock::new(|| compile(r"^(\s*)-\s+(\w+):\s*(.*)$"));
static MACHINE_FIELD: LazyLock<Option<Regex>> =
    LazyLock::new(|| compile(r"^\s+(field|states|transitions):\s*(.*)$"));
static SECTION: LazyLock<Option<Regex>> = LazyLock::new(|| compile(r"^## (\d+)\."));

fn unquote(value: &str) -> String {
    value.trim().trim_matches(['"', '\'']).to_string()
}

/// One rule of a hook file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpecRule {
    pub id: String,
    pub name: String,
    pub error_code: String,
    pub hook_file: String,
    pub enforced_by: Vec<String>,
    pub assertion: String,
}

/// The rules of one hook file: id, name, error code, what it asserts and the files that enforce it
/// (`path::symbol` read as the path, each once).
#[must_use]
pub fn parse_hook_rules(text: &str, hook_file: &str) -> Vec<SpecRule> {
    let mut rules: Vec<SpecRule> = Vec::new();
    for line in split_lines(text) {
        if let Some(id) = groups(RULE_START.as_ref(), line).and_then(|mut g| g.pop()) {
            rules.push(SpecRule {
                id: unquote(&id),
                hook_file: hook_file.to_string(),
                ..SpecRule::default()
            });
            continue;
        }
        let Some(rule) = rules.last_mut() else {
            continue;
        };
        let Some(field) = groups(RULE_FIELD.as_ref(), line) else {
            continue;
        };
        let (key, value) = (field[0].as_str(), unquote(&field[1]));
        match key {
            "name" => rule.name = value,
            "error_code" => rule.error_code = value,
            "assert" => rule.assertion = value,
            _ => {
                let mut paths: Vec<String> = Vec::new();
                for part in value.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                    let path = part.split("::").next().unwrap_or(part).to_string();
                    if !paths.contains(&path) {
                        paths.push(path);
                    }
                }
                rule.enforced_by = paths;
            }
        }
    }
    rules
}

/// The rules an issue cites: by id, or by an error code few rules share. A code as common as
/// `not_found` names dozens of rules, which says nothing about this issue.
#[must_use]
pub fn rules_by_code(rules: &[SpecRule], rule_ids: &[String], codes: &[String]) -> Vec<SpecRule> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for rule in rules {
        *counts.entry(rule.error_code.as_str()).or_default() += 1;
    }
    rules
        .iter()
        .filter(|rule| {
            rule_ids.contains(&rule.id)
                || (codes.contains(&rule.error_code)
                    && counts.get(rule.error_code.as_str()).copied().unwrap_or(0)
                        <= MAX_RULES_PER_CODE)
        })
        .cloned()
        .collect()
}

/// The spec rules whose `enforced_by` names one of the files, in spec order, each once.
#[must_use]
pub fn rules_for_files(rules: &[SpecRule], files: &[String]) -> Vec<SpecRule> {
    rules
        .iter()
        .filter(|rule| rule.enforced_by.iter().any(|p| files.contains(p)))
        .cloned()
        .collect()
}

/// A state machine of a hook file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    pub entity: String,
    pub field: String,
    pub hook_file: String,
}

#[derive(Default)]
struct Open {
    entity: String,
    field: Option<String>,
    machine: bool,
}

/// The state machines of one hook file: a list item that opens with `entity:` and has `states:`
/// or `transitions:` (a rule opens with `id:`).
#[must_use]
pub fn parse_machines(text: &str, hook_file: &str) -> Vec<Machine> {
    let mut machines = Vec::new();
    let mut current: Option<Open> = None;
    let mut indent = 0_usize;
    let close = |open: Option<Open>, machines: &mut Vec<Machine>| {
        if let Some(Open {
            entity,
            field: Some(field),
            machine: true,
        }) = open
        {
            if field.is_empty() {
                return;
            }
            machines.push(Machine {
                entity,
                field,
                hook_file: hook_file.to_string(),
            });
        }
    };
    for line in split_lines(text)
        .into_iter()
        .chain(std::iter::once("- end: closes the last item"))
    {
        if let Some(start) = groups(ITEM_START.as_ref(), line) {
            let depth = start[0].chars().count();
            if current.is_none() || depth <= indent {
                close(current.take(), &mut machines);
                if start[1] == "entity" {
                    current = Some(Open {
                        entity: unquote(&start[2]),
                        ..Open::default()
                    });
                    indent = depth;
                }
                continue;
            }
        }
        let Some(open) = current.as_mut() else {
            continue;
        };
        if let Some(key) = groups(MACHINE_FIELD.as_ref(), line) {
            if key[0] == "field" {
                if open.field.is_none() {
                    open.field = Some(unquote(&key[1]));
                }
            } else {
                open.machine = true;
            }
        }
    }
    machines
}

/// The test files that hold a machine to its hook file: those calling
/// `Machine::load("<hook file>", "<Entity>", ...)`. `sources` is (path, text) in walk order.
#[must_use]
pub fn machine_tests(sources: &[(String, String)], machine: &Machine) -> Vec<String> {
    let pattern = format!(
        r#"Machine::load\(\s*"{}",\s*"{}""#,
        fancy_regex::escape(&machine.hook_file),
        fancy_regex::escape(&machine.entity)
    );
    let Some(call) = compile(&pattern) else {
        return Vec::new();
    };
    sources
        .iter()
        .filter(|(_, text)| call.is_match(text).unwrap_or(false))
        .map(|(path, _)| path.clone())
        .collect()
}

/// The rules page cut at its `## N.` headings, keyed by the section number, in page order.
#[must_use]
pub fn rules_sections(text: &str) -> Vec<(String, String)> {
    let mut sections: Vec<(String, Vec<&str>)> = Vec::new();
    let mut key: Option<usize> = None;
    for line in split_lines(text) {
        if let Some(number) = groups(SECTION.as_ref(), line).and_then(|mut g| g.pop()) {
            if let Some(at) = sections.iter().position(|(k, _)| *k == number) {
                sections[at].1.clear();
                key = Some(at);
            } else {
                sections.push((number, Vec::new()));
                key = Some(sections.len() - 1);
            }
        }
        if let Some(at) = key {
            sections[at].1.push(line);
        }
    }
    sections
        .into_iter()
        .map(|(k, lines)| (k, lines.join("\n").trim_end().to_string()))
        .collect()
}

/// The rules-page text for work of these kinds: the other language's half of the split section
/// and its table rows left out. With no kind, only the map's general sections (all of the page
/// when it names none).
#[must_use]
pub fn rules_for_kinds(text: &str, kinds: &[String], map: &RulesMap) -> String {
    let sections = rules_sections(text);
    if kinds.is_empty() {
        let general: Vec<String> = sections
            .into_iter()
            .filter(|(k, _)| map.general_sections.contains(k))
            .map(|(_, s)| s)
            .collect();
        return if general.is_empty() {
            text.to_string()
        } else {
            general.join("\n\n")
        };
    }
    let drops: Vec<&String> = map
        .rows_of
        .iter()
        .filter(|(kind, _)| !kinds.contains(kind))
        .flat_map(|(_, rows)| rows)
        .collect();
    let mut out = Vec::new();
    for (key, section) in sections {
        let section = if key == map.split_section && kinds.len() == 1 {
            split_half(&section, &map.split_marker, kinds[0] == "rust")
        } else {
            section
        };
        let kept: Vec<&str> = split_lines(&section)
            .into_iter()
            .filter(|line| {
                !(line.starts_with('|') && drops.iter().any(|row| line.contains(row.as_str())))
            })
            .collect();
        out.push(kept.join("\n"));
    }
    out.join("\n\n")
}

/// One half of the split section: the text before the marker (Rust), or the heading and the text
/// from the marker on.
fn split_half(section: &str, marker: &str, rust: bool) -> String {
    let (before, after) = match section.split_once(marker) {
        Some((before, after)) => (before, Some(after)),
        None => (section, None),
    };
    if rust {
        return before.trim_end().to_string();
    }
    let heading = split_lines(section).first().copied().unwrap_or("");
    match after {
        Some(after) => format!("{heading}\n\n{marker}{after}"),
        None => format!("{heading}\n\n"),
    }
}

#[cfg(test)]
#[path = "brief_spec_tests.rs"]
mod tests;
