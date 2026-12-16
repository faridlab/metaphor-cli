//! `metaphor brief --check`: the map and the parser held to what they read, so neither drifts
//! silently: every rules-page row the map names is one table row, every worked example and
//! landmark exists, every app has `metaphor done` checks, every hook field sits on one line, and
//! no path the rules page names is gone. The brief itself also reports stale pointers.

use crate::brief_files::{files_under, load_machines, rust_test_sources};
use crate::brief_map::BriefMap;
use crate::brief_page::{kinds_of, notes_for, rules_excerpt, Part, PartKind};
use crate::brief_spec::rules_sections;
use crate::brief_text::find_all;
use crate::cmd_brief::Workspace;
use crate::commit_guard::split_lines;
use fancy_regex::Regex;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static PATH_WORD: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?<![\w./~-])[\w-][\w.-]*(?:/[\w.-]+)+").ok());
static EXAMPLE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"`(apps/[^`]+\.\w+)`").ok());
static LOADED: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r#"Machine::load\(\s*"([^"]+)",\s*"(\w+)""#).ok());
static FOLDED: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^\s+(name|error_code|enforced_by|assert):\s*[>|]").ok());

/// The relative file paths a text names (a folder path or a URL is not one).
#[must_use]
pub fn file_paths_in(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for word in find_all(PATH_WORD.as_ref(), text) {
        let word = word.trim_end_matches(['.', ',', ';', ':', ')']).to_string();
        let last = word.rsplit('/').next().unwrap_or("");
        let has_suffix = last
            .rfind('.')
            .is_some_and(|at| at > 0 && at + 1 < last.len());
        if has_suffix && !found.contains(&word) {
            found.push(word);
        }
    }
    found
}

/// The folders a path the brief names may live under: the workspace, its main checkout, each app
/// and each framework repo checked out here.
fn search_dirs(ws: &Workspace) -> Vec<PathBuf> {
    let mut dirs = vec![ws.root.clone(), ws.main.clone()];
    dirs.extend(ws.apps.iter().map(|(_, d)| d.clone()));
    dirs.extend(
        ws.map
            .upstream_repos()
            .iter()
            .map(|(n, _)| ws.upstream_dir(n))
            .filter(|d| d.is_dir()),
    );
    dirs
}

/// The paths in `texts` that no checkout here has.
#[must_use]
pub fn missing_paths(texts: &[String], dirs: &[PathBuf]) -> Vec<String> {
    let mut missing = Vec::new();
    for text in texts {
        for path in file_paths_in(text) {
            if !dirs.iter().any(|d| d.join(&path).exists()) && !missing.contains(&path) {
                missing.push(path);
            }
        }
    }
    missing
}

/// The paths the page's own lines name (rules excerpt, checks, tests, start-from lines, notes)
/// that no checkout here has.
#[must_use]
pub fn stale_pointers(ws: &Workspace, parts: &[Part]) -> Vec<String> {
    let mut texts = vec![rules_excerpt(parts, &ws.map, &ws.rules_text).2];
    for part in parts.iter().filter(|p| p.kind != PartKind::Context) {
        texts.extend(part.place.checks.iter().cloned());
        texts.extend(part.place.start_from.iter().map(|s| s.text().to_string()));
        texts.extend(ws.map.tests_line(&part.place).map(str::to_string));
    }
    texts.extend(notes_for(&ws.map, &kinds_of(parts)));
    missing_paths(&texts, &search_dirs(ws))
}

