//! The pure reading parts of `metaphor brief`: what an issue names exactly (paths, file names,
//! rule ids, migration stamps, code names), which apps or repos it names, and what `dit code
//! where | users | explain` print. Each takes text and returns data, so the tests need neither
//! `dit` nor a checkout.

use crate::linked_users::BARREL_NAMES;
use fancy_regex::Regex;
use std::path::Path;
use std::sync::LazyLock;

/// At most this many code names are looked up with `dit code explain`.
pub const MAX_SYMBOLS: usize = 10;

const STOPWORDS: &[&str] = &[
    "the", "and", "for", "with", "from", "into", "onto", "that", "this", "its", "their", "them",
    "when", "then", "than", "each", "every", "one", "two", "only", "not", "but", "all", "any",
    "via", "per", "out", "off", "new", "add", "make", "use", "show", "shows", "get", "set", "can",
    "fix", "move", "keep", "build", "first", "after", "before", "own", "are", "was", "has", "have",
    "does", "should", "must", "never", "reelay", "app", "apps", "phase", "wave", "step", "may",
    "hold", "holds", "which", "what", "who", "how", "why", "where", "writes", "reads", "survives",
    "left", "last", "still", "also", "now", "more", "less", "same", "other",
];

fn compile(pattern: &str) -> Option<Regex> {
    Regex::new(pattern).ok()
}

/// Every match of a pattern (its first group when it has one), in order.
#[must_use]
pub fn find_all(re: Option<&Regex>, text: &str) -> Vec<String> {
    let Some(re) = re else {
        return Vec::new();
    };
    re.captures_iter(text)
        .filter_map(Result::ok)
        .filter_map(|caps| caps.get(1).or_else(|| caps.get(0)))
        .map(|m| m.as_str().to_string())
        .collect()
}

fn unique(items: Vec<String>) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for item in items {
        if !seen.contains(&item) {
            seen.push(item);
        }
    }
    seen
}

static WORD: LazyLock<Option<Regex>> = LazyLock::new(|| compile(r"[a-z][a-z0-9]*"));
static TOKEN: LazyLock<Option<Regex>> = LazyLock::new(|| compile(r"[a-z][a-z0-9-]*"));
static RULE_ID: LazyLock<Option<Regex>> = LazyLock::new(|| compile(r"\bR\d{2,5}\b"));
static MIGRATION: LazyLock<Option<Regex>> = LazyLock::new(|| compile(r"\b(20\d{12})\b"));
static APP_PATH: LazyLock<Option<Regex>> =
    LazyLock::new(|| compile(r"\b[\w./-]+/[\w.-]+\.(?:rs|ts|tsx|sql|yaml|mjs|json)\b"));
static ANY_PATH: LazyLock<Option<Regex>> =
    LazyLock::new(|| compile(r"(?<![\w./~-])[\w-][\w.-]*(?:/[\w.-]+)+/?"));
static FILE_NAME: LazyLock<Option<Regex>> = LazyLock::new(|| {
    compile(r"(?<![\w./-])([\w-]+(?:\.[\w-]+)*\.(?:rs|ts|tsx|mjs|sql|json|yaml))(?![\w/-])")
});
static SYMBOL: LazyLock<Option<Regex>> = LazyLock::new(|| {
    compile(
        r"(?<![\w./-])([a-z]+[A-Z]\w*|[A-Z][a-z0-9]+[A-Z]\w*|[A-Z][A-Z0-9]*_[A-Z0-9_]+|[a-z][a-z0-9]*_[a-z0-9_]+)(?![\w./-])",
    )
});
static CODE: LazyLock<Option<Regex>> =
    LazyLock::new(|| compile(r"(?<![\w./-])([a-z][a-z0-9]*_[a-z0-9_]+)(?![\w/-]|\.\w)"));
static TYPE_NAME: LazyLock<Option<Regex>> = LazyLock::new(|| {
    compile(
        r"(?<![\w./-])([A-Z][a-z0-9]+(?:[A-Z][a-z0-9]+)+)(?=\.(?!(?:rs|ts|tsx|mjs|sql|json|yaml|md)\b)[a-z_]+\b|(?![\w/-]|\.\w))",
    )
});
static TICKED_TYPE: LazyLock<Option<Regex>> = LazyLock::new(|| compile(r"`([A-Z][a-z0-9]+)`"));
static WHERE_LINE: LazyLock<Option<Regex>> = LazyLock::new(|| compile(r"^(\S+?):(\d+)\s*(.*)$"));
static USER_LINE: LazyLock<Option<Regex>> = LazyLock::new(|| compile(r"^(\S+?):\d+$"));
static EXPLAIN_LINE: LazyLock<Option<Regex>> = LazyLock::new(|| compile(r"^\S+ in (\S+)$"));

