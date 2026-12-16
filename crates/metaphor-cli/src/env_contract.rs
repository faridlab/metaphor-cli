//! The env contract: every runtime variable is declared, and none passes silently as empty.
//!
//! The `.env.<stack>.example` beside a compose file is the contract for that stack. A compose
//! `${VAR:-}` hands the service an empty string, which a service that refuses empty values then
//! rejects at boot, so an empty default is a defect unless the service accepts empty on purpose.
//! Three checks, reading only `*.example` files (never a real `.env`):
//!
//! 1. Compose references: every `${VAR}`, `${VAR:?msg}` and `$VAR` with no default is an active
//!    `VAR=` line in the matching example (`compose.<name>.yaml` pairs with
//!    `.env.<name>.example`, `compose.yaml` with `.env.prod.example`). References with a real
//!    default are listed as the stack's documented fallbacks.
//! 2. Empty defaults: `${VAR:-}` and `${VAR-}` fail unless allowlisted as `empty-default`.
//! 3. Service reads: the variables a backend service reads (`env::var("X")`, the names in a file
//!    that reads env through a lookup, `${VAR}` in its `config/*.yml`) are declared for the dev
//!    and prod stacks. A commented `# VAR=` line documents an optional variable and counts. A
//!    variable allowlisted as `required` must be set for real in every stack.
//!
//! Allowlist, one entry per line: `<kind> <NAME> <reason of at least 10 characters>`, kinds
//! `empty-default`, `service-read`, `service-read-dev`, `service-read-prod`, `required`. An entry
//! that no longer matches anything fails the run, so the list cannot rot.

use crate::commit_guard::split_lines;
use fancy_regex::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

const KINDS: &[&str] = &[
    "empty-default",
    "required",
    "service-read",
    "service-read-dev",
    "service-read-prod",
];
const MIN_REASON: usize = 10;

/// Where the check reads from.
pub struct Inputs {
    pub root: PathBuf,
    /// The folder holding `compose*.yaml` and the `.env.*.example` files.
    pub deployment: PathBuf,
    /// Each backend service: how findings name it (empty for a single service) and its folder.
    pub services: Vec<(String, PathBuf)>,
    pub allowlist: PathBuf,
    /// A missing allowlist is a finding only when the caller named the file.
    pub allowlist_required: bool,
}

