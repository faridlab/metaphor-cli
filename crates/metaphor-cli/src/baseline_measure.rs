//! What a ratchet file measures, and which measures rose.
//!
//! Every guarded file is read into named measures: a count (higher is worse), a set of entries (an
//! entry not seen before is worse) or a level (a looser one is worse). `rises` compares a branch's
//! measures with the base's and the merge base's: a value counts as a rise only when it is worse
//! than both, so a branch that is only behind the base is not blamed.

use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// How a guarded file is written, and so how it is read.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Format {
    /// `<folder>\t<kind>\t<count>` rows and `<total>=<count>` lines (the Rust gate's ratchets).
    Rows,
    /// Flat YAML: `key: <int>`, `key: []`, or `key:` followed by `- entry` lines.
    Lists,
    /// cargo-deny's `deny.toml`: its exception lists and policy levels.
    Deny,
    /// The `[lints]` levels of a `Cargo.toml`.
    CargoLints,
}

/// One named measure of a file.
#[derive(Clone, Debug, PartialEq)]
pub enum Measure {
    Count(i64),
    Set(BTreeSet<String>),
    /// A rank (higher is looser) and the setting as written, for the message.
    Level(f64, String),
}

pub type Measures = BTreeMap<String, Measure>;

/// The totals of the Rust gate's file that are sums of rows already compared row by row.
const ROW_SUMS: [&str; 5] = [
    "fmt_files",
    "clippy_warnings",
    "clippy_pedantic",
    "unwrap_expect",
    "allow_without_reason",
];

/// Read a file in its format; the error says which line or key could not be read.
///
/// # Errors
/// A line, value or TOML document the format cannot read.
pub fn measure(format: Format, text: &str) -> Result<Measures, String> {
    match format {
        Format::Rows => rows(text),
        Format::Lists => Ok(lists(text)),
        Format::Deny => deny(&toml_of(text)?),
        Format::CargoLints => cargo_lints(&toml_of(text)?),
    }
}

/// What a measure missing from one side reads as. A lint removed from `Cargo.toml` falls back to
/// the compiler's default, read as warn: removing `forbid` or `deny` loosens it.
fn missing_level(format: Format) -> (f64, &'static str) {
    if format == Format::CargoLints {
        (2.0, "unset")
    } else {
        (-1e9, "unset")
    }
}

/// The rises of `head` over `main` that `merge_base` (the base when absent) does not explain, one
/// readable line each, in name order.
#[must_use]
pub fn rises(
    path: &str,
    format: Format,
    head: &Measures,
    main: &Measures,
    merge_base: Option<&Measures>,
) -> Vec<String> {
    let base = merge_base.unwrap_or(main);
    let names: BTreeSet<&String> = head.keys().chain(main.keys()).collect();
    let mut found = Vec::new();
    for name in names {
        let Some(kind) = head.get(name).or_else(|| main.get(name)) else {
            continue;
        };
        match kind {
            Measure::Count(_) => {
                let [h, m, b] = [head, main, base].map(|side| match side.get(name) {
                    Some(Measure::Count(n)) => *n,
                    _ => 0,
                });
                if h > m && h > b {
                    found.push(format!("{path} {name}: {h} (origin/main {m})"));
                }
            }
            Measure::Set(_) => {
                let empty = BTreeSet::new();
                let [h, m, b] = [head, main, base].map(|side| match side.get(name) {
                    Some(Measure::Set(items)) => items,
                    _ => &empty,
                });
                let new: Vec<&String> = h
                    .iter()
                    .filter(|e| !m.contains(*e) && !b.contains(*e))
                    .collect();
                if !new.is_empty() {
                    let mut shown = new
                        .iter()
                        .take(8)
                        .map(|e| e.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    if new.len() > 8 {
                        shown.push_str(" ...");
                    }
                    found.push(format!(
                        "{path} {name}: {} entries (origin/main {}), new: {shown}",
                        h.len(),
                        m.len()
                    ));
                }
            }
            Measure::Level(..) => {
                let (rank, label) = missing_level(format);
                let [h, m, b] = [head, main, base].map(|side| match side.get(name) {
                    Some(Measure::Level(r, l)) => (*r, l.clone()),
                    _ => (rank, label.to_string()),
                });
                if h.0 > m.0 && h.0 > b.0 {
                    found.push(format!(
                        "{path} {name}: {} (origin/main {}), a looser setting",
                        h.1, m.1
                    ));
                }
            }
        }
    }
    found
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_digit())
}

/// A line as Python's `repr` shows it, so a message names the line exactly as written.
#[must_use]
pub fn py_repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.extend(format!("\\x{:02x}", c as u32).chars());
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

