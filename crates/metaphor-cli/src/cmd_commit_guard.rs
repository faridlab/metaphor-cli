//! `metaphor commit-guard`: refuse planning shorthand and AI attribution in commit messages
//! and in the comments a change adds. Run by a repository's `commit-msg` and `pre-push` hooks.
//!
//! Exit status: 0 clean, 1 a finding, 2 a usage error (clap). When git or a file cannot be
//! read the guard says so and lets the action through: a broken checker never blocks work.

use crate::commit_guard::{self, Finding, Rules};
use clap::Subcommand;
use std::io::Read;
use std::path::PathBuf;
use std::process::Command;

const ZERO_SHA: &str = "0000000000000000000000000000000000000000";

#[derive(Subcommand, Debug)]
pub enum CommitGuardMode {
    /// Check a commit message file (the commit-msg hook's argument)
    CommitMsg {
        /// The message file git passes to the hook
        file: PathBuf,
    },
    /// Check only the comment lines a diff range adds (`<base>...<head>`)
    AddedComments {
        /// The range, as `git diff` takes it
        range: String,
    },
    /// Read git's pre-push lines on stdin and check what is pushed against the remote's main
    PrePush {
        /// The remote's name, as git passes it to the hook
        #[arg(default_value = "origin")]
        remote: String,
        /// The remote's URL, as git passes it to the hook (not used)
        url: Option<String>,
    },
    /// Report hits over existing commit messages (tuning and audit; never rewrites anything)
    History {
        /// How many commits to read
        #[arg(short = 'n', default_value_t = 300)]
        count: usize,
        /// Where to start
        #[arg(default_value = "HEAD")]
        rev: String,
    },
}

/// Why a check could not run. The guard reports it and lets the action through.
#[derive(Debug)]
enum GuardError {
    Git(String),
    Read(std::io::Error),
    Pattern(Box<fancy_regex::Error>),
}

impl std::fmt::Display for GuardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Git(message) => write!(f, "{message}"),
            Self::Read(error) => write!(f, "{error}"),
            Self::Pattern(error) => write!(f, "a pattern does not compile: {error}"),
        }
    }
}

/// Run one mode and return the process exit status.
#[must_use]
pub fn run(mode: &CommitGuardMode, see: &str) -> i32 {
    match check(mode, see) {
        Ok(status) => status,
        Err(error) => {
            eprintln!("commit-guard: could not check ({error}); not blocking");
            0
        }
    }
}

fn check(mode: &CommitGuardMode, see: &str) -> Result<i32, GuardError> {
    let rules = Rules::compile().map_err(GuardError::Pattern)?;
    match mode {
        CommitGuardMode::CommitMsg { file } => {
            let bytes = std::fs::read(file).map_err(GuardError::Read)?;
            let message = String::from_utf8_lossy(&bytes);
            Ok(report(
                &commit_guard::check_message(&rules, &message),
                "the commit message",
                see,
            ))
        }
        CommitGuardMode::AddedComments { range } => Ok(report(
            &added_comments(&rules, range)?,
            "an added comment",
            see,
        )),
        CommitGuardMode::PrePush { remote, .. } => {
            let mut pushed = String::new();
            std::io::stdin()
                .read_to_string(&mut pushed)
                .map_err(GuardError::Read)?;
            Ok(report(
                &check_push(&rules, remote, &pushed)?,
                "the pushed change",
                see,
            ))
        }
        CommitGuardMode::History { count, rev } => {
            let findings = check_history(&rules, *count, rev)?;
            for line in commit_guard::render(&findings, see) {
                println!("{line}");
            }
            println!("commit-guard: {} finding(s)", findings.len());
            Ok(i32::from(!findings.is_empty()))
        }
    }
}

fn report(findings: &[Finding], what: &str, see: &str) -> i32 {
    if findings.is_empty() {
        return 0;
    }
    eprintln!("commit-guard: {what} has planning shorthand or an attribution line:");
    for line in commit_guard::render(findings, see) {
        eprintln!("{line}");
    }
    eprintln!(
        "commit-guard: write what the change is and why, in plain words a reader can follow in a year (see {see})."
    );
    1
}

/// Run git and return what it printed. `strict` turns a failing git into an error; otherwise
/// a failure reads as empty output, for the probes that expect to fail.
fn git(args: &[&str], strict: bool) -> Result<String, GuardError> {
    let output = Command::new("git")
        .args(["-c", "core.quotepath=false"])
        .args(args)
        .output()
        .map_err(|error| GuardError::Git(format!("git {}: {error}", args.join(" "))))?;
    if !output.status.success() {
        if strict {
            return Err(GuardError::Git(format!(
                "git {} failed: {}",
                args.join(" "),
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        return Ok(String::new());
    }
    String::from_utf8(output.stdout).map_err(|_| {
        GuardError::Git(format!(
            "git {} printed text that is not UTF-8",
            args.join(" ")
        ))
    })
}

fn added_comments(rules: &Rules, range: &str) -> Result<Vec<Finding>, GuardError> {
    let diff = git(
        &[
            "diff",
            "--unified=0",
            "--no-color",
            "--no-ext-diff",
            "--diff-filter=ACMR",
            range,
            "--",
        ],
        true,
    )?;
    Ok(commit_guard::check_added_comments(rules, &diff))
}

fn messages_of(rules: &Rules, shas: &str) -> Result<Vec<Finding>, GuardError> {
    let mut findings = Vec::new();
    for sha in shas.split_whitespace() {
        let message = git(&["show", "-s", "--format=%B", sha], true)?;
        let short = sha.get(..10).unwrap_or(sha);
        findings.extend(
            commit_guard::check_message(rules, &message)
                .into_iter()
                .map(|f| Finding {
                    place: format!("{short} {}", f.place),
                    ..f
                }),
        );
    }
    Ok(findings)
}

fn remote_main(remote: &str) -> Result<Option<String>, GuardError> {
    for candidate in [
        format!("refs/remotes/{remote}/main"),
        "refs/remotes/origin/main".to_string(),
        "refs/heads/main".to_string(),
    ] {
        if !git(&["rev-parse", "--verify", "--quiet", &candidate], false)?
            .trim()
            .is_empty()
        {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

fn check_push(rules: &Rules, remote: &str, pushed: &str) -> Result<Vec<Finding>, GuardError> {
    let Some(base) = remote_main(remote)? else {
        println!("commit-guard: no main branch to compare with; pushed range not checked");
        return Ok(Vec::new());
    };
    let mut findings = Vec::new();
    for line in commit_guard::split_lines(pushed) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        let [local_ref, local_sha, _, _, ..] = parts.as_slice() else {
            continue;
        };
        if *local_sha == ZERO_SHA || local_ref.starts_with("refs/tags/") {
            continue;
        }
        // Messages: only commits main does not already hold, so history merged in from main is
        // never judged again.
        let shas = git(
            &["rev-list", "--no-merges", local_sha, "--not", &base],
            false,
        )?;
        findings.extend(messages_of(rules, &shas)?);
        findings.extend(added_comments(rules, &format!("{base}...{local_sha}"))?);
    }
    Ok(findings)
}

fn check_history(rules: &Rules, count: usize, rev: &str) -> Result<Vec<Finding>, GuardError> {
    let shas = git(&["rev-list", &format!("--max-count={count}"), rev], true)?;
    messages_of(rules, &shas)
}