/// Problems of the map against the rules page.
#[must_use]
pub fn rules_problems(map: &BriefMap, rules: &str) -> Vec<String> {
    let rows: Vec<&str> = split_lines(rules)
        .into_iter()
        .filter(|l| l.starts_with('|'))
        .collect();
    let mut problems = Vec::new();
    for (kind, texts) in &map.rules.rows_of {
        for text in texts {
            let matching = rows.iter().filter(|r| r.contains(text.as_str())).count();
            if matching != 1 {
                problems.push(format!(
                    "{kind}: '{text}' matches {matching} rows of the rules page"
                ));
            }
        }
    }
    let sections = rules_sections(rules);
    let split = sections.iter().find(|(k, _)| *k == map.rules.split_section);
    if !split.is_some_and(|(_, s)| s.contains(&map.rules.split_marker)) {
        problems.push(format!(
            "the split marker '{}' is not in rules section {}",
            map.rules.split_marker, map.rules.split_section
        ));
    }
    for section in map
        .rules
        .general_sections
        .iter()
        .chain(&map.rules.tracking_section)
        .chain(&map.rules.scaffold_section)
    {
        if !sections.iter().any(|(k, _)| k == section) {
            problems.push(format!("the rules page has no section {section}"));
        }
    }
    problems
}

/// Problems of the map on its own: aliases, kinds, checks, phrases.
#[must_use]
pub fn shape_problems(map: &BriefMap) -> Vec<String> {
    let mut problems = Vec::new();
    for (alias, name) in map.aliases.iter() {
        if !map.apps.contains(name) {
            problems.push(format!(
                "alias {alias} names {name}, which is no app of the map"
            ));
        }
    }
    let known_kind = |kind: &Option<String>| {
        kind.as_ref()
            .is_some_and(|k| map.rules.rows_of.contains_key(k) && map.tests.contains_key(k))
    };
    for (name, app) in map.apps.iter() {
        if !known_kind(&app.kind) {
            problems.push(format!("{name}: its kind needs rows_of and tests entries"));
        }
        if app.checks.is_empty() {
            problems.push(format!("{name}: no checks"));
        }
    }
    for (name, repo) in map.upstream_repos() {
        if !known_kind(&repo.kind) || repo.checks.is_empty() || repo.phrases.is_empty() {
            problems.push(format!(
                "{name}: a framework repo needs a known kind, checks and phrases"
            ));
        }
    }
    let areas = map.workspace.iter().flat_map(|w| w.areas.iter());
    for (folder, area) in areas {
        if area.kind.is_some() && !known_kind(&area.kind) {
            problems.push(format!(
                "{folder}: its kind needs rows_of and tests entries"
            ));
        }
    }
    for note in &map.notes {
        for kind in &note.kinds {
            if !map.rules.rows_of.contains_key(kind) {
                problems.push(format!("a practical note names the unknown kind {kind}"));
            }
        }
    }
    problems
}

/// Problems of the map against the checkouts: worked examples, landmarks, folders, `metaphor done`.
#[must_use]
pub fn checkout_problems(ws: &Workspace) -> Vec<String> {
    let mut problems = Vec::new();
    for (_, app) in ws.map.apps.iter() {
        for line in &app.start_from {
            for path in find_all(EXAMPLE.as_ref(), line.text()) {
                let mut parts = path.splitn(3, '/');
                let (Some(_), Some(app_name), Some(rel)) =
                    (parts.next(), parts.next(), parts.next())
                else {
                    continue;
                };
                let dir = ws
                    .apps
                    .iter()
                    .find(|(n, _)| n == app_name)
                    .map(|(_, d)| d.clone());
                if dir
                    .as_ref()
                    .is_some_and(|d| d.is_dir() && !d.join(rel).is_file())
                {
                    problems.push(format!(
                        "{path}: the worked example is gone; point start_from at its new path"
                    ));
                }
            }
        }
    }
    for (name, repo) in ws.map.upstream_repos() {
        let dir = ws.upstream_dir(name);
        if dir.is_dir() {
            for landmark in repo
                .landmarks
                .iter()
                .filter(|l| !dir.join(l.trim_end_matches('/')).exists())
            {
                problems.push(format!("{name}: landmark {landmark} is gone"));
            }
        }
    }
    for (folder, _) in ws.map.workspace.iter().flat_map(|w| w.areas.iter()) {
        if !ws.root.join(folder).is_dir() && !ws.main.join(folder).is_dir() {
            problems.push(format!("workspace folder {folder} is gone"));
        }
    }
    problems.extend(done_problems(ws));
    problems
}