/// What a run found.
#[derive(Debug, Default)]
pub struct Report {
    /// Lines printed first: services that are not checked out.
    pub skipped: Vec<String>,
    /// References with a real default, the stack's documented fallbacks.
    pub defaults: Vec<String>,
    pub findings: Vec<(&'static str, String)>,
    pub stacks: usize,
    pub reads: usize,
    /// Set when a service could not be read: the run stops with this message.
    pub unreadable: Option<String>,
}

struct Patterns {
    reference: Regex,
    bare: Regex,
    keyline: Regex,
    example_active: Regex,
    example_commented: Regex,
    env_name: Regex,
    env_direct: Regex,
    env_mark: Regex,
    test_file: Regex,
    comment: Regex,
}

fn compiled(pattern: &str) -> Result<Regex, Box<fancy_regex::Error>> {
    Regex::new(pattern).map_err(Box::new)
}

impl Patterns {
    fn compile() -> Result<Self, Box<fancy_regex::Error>> {
        Ok(Self {
            reference: compiled(r"\$\{([A-Za-z_][A-Za-z0-9_]*)(?:(:?[-?+=])([^}]*))?\}")?,
            bare: compiled(r"(?<!\$)\$([A-Za-z_][A-Za-z0-9_]*)")?,
            keyline: compiled(r"^\s{4,}([A-Za-z_][A-Za-z0-9_]*):")?,
            example_active: compiled(r"^([A-Za-z_][A-Za-z0-9_]*)=(.*)$")?,
            example_commented: compiled(r"^#\s*([A-Z][A-Z0-9_]*)=")?,
            env_name: compiled(r#""([A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+)""#)?,
            env_direct: compiled(r#"env::var(?:_os)?\(\s*"([A-Z][A-Z0-9_]*)""#)?,
            env_mark: compiled(
                r"env::var|from_lookup|Fn\(&str\) -> Option<String>|\blookup\b|option_env!",
            )?,
            test_file: compiled(r"(_tests?|test_support)\.rs$|/tests/")?,
            comment: compiled(r"(^|\s)#.*$")?,
        })
    }
}

/// The first capture group of every match of a pattern.
fn group_all(regex: &Regex, text: &str, group: usize) -> Vec<String> {
    regex
        .captures_iter(text)
        .filter_map(Result::ok)
        .filter_map(|caps| caps.get(group).map(|m| m.as_str().to_string()))
        .collect()
}

fn matches(regex: &Regex, text: &str) -> bool {
    regex.is_match(text).unwrap_or(false)
}

/// A YAML line without its trailing comment (a `#` at the start or after whitespace).
fn strip_comment(p: &Patterns, line: &str) -> String {
    p.comment.replace_all(line, "").into_owned()
}

/// One reference in a compose file: its line, name, operator and default.
#[derive(Debug, PartialEq, Eq)]
pub struct Reference {
    pub line: usize,
    pub name: String,
    pub op: String,
    pub default: String,
}

fn compose_refs(p: &Patterns, text: &str) -> Vec<Reference> {
    let mut found = Vec::new();
    for (index, raw) in split_lines(text).into_iter().enumerate() {
        let line = strip_comment(p, raw);
        for caps in p.reference.captures_iter(&line).filter_map(Result::ok) {
            let text_of = |i: usize| caps.get(i).map_or("", |m| m.as_str()).to_string();
            found.push(Reference {
                line: index + 1,
                name: text_of(1),
                op: text_of(2),
                default: text_of(3),
            });
        }
        let rest = p.reference.replace_all(&line, "");
        for name in group_all(&p.bare, &rest, 1) {
            found.push(Reference {
                line: index + 1,
                name,
                op: String::new(),
                default: String::new(),
            });
        }
    }
    found
}

fn compose_env_keys(p: &Patterns, text: &str) -> BTreeSet<String> {
    split_lines(text)
        .into_iter()
        .flat_map(|raw| group_all(&p.keyline, &strip_comment(p, raw), 1))
        .collect()
}

/// The active `NAME=` lines and the commented `# NAME=` lines of an example.
fn example_names(p: &Patterns, text: &str) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut active = BTreeSet::new();
    let mut commented = BTreeSet::new();
    for raw in split_lines(text) {
        if let Some(name) = group_all(&p.example_active, raw, 1).into_iter().next() {
            active.insert(name);
        } else if let Some(name) = group_all(&p.example_commented, raw, 1).into_iter().next() {
            commented.insert(name);
        }
    }
    (active, commented)
}

/// A string as Python's `repr` writes it, so a listed default reads the same as before.
#[must_use]
pub fn py_repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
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

/// The tracked files of a service, as `git ls-files` lists them. Git's own variables are
/// dropped: under a hook they name the repository being pushed.
fn tracked_files(service: &Path) -> Result<Vec<String>, String> {
    let mut command = Command::new("git");
    command
        .args(["ls-files", "src", "crates", "config", "build.rs"])
        .current_dir(service);
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    let output = command
        .output()
        .map_err(|error| format!("git ls-files failed in {}: {error}", service.display()))?;
    if !output.status.success() {
        return Err(format!(
            "git ls-files failed in {}: {}",
            service.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .map(str::to_string)
        .collect())
}

/// The variables a service reads -> the first file that reads each, relative to the service.
fn service_reads(p: &Patterns, service: &Path) -> Result<BTreeMap<String, String>, String> {
    let mut reads: BTreeMap<String, String> = BTreeMap::new();
    for rel in tracked_files(service)? {
        let path = service.join(&rel);
        let is_config = rel.starts_with("config/")
            && Path::new(&rel)
                .extension()
                .is_some_and(|ext| ext == "yml" || ext == "yaml");
        if is_config {
            let text = std::fs::read_to_string(&path)
                .map_err(|error| format!("{}: {error}", path.display()))?;
            let stripped: Vec<String> = split_lines(&text)
                .into_iter()
                .map(|line| strip_comment(p, line))
                .collect();
            for name in group_all(&p.reference, &stripped.join("\n"), 1) {
                reads.entry(name).or_insert_with(|| rel.clone());
            }
            continue;
        }
        let is_rust = Path::new(&rel).extension().is_some_and(|ext| ext == "rs");
        if !is_rust || matches(&p.test_file, &format!("/{rel}")) {
            continue;
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        for name in group_all(&p.env_direct, &text, 1) {
            reads.entry(name).or_insert_with(|| rel.clone());
        }
        if matches(&p.env_mark, &text) {
            for name in group_all(&p.env_name, &text, 1) {
                reads.entry(name).or_insert_with(|| rel.clone());
            }
        }
    }
    Ok(reads)
}

type Allowlist = BTreeMap<(String, String), String>;

fn load_allowlist(path: &Path, required: bool) -> (Allowlist, Vec<(&'static str, String)>) {
    let mut entries = Allowlist::new();
    let mut problems = Vec::new();
    let Ok(text) = std::fs::read_to_string(path) else {
        if required {
            problems.push((
                "allowlist-invalid",
                format!("{}: allowlist file is missing", path.display()),
            ));
        }
        return (entries, problems);
    };
    let name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    for (index, raw) in split_lines(&text).into_iter().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(2, char::is_whitespace);
        let kind = parts.next().unwrap_or_default();
        let mut rest = parts
            .next()
            .unwrap_or_default()
            .trim_start()
            .splitn(2, char::is_whitespace);
        let var = rest.next().unwrap_or_default();
        let reason = rest.next().unwrap_or_default().trim_start();
        if var.is_empty() || !KINDS.contains(&kind) || reason.chars().count() < MIN_REASON {
            problems.push((
                "allowlist-invalid",
                format!(
                    "{name}:{}: expected `<{}> NAME <reason>`: {}",
                    index + 1,
                    KINDS.join("|"),
                    py_repr(line)
                ),
            ));
            continue;
        }
        entries.insert((kind.to_string(), var.to_string()), reason.to_string());
    }
    (entries, problems)
}

struct Stack {
    compose_text: String,
    active: BTreeSet<String>,
    commented: BTreeSet<String>,
    keys: BTreeSet<String>,
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

/// The compose files of the deployment folder, in name order, with the stack each belongs to.
fn compose_files(deployment: &Path) -> Vec<(PathBuf, String)> {
    let Ok(entries) = std::fs::read_dir(deployment) else {
        return Vec::new();
    };
    let mut files: Vec<(PathBuf, String)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let stem = name.strip_prefix("compose")?.strip_suffix(".yaml")?;
            let stack = stem.trim_start_matches('.');
            let stack = if stack.is_empty() { "prod" } else { stack };
            Some((entry.path(), stack.to_string()))
        })
        .collect();
    files.sort();
    files
}

/// Run every check.
///
/// # Errors
/// A pattern that does not compile, which is a bug in this file.
pub fn check(inputs: &Inputs) -> Result<Report, Box<fancy_regex::Error>> {
    let p = Patterns::compile()?;
    let mut report = Report::default();
    let (allow, problems) = load_allowlist(&inputs.allowlist, inputs.allowlist_required);
    report.findings.extend(problems);

    // 1 and 2: compose files against their examples.
    let stacks = check_compose(&p, inputs, &allow, &mut report);
    report.stacks = stacks.len();

    // 3: what each service reads.
    let mut all_reads: BTreeMap<String, String> = BTreeMap::new();
    for (label, service) in &inputs.services {
        if !service.join("src").is_dir() {
            report.skipped.push(format!(
                "SKIP env-contract service reads: {} is not present; only the compose checks ran",
                service.display()
            ));
            continue;
        }
        let reads = match service_reads(&p, service) {
            Ok(reads) => reads,
            Err(error) => {
                report.unreadable = Some(error);
                return Ok(report);
            }
        };
        check_service(&p, &allow, &stacks, (label, service), &reads, &mut report);
        for (name, file) in reads {
            all_reads.entry(name).or_insert(file);
        }
    }
    report.reads = all_reads.len();

    // An allowlist entry must still match something, so the list cannot rot.
    check_stale(&p, inputs, &allow, &stacks, &all_reads, &mut report);
    Ok(report)
}

fn allowed(allow: &Allowlist, kind: &str, name: &str) -> bool {
    allow.contains_key(&(kind.to_string(), name.to_string()))
}

fn check_compose(
    p: &Patterns,
    inputs: &Inputs,
    allow: &Allowlist,
    report: &mut Report,
) -> BTreeMap<String, Stack> {
    let mut stacks: BTreeMap<String, Stack> = BTreeMap::new();
    for (compose, stack) in compose_files(&inputs.deployment) {
        let example = inputs.deployment.join(format!(".env.{stack}.example"));
        let example_name = format!(".env.{stack}.example");
        let compose_name = relative(&inputs.root, &compose);
        let Ok(example_text) = std::fs::read_to_string(&example) else {
            report.findings.push((
                "compose-without-example",
                format!("{compose_name}: no matching {example_name} (compose.<name>.yaml pairs with .env.<name>.example; compose.yaml pairs with .env.prod.example)"),
            ));
            continue;
        };
        let compose_text = std::fs::read_to_string(&compose).unwrap_or_default();
        let (active, commented) = example_names(p, &example_text);
        let mut seen_missing: BTreeSet<String> = BTreeSet::new();
        for reference in compose_refs(p, &compose_text) {
            let place = format!("{compose_name}:{}", reference.line);
            let name = &reference.name;
            match reference.op.as_str() {
                "-" | ":-" => {
                    if reference.default.is_empty() {
                        if !allowed(allow, "empty-default", name) {
                            report.findings.push((
                                "empty-default",
                                format!("{place}: ${{{name}{}}} passes an empty string when unset, and a service that refuses empty values fails at boot ({name}, {example_name})", reference.op),
                            ));
                        }
                    } else {
                        let note = format!(
                            "{place}: {name} defaults to {}",
                            py_repr(&reference.default)
                        );
                        if !report.defaults.contains(&note) {
                            report.defaults.push(note);
                        }
                    }
                }
                "+" | ":+" | "=" | ":=" => {}
                _ => {
                    if !active.contains(name) && seen_missing.insert(name.clone()) {
                        let hint = if commented.contains(name) {
                            " (it is commented out there)"
                        } else {
                            ""
                        };
                        report.findings.push((
                            "compose-var-undeclared",
                            format!("{place}: {name} is required here but has no active `{name}=` line in {example_name}{hint}"),
                        ));
                    }
                }
            }
        }
        let keys = compose_env_keys(p, &compose_text);
        stacks.insert(
            stack,
            Stack {
                compose_text,
                active,
                commented,
                keys,
            },
        );
    }
    stacks
}

fn check_service(
    p: &Patterns,
    allow: &Allowlist,
    stacks: &BTreeMap<String, Stack>,
    (label, service): (&str, &Path),
    reads: &BTreeMap<String, String>,
    report: &mut Report,
) {
    let required: BTreeSet<&str> = allow
        .keys()
        .filter(|(kind, _)| kind == "required")
        .map(|(_, name)| name.as_str())
        .collect();
    let prefix = if label.is_empty() {
        String::new()
    } else {
        format!("{label}/")
    };
    let mut sources: Vec<(&str, BTreeSet<String>)> = Vec::new();
    let mut set_for_real: Vec<(&str, BTreeSet<String>)> = Vec::new();
    if let Some(s) = stacks.get("dev") {
        sources.push((
            "dev",
            s.active
                .iter()
                .chain(&s.commented)
                .chain(&s.keys)
                .cloned()
                .collect(),
        ));
        set_for_real.push(("dev", s.active.iter().chain(&s.keys).cloned().collect()));
    }
    if let Some(s) = stacks.get("prod") {
        let mut names: BTreeSet<String> = s
            .active
            .iter()
            .chain(&s.commented)
            .chain(&s.keys)
            .cloned()
            .collect();
        let mut real: BTreeSet<String> = s.active.iter().chain(&s.keys).cloned().collect();
        if let Ok(text) = std::fs::read_to_string(service.join(".env.prod.example")) {
            let (active, commented) = example_names(p, &text);
            names.extend(active.iter().cloned());
            names.extend(commented);
            real.extend(active);
        }
        sources.push(("prod", names));
        set_for_real.push(("prod", real));
    }
    for (name, file) in reads {
        if !required.contains(name.as_str()) {
            continue;
        }
        for (stack, real) in &set_for_real {
            if !real.contains(name) {
                report.findings.push((
                    "required-var-unset",
                    format!("{prefix}{file}: the service refuses to start without {name}, which the {stack} stack does not set (an active `{name}=` line in the {stack} example or a compose `environment:` key; a commented line or an allowlist entry is not enough)"),
                ));
            }
        }
    }
    for (name, file) in reads {
        if required.contains(name.as_str()) || allowed(allow, "service-read", name) {
            continue;
        }
        for (stack, declared) in &sources {
            if declared.contains(name) || allowed(allow, &format!("service-read-{stack}"), name) {
                continue;
            }
            report.findings.push((
                "service-read-undeclared",
                format!("{prefix}{file}: the service reads {name}, which the {stack} stack does not declare (add `{name}=` with a comment to the {stack} example, or allowlist it with a reason)"),
            ));
        }
    }
}

fn check_stale(
    p: &Patterns,
    inputs: &Inputs,
    allow: &Allowlist,
    stacks: &BTreeMap<String, Stack>,
    all_reads: &BTreeMap<String, String>,
    report: &mut Report,
) {
    let compose_empty: BTreeSet<String> = stacks
        .values()
        .flat_map(|s| compose_refs(p, &s.compose_text))
        .filter(|r| (r.op == "-" || r.op == ":-") && r.default.is_empty())
        .map(|r| r.name)
        .collect();
    let list_name = inputs
        .allowlist
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    for (kind, name) in allow.keys() {
        if kind == "empty-default" && !compose_empty.contains(name) {
            report.findings.push((
                "allowlist-stale",
                format!("{list_name}: `empty-default {name}` matches no `${{{name}:-}}` in a compose file; remove it"),
            ));
        } else if (kind.starts_with("service-read") || kind == "required")
            && !all_reads.is_empty()
            && !all_reads.contains_key(name)
        {
            report.findings.push((
                "allowlist-stale",
                format!("{list_name}: `{kind} {name}` names nothing the service reads; remove it"),
            ));
        }
    }
}

/// What to change, per kind of finding. `allowlist` is the allowlist as the root sees it.
#[must_use]
pub fn fix_for(kind: &str, allowlist: &str, deployment: &str) -> String {
    match kind {
        "allowlist-invalid" => format!("restore {allowlist} if it is missing, and write each entry as `<empty-default|service-read|service-read-dev|service-read-prod|required> NAME <reason, at least 10 characters>`"),
        "compose-without-example" => format!("add the matching {deployment}/.env.<name>.example for the compose file (compose.<name>.yaml pairs with .env.<name>.example, compose.yaml with .env.prod.example), listing every variable it needs"),
        "empty-default" => format!("declare the variable in the matching .env.<stack>.example and drop the `:-` default from the compose file; keep it only when the service accepts empty on purpose, as `empty-default NAME <reason>` in {allowlist}"),
        "compose-var-undeclared" => format!("add an active `NAME=` line to the matching {deployment}/.env.<stack>.example (a commented line does not count), or give the compose reference a real default"),
        "required-var-unset" => "set the variable for real in that stack: an active `NAME=` line in its .env.<stack>.example or a key under `environment:` in its compose file; a commented line or an allowlist entry is not enough".to_string(),
        "service-read-undeclared" => format!("add `NAME=` with a comment to the .env.<stack>.example of the stack named, or allowlist it as `service-read NAME <reason>` in {allowlist} when it is not env or optional by design"),
        "allowlist-stale" => format!("delete that entry from {allowlist}: the variable it names is no longer used, so the entry only hides a future mistake"),
        _ => "run the check where each backend service is a git checkout, or pass --service <dir>".to_string(),
    }
}

/// Finding lines grouped by kind; after each kind's hits, its `fix:` and `see:` once.
#[must_use]
pub fn render(
    findings: &[(&'static str, String)],
    allowlist: &str,
    deployment: &str,
    see: &str,
) -> Vec<String> {
    let mut order: Vec<&str> = Vec::new();
    for (kind, _) in findings {
        if !order.contains(kind) {
            order.push(kind);
        }
    }
    let mut lines = Vec::new();
    for kind in order {
        lines.extend(
            findings
                .iter()
                .filter(|(k, _)| *k == kind)
                .map(|(_, text)| format!("  {text}")),
        );
        lines.push(format!("  fix: {}", fix_for(kind, allowlist, deployment)));
        lines.push(format!("  see: {see}"));
    }
    lines
}

#[cfg(test)]
#[path = "env_contract_tests.rs"]
mod tests;
