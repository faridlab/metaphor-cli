//! `metaphor rust`: the checks of a metaphor Rust service that no compiler or clippy lint holds.
//! Each check's logic lives in its own module; this file reads the inputs and prints the report.

use crate::{baseline_guard, boundary_check, inline_tests, mutants};
use clap::Subcommand;
use std::path::{Path, PathBuf};

/// The reference section on `metaphor rust`, used when `--see` is not given.
pub const DEFAULT_SEE: &str =
    "https://github.com/faridlab/metaphor-cli/blob/main/docs/cli-reference.md#metaphor-rust-inline-tests";

#[derive(Debug, Subcommand)]
pub enum RustCommand {
    /// Fail when a hand-written source file holds an inline test module (`#[cfg(test)] mod x { .. }`)
    InlineTests {
        /// The hand-written .rs files to check (the gate builds the list; generated files are left out)
        files: Vec<PathBuf>,
        /// The page each `see:` line points at
        #[arg(long, env = "METAPHOR_RUST_SEE")]
        see: Option<String>,
    },
    /// Hold the NS06 boundary and the rule ratchets of a metaphor service's hand-written code
    Boundary {
        /// `path<TAB>hand|generated<TAB>folder` per .rs file (the gate builds it from metaphor.codegen.yaml)
        #[arg(long)]
        files: PathBuf,
        /// The service's root, which the listed paths and baselines are relative to (default: here)
        #[arg(long, default_value = ".")]
        root: PathBuf,
        /// The NS06 baseline
        #[arg(long, default_value = "scripts/boundary-guard.baseline")]
        baseline: PathBuf,
        /// The rule-ratchet baseline
        #[arg(long, default_value = "scripts/boundary-guard.rules.baseline")]
        rules_baseline: PathBuf,
        /// Print every finding and the counts instead of checking
        #[arg(long, conflicts_with = "write")]
        report: bool,
        /// Write the current NS06 counts to this file (with --write-rules)
        #[arg(long, requires = "write_rules")]
        write: Option<PathBuf>,
        /// Write the current rule counts to this file (with --write)
        #[arg(long, requires = "write")]
        write_rules: Option<PathBuf>,
        /// The page each `see:` line points at
        #[arg(long, env = "METAPHOR_RUST_SEE")]
        see: Option<String>,
    },
    /// The parts of a mutation run around cargo-mutants: which files to mutate, and the report
    #[command(subcommand)]
    Mutants(MutantsCommand),
    /// Fail when a ratchet file rises against the base branch (the files are listed in metaphor.baseline.yaml)
    Baseline {
        /// The repository's root (default: the git checkout around the current folder)
        #[arg(long)]
        root: Option<PathBuf>,
        /// The list of guarded files (default: <root>/metaphor.baseline.yaml)
        #[arg(long)]
        config: Option<PathBuf>,
        /// Check this commit instead of the working tree (the pre-push hook passes each pushed commit)
        #[arg(long)]
        rev: Option<String>,
        /// Check a proposed file in place of a guarded one, and only that file: <guarded path>=<file>
        #[arg(long, value_name = "PATH=FILE")]
        candidate: Vec<String>,
        /// When nothing rose, write each candidate over its guarded file (keeping that file's header)
        #[arg(long, requires = "candidate")]
        write: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum MutantsCommand {
    /// Print the hand-written, non-test .rs files of the folders, one per line (for `cargo mutants --file`)
    Files {
        /// The service's root (default: here)
        #[arg(long, default_value = ".")]
        root: PathBuf,
        /// The folders to list, comma-separated
        #[arg(long, default_value = "src/domain")]
        folders: String,
    },
    /// Print a Markdown report of a cargo-mutants run: totals, and every surviving mutant by file
    Report {
        /// The run's `mutants.out` folder (it holds outcomes.json)
        folder: PathBuf,
        /// The report's heading
        #[arg(long, default_value = "Mutation run")]
        title: String,
        /// How long the run took, printed under the totals
        #[arg(long, default_value = "")]
        elapsed: String,
        /// How many files the survivor ranking shows
        #[arg(long, default_value_t = 10)]
        top: usize,
    },
}

fn mutants_files(root: &Path, folders: &str) -> i32 {
    let folders: Vec<String> = folders
        .split(',')
        .filter(|f| !f.is_empty())
        .map(|f| f.trim_matches('/').to_string())
        .collect();
    match mutants::files(root, &folders) {
        Ok(found) => {
            println!("{}", found.join("\n"));
            0
        }
        Err(message) => {
            eprintln!("metaphor rust mutants files: {message}");
            2
        }
    }
}

fn mutants_report(folder: &Path, options: &mutants::ReportOptions) -> i32 {
    let path = folder.join("outcomes.json");
    let parsed = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {}", path.display(), reason(&e)))
        .and_then(|text| {
            serde_json::from_str(&text).map_err(|e| format!("{} is not JSON: {e}", path.display()))
        })
        .and_then(|value| mutants::report(&value, options));
    match parsed {
        Ok(markdown) => {
            // A blank line ends the report, as the weekly run's report file always had.
            println!("{markdown}");
            0
        }
        Err(message) => {
            eprintln!("metaphor rust mutants report: {message}");
            2
        }
    }
}

const INLINE_FIX: &str =
    "move the body of each `mod <name> { .. }` into <stem>_tests.rs beside the \
     file and declare it with `#[cfg(test)] #[path = \"<stem>_tests.rs\"] mod tests;`";
const UNREADABLE_FIX: &str = "pass the paths of existing hand-written .rs files (the gate builds \
     the list); a file deleted on this branch is dropped from it";

fn fix_lines(fix: &str, see: &str) {
    eprintln!("  fix: {fix}");
    eprintln!("  see: {see}");
}

/// The reason an OS error gives, without Rust's `(os error N)` suffix.
pub(crate) fn reason(error: &std::io::Error) -> String {
    let text = error.to_string();
    match text.rfind(" (os error ") {
        Some(at) if text.ends_with(')') => text[..at].to_string(),
        _ => text,
    }
}

fn inline_tests_check(files: &[PathBuf], see: &str) -> i32 {
    let mut found = Vec::new();
    for path in files {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!(
                    "FAIL inline test guard: cannot read {}: {}",
                    path.display(),
                    reason(&error)
                );
                fix_lines(UNREADABLE_FIX, see);
                return 2;
            }
        };
        let text = String::from_utf8_lossy(&bytes);
        for (line, name) in inline_tests::inline_test_modules(&text) {
            found.push(format!("{}:{line}: mod {name} {{ ... }}", path.display()));
        }
    }
    if found.is_empty() {
        println!(
            "ok   inline test modules: none in {} hand-written files",
            files.len()
        );
        return 0;
    }
    eprintln!(
        "FAIL inline test modules: move each body into a sibling file and declare it as\n       \
         #[cfg(test)]\n       #[path = \"<stem>_tests.rs\"]\n       mod tests;"
    );
    for line in &found {
        eprintln!("  {line}");
    }
    fix_lines(INLINE_FIX, see);
    1
}

