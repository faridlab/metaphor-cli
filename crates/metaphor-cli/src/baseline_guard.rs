//! `metaphor rust baseline`: no ratchet file may rise against the base branch.
//!
//! A repository keeps ratchets, files that record how much known debt is allowed. Each may only go
//! down, but each is a plain file the same change can edit, so without this check a change could
//! raise a count and pass its own gate. The guarded files, how each is written and how to lower
//! each are listed in the repository's `metaphor.baseline.yaml`; the comparison is in
//! `baseline_measure`. The only escape is a `Baseline-Raise: <file>: <why>` trailer on a commit of
//! the branch, which passes that file and prints the raise loudly on every run.

use crate::baseline_measure::{self, Format, Measures};
use crate::dit_tracker::clean_command;
use fancy_regex::Regex;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const CONFIG_FILE: &str = "metaphor.baseline.yaml";
pub const TRAILER: &str = "Baseline-Raise";
const MIN_REASON: usize = 15;
pub const DEFAULT_SEE: &str =
    "https://github.com/faridlab/metaphor-cli/blob/main/docs/cli-reference.md#metaphor-rust-baseline";

/// The repository's `metaphor.baseline.yaml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// The branch every ratchet is held to.
    #[serde(default = "default_base")]
    pub base: String,
    /// The page the guard's own failures point at (a deleted file, a bad trailer, no base).
    #[serde(default)]
    pub see: Option<String>,
    pub guarded: Vec<Guarded>,
    /// Patterns (whole path) of the files that make up the gate: a change to one is always named.
    #[serde(default)]
    pub gate_files: Vec<String>,
}

/// One ratchet file, how it is written, and what to do when it rises.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Guarded {
    pub path: String,
    pub format: Format,
    pub fix: String,
    pub see: String,
}

fn default_base() -> String {
    "origin/main".to_string()
}

impl Config {
    /// Read and check a config file.
    ///
    /// # Errors
    /// A missing or unreadable file, a YAML error, no guarded file, a path listed twice, or a
    /// gate-file pattern that does not compile.
    pub fn load(path: &Path) -> Result<(Config, Vec<Regex>), String> {
        let text = std::fs::read_to_string(path).map_err(|e| crate::cmd_rust::reason(&e))?;
        let config: Config = serde_yaml::from_str(&text).map_err(|e| e.to_string())?;
        if config.guarded.is_empty() {
            return Err("`guarded` lists no file".to_string());
        }
        let mut seen = std::collections::BTreeSet::new();
        for g in &config.guarded {
            if !seen.insert(g.path.as_str()) {
                return Err(format!("`{}` is listed twice", g.path));
            }
        }
        let gate = config
            .gate_files
            .iter()
            .map(|p| {
                Regex::new(&format!("^(?:{p})$")).map_err(|e| format!("gate_files `{p}`: {e}"))
            })
            .collect::<Result<_, _>>()?;
        Ok((config, gate))
    }

    fn guarded(&self, path: &str) -> Option<&Guarded> {
        self.guarded.iter().find(|g| g.path == path)
    }
}

/// What one run checks.
pub struct Run {
    pub root: PathBuf,
    pub rev: Option<String>,
    /// Proposed files, guarded path to its text, in the order given; only these are checked.
    pub candidates: Vec<(String, String)>,
    pub write: bool,
}

/// A failure kind of the guard's own (a rise has the fix of its file).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Deleted,
    BadTrailer,
    NoBase,
    GitFailed,
    Unreadable,
}

struct Guard<'a> {
    root: &'a Path,
    config: &'a Config,
    see: String,
}

