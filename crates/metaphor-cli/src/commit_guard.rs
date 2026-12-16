//! Planning shorthand and AI attribution in commit messages and code comments.
//!
//! The pure half of `metaphor commit-guard`: every function here takes text and returns
//! findings, so the tests need no git. `cmd_commit_guard` reads git and prints.
//!
//! A commit message or comment must make sense to a reader a year from now, without the
//! conversation it was written in (rust-rules NS08). Wave and pass labels, plan phase names,
//! spec ids standing alone, test-matrix scores and council references do not; an AI
//! attribution line or `Co-Authored-By` trailer is not wanted either. A comment can opt out
//! with `commit-guard:allow` plus a reason (a compiler pass, a protocol phase); a commit
//! message cannot.

use fancy_regex::Regex;

/// The marker that lets one comment line through, for the rare comment that really means a
/// compiler pass or a protocol phase.
pub const ALLOW_MARKER: &str = "commit-guard:allow";

/// The page every fix points at unless the caller names another (`--see`).
pub const DEFAULT_SEE: &str = "https://github.com/faridlab/metaphora/blob/main/docs/handbook/rust-rules.md#ns08-comments-and-naming";

/// One finding: where it is, which rule fired, and the text that matched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub place: String,
    pub rule: &'static str,
    pub matched: String,
}

/// A spec or test id: one or two capitals, a hyphen, up to three digits (H-7, QM-3). The curve
/// and phone standards of the same shape are listed out.
const SPEC_ID: &str = r"(?<![\w-])(?!(?:P-(?:256|384|521)|E-164)\b)[A-Z]{1,2}-\d{1,3}(?![\w-])";

/// The rules in the order they are checked and reported. Each pattern runs on one line of
/// text; they were tuned against the last 300 commit messages of every Reelay repo, so the
/// rules that fire on plain prose were narrowed to the shapes below.
const RULE_PATTERNS: &[(&str, &str)] = &[
    (
        "attribution",
        r"(?i)generated with\s+\[?claude|\x{1F916}|^\s*claude-session\s*:|claude\.ai/code/session|noreply@anthropic\.com",
    ),
    (
        "wave-or-pass-label",
        // A pass label is one digit: "pass 2". Prose such as "the service passes 24" and a
        // verdict such as "PASS 30 of 30" are not labels.
        r"(?i)\bw\d+\s*[-/]?\s*p\d+\b|\bwave[\s-]*\d+\b|\b(?-i:[Pp]ass)[\s-]?[1-9]\b(?![\d.]|\s*(?:of|/)\s*\d)",
    ),
    ("phase-name", r"(?i)\bphase[\s-]*\d+\b"),
    ("council", r"(?i)\bcouncils?\b"),
    ("spec-id", SPEC_ID),
    (
        "matrix-count",
        r"(?i)(?<![\w/.:-])(\d{2,})/\1(?![\w/.-])|(?<![\w/.:-])\d+/\d+\s+(?:green|passing|passed|matrix|cells|scenarios)\b",
    ),
    (
        "plan-item-number",
        r"(?i)\b(?:plan\s+)?(?:item|task|step)\s+\d+\.\d+\b|\bplan\s+\d+\.\d+\b",
    ),
];

/// What to change, per rule. Every reportable rule has an entry; `fix_for` is total.
const FIXES: &[(&str, &str)] = &[
    (
        "attribution",
        "delete the AI attribution (a `Generated with ...` line, the robot emoji, a `Claude-Session:` trailer or a claude.ai/code link) from the message or comment; this workspace keeps none",
    ),
    (
        "co-authored-by",
        "delete the `Co-Authored-By:` line from the commit message or comment; commits here carry no attribution trailer",
    ),
    (
        "wave-or-pass-label",
        "replace the wave or pass label (`W2 P3`, `wave 4`, `pass 2`) with what the change does and why; a comment that really means a compiler pass may keep it with `commit-guard:allow <reason>`",
    ),
    (
        "phase-name",
        "replace the plan phase name (`phase 2`) with what the change does and why, in words a reader understands without the plan; a comment that means a protocol phase may say `commit-guard:allow <reason>`",
    ),
    (
        "council",
        "drop the council reference and write the finding itself: what was wrong and what the change does about it",
    ),
    (
        "spec-id",
        "say in words what the rule or test is; in a comment an id may follow a plain sentence as a pointer (`// A paid order cannot be paid twice (rule R13).`), in a commit message it never stands",
    ),
    (
        "matrix-count",
        "drop the score (`44/44`, `12/12 green`) and say what was checked and what it proved",
    ),
    (
        "plan-item-number",
        "drop the plan item number (`plan item 3.2`, a subject that opens `3.2:`) and name the change itself",
    ),
];