/// The lower-case words of a text, in order, without numbers like '#123'.
#[must_use]
pub fn words_of(text: &str) -> Vec<String> {
    find_all(WORD.as_ref(), &text.to_lowercase())
}

/// The words of an issue title worth searching the code map for, first ones first.
#[must_use]
pub fn search_words(title: &str, limit: usize) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for word in words_of(title) {
        if word.chars().count() < 3 || STOPWORDS.contains(&word.as_str()) || seen.contains(&word) {
            continue;
        }
        seen.push(word);
    }
    seen.truncate(limit);
    seen
}

fn tokens(text: &str) -> Vec<String> {
    find_all(TOKEN.as_ref(), &text.to_lowercase())
}

/// The apps an issue names: by full name anywhere, by a short alias ('webapp', 'seller') only in
/// the title. Aliases are ordinary words too ('the service', 'a console'), and a body uses them in
/// passing. In the order of `apps`.
#[must_use]
pub fn apps_named<'a>(
    title: &str,
    body: &str,
    apps: impl Iterator<Item = &'a str>,
    aliases: &[(String, String)],
) -> Vec<String> {
    let all = tokens(&format!("{title} {body}"));
    let in_title = tokens(title);
    apps.filter(|name| {
        all.iter().any(|t| t == name)
            || aliases
                .iter()
                .any(|(alias, app)| app == name && in_title.contains(alias))
    })
    .map(str::to_string)
    .collect()
}

/// The places (framework repos, workspace folders) an issue names: by name or by one of their
/// phrases, anywhere in the title or body.
#[must_use]
pub fn places_named<'a>(
    title: &str,
    body: &str,
    places: impl Iterator<Item = (&'a str, &'a [String])>,
) -> Vec<String> {
    let text = format!("{title} {body}").to_lowercase();
    places
        .filter(|(name, phrases)| {
            text.contains(&name.to_lowercase())
                || phrases.iter().any(|p| text.contains(&p.to_lowercase()))
        })
        .map(|(name, _)| name.to_string())
        .collect()
}

/// A test file by the workspace's naming rules, or one in a top-level tests/ folder.
pub use crate::linked_users::is_test_file;

/// What an issue names exactly: these beat the fuzzy word search, so they come first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct References {
    pub rule_ids: Vec<String>,
    pub migrations: Vec<String>,
    /// Paths with a source or spec suffix, as the apps are searched for them.
    pub paths: Vec<String>,
    pub symbols: Vec<String>,
    /// File names written without a folder ("metrics.test.tsx"): found by name in an app.
    pub file_names: Vec<String>,
    /// Every `snake_case` word, unlimited: an issue often names a refusal by its error code only.
    pub codes: Vec<String>,
    /// Every type name (two humps, or one in backticks): an issue names a state machine this way.
    pub types: Vec<String>,
    /// Every other path-like word (`deployment/media-worker/app.py`, `deployment/chaos`), for files
    /// and folders of any kind; kept only where it exists.
    pub other_paths: Vec<String>,
}

fn trim_path(path: &str) -> String {
    path.trim_end_matches(['.', ',', ';', ':', ')']).to_string()
}

/// The exact things an issue names.
#[must_use]
pub fn references_in(text: &str) -> References {
    let paths = unique(
        find_all(APP_PATH.as_ref(), text)
            .iter()
            .map(|p| trim_path(p))
            .collect(),
    );
    let other_paths = unique(
        find_all(ANY_PATH.as_ref(), text)
            .iter()
            .map(|p| trim_path(p))
            .filter(|p| !paths.contains(p) && p.contains('/'))
            .collect(),
    );
    let mut symbols = unique(find_all(SYMBOL.as_ref(), text));
    symbols.truncate(MAX_SYMBOLS);
    let mut types = find_all(TYPE_NAME.as_ref(), text);
    types.extend(find_all(TICKED_TYPE.as_ref(), text));
    References {
        rule_ids: unique(find_all(RULE_ID.as_ref(), text)),
        migrations: unique(find_all(MIGRATION.as_ref(), text)),
        paths,
        symbols,
        file_names: unique(find_all(FILE_NAME.as_ref(), text)),
        codes: unique(find_all(CODE.as_ref(), text)),
        types: unique(types),
        other_paths,
    }
}