impl Guard<'_> {
    fn fix(&self, kind: Kind) -> String {
        let base = &self.config.base;
        let remote = base.split('/').next().unwrap_or("origin");
        match kind {
            Kind::Deleted => format!(
                "restore the deleted file (`git checkout {base} -- <file>`); a ratchet file is lowered by \
                 editing it, never by removing it"
            ),
            Kind::BadTrailer => format!(
                "write the trailer as `{TRAILER}: <a guarded file of the list above>: <reason of \
                 {MIN_REASON} characters at least>`, one per raised file"
            ),
            Kind::NoBase => format!("run `git fetch {remote}` so {base} exists, then run the guard again"),
            Kind::GitFailed => format!(
                "run it inside the repository's checkout with the commit or ref you named present locally \
                 (`git fetch {remote}`), then retry"
            ),
            Kind::Unreadable => format!(
                "restore the file's format (`git checkout {base} -- <file>` shows the last good copy) and \
                 make the edit again by lowering a number or removing an entry"
            ),
        }
    }

    fn fix_lines(&self, kinds: &[Kind]) {
        let mut shown = Vec::new();
        for kind in kinds {
            if !shown.contains(kind) {
                shown.push(*kind);
                eprintln!("  fix: {}", self.fix(*kind));
                eprintln!("  see: {}", self.see);
            }
        }
    }

    /// git's output, or None when it failed and `check` is off. A failure with `check` on is
    /// reported and ends the run (exit 2).
    fn git(&self, args: &[&str], check: bool) -> Result<Option<String>, i32> {
        let out = clean_command("git", args, self.root).output();
        match out {
            Ok(out) if out.status.success() => {
                Ok(Some(String::from_utf8_lossy(&out.stdout).into_owned()))
            }
            Ok(_) | Err(_) if !check => Ok(None),
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr);
                eprintln!(
                    "FAIL baseline guard: git {}: {}",
                    args.join(" "),
                    err.trim()
                );
                self.fix_lines(&[Kind::GitFailed]);
                Err(2)
            }
            Err(error) => {
                eprintln!("FAIL baseline guard: git {}: {error}", args.join(" "));
                self.fix_lines(&[Kind::GitFailed]);
                Err(2)
            }
        }
    }

    /// A file's text at a commit, or in the working tree when `rev` is None; None when absent.
    fn read_at(&self, rev: Option<&str>, path: &str) -> Result<Option<String>, i32> {
        match rev {
            None => {
                let full = self.root.join(path);
                if !full.exists() {
                    return Ok(None);
                }
                std::fs::read_to_string(&full).map(Some).map_err(|e| {
                    eprintln!(
                        "FAIL baseline guard: cannot read {path}: {}",
                        crate::cmd_rust::reason(&e)
                    );
                    self.fix_lines(&[Kind::Unreadable]);
                    2
                })
            }
            Some(rev) => self.git(&["show", &format!("{rev}:{path}")], false),
        }
    }

    fn measure(&self, guarded: &Guarded, text: Option<&str>) -> Result<Option<Measures>, i32> {
        let Some(text) = text else { return Ok(None) };
        baseline_measure::measure(guarded.format, text)
            .map(Some)
            .map_err(|err| {
                eprintln!("FAIL baseline guard: cannot read {}: {err}", guarded.path);
                self.fix_lines(&[Kind::Unreadable]);
                2
            })
    }
}

/// `(commit, path, reason)` of every trailer in `git log` output written with
/// `%h%x1f%(trailers:key=..,valueonly,separator=%x1e)%x1d`.
#[must_use]
pub fn parse_trailers(log: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for record in log.split('\x1d') {
        let Some((sha, values)) = record.trim_matches('\n').split_once('\x1f') else {
            continue;
        };
        for value in values.split('\x1e') {
            let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
            if value.is_empty() {
                continue;
            }
            let (path, reason) = value.split_once(':').unwrap_or((&value, ""));
            out.push((
                sha.to_string(),
                path.trim().to_string(),
                reason.trim().to_string(),
            ));
        }
    }
    out
}

/// The leading `#` lines of `current` above the body of `candidate` (its own leading comments
/// dropped), so a hand-written header survives a rewrite. No current file: the candidate as is.
#[must_use]
pub fn rewritten(current: Option<&str>, candidate: &str) -> String {
    let Some(current) = current else {
        return candidate.to_string();
    };
    let header: String = current
        .split_inclusive('\n')
        .take_while(|l| l.starts_with('#'))
        .collect();
    let mut body = candidate
        .split_inclusive('\n')
        .skip_while(|l| l.starts_with('#'));
    let mut out = header;
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.extend(body.by_ref());
    out
}