const CONFIG_FIX: &str = "list the ratchet files in metaphor.baseline.yaml at the repository root \
     (`guarded:` entries of path, format, fix and see; `gate_files:` patterns), or pass --config";

fn baseline_stop(message: &str, fix: &str) -> i32 {
    eprintln!("FAIL baseline guard: {message}");
    fix_lines(fix, baseline_guard::DEFAULT_SEE);
    2
}

fn baseline(
    root: Option<&Path>,
    config: Option<&Path>,
    rev: Option<String>,
    candidates: &[String],
    write: bool,
) -> i32 {
    let root = if let Some(root) = root {
        root.to_path_buf()
    } else {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let top = crate::dit_tracker::clean_command("git", &["rev-parse", "--show-toplevel"], &cwd)
            .output()
            .ok()
            .filter(|out| out.status.success());
        let Some(top) = top else {
            return baseline_stop(
                "not inside a git checkout",
                "run it inside the repository's checkout, or pass --root",
            );
        };
        PathBuf::from(String::from_utf8_lossy(&top.stdout).trim())
    };
    let config_path =
        config.map_or_else(|| root.join(baseline_guard::CONFIG_FILE), Path::to_path_buf);
    let (loaded, gate_files) = match baseline_guard::Config::load(&config_path) {
        Ok(loaded) => loaded,
        Err(err) => {
            return baseline_stop(
                &format!("cannot read {}: {err}", config_path.display()),
                CONFIG_FIX,
            )
        }
    };
    let mut proposed = Vec::new();
    for given in candidates {
        let (path, file) = given.split_once('=').unwrap_or((given, ""));
        if file.is_empty() || !loaded.guarded.iter().any(|g| g.path == path) {
            return baseline_stop(
                &format!("--candidate needs <guarded path>=<file>, got {given}"),
                &format!(
                    "name a guarded file of {} before the `=`",
                    config_path.display()
                ),
            );
        }
        match std::fs::read_to_string(file) {
            Ok(text) => proposed.push((path.to_string(), text)),
            Err(error) => {
                return baseline_stop(
                    &format!("cannot read the candidate {file}: {}", reason(&error)),
                    "pass the file the update step wrote",
                )
            }
        }
    }
    let run = baseline_guard::Run {
        root,
        rev,
        candidates: proposed,
        write,
    };
    baseline_guard::run(&run, &loaded, &gate_files)
}

const BOUNDARY_SEE: &str =
    "https://github.com/faridlab/metaphor-cli/blob/main/docs/cli-reference.md#metaphor-rust-boundary";

/// Run one `metaphor rust` check; the exit status is 0 clean, 1 findings, 2 not run.
#[must_use]
pub fn run(command: &RustCommand) -> i32 {
    match command {
        RustCommand::InlineTests { files, see } => {
            inline_tests_check(files, see.as_deref().unwrap_or(DEFAULT_SEE))
        }
        RustCommand::Boundary {
            files,
            root,
            baseline,
            rules_baseline,
            report,
            write,
            write_rules,
            see,
        } => {
            let mode = match (write, write_rules) {
                (Some(core), Some(rules)) => {
                    boundary_check::Mode::Write(core.clone(), rules.clone())
                }
                _ if *report => boundary_check::Mode::Report,
                _ => boundary_check::Mode::Check,
            };
            boundary_check::run(&boundary_check::Run {
                root: root.clone(),
                files: files.clone(),
                baseline: baseline.clone(),
                rules_baseline: rules_baseline.clone(),
                mode,
                see: see.clone().unwrap_or_else(|| BOUNDARY_SEE.to_string()),
            })
        }
        RustCommand::Mutants(MutantsCommand::Files { root, folders }) => {
            mutants_files(root, folders)
        }
        RustCommand::Mutants(MutantsCommand::Report {
            folder,
            title,
            elapsed,
            top,
        }) => mutants_report(
            folder,
            &mutants::ReportOptions {
                title,
                elapsed,
                top: *top,
            },
        ),
        RustCommand::Baseline {
            root,
            config,
            rev,
            candidate,
            write,
        } => baseline(
            root.as_deref(),
            config.as_deref(),
            rev.clone(),
            candidate,
            *write,
        ),
    }
}