/// Whether a file name is a barrel: a file that only re-exports others.
#[must_use]
pub fn is_barrel(path: &str) -> bool {
    let name = Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    BARREL_NAMES.contains(&name)
}

/// One line of `dit code where`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub path: String,
    pub line: String,
    pub note: String,
}

impl Hit {
    #[must_use]
    pub fn new(path: impl Into<String>, note: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            line: String::new(),
            note: note.into(),
        }
    }
}

fn line_captures(re: Option<&Regex>, line: &str) -> Option<Vec<String>> {
    let caps = re?.captures(line.trim()).ok()??;
    Some(
        (1..caps.len())
            .map(|i| caps.get(i).map_or("", |m| m.as_str()).to_string())
            .collect(),
    )
}

/// Read `dit code where`: one 'path:line  names' line per file, barrel files left out.
#[must_use]
pub fn parse_where(text: &str) -> Vec<Hit> {
    text.lines()
        .filter_map(|raw| line_captures(WHERE_LINE.as_ref(), raw))
        .filter_map(|mut parts| {
            let note = parts.pop()?.trim().to_string();
            let line = parts.pop()?;
            let path = parts.pop()?;
            (!is_barrel(&path)).then_some(Hit { path, line, note })
        })
        .collect()
}

/// Read `dit code users`: one 'path:line' per user; the file itself and barrels left out.
#[must_use]
pub fn parse_users(text: &str, of: &str) -> Vec<String> {
    let mut users: Vec<String> = Vec::new();
    for raw in text.lines() {
        let Some(path) = line_captures(USER_LINE.as_ref(), raw).and_then(|mut p| p.pop()) else {
            continue;
        };
        if path != of && !is_barrel(&path) && !users.contains(&path) {
            users.push(path);
        }
    }
    users
}

/// Read `dit code explain <symbol>`: its first line is '<symbol> in <path>'.
#[must_use]
pub fn parse_explain(text: &str) -> Option<String> {
    let first = text.trim().lines().next().unwrap_or("");
    line_captures(EXPLAIN_LINE.as_ref(), first).and_then(|mut p| p.pop())
}

/// The test files that sit beside a source file by the workspace's naming rules: `x_tests.rs`,
/// `x.test.ts(x)`, `test_x.py`, `x.test.sh`.
#[must_use]
pub fn test_files_beside(path: &str, exists: impl Fn(&str) -> bool) -> Vec<String> {
    let p = Path::new(path);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
    let python = p.extension().is_some_and(|e| e == "py");
    let test_stem = Path::new(stem).extension().is_some_and(|e| e == "test");
    if stem.ends_with("_tests") || test_stem || (python && name.starts_with("test_")) {
        return vec![path.to_string()];
    }
    let sibling = |file: String| p.with_file_name(file).display().to_string();
    let candidates: Vec<String> = match p.extension().and_then(|e| e.to_str()) {
        Some("rs") => vec![sibling(format!("{stem}_tests.rs"))],
        Some("ts" | "tsx") => vec![
            sibling(format!("{stem}.test.ts")),
            sibling(format!("{stem}.test.tsx")),
        ],
        Some("py") => vec![sibling(format!("test_{stem}.py"))],
        Some("sh") => vec![sibling(format!("{stem}.test.sh"))],
        _ => Vec::new(),
    };
    candidates.into_iter().filter(|c| exists(c)).collect()
}

/// The files whose path ends with a partial path an issue wrote ('orders/stages.ts' for
/// 'src/reelay/orders/stages.ts'), matched on whole folder names.
#[must_use]
pub fn ending_with(files: &[String], partial: &str) -> Vec<String> {
    let tail = partial.trim_matches('/');
    let suffix = format!("/{tail}");
    files
        .iter()
        .filter(|rel| *rel == tail || rel.ends_with(&suffix))
        .cloned()
        .collect()
}

/// A path as an issue writes it, without the place's own name in front (`apps/reelay-service/`).
#[must_use]
pub fn after_name<'a>(path: &'a str, name: &str) -> &'a str {
    path.split_once(&format!("{name}/"))
        .map_or(path, |(_, rest)| rest)
}

#[cfg(test)]
#[path = "brief_text_tests.rs"]
mod tests;