/// Run the guard; the exit status is 0 nothing rose (or every raise carries a trailer), 1 a count
/// rose, 2 the check could not run.
#[must_use]
pub fn run(run: &Run, config: &Config, gate_files: &[Regex]) -> i32 {
    let guard = Guard {
        root: &run.root,
        config,
        see: config
            .see
            .clone()
            .unwrap_or_else(|| DEFAULT_SEE.to_string()),
    };
    match check(&guard, run, gate_files) {
        Ok(status) | Err(status) => status,
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "one pass in the order the report is printed"
)]
fn check(guard: &Guard, run: &Run, gate_files: &[Regex]) -> Result<i32, i32> {
    let config = guard.config;
    let base = config.base.as_str();
    if guard
        .git(
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{base}^{{commit}}"),
            ],
            false,
        )?
        .is_none()
    {
        let remote = base.split('/').next().unwrap_or("origin");
        eprintln!("FAIL baseline guard: {base} is not known here; run `git fetch {remote}` first");
        guard.fix_lines(&[Kind::NoBase]);
        return Err(2);
    }
    let tip = run.rev.as_deref().unwrap_or("HEAD");
    let merge_base = guard
        .git(&["merge-base", base, tip], true)?
        .unwrap_or_default()
        .trim()
        .to_string();

    let paths: Vec<&str> = if run.candidates.is_empty() {
        config.guarded.iter().map(|g| g.path.as_str()).collect()
    } else {
        run.candidates.iter().map(|(p, _)| p.as_str()).collect()
    };
    let mut raised: Vec<(&str, Vec<String>)> = Vec::new();
    let mut notes = Vec::new();
    let mut deleted = Vec::new();
    for path in &paths {
        let Some(guarded) = config.guarded(path) else {
            continue;
        };
        let head_text = match run.candidates.iter().find(|(p, _)| p == path) {
            Some((_, text)) => Some(text.clone()),
            None => guard.read_at(run.rev.as_deref(), path)?,
        };
        let Some(main_text) = guard.read_at(Some(base), path)? else {
            notes.push(format!(
                "note baseline guard: {path} is not on {base}; nothing to compare, not a rise"
            ));
            continue;
        };
        let Some(head_text) = head_text else {
            raised.push((
                path,
                vec![format!("{path}: deleted, while {base} holds it")],
            ));
            deleted.push(*path);
            continue;
        };
        let head = guard
            .measure(guarded, Some(&head_text))?
            .unwrap_or_default();
        let main = guard
            .measure(guarded, Some(&main_text))?
            .unwrap_or_default();
        let at_merge_base = if merge_base.is_empty() {
            None
        } else {
            guard.read_at(Some(&merge_base), path)?
        };
        let mb = guard.measure(guarded, at_merge_base.as_deref())?;
        let found = baseline_measure::rises(path, guarded.format, &head, &main, mb.as_ref());
        if !found.is_empty() {
            raised.push((path, found));
        }
    }

    // The escape: a trailer per raised file, in a commit on this branch.
    let mut excused: BTreeMap<&str, Vec<(String, String)>> = BTreeMap::new();
    let mut unused = Vec::new();
    let mut bad = Vec::new();
    if !merge_base.is_empty() {
        let format =
            format!("--format=%h%x1f%(trailers:key={TRAILER},valueonly,separator=%x1e)%x1d");
        let log = guard
            .git(&["log", &format, &format!("{merge_base}..{tip}")], true)?
            .unwrap_or_default();
        for (sha, path, reason) in parse_trailers(&log) {
            if config.guarded(&path).is_none() {
                let all: Vec<&str> = config.guarded.iter().map(|g| g.path.as_str()).collect();
                bad.push(format!(
                    "{sha}: `{TRAILER}: {path}: ...` names no guarded file ({})",
                    all.join(", ")
                ));
            } else if reason.chars().count() < MIN_REASON {
                bad.push(format!(
                    "{sha}: `{TRAILER}: {path}:` needs a reason of at least {MIN_REASON} characters"
                ));
            } else if let Some((p, _)) = raised.iter().find(|(p, _)| *p == path) {
                excused.entry(p).or_default().push((sha, reason));
            } else if paths.contains(&path.as_str()) {
                unused.push(format!(
                    "{sha}: {path} (no count in it rose; the trailer is not needed)"
                ));
            }
        }
    }

    for note in &notes {
        println!("{note}");
    }
    for b in &bad {
        eprintln!("FAIL baseline guard: bad trailer {b}");
    }
    if !bad.is_empty() {
        guard.fix_lines(&[Kind::BadTrailer]);
    }
    for u in &unused {
        println!("note baseline guard: unused {TRAILER} trailer {u}");
    }

    let mut status = i32::from(!bad.is_empty());
    let mut failed: Vec<&str> = Vec::new();
    for (path, found) in &raised {
        if let Some(reasons) = excused.get(path) {
            let bar = "!".repeat(96);
            eprintln!("{bar}");
            eprintln!("!!! BASELINE RAISED with an explicit {TRAILER} trailer: {path}");
            for f in found {
                eprintln!("!!!   {f}");
            }
            for (sha, reason) in reasons {
                eprintln!("!!!   commit {sha}: {reason}");
            }
            eprintln!(
                "!!! State this raise in the PR. The coordinator reports every raise to the owner."
            );
            eprintln!("{bar}");
        } else {
            status = 1;
            for f in found {
                eprintln!("FAIL baseline guard: {f}");
            }
            eprintln!("     counts in {path} may only go down. Fix the new findings; if the raise is truly");
            eprintln!("     intended, add a trailer to a commit on this branch, stated in the PR:");
            eprintln!("       {TRAILER}: {path}: <why this debt is accepted>");
            failed.push(path);
        }
    }
    let mut deleted_explained = false;
    for path in failed {
        if deleted.contains(&path) {
            if !deleted_explained {
                deleted_explained = true;
                guard.fix_lines(&[Kind::Deleted]);
            }
        } else if let Some(g) = config.guarded(path) {
            eprintln!("  fix: {}", g.fix);
            eprintln!("  see: {}", g.see);
        }
    }

    // The gate's own files: allowed to change, never silently.
    if run.candidates.is_empty() && !merge_base.is_empty() {
        let mut changed: Vec<String> = guard
            .git(&["diff", "--name-only", &merge_base, tip], true)?
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_string)
            .collect();
        if run.rev.is_none() {
            let dirty = guard
                .git(&["diff", "--name-only", "HEAD"], true)?
                .unwrap_or_default();
            changed.extend(dirty.split_whitespace().map(str::to_string));
        }
        changed.sort();
        changed.dedup();
        let gate: Vec<&str> = changed
            .iter()
            .filter(|p| gate_files.iter().any(|re| re.is_match(p).unwrap_or(false)))
            .map(String::as_str)
            .collect();
        if !gate.is_empty() {
            println!(
                "note baseline guard: this branch changes the gate itself ({}); say so in the PR",
                gate.join(", ")
            );
        }
    }

    if status == 0 {
        let place = run
            .rev
            .as_ref()
            .map_or_else(|| "the working tree".to_string(), |r| format!("commit {r}"));
        if excused.is_empty() {
            println!(
                "ok   baseline guard: no ratchet rose in {place} against {base} ({})",
                paths.join(", ")
            );
        } else {
            let names: Vec<&str> = excused.keys().copied().collect();
            println!(
                "ok   baseline guard: {place} against {base}: RAISED with a trailer: {}; nothing else rose",
                names.join(", ")
            );
        }
        if run.write {
            for (path, text) in &run.candidates {
                let full = guard.root.join(path);
                let current = std::fs::read_to_string(&full).ok();
                if let Err(error) = std::fs::write(&full, rewritten(current.as_deref(), text)) {
                    eprintln!(
                        "FAIL baseline guard: cannot write {path}: {}",
                        crate::cmd_rust::reason(&error)
                    );
                    return Err(2);
                }
                println!("ok   baseline guard: wrote {path}");
            }
        }
    } else if run.write {
        let names: Vec<&str> = run.candidates.iter().map(|(p, _)| p.as_str()).collect();
        eprintln!(
            "FAIL baseline guard: --write refused; {} unchanged",
            names.join(", ")
        );
    }
    Ok(status)
}

#[cfg(test)]
#[path = "baseline_guard_tests.rs"]
mod tests;
