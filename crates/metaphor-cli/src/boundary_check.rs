//! `metaphor rust boundary`: scan the files the gate lists and hold both boundary baselines.

use crate::boundary::{
    self, is_core, is_test, Counts, Patterns, MAX_LINES, MIN_REASON, REASON_MARK,
};
use std::path::{Path, PathBuf};

/// What one run does.
pub struct Run {
    pub root: PathBuf,
    pub files: PathBuf,
    pub baseline: PathBuf,
    pub rules_baseline: PathBuf,
    pub mode: Mode,
    pub see: String,
}

pub enum Mode {
    Check,
    Report,
    /// Write the NS06 rows to the first file and the rule rows to the second.
    Write(PathBuf, PathBuf),
}

const CORE_HEAD: &str =
    "# NS06 boundary ratchet: imports of sqlx / axum / reqwest / std::env, wall-clock reads and\n\
# (src/domain only) anyhow, per folder and kind, in hand-written code. Counts may only go down;\n\
# the gate's update step rewrites it (`metaphor rust boundary --write`).\n\
# folder\tkind\tcount\n";
const RULES_HEAD: &str = "# Rule ratchets, in hand-written code: anyhow in src/application, presentation building adapters,\n\
# hand-built error bodies, environment reads and silent env defaults, failures dropped without a\n\
# stated reason, and files over 500 lines (one row per file, the count is its length). Counts may\n\
# only go down; the gate's update step rewrites it (`metaphor rust boundary --write`).\n\
# folder (or file)\tkind\tcount\n";

fn fix(kind: &str) -> String {
    let edge = |what: &str| {
        format!(
            "pass {what} in from the edge: take a repository trait, a `now` value or a config struct as an \
             argument and build the real one in src/bootstrap"
        )
    };
    match kind {
        "sqlx" => edge("the database call"),
        "axum" => edge("the HTTP type"),
        "reqwest" => edge("the outbound HTTP client"),
        "std_env" => edge("the environment read"),
        "clock" => "take `now` as an argument and read the clock at the edge (src/bootstrap or the caller), \
                    not with `Utc::now()` / `SystemTime::now()` inside the layer"
            .to_string(),
        "anyhow" => "return a thiserror enum (`<Name>Error`) instead of anyhow; anyhow belongs to src/main.rs \
                     and tests (NS03)"
            .to_string(),
        "infrastructure" => "build the adapter in src/bootstrap and hand the handler a service or port, so \
                             src/presentation never names `crate::infrastructure`"
            .to_string(),
        "repository_new" => "build the repository in src/bootstrap and hand the handler a service or port, so \
                             no handler calls `<Name>Repository::new(`"
            .to_string(),
        "error_json" => format!(
            "answer through `error_response` / `error_response_with` in {} instead of a hand-built \
             `json!({{\"error\": ..}})` body",
            boundary::ERROR_HELPER
        ),
        "error_fn" => format!(
            "delete the private `fn error_response..` and call the shared helper in {}",
            boundary::ERROR_HELPER
        ),
        "env_read" => "read the setting once in src/bootstrap or src/configuration and pass it in as a value; \
                       no `env::var(` / `from_env(` / dotenv here"
            .to_string(),
        "env_default" => "fail at start-up on a missing variable (return the error, or `.expect` it in \
                          src/bootstrap) instead of `.unwrap_or(..)` on an environment read"
            .to_string(),
        "swallowed" => format!(
            "handle or return the error, or state why it may be dropped with `// {REASON_MARK} <why, \
             {MIN_REASON} characters at least>` on the statement or the line above"
        ),
        "lines" => format!(
            "split the file below {MAX_LINES} lines by moving a cohesive part into a sibling file; a listed \
             file may shrink but never grow, and splitting into a new file still over the limit needs a \
             `Baseline-Raise:` trailer"
        ),
        "baseline_missing" => "restore the baseline files from the base branch (`git checkout origin/main -- \
                               <file>`), or write them with `--write`"
            .to_string(),
        _ => "pass `--files <files.tsv>` with `path<TAB>hand|generated<TAB>folder` rows of files that exist \
              (the gate builds it)"
            .to_string(),
    }
}

fn fix_lines(kinds: &[&str], see: &str) {
    let mut shown: Vec<&str> = Vec::new();
    for kind in kinds {
        if !shown.contains(kind) {
            shown.push(kind);
            eprintln!("  fix: {}", fix(kind));
            eprintln!("  see: {see}");
        }
    }
}

/// What a scan found: hand-written counts, generated counts, hand findings, stated reasons.
pub struct Scan {
    pub hand: Counts,
    pub generated: Counts,
    pub findings: Vec<(String, String, String)>,
    pub escaped: usize,
}

/// Read a file the way the guard reads sources: lossy UTF-8, `\r\n` and `\r` as `\n`.
fn read_source(path: &Path) -> std::io::Result<String> {
    let bytes = std::fs::read(path)?;
    Ok(String::from_utf8_lossy(&bytes)
        .replace("\r\n", "\n")
        .replace('\r', "\n"))
}

