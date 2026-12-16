//! `metaphor shell check | update | guard`: shellcheck with a per-file ratchet baseline, strict
//! mode, loopback addresses and reasoned disables, on a repository's shell scripts. The text
//! checks live in `shell_hygiene`; this file runs git and shellcheck and prints the report.
//!
//! Exit status: 0 clean, 1 findings, 2 the check could not run.

use crate::env_contract::py_repr;
use crate::shell_hygiene::{self as hygiene, Finding, Patterns, ShellKind};
use clap::{Args, Subcommand};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BASE: &str = "origin/main";
/// The page each `see:` line points at when `--see` is not given.
pub const DEFAULT_SEE: &str =
    "https://github.com/faridlab/metaphor-cli/blob/main/docs/cli-reference.md#metaphor-shell";

#[derive(Args, Debug, Clone)]
pub struct ShellArgs {
    /// The checkout whose scripts to check (default: the git checkout around the current folder)
    #[arg(long)]
    pub root: Option<PathBuf>,
    /// Paths to check, relative to the root (default: deployment .githooks)
    #[arg(long, num_args = 1..)]
    pub paths: Vec<String>,
    /// The shellcheck ratchet file, relative to the root
    #[arg(long, default_value = "deployment/scripts/shell-hygiene.baseline")]
    pub baseline: String,
    /// The page each `see:` line points at
    #[arg(long, env = "METAPHOR_SHELL_SEE", default_value = DEFAULT_SEE)]
    pub see: String,
}

#[derive(Subcommand, Debug, Clone)]
pub enum ShellCommand {
    /// Check strict mode, loopback addresses, disable reasons and shellcheck against the baseline
    Check {
        #[command(flatten)]
        args: ShellArgs,
        /// Run shellcheck only on files changed against origin/main or not yet committed
        #[arg(long)]
        changed: bool,
    },
    /// Rewrite the baseline from shellcheck's counts; refuses a count that rose
    Update {
        #[command(flatten)]
        args: ShellArgs,
    },
    /// Compare the baseline with origin/main's copy: no count may rise
    Guard {
        #[command(flatten)]
        args: ShellArgs,
    },
}

/// A run that ends early: its kind, message and exit status.
struct Stop {
    kind: &'static str,
    message: String,
    status: i32,
}

fn stop(kind: &'static str, message: String, status: i32) -> Stop {
    Stop {
        kind,
        message,
        status,
    }
}

fn command(program: &str, args: &[&str], cwd: &Path) -> std::io::Result<Output> {
    let mut command = Command::new(program);
    command.args(args).current_dir(cwd);
    // Under a hook git's own variables name the repository being pushed; the root is found by
    // its folder instead.
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    command.output()
}

fn git_lines(root: &Path, args: &[&str]) -> Option<Vec<String>> {
    let output = command("git", args, root).ok()?;
    if !output.status.success() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&output.stdout)
            .split('\n')
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect(),
    )
}

fn base_known(root: &Path) -> bool {
    git_lines(
        root,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{BASE}^{{commit}}"),
        ],
    )
    .is_some()
}

fn merge_base(root: &Path) -> String {
    git_lines(root, &["merge-base", BASE, "HEAD"])
        .and_then(|lines| lines.into_iter().next())
        .unwrap_or_default()
}