const SOURCE_EXTENSIONS: &[&str] = &[
    "rs",
    "ts",
    "tsx",
    "js",
    "jsx",
    "mjs",
    "cjs",
    "py",
    "sh",
    "bash",
    "zsh",
    "sql",
    "css",
    "scss",
    "html",
    "yaml",
    "yml",
    "toml",
    "kt",
    "kts",
    "gradle",
    "swift",
    "java",
    "go",
    "rb",
    "lua",
    "dockerfile",
];
const HASH_COMMENT_EXTENSIONS: &[&str] = &[
    "py",
    "sh",
    "bash",
    "zsh",
    "yaml",
    "yml",
    "toml",
    "rb",
    "dockerfile",
];
const SLASH_COMMENT_EXTENSIONS: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "css", "scss", "kt", "kts", "gradle", "swift",
    "java", "go", "sql",
];
const DASH_COMMENT_EXTENSIONS: &[&str] = &["sql", "lua"];

/// Never scanned: generated output, lock files, planning documents (which may keep plan
/// vocabulary), and the checker with its own tests.
const SKIPPED_PATH: &str = r"(^|/)(generated|node_modules|dist|target|docs|artifacts|design)/|(^|/)commit-guard[^/]*$|\.lock$|-lock\.yaml$|\.min\.|\.snap$|\.manifest$";

fn compiled(pattern: &str) -> Result<Regex, Box<fancy_regex::Error>> {
    Regex::new(pattern).map_err(Box::new)
}

/// The compiled patterns, built once per run.
pub struct Rules {
    patterns: Vec<(&'static str, Regex)>,
    spec_id: Regex,
    words: Regex,
    co_author: Regex,
    co_author_in_comment: Regex,
    subject_item_number: Regex,
    merge_subject: Regex,
    scissors: Regex,
    skipped_path: Regex,
    slash_trailing: Regex,
    hash_trailing: Regex,
    hunk: Regex,
}

impl Rules {
    /// Compile every pattern.
    ///
    /// # Errors
    /// A pattern that does not compile, which is a bug in this file.
    pub fn compile() -> Result<Self, Box<fancy_regex::Error>> {
        let patterns = RULE_PATTERNS
            .iter()
            .map(|(name, pattern)| compiled(pattern).map(|regex| (*name, regex)))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            patterns,
            spec_id: compiled(SPEC_ID)?,
            words: compiled(r"[A-Za-z]{2,}")?,
            co_author: compiled(r"(?i)^\s*co-authored-by\s*:")?,
            co_author_in_comment: compiled(r"(?i)co-authored-by\s*:")?,
            subject_item_number: compiled(r"^\s*\d+\.\d+\s*[:–-]")?,
            merge_subject: compiled(
                r"^Merge (?:pull request|branch|remote-tracking branch|tag|commit)\b",
            )?,
            scissors: compiled(r"^# -+ >8 -+$")?,
            skipped_path: compiled(SKIPPED_PATH)?,
            slash_trailing: compiled(r"\s(//|/\*)\s?(.*)$")?,
            hash_trailing: compiled(r"\s#\s(.*)$")?,
            hunk: compiled(r"^@@ -\d+(?:,\d+)? \+(\d+)")?,
        })
    }
}

/// The first match of a pattern on one line. The engine gives up only past its backtrack
/// limit, which a single line does not reach; a line it cannot judge is let through, as
/// every other failure of the guard is.
fn first<'t>(regex: &Regex, text: &'t str) -> Option<fancy_regex::Match<'t>> {
    regex.find(text).ok().flatten()
}

fn is_match(regex: &Regex, text: &str) -> bool {
    regex.is_match(text).unwrap_or(false)
}

/// True when a comment's id is a pointer after a plain sentence, not a bare label: the line
/// holds a word besides its ids, or lists several ids.
#[must_use]
pub fn is_pointer_not_label(rules: &Rules, comment: &str) -> bool {
    let ids = rules.spec_id.find_iter(comment).flatten().count();
    let rest = rules.spec_id.replace_all(comment, " ");
    ids > 1 || is_match(&rules.words, &rest)
}

