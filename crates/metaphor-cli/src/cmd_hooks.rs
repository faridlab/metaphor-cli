//! `metaphor hooks check`: report the workspace's repositories whose git hooks do not run.
//!
//! Exit status: 0 when every repository runs its hooks (or is exempt), 1 when one does not.

use crate::git_hooks::{self, RepoReport, Verdict};
use anyhow::Result;
use clap::Subcommand;
use std::path::{Path, PathBuf};

#[derive(Subcommand, Debug)]
pub enum HooksCommand {
    /// Check that the workspace and each working clone in it run their git hooks
    Check {
        /// Print only the repositories with a problem
        #[arg(long)]
        quiet: bool,
        /// Emit machine-readable JSON
        #[arg(long)]
        json: bool,
        /// Check only the repository at this path (with its exemption from metaphor.yaml)
        #[arg(long, value_name = "DIR")]
        path: Option<PathBuf>,
    },
}

/// Run the command and return the process exit status.
///
/// # Errors
/// No `metaphor.yaml` above the current folder, or one that does not parse.
pub fn run(command: &HooksCommand) -> Result<i32> {
    let HooksCommand::Check { quiet, json, path } = command;
    let cwd = std::env::current_dir()?;
    let (_, found_root) = metaphor_workspace::find_and_load(&cwd)?;
    let root = git_hooks::main_checkout(&found_root);
    let (manifest, root) = metaphor_workspace::find_and_load(&root)?;
    let mut reports = git_hooks::check_workspace(&manifest, &root);
    if let Some(only) = path {
        let wanted = canonical(only);
        reports.retain(|report| canonical(&report.path) == wanted);
        if reports.is_empty() {
            reports.push(RepoReport {
                name: only.display().to_string(),
                path: only.clone(),
                kind: "clone",
                verdict: git_hooks::inspect(only, None),
            });
        }
    }
    let off = reports
        .iter()
        .filter(|report| matches!(report.verdict, Verdict::Off(_)))
        .count();
    if *json {
        print_json(&reports)?;
    } else {
        print_text(&reports, *quiet);
        if off > 0 {
            eprintln!("hooks check: {off} repo(s) run no git hooks, so their commit and push checks do not run.");
        }
    }
    Ok(i32::from(off > 0))
}

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn print_text(reports: &[RepoReport], quiet: bool) {
    for report in reports {
        match &report.verdict {
            Verdict::Runs if !quiet => println!(
                "ok      {} ({}): core.hooksPath = .githooks, hooks executable",
                report.name, report.kind
            ),
            Verdict::Exempt(reason) if !quiet => println!("exempt  {}: {reason}", report.name),
            Verdict::Off(problems) => {
                println!(
                    "FAIL    {} ({}): {}",
                    report.name,
                    report.kind,
                    problems.join("; ")
                );
                println!("        fix: {}", git_hooks::fix_for(&report.path));
            }
            _ => {}
        }
    }
}

fn print_json(reports: &[RepoReport]) -> Result<()> {
    let repos: Vec<serde_json::Value> = reports
        .iter()
        .map(|report| {
            let (status, problems, reason) = match &report.verdict {
                Verdict::Runs => ("ok", Vec::new(), None),
                Verdict::Exempt(reason) => ("exempt", Vec::new(), Some(reason.clone())),
                Verdict::Off(problems) => ("fail", problems.clone(), None),
            };
            serde_json::json!({
                "name": report.name,
                "path": report.path.display().to_string(),
                "kind": report.kind,
                "status": status,
                "problems": problems,
                "reason": reason,
                "fix": (status == "fail").then(|| git_hooks::fix_for(&report.path)),
            })
        })
        .collect();
    let payload = crate::json_envelope(serde_json::json!({ "repos": repos }));
    println!("{}", serde_json::to_string_pretty(&payload)?);
    Ok(())
}