fn read_lossy(path: &Path) -> Option<String> {
    std::fs::read(path)
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

fn baseline_rows(text: Option<&str>) -> Result<BTreeMap<String, u64>, Stop> {
    hygiene::parse_baseline(text.unwrap_or_default()).map_err(|row| {
        stop(
            "baseline-unreadable",
            format!("shell-hygiene: unreadable baseline row {}", py_repr(&row)),
            1,
        )
    })
}

fn changed_files(root: &Path) -> Option<BTreeSet<String>> {
    if !base_known(root) {
        return None;
    }
    let base = merge_base(root);
    let mut out = BTreeSet::new();
    if !base.is_empty() {
        out.extend(git_lines(root, &["diff", "--name-only", &base, "HEAD"]).unwrap_or_default());
    }
    out.extend(git_lines(root, &["diff", "--name-only", "HEAD"]).unwrap_or_default());
    out.extend(
        git_lines(root, &["ls-files", "--others", "--exclude-standard"]).unwrap_or_default(),
    );
    Some(out)
}

type Counts = (BTreeMap<String, u64>, BTreeMap<String, Vec<String>>);

fn shellcheck_counts(root: &Path, files: &[String]) -> Result<Counts, Stop> {
    let mut counts: BTreeMap<String, u64> = files.iter().map(|f| (f.clone(), 0)).collect();
    let mut detail: BTreeMap<String, Vec<String>> =
        files.iter().map(|f| (f.clone(), Vec::new())).collect();
    for chunk in files.chunks(60) {
        let mut args = vec!["-f", "json1"];
        args.extend(chunk.iter().map(String::as_str));
        let output = command("shellcheck", &args, root).map_err(|error| {
            stop(
                "shellcheck-failed",
                format!("shell-hygiene: shellcheck failed: {error}"),
                2,
            )
        })?;
        if !matches!(output.status.code(), Some(0 | 1)) {
            let stderr: String = String::from_utf8_lossy(&output.stderr)
                .trim()
                .chars()
                .take(300)
                .collect();
            return Err(stop(
                "shellcheck-failed",
                format!("shell-hygiene: shellcheck failed: {stderr}"),
                2,
            ));
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        if stdout.trim().is_empty() {
            continue;
        }
        let unreadable = |what: String| {
            stop(
                "shellcheck-failed",
                format!("shell-hygiene: unreadable shellcheck output: {what}"),
                2,
            )
        };
        let parsed: serde_json::Value =
            serde_json::from_str(&stdout).map_err(|error| unreadable(error.to_string()))?;
        let comments = parsed
            .get("comments")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| unreadable("'comments'".to_string()))?;
        for comment in comments {
            let text = |key: &str| match comment.get(key) {
                Some(serde_json::Value::String(s)) => s.clone(),
                Some(other) => other.to_string(),
                None => String::new(),
            };
            let file = text("file");
            *counts.entry(file.clone()).or_insert(0) += 1;
            detail.entry(file.clone()).or_default().push(format!(
                "{file}:{}:{} {} SC{}: {}",
                text("line"),
                text("column"),
                text("level"),
                text("code"),
                text("message")
            ));
        }
    }
    Ok((counts, detail))
}

fn root_of(args: &ShellArgs) -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let root = match &args.root {
        Some(root) if root.is_absolute() => root.clone(),
        Some(root) => cwd.join(root),
        None => git_lines(&cwd, &["rev-parse", "--show-toplevel"])
            .and_then(|lines| lines.into_iter().next())
            .map_or(cwd, PathBuf::from),
    };
    root.canonicalize().unwrap_or(root)
}

/// Run one mode and print its report; returns the exit status.
#[must_use]
pub fn run(cmd: &ShellCommand) -> i32 {
    let (args, outcome) = match cmd {
        ShellCommand::Check { args, changed } => (args, check(args, *changed, false)),
        ShellCommand::Update { args } => (args, check(args, false, true)),
        ShellCommand::Guard { args } => (args, guard(args)),
    };
    match outcome {
        Ok(status) => status,
        Err(stop) => {
            eprintln!("{}", stop.message);
            for line in hygiene::fix_lines(stop.kind, &args.baseline, &args.see) {
                eprintln!("{line}");
            }
            stop.status
        }
    }
}