/// Scan every file the list names.
///
/// # Errors
/// An unreadable list or source file, or a list row that is not three fields.
pub fn scan(patterns: &Patterns, root: &Path, files: &Path) -> Result<Scan, String> {
    let list = std::fs::read_to_string(files).map_err(|e| {
        format!(
            "cannot read {}: {}",
            files.display(),
            crate::cmd_rust::reason(&e)
        )
    })?;
    let mut out = Scan {
        hand: Counts::new(),
        generated: Counts::new(),
        findings: Vec::new(),
        escaped: 0,
    };
    for line in list.lines().filter(|l| !l.trim().is_empty()) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [path, kind, folder] = fields.as_slice() else {
            return Err(format!(
                "{}: not `path<TAB>kind<TAB>folder`: {line}",
                files.display()
            ));
        };
        if is_test(path) {
            continue;
        }
        let src = read_source(&root.join(path))
            .map_err(|e| format!("cannot read {path}: {}", crate::cmd_rust::reason(&e)))?;
        let (hits, escaped) = patterns.file_hits(path, folder, &src);
        if *kind == "generated" {
            for (row, name, _) in hits {
                if name != "lines" {
                    *out.generated.entry((row, name.to_string())).or_default() += 1;
                }
            }
            continue;
        }
        out.escaped += escaped;
        for (row, name, n) in hits {
            let key = (row.clone(), name.to_string());
            if name == "lines" {
                out.hand.insert(key, n);
                out.findings
                    .push((row, name.to_string(), format!("{path} ({n} lines)")));
            } else {
                *out.hand.entry(key).or_default() += 1;
                out.findings
                    .push((row, name.to_string(), format!("{path}:{n}")));
            }
        }
    }
    Ok(out)
}

fn check(run: &Run, found: &Scan) -> i32 {
    let mut base = Counts::new();
    for file in [&run.baseline, &run.rules_baseline] {
        let shown = file
            .strip_prefix(&run.root)
            .unwrap_or(file)
            .display()
            .to_string();
        let full = run.root.join(file);
        let Ok(text) = std::fs::read_to_string(&full) else {
            eprintln!("FAIL boundary guard: {shown} is missing");
            fix_lines(&["baseline_missing"], &run.see);
            return 2;
        };
        match boundary::load(&text) {
            Ok(counts) => base.extend(counts),
            Err(err) => {
                eprintln!("FAIL boundary guard: cannot read {shown}: {err}");
                fix_lines(&["baseline_missing"], &run.see);
                return 2;
            }
        }
    }
    let keys: std::collections::BTreeSet<&(String, String)> =
        base.keys().chain(found.hand.keys()).collect();
    let (mut over, mut under) = (Vec::new(), Vec::new());
    for key in keys {
        let n = found.hand.get(key).copied().unwrap_or(0);
        let b = base.get(key).copied().unwrap_or(0);
        if n > b {
            over.push((key, n, b));
        } else if n < b {
            under.push((key, n, b));
        }
    }
    if !over.is_empty() {
        let mut kinds: Vec<&str> = Vec::new();
        for ((row, kind), n, b) in &over {
            eprintln!("FAIL boundary guard: {row} {kind}: {n} (baseline {b})");
            if kind != "lines" {
                let places = found
                    .findings
                    .iter()
                    .filter(|(r, k, _)| r == row && k == kind);
                for (_, _, place) in places.take(20) {
                    eprintln!("    {place}");
                }
            }
            if !kinds.contains(&kind.as_str()) {
                kinds.push(kind);
            }
        }
        fix_lines(&kinds, &run.see);
        return 1;
    }
    let hits: usize = found
        .hand
        .iter()
        .filter(|((_, k), _)| k != "lines")
        .map(|(_, v)| v)
        .sum();
    let long = found.hand.keys().filter(|(_, k)| k == "lines").count();
    println!(
        "ok   boundary guard (NS06 and rule ratchets): {hits} hand-written hits and {long} files over \
         {MAX_LINES} lines, none over the baselines; {} dropped failures carry a stated reason; generated \
         files, not ratcheted: {}",
        found.escaped,
        boundary::total(&found.generated)
    );
    if !under.is_empty() {
        println!("     the baselines can go down, rewrite them with the gate's update step and commit them:");
        for ((row, kind), n, b) in under {
            println!("       {row} {kind}: {b} -> {n}");
        }
    }
    0
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| {
        format!(
            "cannot write {}: {}",
            path.display(),
            crate::cmd_rust::reason(&e)
        )
    })
}

/// Run the check; the exit status is 0 nothing rose, 1 a count rose, 2 the check could not run.
#[must_use]
pub fn run(run: &Run) -> i32 {
    let Ok(patterns) = Patterns::new() else {
        eprintln!("FAIL boundary guard: a pattern does not compile");
        return 2;
    };
    let found = match scan(&patterns, &run.root, &run.files) {
        Ok(found) => found,
        Err(err) => {
            eprintln!("FAIL boundary guard: {err}");
            fix_lines(&["usage"], &run.see);
            return 2;
        }
    };
    match &run.mode {
        Mode::Check => check(run, &found),
        Mode::Report => {
            for (row, kind, place) in &found.findings {
                println!("{row}\t{kind}\t{place}");
            }
            println!("hand-written: {}", boundary::total(&found.hand));
            println!("dropped failures with a stated reason: {}", found.escaped);
            println!(
                "generated (not ratcheted): {}",
                boundary::total(&found.generated)
            );
            0
        }
        Mode::Write(core_file, rules_file) => {
            let (core, rules): (Counts, Counts) = found
                .hand
                .into_iter()
                .partition(|((row, kind), _)| is_core(row, kind));
            let written = write(core_file, &boundary::render(&core, CORE_HEAD))
                .and_then(|()| write(rules_file, &boundary::render(&rules, RULES_HEAD)));
            if let Err(err) = written {
                eprintln!("FAIL boundary guard: {err}");
                return 2;
            }
            0
        }
    }
}
