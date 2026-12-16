//! What the boundary check counts in one hand-written file of a metaphor service.
//!
//! Two baselines, one scan; each counts hits per folder and kind, and a count may only go down.
//!
//! The NS06 boundary (a pure core): code under `src/domain` and `src/application` may not reach the
//! database, HTTP, the process environment or the wall clock itself, and `src/domain` keeps its
//! errors typed. The rule ratchets: `anyhow` in `src/application`, `src/presentation` building
//! adapters, hand-built error bodies, environment reads outside the edge and reads that fall back to
//! a default, failures dropped without a stated reason, and files over 500 lines.
//!
//! Comments and string literals are blanked first, so prose that names a crate does not count;
//! `error_json` keeps the strings (the key it looks for is one) and blanks only the comments.

use crate::inline_tests::{blank_comments, blank_literals};
use regex::Regex;
use std::collections::BTreeMap;

/// The pure folders the NS06 kinds apply to.
pub const FOLDERS: [&str; 2] = ["src/domain", "src/application"];
/// The NS06 kinds, in the order they are reported.
pub const CORE_KINDS: [&str; 6] = ["sqlx", "axum", "reqwest", "std_env", "clock", "anyhow"];
/// The one file allowed to build an error body.
pub const ERROR_HELPER: &str = "src/shared/error_response.rs";
const ENV_READERS: [&str; 2] = ["src/bootstrap", "src/configuration"];
const ENV_READER_FILES: [&str; 1] = ["src/main.rs"];
pub const MAX_LINES: usize = 500;
pub const REASON_MARK: &str = "failure-ignored:";
pub const MIN_REASON: usize = 15;
const TEST_FILES: [&str; 3] = ["_tests.rs", "/tests.rs", "test_support.rs"];

/// One branch of an alternation: a pattern without look-around, and the text that may not come
/// right before a match (the lookbehind the branch stands for).
struct Branch {
    re: Regex,
    refuse_after: fn(&str) -> bool,
}

/// An alternation matched as Python's `re` does (the leftmost match, the first branch on a tie),
/// with the `regex` crate, which has no lookbehind: a backtracking engine runs from every
/// position, which is quadratic on a large file.
pub struct Alt(Vec<Branch>);

/// A branch's pattern and its lookbehind check, as `Alt::new` takes them.
type BranchSpec<'a> = (&'a str, fn(&str) -> bool);

fn never(_: &str) -> bool {
    false
}

/// `(?<![\w:])`: the match may not follow a word character or a colon.
fn after_word_or_colon(before: &str) -> bool {
    before
        .chars()
        .next_back()
        .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == ':')
}

/// `(?<!fn )`.
fn after_fn(before: &str) -> bool {
    before.ends_with("fn ")
}

/// `(?<!::)`.
fn after_path(before: &str) -> bool {
    before.ends_with("::")
}

impl Alt {
    fn new(branches: Vec<BranchSpec>) -> Result<Alt, regex::Error> {
        let compiled = branches
            .into_iter()
            .map(|(p, refuse_after)| Regex::new(p).map(|re| Branch { re, refuse_after }))
            .collect::<Result<_, _>>()?;
        Ok(Alt(compiled))
    }

    /// The leftmost match of one branch at or after `from` that its lookbehind allows.
    fn next_of(branch: &Branch, text: &str, mut from: usize) -> Option<(usize, usize)> {
        while from <= text.len() {
            let m = branch.re.find_at(text, from)?;
            if !(branch.refuse_after)(&text[..m.start()]) {
                return Some((m.start(), m.end()));
            }
            from = m.start() + text[m.start()..].chars().next().map_or(1, char::len_utf8);
        }
        None
    }

    /// Every match, left to right, without overlap.
    #[must_use]
    pub fn find_all(&self, text: &str) -> Vec<(usize, usize)> {
        let mut next: Vec<Option<(usize, usize)>> =
            self.0.iter().map(|b| Self::next_of(b, text, 0)).collect();
        let mut out = Vec::new();
        let mut pos = 0;
        loop {
            for (slot, branch) in next.iter_mut().zip(&self.0) {
                if slot.is_some_and(|(start, _)| start < pos) {
                    *slot = Self::next_of(branch, text, pos);
                }
            }
            let best = next
                .iter()
                .flatten()
                .min_by_key(|(start, _)| *start)
                .copied();
            let Some((start, end)) = best else { break };
            out.push((start, end));
            pos = if end > start {
                end
            } else {
                end + text[end..].chars().next().map_or(1, char::len_utf8)
            };
            if pos > text.len() {
                break;
            }
        }
        out
    }
}