/// The rules that fire on one line, with the text each matched, in report order.
#[must_use]
pub fn scan_text(
    rules: &Rules,
    text: &str,
    comment: bool,
    subject: bool,
) -> Vec<(&'static str, String)> {
    let mut hits = Vec::new();
    let co_author = if comment {
        &rules.co_author_in_comment
    } else {
        &rules.co_author
    };
    if let Some(found) = first(co_author, text) {
        hits.push(("co-authored-by", found.as_str().trim().to_string()));
    }
    for (name, regex) in &rules.patterns {
        let Some(found) = first(regex, text) else {
            continue;
        };
        if *name == "spec-id" && comment && is_pointer_not_label(rules, text) {
            continue;
        }
        hits.push((*name, found.as_str().trim().to_string()));
    }
    if subject {
        if let Some(found) = first(&rules.subject_item_number, text) {
            hits.push(("plan-item-number", found.as_str().trim().to_string()));
        }
    }
    hits
}

/// The lines of a text as Python's `str.splitlines` cuts them, so a message reads the same
/// whichever tool checks it.
#[must_use]
pub fn split_lines(text: &str) -> Vec<&str> {
    let breaks = [
        '\n', '\r', '\u{0b}', '\u{0c}', '\u{1c}', '\u{1d}', '\u{1e}', '\u{85}', '\u{2028}',
        '\u{2029}',
    ];
    let mut lines = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((index, ch)) = chars.next() {
        if !breaks.contains(&ch) {
            continue;
        }
        lines.push(&text[start..index]);
        let mut end = index + ch.len_utf8();
        if ch == '\r' {
            if let Some((next, '\n')) = chars.peek().copied() {
                chars.next();
                end = next + 1;
            }
        }
        start = end;
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
}

/// Findings for one commit message, placed as `line N`. Lines starting with `#` and
/// everything below git's scissors line are git's own, and so is a merge subject.
#[must_use]
pub fn check_message(rules: &Rules, message: &str) -> Vec<Finding> {
    let lines = split_lines(message);
    let first_content = lines.iter().position(|line| !line.starts_with('#'));
    let merge = first_content.is_some_and(|i| is_match(&rules.merge_subject, lines[i]));
    let mut findings = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if is_match(&rules.scissors, line) {
            break;
        }
        if line.starts_with('#') {
            continue;
        }
        let subject = first_content == Some(index);
        if merge && subject {
            continue; // git's own subject carries branch names such as feat/w3-cart
        }
        for (rule, matched) in scan_text(rules, line, false, subject) {
            findings.push(Finding {
                place: format!("line {}", index + 1),
                rule,
                matched,
            });
        }
    }
    findings
}

/// A path's extension, lower case; a name without a dot (`Dockerfile`) is its own extension.
fn extension(path: &str) -> String {
    let base = path.rsplit('/').next().unwrap_or(path);
    base.rsplit_once('.')
        .map_or(base, |(_, ext)| ext)
        .to_lowercase()
}

/// The comment part of an added source line, or `None` when the line has no comment.
#[must_use]
pub fn comment_text<'l>(rules: &Rules, path: &str, line: &'l str) -> Option<&'l str> {
    let ext = extension(path);
    let ext = ext.as_str();
    let stripped = line.trim();
    if stripped.is_empty() {
        return None;
    }
    if SLASH_COMMENT_EXTENSIONS.contains(&ext) {
        if stripped.starts_with("//") || stripped.starts_with("/*") || stripped.starts_with('*') {
            return Some(stripped);
        }
        if let Some(caps) = rules.slash_trailing.captures(line).ok().flatten() {
            if let (Some(marker), Some(text)) = (caps.get(1), caps.get(2)) {
                // A URL's `://` before the marker means the `//` belongs to the URL.
                if !line[..=marker.start()].contains("://") {
                    return Some(text.as_str());
                }
            }
        }
    }
    if HASH_COMMENT_EXTENSIONS.contains(&ext) {
        if stripped.starts_with('#') && !stripped.starts_with("#!") {
            return Some(stripped);
        }
        if let Some(text) = rules
            .hash_trailing
            .captures(line)
            .ok()
            .flatten()
            .and_then(|caps| caps.get(1))
        {
            return Some(text.as_str());
        }
    }
    if DASH_COMMENT_EXTENSIONS.contains(&ext) && stripped.starts_with("--") {
        return Some(stripped);
    }
    if ext == "html" {
        if let Some(at) = stripped.find("<!--") {
            return Some(&stripped[at..]);
        }
    }
    None
}

