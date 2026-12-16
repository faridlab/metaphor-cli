//! The map `metaphor brief` reads: what it knows about a workspace's apps, its framework repos, its
//! own folders and its rules page. Every workspace-specific name (a check command, a worked
//! example, a rules section number, a practical note) lives in this file, so the brief never
//! carries a tool name that can go stale in the code.

use serde::de::{DeserializeOwned, Deserializer, IgnoredAny, MapAccess, Visitor};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;

/// The default map file, beside `metaphor.yaml`.
pub const MAP_FILE: &str = "metaphor.brief.json";
/// The rules page when the map names none, relative to the workspace root.
pub const RULES_FILE: &str = "docs/agent/rules.md";

/// A JSON object read in the order the file writes it, keys starting with `_` (comments such as
/// `_about`) left out. The order of `apps` is the order of a brief's sections.
#[derive(Debug, Clone, PartialEq)]
pub struct Ordered<T>(pub Vec<(String, T)>);

impl<T> Default for Ordered<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T> Ordered<T> {
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&T> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    #[must_use]
    pub fn contains(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|(k, _)| k.as_str())
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &T)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v))
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Ordered<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct InOrder<T>(PhantomData<T>);
        impl<'de, T: DeserializeOwned> Visitor<'de> for InOrder<T> {
            type Value = Ordered<T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a JSON object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Ordered<T>, A::Error> {
                let mut pairs = Vec::new();
                while let Some(key) = map.next_key::<String>()? {
                    if key.starts_with('_') {
                        map.next_value::<IgnoredAny>()?;
                    } else {
                        pairs.push((key, map.next_value::<T>()?));
                    }
                }
                Ok(Ordered(pairs))
            }
        }
        deserializer.deserialize_map(InOrder(PhantomData))
    }
}

/// A line of "Start from": always shown when written as plain text, or shown only when a file the
/// issue names matches one of `covers` (globs relative to the place, `**` for any folders).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum StartFrom {
    Always(String),
    Covered { text: String, covers: Vec<String> },
}

impl StartFrom {
    #[must_use]
    pub fn text(&self) -> &str {
        match self {
            Self::Always(text) | Self::Covered { text, .. } => text,
        }
    }

    /// Whether this line applies to a part whose named files are `files`.
    #[must_use]
    pub fn applies(&self, files: &[&str]) -> bool {
        match self {
            Self::Always(_) => true,
            Self::Covered { covers, .. } => files
                .iter()
                .any(|file| covers.iter().any(|glob| glob_match(glob, file))),
        }
    }
}

/// An app, a framework repo or a workspace folder: what a brief prints in its section.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Place {
    /// `rust` or `ts`, which cuts the rules page; none for a folder of configuration or docs.
    #[serde(default)]
    pub kind: Option<String>,
    /// Whether it draws screens.
    #[serde(default)]
    pub ui: bool,
    /// The checks before merge. `{tests}` is replaced by the test files found, and a line holding
    /// it is left out when none were.
    #[serde(default)]
    pub checks: Vec<String>,
    #[serde(default)]
    pub start_from: Vec<StartFrom>,
    /// The test line; the map's `tests` for the kind when absent.
    #[serde(default)]
    pub tests: Option<String>,
    /// Words that name it in an issue (framework repos and workspace folders).
    #[serde(default)]
    pub phrases: Vec<String>,
    /// Files and folders worth knowing, those that exist are listed (framework repos).
    #[serde(default)]
    pub landmarks: Vec<String>,
}

/// How the rules page is cut.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RulesMap {
    /// The rules page, relative to the workspace root.
    #[serde(default)]
    pub file: Option<String>,
    /// The section split into a Rust half and a TypeScript half at `split_marker`.
    pub split_section: String,
    pub split_marker: String,
    /// Per kind, table rows (by text) that only that kind needs.
    pub rows_of: BTreeMap<String, Vec<String>>,
    /// The sections shown when the work has no language (configuration, docs).
    #[serde(default)]
    pub general_sections: Vec<String>,
    /// The section on tracking an issue, named in the status line.
    #[serde(default)]
    pub tracking_section: Option<String>,
    /// The section on starting from the scaffold, named above "Start from".
    #[serde(default)]
    pub scaffold_section: Option<String>,
}

impl RulesMap {
    #[must_use]
    pub fn file(&self) -> &str {
        self.file.as_deref().unwrap_or(RULES_FILE)
    }
}

