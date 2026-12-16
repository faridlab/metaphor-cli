//! `metaphor rust mutants`: the two halves of a service's mutation run that are not cargo-mutants
//! itself. `files` lists what to mutate: the hand-written, non-test files of the pure folders (a
//! generated file changes only by regenerating, so mutating it tests the generator, not the
//! service). `report` turns cargo-mutants' `outcomes.json` into a Markdown list of the survivors.

use regex::Regex;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use walkdir::WalkDir;

/// Test-only files: never mutated.
const TEST_FILES: [&str; 3] = ["_tests.rs", "/tests.rs", "test_support.rs"];
/// A generated file names its generator in its first lines.
const BANNER_LINES: usize = 15;

/// The `user_owned:` list of a `metaphor.codegen.yaml`, read line by line: one glob per `- ` item,
/// quoted or not, with an optional trailing comment. The list ends at the next top-level key.
///
/// # Errors
/// Only if a built-in pattern fails to compile.
pub fn user_owned_globs(text: &str) -> Result<Vec<String>, regex::Error> {
    let key = Regex::new(r"^[A-Za-z_]+:")?;
    let item = Regex::new(r#"^\s*-\s*["']?([^"'#]+?)["']?\s*(#.*)?$"#)?;
    let mut globs = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        if key.is_match(line) {
            inside = line.starts_with("user_owned:");
            continue;
        }
        if inside {
            if let Some(found) = item.captures(line) {
                globs.push(found[1].to_string());
            }
        }
    }
    Ok(globs)
}

/// A glob as an anchored pattern, the way the generator matches `user_owned`: `*` and `**` both
/// cross `/`, `**/` may match nothing, `?` is one character and `[..]` a character class.
#[must_use]
pub fn glob_pattern(glob: &str) -> String {
    let chars: Vec<char> = glob.chars().collect();
    let mut out = String::from("^");
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        let rest: String = chars[i..].iter().take(3).collect();
        if rest == "**/" {
            out.push_str("(?:.*/)?");
            i += 3;
        } else if rest.starts_with("**") {
            out.push_str(".*");
            i += 2;
        } else if c == '*' {
            out.push_str(".*");
            i += 1;
        } else if c == '?' {
            out.push('.');
            i += 1;
        } else if c == '[' {
            if let Some(close) = chars[i..].iter().position(|&x| x == ']') {
                out.extend(&chars[i..=i + close]);
                i += close + 1;
            } else {
                out.push_str(&regex::escape("["));
                i += 1;
            }
        } else {
            out.push_str(&regex::escape(&c.to_string()));
            i += 1;
        }
    }
    out.push('$');
    out
}

fn has_banner(path: &Path, banner: &Regex) -> Result<bool, String> {
    let file = fs::File::open(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let mut reader = BufReader::new(file);
    let mut buf = Vec::new();
    for _ in 0..BANNER_LINES {
        buf.clear();
        let read = reader
            .read_until(b'\n', &mut buf)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        if read == 0 {
            break;
        }
        if banner.is_match(&String::from_utf8_lossy(&buf)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The hand-written, non-test `.rs` files under the folders, relative to the root and sorted.
///
/// # Errors
/// A message when `metaphor.codegen.yaml` or a source file cannot be read, a `user_owned` glob is
/// not a valid pattern, or no file is found.
pub fn files(root: &Path, folders: &[String]) -> Result<Vec<String>, String> {
    let manifest = root.join("metaphor.codegen.yaml");
    let text = fs::read_to_string(&manifest)
        .map_err(|e| format!("cannot read {}: {e}", manifest.display()))?;
    let owned = user_owned_globs(&text)
        .map_err(|e| e.to_string())?
        .iter()
        .map(|g| Regex::new(&glob_pattern(g)).map_err(|e| format!("user_owned glob {g}: {e}")))
        .collect::<Result<Vec<_>, _>>()?;
    let banner = Regex::new(r"(?i)(generated|auto-generated)\s+by\s+(metaphor|backbone)-schema")
        .map_err(|e| e.to_string())?;
    let mut found = Vec::new();
    for folder in folders {
        for entry in WalkDir::new(root.join(folder))
            .into_iter()
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(relative) = entry.path().strip_prefix(root) else {
                continue;
            };
            let path = relative.to_string_lossy().replace('\\', "/");
            if entry.path().extension().is_none_or(|e| e != "rs")
                || TEST_FILES.iter().any(|t| path.ends_with(t))
            {
                continue;
            }
            if has_banner(entry.path(), &banner)? || !owned.iter().any(|r| r.is_match(&path)) {
                continue;
            }
            found.push(path);
        }
    }
    if found.is_empty() {
        return Err("no hand-written files found; check the folders".to_string());
    }
    found.sort();
    Ok(found)
}

/// What the report shows besides the outcomes.
pub struct ReportOptions<'a> {
    pub title: &'a str,
    pub elapsed: &'a str,
    pub top: usize,
}

fn field<'a>(value: &'a Value, key: &str) -> Result<&'a Value, String> {
    value
        .get(key)
        .ok_or_else(|| format!("outcomes.json: an entry has no `{key}`"))
}

fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    field(value, key)?
        .as_str()
        .ok_or_else(|| format!("outcomes.json: `{key}` is not a string"))
}

/// The Markdown report of a cargo-mutants run: the totals, the files with the most survivors, and
/// every survivor by file with its line and mutation.
///
/// # Errors
/// A message when the outcomes do not have the shape cargo-mutants writes.
pub fn report(outcomes: &Value, options: &ReportOptions) -> Result<String, String> {
    let list = field(outcomes, "outcomes")?
        .as_array()
        .ok_or("outcomes.json: `outcomes` is not a list")?;
    let mut counts: BTreeMap<&str, u64> = BTreeMap::new();
    let mut per_file: BTreeMap<&str, u64> = BTreeMap::new();
    let mut missed: BTreeMap<&str, Vec<(i64, &str)>> = BTreeMap::new();
    for outcome in list {
        let scenario = field(outcome, "scenario")?;
        if scenario.as_str() == Some("Baseline") {
            continue;
        }
        let mutant = field(scenario, "Mutant")?;
        let summary = text(outcome, "summary")?;
        *counts.entry(summary).or_default() += 1;
        let path = text(mutant, "file")?;
        *per_file.entry(path).or_default() += 1;
        if summary == "MissedMutant" {
            let line = field(field(field(mutant, "span")?, "start")?, "line")?
                .as_i64()
                .ok_or("outcomes.json: a span line is not a number")?;
            missed
                .entry(path)
                .or_default()
                .push((line, text(mutant, "name")?));
        }
    }
    let count = |kind: &str| counts.get(kind).copied().unwrap_or(0);
    let total: u64 = counts.values().sum();
    let (caught, missed_n) = (count("CaughtMutant"), count("MissedMutant"));
    let (timeout, unviable) = (count("Timeout"), count("Unviable"));
    let tested = caught + missed_n + timeout;
    let score = if tested == 0 {
        "n/a".to_string()
    } else {
        let share = 100.0 * f64::from(u32::try_from(caught).unwrap_or(u32::MAX))
            / f64::from(u32::try_from(tested).unwrap_or(u32::MAX));
        format!("{share:.1}%")
    };
    let mut out = vec![
        format!("# {}", options.title),
        String::new(),
        "| Total mutants | Caught | Missed | Timeouts | Unviable | Caught share of tested |"
            .to_string(),
        "|---|---|---|---|---|---|".to_string(),
        format!("| {total} | {caught} | {missed_n} | {timeout} | {unviable} | {score} |"),
    ];
    if !options.elapsed.is_empty() {
        out.extend([String::new(), format!("Run time: {}.", options.elapsed)]);
    }
    out.extend([
        String::new(),
        format!("## The {} files with the most survivors", options.top),
        String::new(),
        "| Survivors | Mutants | File |".to_string(),
        "|---|---|---|".to_string(),
    ]);
    let mut ranked: Vec<(&str, Vec<(i64, &str)>)> = missed.into_iter().collect();
    ranked.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(b.0)));
    for (path, items) in ranked.iter().take(options.top) {
        let mutants = per_file.get(path).copied().unwrap_or(0);
        out.push(format!("| {} | {mutants} | `{path}` |", items.len()));
    }
    out.extend([
        String::new(),
        "## Survivors by file".to_string(),
        String::new(),
    ]);
    for (path, items) in &mut ranked {
        out.push(format!("### `{path}` ({})", items.len()));
        out.push(String::new());
        items.sort_unstable();
        for (line, name) in items.iter() {
            out.push(format!("- line {line}: {name}"));
        }
        out.push(String::new());
    }
    Ok(format!("{}\n", out.join("\n").trim_end()))
}

#[cfg(test)]
#[path = "mutants_tests.rs"]
mod tests;