/// The compiled matchers.
pub struct Patterns {
    core: Vec<(&'static str, Alt)>,
    env_read: Alt,
    env_default: Regex,
    panic: Regex,
    infrastructure: Regex,
    repository_new: Regex,
    error_json: Regex,
    error_fn: Regex,
    swallowed: Regex,
    reason: Regex,
}

fn path_of(krate: &str) -> Result<Alt, regex::Error> {
    Alt::new(vec![
        (&format!(r"(?:::)?{krate}\s*::"), after_word_or_colon),
        (&format!(r"\buse\s+{krate}\s*;"), never),
        (&format!(r"\bextern\s+crate\s+{krate}\b"), never),
    ])
}

impl Patterns {
    /// Compile every matcher.
    ///
    /// # Errors
    /// A pattern that does not compile (a bug in this file).
    pub fn new() -> Result<Patterns, regex::Error> {
        Ok(Patterns {
            core: vec![
                ("sqlx", path_of("sqlx")?),
                ("axum", path_of("axum")?),
                ("reqwest", path_of("reqwest")?),
                (
                    "std_env",
                    Alt::new(vec![(
                        r"\bstd\s*::\s*env\b|\buse\s+std\s*::\s*\{[^}]*\benv\b",
                        never,
                    )])?,
                ),
                (
                    "clock",
                    Alt::new(vec![(r"\b(?:Utc|Local|SystemTime)\s*::\s*now\s*\(", never)])?,
                ),
                (
                    "anyhow",
                    Alt::new(vec![
                        (r"(?:::)?anyhow\s*(?:::|!)", after_word_or_colon),
                        (r"\buse\s+anyhow\s*;", never),
                    ])?,
                ),
            ],
            env_read: Alt::new(vec![
                (r"\benv\s*::\s*(?:var|var_os|vars)\s*\(", never),
                (r"\b\w*from_env\s*\(", after_fn),
                (r"\bdotenvy?\b", after_path),
            ])?,
            env_default: Regex::new(
                r"\.\s*(?:unwrap_or|unwrap_or_else|unwrap_or_default|map_or|map_or_else)\s*\(",
            )?,
            panic: Regex::new(r"\bpanic!")?,
            infrastructure: Regex::new(r"\bcrate\s*::\s*infrastructure\b")?,
            repository_new: Regex::new(r"\b[A-Z]\w*Repository\w*\s*::\s*new\s*\(")?,
            error_json: Regex::new(
                r#"\bjson!\s*[({\[]\s*\{\s*"error"\s*:|\br#+"\s*\{\s*"error"\s*:"#,
            )?,
            error_fn: Regex::new(r"\bfn\s+error_response\w*\b")?,
            swallowed: Regex::new(
                r"\.await\s*\.\s*(?:ok|unwrap_or_default)\s*\(\s*\)|\.\s*ok\s*\(\s*\)\s*\?",
            )?,
            reason: Regex::new(r"//+!?\s*failure-ignored:\s*(.*)$")?,
        })
    }
}

/// One hit: the row (the folder, or the file for `lines`), the kind, and the line (or, for
/// `lines`, the file's length).
pub type Hit = (String, &'static str, usize);

/// Whether a file is test-only: a sibling unit test or a `#[cfg(test)]` fixture module.
#[must_use]
pub fn is_test(path: &str) -> bool {
    TEST_FILES.iter().any(|end| path.ends_with(end))
}

/// Whether a row belongs to the NS06 baseline (the rest go to the rules baseline).
#[must_use]
pub fn is_core(folder: &str, kind: &str) -> bool {
    FOLDERS.contains(&folder)
        && CORE_KINDS.contains(&kind)
        && !(kind == "anyhow" && folder != "src/domain")
}

fn starts(re: &Regex, text: &str) -> Vec<usize> {
    re.find_iter(text).map(|m| m.start()).collect()
}

/// The offsets of a text's newlines, to find the line of an offset by search.
struct Lines(Vec<usize>);

impl Lines {
    fn of(text: &str) -> Lines {
        Lines(text.match_indices('\n').map(|(at, _)| at).collect())
    }

    /// The 1-based line of an offset.
    fn at(&self, pos: usize) -> usize {
        self.0.partition_point(|&nl| nl < pos) + 1
    }
}

/// The offset of the first character of the statement holding `pos` (after the previous `;`, `{`
/// or `}`), in literal-blanked code.
fn statement_start(code: &str, pos: usize) -> usize {
    let before = &code[..pos];
    let mut k = before.rfind([';', '{', '}']).map_or(0, |at| at + 1);
    while k < pos {
        match code[k..].chars().next() {
            Some(c) if c.is_whitespace() => k += c.len_utf8(),
            _ => break,
        }
    }
    k
}

impl Patterns {
    /// A `// failure-ignored: <why>` with a long enough reason on lines `first - 1 ..= last`.
    fn has_reason(&self, raw_lines: &[&str], first: usize, last: usize) -> bool {
        (first.saturating_sub(1).max(1)..=last).any(|line| {
            raw_lines
                .get(line - 1)
                .and_then(|text| self.reason.captures(text))
                .and_then(|c| c.get(1))
                .is_some_and(|why| why.as_str().trim().chars().count() >= MIN_REASON)
        })
    }

    /// Offsets of environment reads whose statement falls back to a default.
    fn env_defaults(&self, code: &str) -> Vec<usize> {
        let mut found = Vec::new();
        for (start, end) in self.env_read.find_all(code) {
            if code[start..end].trim().starts_with("dotenv") {
                continue;
            }
            let rest = &code[end..];
            let stop = end + rest.find([';', '{', '}']).unwrap_or(rest.len());
            let span = &code[end..stop];
            let Some(fallback) = self.env_default.find(span) else {
                continue;
            };
            // A fallback that panics is a fail-fast, not a default.
            if !self.panic.is_match(&span[fallback.end()..]) {
                found.push(start);
            }
        }
        found
    }

    /// The hits of one non-test file, and how many dropped failures carry a stated reason.
    #[must_use]
    pub fn file_hits(&self, path: &str, folder: &str, src: &str) -> (Vec<Hit>, usize) {
        let code: String = blank_literals(src).into_iter().collect();
        // Blanking keeps every newline, so the code and the source share their line breaks.
        let lines = Lines::of(&code);
        let mut hits: Vec<Hit> = Vec::new();
        let mut add = |kind: &'static str, starts: Vec<usize>, text: &str| {
            let index = if std::ptr::eq(text, code.as_str()) {
                None
            } else {
                Some(Lines::of(text))
            };
            for at in starts {
                let line = index.as_ref().map_or_else(|| lines.at(at), |i| i.at(at));
                hits.push((folder.to_string(), kind, line));
            }
        };
        let alt = |m: &Alt, text: &str| {
            m.find_all(text)
                .into_iter()
                .map(|(s, _)| s)
                .collect::<Vec<_>>()
        };
        let in_src = folder.starts_with("src");
        if FOLDERS.contains(&folder) {
            for (kind, re) in &self.core {
                if *kind == "anyhow" && folder != "src/domain" {
                    continue;
                }
                add(kind, alt(re, &code), &code);
            }
        }
        if folder == "src/application" {
            add("anyhow", alt(&self.core[5].1, &code), &code);
        }
        if folder == "src/presentation" {
            add("infrastructure", starts(&self.infrastructure, &code), &code);
            add("repository_new", starts(&self.repository_new, &code), &code);
        }
        if in_src && path != ERROR_HELPER {
            let with_strings: String = blank_comments(src).into_iter().collect();
            add(
                "error_json",
                starts(&self.error_json, &with_strings),
                &with_strings,
            );
            add("error_fn", starts(&self.error_fn, &code), &code);
        }
        if in_src && !ENV_READERS.contains(&folder) && !ENV_READER_FILES.contains(&path) {
            add("env_read", alt(&self.env_read, &code), &code);
        }
        if in_src {
            for at in self.env_defaults(&code) {
                hits.push((folder.to_string(), "env_default", lines.at(at)));
            }
        }
        let mut escaped = 0;
        if in_src {
            let raw_lines: Vec<&str> = src.split('\n').collect();
            for m in self.swallowed.find_iter(&code) {
                let first = lines.at(statement_start(&code, m.start()));
                let last = lines.at(m.end());
                if self.has_reason(&raw_lines, first, last) {
                    escaped += 1;
                } else {
                    hits.push((folder.to_string(), "swallowed", lines.at(m.start())));
                }
            }
        }
        if in_src || path == "build.rs" {
            let newlines = src.matches('\n').count();
            let lines = newlines + usize::from(!src.is_empty() && !src.ends_with('\n'));
            if lines > MAX_LINES {
                hits.push((path.to_string(), "lines", lines));
            }
        }
        (hits, escaped)
    }
}

/// Counts per (row, kind).
pub type Counts = BTreeMap<(String, String), usize>;

/// Read a baseline: `row<TAB>kind<TAB>count` lines, `#` comments.
///
/// # Errors
/// A line that is not three tab-separated fields ending in a number.
pub fn load(text: &str) -> Result<Counts, String> {
    let mut out = Counts::new();
    for line in text.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        let [row, kind, count] = fields.as_slice() else {
            return Err(format!("not `row<TAB>kind<TAB>count`: {line}"));
        };
        let count = count
            .trim()
            .parse()
            .map_err(|_| format!("not a count: {line}"))?;
        out.insert(((*row).to_string(), (*kind).to_string()), count);
    }
    Ok(out)
}

/// A baseline file: the header, then one row per non-zero count, sorted.
#[must_use]
pub fn render(counts: &Counts, head: &str) -> String {
    let mut out = head.to_string();
    for ((row, kind), n) in counts {
        if *n > 0 {
            out.extend(format!("{row}\t{kind}\t{n}\n").chars());
        }
    }
    out
}

/// The counts per folder and kind, files over the limit counted as one sum, for the summary line.
#[must_use]
pub fn total(counts: &Counts) -> String {
    let mut sums: BTreeMap<(String, String), usize> = BTreeMap::new();
    for ((row, kind), n) in counts {
        if kind == "lines" {
            *sums
                .entry((format!("files over {MAX_LINES} lines"), String::new()))
                .or_default() += 1;
        } else {
            *sums.entry((row.clone(), kind.clone())).or_default() += n;
        }
    }
    if sums.is_empty() {
        return "none".to_string();
    }
    sums.iter()
        .map(|((row, kind), n)| format!("{row} {kind} {n}").replace("  ", " "))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
#[path = "boundary_tests.rs"]
mod tests;