/// Framework repos outside the workspace that an issue may name.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Upstream {
    /// Where they are checked out, relative to the workspace's main checkout.
    pub root: String,
    pub repos: Ordered<Place>,
}

/// The workspace's own folders (outside the apps): checks for any of them, and per folder.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct WorkspaceMap {
    #[serde(default)]
    pub checks: Vec<String>,
    /// Per folder relative to the workspace root (`tools/reelay-tools`), what work there needs.
    #[serde(default)]
    pub areas: Ordered<Place>,
    /// Globs of files an issue names for context (the product docs): listed, but they alone do
    /// not make the workspace a place the work is in.
    #[serde(default)]
    pub context: Vec<String>,
}

/// A practical note: shown when the brief has a part of one of `kinds` (always when empty).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Note {
    pub text: String,
    #[serde(default)]
    pub kinds: Vec<String>,
}

/// The whole map.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct BriefMap {
    pub apps: Ordered<Place>,
    #[serde(default)]
    pub aliases: Ordered<String>,
    pub rules: RulesMap,
    /// Per kind, the line saying how to find the tests to run.
    pub tests: BTreeMap<String, String>,
    /// Files and folders worth knowing in an app; those it has are listed.
    #[serde(default)]
    pub landmarks: Vec<String>,
    #[serde(default)]
    pub upstream: Option<Upstream>,
    #[serde(default)]
    pub workspace: Option<WorkspaceMap>,
    #[serde(default)]
    pub notes: Vec<Note>,
    /// The check line of a part that draws screens.
    #[serde(default)]
    pub screen_check: Option<String>,
}

impl BriefMap {
    /// The framework repos.
    #[must_use]
    pub fn upstream_repos(&self) -> &[(String, Place)] {
        self.upstream.as_ref().map_or(&[], |u| u.repos.0.as_slice())
    }

    /// The test line of a place: its own, else the map's for its kind.
    #[must_use]
    pub fn tests_line<'a>(&'a self, place: &'a Place) -> Option<&'a str> {
        place.tests.as_deref().or_else(|| {
            place
                .kind
                .as_deref()
                .and_then(|kind| self.tests.get(kind))
                .map(String::as_str)
        })
    }
}

/// Read a map from its JSON text.
///
/// # Errors
/// The parser's message when the text is not a map.
pub fn parse(text: &str) -> Result<BriefMap, String> {
    serde_json::from_str(text).map_err(|error| error.to_string())
}

fn glob_parts(pattern: &[&str], path: &[&str]) -> bool {
    match (pattern.split_first(), path.split_first()) {
        (None, None) => true,
        (Some((&"**", rest)), _) => {
            glob_parts(rest, path)
                || path
                    .split_first()
                    .is_some_and(|(_, tail)| glob_parts(pattern, tail))
        }
        (Some((head, rest)), Some((name, tail))) => {
            segment_match(head, name) && glob_parts(rest, tail)
        }
        _ => false,
    }
}

fn segment_match(pattern: &str, name: &str) -> bool {
    let Some((before, after)) = pattern.split_once('*') else {
        return pattern == name;
    };
    if !name.starts_with(before) {
        return false;
    }
    let rest = &name[before.len()..];
    (0..=rest.len())
        .filter(|&at| rest.is_char_boundary(at))
        .any(|at| segment_match(after, &rest[at..]))
}

/// Whether a relative path matches a glob: `*` within one folder name, `**` for any folders.
#[must_use]
pub fn glob_match(pattern: &str, path: &str) -> bool {
    let pattern: Vec<&str> = pattern.trim_matches('/').split('/').collect();
    let path: Vec<&str> = path.trim_matches('/').split('/').collect();
    glob_parts(&pattern, &path)
}

/// A check line for a part: `{tests}` filled with the test files, or the line left out when none
/// were found.
#[must_use]
pub fn fill_check(line: &str, tests: &[String]) -> Option<String> {
    if !line.contains("{tests}") {
        return Some(line.to_string());
    }
    if tests.is_empty() {
        return None;
    }
    let listed = tests
        .iter()
        .map(|t| format!("`{t}`"))
        .collect::<Vec<_>>()
        .join(", ");
    Some(line.replace("{tests}", &listed))
}

#[cfg(test)]
#[path = "brief_map_tests.rs"]
mod tests;