/// `metaphor done` reads `metaphor.done.json`: the brief and the done check must agree on the apps
/// and on which of them draw screens.
fn done_problems(ws: &Workspace) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(ws.root.join(crate::done_check::MAP_FILE)) else {
        return Vec::new();
    };
    let Ok(done) = serde_json::from_str::<serde_json::Value>(&text) else {
        return vec![format!("{} is not JSON", crate::done_check::MAP_FILE)];
    };
    let mut problems = Vec::new();
    let repos = done.get("repos").and_then(|r| r.as_object());
    for name in ws.map.apps.keys() {
        if !repos.is_some_and(|r| r.contains_key(name)) {
            problems.push(format!(
                "{name}: no entry in {}",
                crate::done_check::MAP_FILE
            ));
        }
    }
    let screens: BTreeSet<&str> = done
        .get("screen_apps")
        .and_then(|s| s.as_array())
        .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();
    let ui: BTreeSet<&str> = ws
        .map
        .apps
        .iter()
        .filter(|(_, a)| a.ui)
        .map(|(n, _)| n)
        .collect();
    if screens != ui {
        problems.push(format!(
            "the apps that draw screens differ: map {ui:?}, {} {screens:?}",
            crate::done_check::MAP_FILE
        ));
    }
    problems
}

/// Problems of the hook files the parser reads: a folded field, a machine a test loads that the
/// parser does not see.
#[must_use]
pub fn hook_problems(dir: &Path) -> Vec<String> {
    let hooks = dir.join("schema").join("hooks");
    let Ok(entries) = std::fs::read_dir(&hooks) else {
        return Vec::new();
    };
    let mut problems = Vec::new();
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".hook.yaml"))
        .collect();
    names.sort();
    for name in &names {
        let text = std::fs::read_to_string(hooks.join(name)).unwrap_or_default();
        for (number, line) in split_lines(&text).into_iter().enumerate() {
            if FOLDED
                .as_ref()
                .is_some_and(|re| re.is_match(line).unwrap_or(false))
            {
                problems.push(format!(
                    "{name}:{} spans lines; the brief reads one line per field",
                    number + 1
                ));
            }
        }
    }
    let declared: BTreeSet<(String, String)> = load_machines(dir)
        .into_iter()
        .map(|m| (m.hook_file, m.entity))
        .collect();
    let files = files_under(dir, &[]);
    let Some(loaded_re) = LOADED.as_ref() else {
        return problems;
    };
    for (path, text) in rust_test_sources(dir, &files) {
        for caps in loaded_re.captures_iter(&text).filter_map(Result::ok) {
            let pair = (
                caps.get(1).map_or("", |m| m.as_str()).to_string(),
                caps.get(2).map_or("", |m| m.as_str()).to_string(),
            );
            if !declared.contains(&pair) {
                problems.push(format!(
                    "{path} loads {} {}, which the parser does not see",
                    pair.0, pair.1
                ));
            }
        }
    }
    problems
}

/// Run every check and print the result; 0 when the map holds, 1 when it does not.
#[must_use]
pub fn report(ws: &Workspace) -> i32 {
    let mut problems = rules_problems(&ws.map, &ws.rules_text);
    problems.extend(shape_problems(&ws.map));
    problems.extend(checkout_problems(ws));
    for (_, dir) in &ws.apps {
        problems.extend(hook_problems(dir));
    }
    let stale = missing_paths(std::slice::from_ref(&ws.rules_text), &search_dirs(ws));
    problems.extend(stale.iter().map(|p| {
        format!(
            "{}: names {p}, which no checkout here has",
            ws.map.rules.file()
        )
    }));
    if problems.is_empty() {
        println!("brief: the map holds ({} apps)", ws.map.apps.0.len());
        return 0;
    }
    for problem in &problems {
        eprintln!("brief: {problem}");
    }
    1
}

#[cfg(test)]
#[path = "brief_check_tests.rs"]
mod tests;