fn rows(text: &str) -> Result<Measures, String> {
    let mut out = Measures::new();
    for line in text.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        if !line.contains('\t') {
            if let Some((name, value)) = line.split_once('=') {
                let name = name.trim();
                if name == "options" || ROW_SUMS.contains(&name) {
                    continue;
                }
                let count = parse_count(value.trim())
                    .ok_or_else(|| format!("unreadable total {}", py_repr(line)))?;
                out.insert(format!("total {name}"), Measure::Count(count));
                continue;
            }
        }
        let parts: Vec<&str> = line.split('\t').collect();
        let count = match parts.as_slice() {
            [_, _, count] => parse_count(count.trim()),
            _ => None,
        }
        .ok_or_else(|| format!("unreadable row {}", py_repr(line)))?;
        out.insert(format!("{} {}", parts[0], parts[1]), Measure::Count(count));
    }
    Ok(out)
}

fn parse_count(text: &str) -> Option<i64> {
    if is_digits(text) {
        text.parse().ok()
    } else {
        None
    }
}

fn lists(text: &str) -> Measures {
    let mut out = Measures::new();
    let mut current: Option<String> = None;
    for raw in text.lines() {
        if raw.trim_start().starts_with('#') {
            continue;
        }
        let line = raw
            .split_once(" #")
            .map_or(raw, |(kept, _)| kept)
            .trim_end();
        if line.trim().is_empty() {
            continue;
        }
        if let Some((key, value)) = key_line(line) {
            current = None;
            let value = value.trim();
            let signed = value.strip_prefix('-').unwrap_or(value);
            if is_digits(signed) {
                if let Ok(n) = value.parse() {
                    out.insert(key.to_string(), Measure::Count(n));
                }
            } else if value == "[]" {
                out.insert(key.to_string(), Measure::Set(BTreeSet::new()));
            } else if value.is_empty() {
                out.insert(key.to_string(), Measure::Set(BTreeSet::new()));
                current = Some(key.to_string());
            }
            continue;
        }
        let item = line.trim_start().strip_prefix('-').map(str::trim_start);
        if let (Some(item), Some(key)) = (item.filter(|i| !i.is_empty()), &current) {
            let item = item
                .trim()
                .trim_matches(|c| c == '\'' || c == '"')
                .to_string();
            if let Some(Measure::Set(items)) = out.get_mut(key) {
                items.insert(item);
            }
        }
    }
    out
}

/// `key: value` at the start of a line, the key a word that may hold `-`.
fn key_line(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once(':')?;
    let mut chars = key.chars();
    let first = chars.next()?;
    let word = (first.is_alphabetic() || first == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_' || c == '-');
    word.then_some((key, value))
}

fn toml_of(text: &str) -> Result<toml::Table, String> {
    text.parse::<toml::Table>().map_err(|e| {
        let message = e.message().trim().replace('\n', "; ");
        match e.span() {
            Some(span) => {
                let before = &text[..span.start.min(text.len())];
                let line = before.matches('\n').count() + 1;
                let column = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
                format!("{message} (at line {line}, column {column})")
            }
            None => message,
        }
    })
}

/// A TOML value as the message shows it: a string bare, a float always with a decimal point.
fn shown(value: &toml::Value) -> String {
    match value {
        toml::Value::String(s) => s.clone(),
        toml::Value::Float(f) if f.is_finite() && f.fract() == 0.0 => format!("{f:.1}"),
        other => other.to_string(),
    }
}

fn table<'a>(root: &'a toml::Table, key: &str) -> Result<Option<&'a toml::Table>, String> {
    match root.get(key) {
        None => Ok(None),
        Some(toml::Value::Table(t)) => Ok(Some(t)),
        Some(_) => Err(format!("`{key}` is not a table")),
    }
}

fn array<'a>(section: Option<&'a toml::Table>, key: &str) -> Result<&'a [toml::Value], String> {
    match section.and_then(|s| s.get(key)) {
        None => Ok(&[]),
        Some(toml::Value::Array(items)) => Ok(items),
        Some(_) => Err(format!("`{key}` is not a list")),
    }
}

/// A list entry's name: the string itself, else the first of `keys` the table holds.
fn entry_name(entry: &toml::Value, keys: &[&str]) -> String {
    match entry {
        toml::Value::String(s) => s.clone(),
        toml::Value::Table(t) => keys
            .iter()
            .find_map(|k| t.get(*k))
            .map_or_else(|| entry.to_string(), shown),
        other => other.to_string(),
    }
}