fn guard(args: &ShellArgs) -> Result<i32, Stop> {
    let root = root_of(args);
    let baseline = &args.baseline;
    if !base_known(&root) {
        return Err(stop(
            "origin-main-unknown",
            format!(
                "FAIL shell-hygiene guard: {BASE} is not known here; run `git fetch origin` first"
            ),
            2,
        ));
    }
    let shown = command("git", &["show", &format!("{BASE}:{baseline}")], &root).ok();
    let head = baseline_rows(read_lossy(&root.join(baseline)).as_deref())?;
    let Some(shown) = shown.filter(|o| o.status.success()) else {
        println!(
            "note shell-hygiene guard: {baseline} is not on {BASE}; nothing to compare, not a rise"
        );
        return Ok(0);
    };
    let main = baseline_rows(Some(&String::from_utf8_lossy(&shown.stdout)))?;
    let base = merge_base(&root);
    let at_base = if base.is_empty() {
        main.clone()
    } else {
        let output = command("git", &["show", &format!("{base}:{baseline}")], &root).ok();
        let text = output.map_or_else(String::new, |o| {
            String::from_utf8_lossy(&o.stdout).into_owned()
        });
        baseline_rows(Some(&text))?
    };
    let rises: Vec<String> = head
        .iter()
        .filter(|(f, n)| {
            **n > main.get(*f).copied().unwrap_or(0) && **n > at_base.get(*f).copied().unwrap_or(0)
        })
        .map(|(f, n)| {
            format!(
                "{f}: {n} (origin/main {})",
                main.get(f).copied().unwrap_or(0)
            )
        })
        .collect();
    if !rises.is_empty() {
        for rise in &rises {
            eprintln!("FAIL shell-hygiene guard: {baseline} {rise}; counts may only go down");
        }
        for line in hygiene::fix_lines("baseline-rise-guard", baseline, &args.see) {
            eprintln!("{line}");
        }
        return Ok(1);
    }
    println!("ok   shell-hygiene guard: no count in {baseline} rose against {BASE}");
    Ok(0)
}

/// The shell files among the tracked ones, by kind, and the findings of the text checks.
fn text_checks(
    p: &Patterns,
    root: &Path,
    tracked: &[String],
) -> (BTreeMap<String, ShellKind>, Vec<Finding>) {
    let mut shell: BTreeMap<String, ShellKind> = BTreeMap::new();
    let mut texts: BTreeMap<&str, String> = BTreeMap::new();
    for rel in tracked {
        let path = root.join(rel);
        if !path.is_file() {
            continue;
        }
        let Some(text) = read_lossy(&path) else {
            continue;
        };
        if let Some(kind) = hygiene::classify(p, rel, &text) {
            shell.insert(rel.clone(), kind);
        }
        texts.insert(rel, text);
    }
    let mut findings: Vec<Finding> = Vec::new();
    for (rel, kind) in &shell {
        findings.extend(hygiene::strict_finding(p, rel, *kind, &texts[rel.as_str()]));
    }
    for rel in tracked {
        if let Some(text) = texts.get(rel.as_str()) {
            if hygiene::loopback_scanned(p, rel, shell.contains_key(rel)) {
                findings.extend(hygiene::localhost_findings(p, rel, text));
            }
        }
    }
    for rel in shell.keys() {
        findings.extend(hygiene::disable_findings(p, rel, &texts[rel.as_str()]));
    }
    (shell, findings)
}