/// Whether a changed file's comments are checked: source files only, never generated output,
/// lock files, planning documents or the checker itself.
#[must_use]
pub fn is_scanned(rules: &Rules, path: &str) -> bool {
    !is_match(&rules.skipped_path, path) && SOURCE_EXTENSIONS.contains(&extension(path).as_str())
}

/// One added line of a diff: its file, its line number in the new file, its text.
#[derive(Debug, PartialEq, Eq)]
pub struct AddedLine<'d> {
    pub path: &'d str,
    pub number: u64,
    pub text: &'d str,
}

/// The added lines of a zero-context diff (`git diff --unified=0`).
#[must_use]
pub fn added_lines<'d>(rules: &Rules, diff: &'d str) -> Vec<AddedLine<'d>> {
    let mut found = Vec::new();
    let mut path: Option<&str> = None;
    let mut number = 0_u64;
    for raw in split_lines(diff) {
        if let Some(target) = raw.strip_prefix("+++ ") {
            let target = target.split('\t').next().unwrap_or(target);
            path = target.strip_prefix("b/");
        } else if raw.starts_with("@@") {
            number = rules
                .hunk
                .captures(raw)
                .ok()
                .flatten()
                .and_then(|caps| caps.get(1))
                .and_then(|start| start.as_str().parse().ok())
                .unwrap_or(0);
        } else if let (Some(text), Some(file)) = (raw.strip_prefix('+'), path) {
            if !raw.starts_with("+++") {
                found.push(AddedLine {
                    path: file,
                    number,
                    text,
                });
                number += 1;
            }
        }
    }
    found
}

/// Findings for the comments a diff adds, placed as `path:line`.
#[must_use]
pub fn check_added_comments(rules: &Rules, diff: &str) -> Vec<Finding> {
    let mut findings = Vec::new();
    for added in added_lines(rules, diff) {
        if !is_scanned(rules, added.path) {
            continue;
        }
        let Some(comment) = comment_text(rules, added.path, added.text) else {
            continue;
        };
        if comment.contains(ALLOW_MARKER) {
            continue;
        }
        for (rule, matched) in scan_text(rules, comment, true, false) {
            findings.push(Finding {
                place: format!("{}:{}", added.path, added.number),
                rule,
                matched,
            });
        }
    }
    findings
}

fn fix_for(rule: &str) -> &'static str {
    FIXES.iter().find(|(name, _)| *name == rule).map_or(
        "write what the change is and why, in plain words",
        |(_, fix)| fix,
    )
}

/// The finding lines grouped by rule, in the order rules first fired; after each rule's hits,
/// its `fix:` line and a `see:` line, once.
#[must_use]
pub fn render(findings: &[Finding], see: &str) -> Vec<String> {
    let mut order: Vec<&str> = Vec::new();
    for finding in findings {
        if !order.contains(&finding.rule) {
            order.push(finding.rule);
        }
    }
    let mut lines = Vec::new();
    for rule in order {
        lines.extend(
            findings
                .iter()
                .filter(|f| f.rule == rule)
                .map(|f| format!("  {}: {}: {}", f.place, f.rule, f.matched)),
        );
        lines.push(format!("  fix: {}", fix_for(rule)));
        lines.push(format!("  see: {see}"));
    }
    lines
}

/// Every rule a finding can carry, for the test that holds `FIXES` complete.
#[cfg(test)]
#[must_use]
pub fn reportable_rules() -> Vec<&'static str> {
    let mut rules: Vec<&str> = RULE_PATTERNS.iter().map(|(name, _)| *name).collect();
    rules.push("co-authored-by");
    rules
}

/// The rules `FIXES` explains.
#[cfg(test)]
#[must_use]
pub fn explained_rules() -> Vec<&'static str> {
    FIXES.iter().map(|(name, _)| *name).collect()
}

#[cfg(test)]
#[path = "commit_guard_tests.rs"]
mod tests;