const LEVEL: [(&str, f64); 3] = [("deny", 0.0), ("warn", 1.0), ("allow", 2.0)];
const UNMAINTAINED: [(&str, f64); 4] = [
    ("all", 0.0),
    ("workspace", 1.0),
    ("transitive", 2.0),
    ("none", 3.0),
];
const LINT_LEVEL: [(&str, f64); 4] = [
    ("forbid", 0.0),
    ("deny", 1.0),
    ("warn", 2.0),
    ("allow", 3.0),
];

type Scale = &'static [(&'static str, f64)];

/// cargo-deny's defaults, so a removed key reads as the level cargo-deny would then use.
const DENY_LEVELS: [(&str, &str, &str, Scale); 7] = [
    ("advisories", "unmaintained", "all", &UNMAINTAINED),
    ("advisories", "yanked", "warn", &LEVEL),
    ("advisories", "unsound", "all", &UNMAINTAINED),
    ("bans", "multiple-versions", "warn", &LEVEL),
    ("bans", "wildcards", "allow", &LEVEL),
    ("sources", "unknown-registry", "warn", &LEVEL),
    ("sources", "unknown-git", "warn", &LEVEL),
];

fn rank(scale: Scale, level: &str) -> f64 {
    let worst = scale.iter().map(|(_, r)| *r).fold(0.0, f64::max);
    scale
        .iter()
        .find(|(name, _)| *name == level)
        .map_or(worst, |(_, r)| *r)
}

fn deny(root: &toml::Table) -> Result<Measures, String> {
    let mut out = Measures::new();
    let lists: [(&str, &str, &[&str]); 6] = [
        ("advisories", "ignore", &["id"]),
        ("licenses", "allow", &[]),
        ("bans", "skip", &["crate", "name"]),
        ("bans", "skip-tree", &["crate", "name"]),
        ("sources", "allow-git", &[]),
        ("sources", "allow-registry", &[]),
    ];
    for (section, key, names) in lists {
        let items = array(table(root, section)?, key)?;
        let set = items.iter().map(|e| entry_name(e, names)).collect();
        out.insert(format!("{section}.{key}"), Measure::Set(set));
    }
    let licenses = table(root, "licenses")?;
    let mut exceptions = BTreeSet::new();
    for entry in array(licenses, "exceptions")? {
        let toml::Value::Table(e) = entry else {
            return Err("an entry of `licenses.exceptions` is not a table".to_string());
        };
        let krate = e
            .get("crate")
            .or_else(|| e.get("name"))
            .map_or_else(|| "None".to_string(), shown);
        if let Some(toml::Value::Array(allowed)) = e.get("allow") {
            exceptions.extend(allowed.iter().map(|lic| format!("{krate}: {}", shown(lic))));
        }
    }
    out.insert("licenses.exceptions".to_string(), Measure::Set(exceptions));
    for (section, key, default, scale) in DENY_LEVELS {
        let level = table(root, section)?
            .and_then(|s| s.get(key))
            .map_or_else(|| default.to_string(), shown);
        out.insert(
            format!("{section}.{key}"),
            Measure::Level(rank(scale, &level), level),
        );
    }
    let threshold = licenses.and_then(|s| s.get("confidence-threshold"));
    let (value, label) = match threshold {
        None => (0.8, "0.8".to_string()),
        Some(toml::Value::Float(f)) => (*f, shown(&toml::Value::Float(*f))),
        Some(toml::Value::Integer(i)) => {
            let value =
                i32::try_from(*i).map_err(|_| "`licenses.confidence-threshold` is out of range")?;
            (f64::from(value), i.to_string())
        }
        Some(_) => return Err("`licenses.confidence-threshold` is not a number".to_string()),
    };
    out.insert(
        "licenses.confidence-threshold".to_string(),
        Measure::Level(-value, label),
    );
    Ok(out)
}

fn cargo_lints(root: &toml::Table) -> Result<Measures, String> {
    let mut out = Measures::new();
    let Some(lints) = table(root, "lints")? else {
        return Ok(out);
    };
    for (tool, lints) in lints {
        let toml::Value::Table(lints) = lints else {
            continue;
        };
        for (name, spec) in lints {
            let level = match spec {
                toml::Value::String(s) => s.clone(),
                toml::Value::Table(t) => t.get("level").map_or_else(|| "warn".to_string(), shown),
                _ => {
                    return Err(format!(
                        "`lints.{tool}.{name}` is neither a level nor a table"
                    ))
                }
            };
            out.insert(
                format!("[lints.{tool}] {name}"),
                Measure::Level(rank(&LINT_LEVEL, &level), level),
            );
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "baseline_measure_tests.rs"]
mod tests;