fn check(args: &ShellArgs, changed: bool, update: bool) -> Result<i32, Stop> {
    let root = root_of(args);
    let baseline_rel = &args.baseline;
    if !crate::cmd_doctor::which("shellcheck") {
        return Err(stop(
            "shellcheck-missing",
            "FAIL shell-hygiene: shellcheck is not on PATH (brew install shellcheck)".to_string(),
            2,
        ));
    }
    let paths: Vec<&str> = if args.paths.is_empty() {
        vec!["deployment", ".githooks"]
    } else {
        args.paths.iter().map(String::as_str).collect()
    };
    let mut ls = vec!["ls-files", "-co", "--exclude-standard", "--"];
    ls.extend(paths);
    let tracked: Vec<String> = git_lines(&root, &ls)
        .ok_or_else(|| {
            stop(
                "not-a-git-checkout",
                format!("shell-hygiene: {} is not a git checkout", root.display()),
                1,
            )
        })?
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let p = Patterns::compile()
        .map_err(|error| stop("shellcheck-failed", format!("shell-hygiene: {error}"), 2))?;
    let (shell, mut findings) = text_checks(&p, &root, &tracked);

    let mut scan: Vec<String> = shell.keys().cloned().collect();
    if changed && !update {
        match changed_files(&root) {
            None => println!(
                "note shell-hygiene: {BASE} is not known here; running shellcheck on every file"
            ),
            Some(touched) => scan.retain(|f| touched.contains(f)),
        }
    }
    let (counts, detail) = shellcheck_counts(&root, &scan)?;
    let base_path = root.join(baseline_rel);
    let baseline = baseline_rows(read_lossy(&base_path).as_deref())?;

    if update {
        if let Some(status) = write_update(args, &base_path, &counts, &baseline) {
            return Ok(status);
        }
    }

    let mut lower = Vec::new();
    for file in &scan {
        let n = counts.get(file).copied().unwrap_or(0);
        let allowed = baseline.get(file).copied().unwrap_or(0);
        if n > allowed && !update {
            let mut text = format!("{file}: {n} shellcheck findings, baseline {allowed}");
            for line in detail.get(file).into_iter().flatten() {
                text.push_str("\n    ");
                text.push_str(line);
            }
            findings.push(("shellcheck-findings", text));
        } else if n < allowed {
            lower.push(format!("{file}: {n} (baseline {allowed})"));
        }
    }
    let gone: Vec<&String> = baseline.keys().filter(|f| !root.join(f).exists()).collect();
    if (!lower.is_empty() || !gone.is_empty()) && !update {
        for item in &lower {
            println!("note shell-hygiene: fewer findings than the baseline, {item}");
        }
        for file in &gone {
            println!("note shell-hygiene: {file} is in the baseline but no longer exists");
        }
        println!("note shell-hygiene: run `metaphor shell update` and commit the lower baseline");
    }

    if !findings.is_empty() {
        eprintln!("FAIL shell-hygiene: {} finding(s)", findings.len());
        for line in hygiene::render(&findings, baseline_rel, &args.see) {
            eprintln!("{line}");
        }
        return Ok(1);
    }
    println!(
        "ok   shell-hygiene: {} shell files ({} sourced fragments), shellcheck run on {}, baseline {} findings",
        shell.len(),
        shell.values().filter(|k| **k == ShellKind::Fragment).count(),
        scan.len(),
        baseline.values().sum::<u64>()
    );
    Ok(0)
}

/// `update`: write the baseline from the counts, refusing any count that rose. Returns the exit
/// status when the run stops here.
fn write_update(
    args: &ShellArgs,
    base_path: &Path,
    counts: &BTreeMap<String, u64>,
    baseline: &BTreeMap<String, u64>,
) -> Option<i32> {
    let rose: Vec<String> = counts
        .iter()
        .filter(|(f, n)| **n > baseline.get(*f).copied().unwrap_or(0))
        .map(|(f, n)| {
            format!(
                "{f}: {n} (baseline {})",
                baseline.get(f).copied().unwrap_or(0)
            )
        })
        .collect();
    if !rose.is_empty() {
        for item in &rose {
            eprintln!(
                "FAIL shell-hygiene --update: {item}; fix the new findings, a baseline never rises"
            );
        }
        for line in hygiene::fix_lines("baseline-rise-update", &args.baseline, &args.see) {
            eprintln!("{line}");
        }
        return Some(1);
    }
    if let Err(error) = std::fs::write(base_path, hygiene::baseline_text(counts)) {
        eprintln!("shell-hygiene: cannot write {}: {error}", args.baseline);
        return Some(2);
    }
    println!(
        "shell-hygiene: wrote {} ({} findings in {} of {} scripts)",
        args.baseline,
        counts.values().sum::<u64>(),
        counts.values().filter(|n| **n > 0).count(),
        counts.len()
    );
    None
}
