//! Whether the workspace and each working clone in it run their git hooks.
//!
//! A clone whose `core.hooksPath` does not point at its `.githooks` folder runs no commit-msg
//! check and no pre-push gate, and nothing says so. `metaphor hooks check` and `metaphor doctor`
//! report, per repository:
//!
//! - `core.hooksPath` is `.githooks` (or the absolute path of the repository's own folder);
//! - the `.githooks` folder exists and holds at least a `pre-push` hook;
//! - every hook in it that git runs by name is executable. Helpers the hooks source need not be.
//!
//! A project that carries no hooks on purpose says why under `git_hooks: exempt:` in
//! `metaphor.yaml`, and is listed with that reason.

use metaphor_workspace::Manifest;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Hook names git runs itself; anything else in `.githooks` is a helper the hooks source.
const GIT_HOOKS: &[&str] = &[
    "applypatch-msg",
    "pre-applypatch",
    "post-applypatch",
    "pre-commit",
    "pre-merge-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "pre-rebase",
    "post-checkout",
    "post-merge",
    "pre-push",
    "pre-receive",
    "update",
    "post-receive",
    "post-update",
    "push-to-checkout",
    "pre-auto-gc",
    "post-rewrite",
    "sendemail-validate",
    "reference-transaction",
];

/// What one repository's check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Its hooks run.
    Runs,
    /// It carries none on purpose, for this reason.
    Exempt(String),
    /// What keeps its hooks from running.
    Off(Vec<String>),
}

/// One repository and what its check found.
#[derive(Debug, Clone)]
pub struct RepoReport {
    /// `(workspace)` or the project's path as `metaphor.yaml` writes it.
    pub name: String,
    pub path: PathBuf,
    /// `clone` or `worktree`.
    pub kind: &'static str,
    pub verdict: Verdict,
}

/// The `core.hooksPath` git reads in a repository, or `None` when it is not set. Git's own
/// variables are cleared: under a hook they name the repository being pushed, not this one.
pub(crate) fn configured_hooks_path(repo: &Path) -> Option<String> {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(repo)
        .args(["config", "--get", "core.hooksPath"]);
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    let output = command.output().ok()?;
    let value = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!value.is_empty()).then_some(value)
}

/// A path as the file system resolves it, or as written when it does not exist.
fn resolved(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn expand_home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), dirs::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ if path == "~" => dirs::home_dir().unwrap_or_else(|| PathBuf::from(path)),
        _ => PathBuf::from(path),
    }
}

pub(crate) fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.exists()
    }
}

/// Why `core.hooksPath` does not point at the repository's own `.githooks` folder, or `None`
/// when it does.
#[must_use]
pub fn hooks_path_problem(repo: &Path, configured: Option<&str>) -> Option<String> {
    let Some(value) = configured else {
        return Some("core.hooksPath is not set".to_string());
    };
    let mut target = expand_home(value);
    if target.is_relative() {
        target = repo.join(target);
    }
    (resolved(&target) != resolved(&repo.join(".githooks")))
        .then(|| format!("core.hooksPath is '{value}', not .githooks"))
}

/// The problems that keep one repository's hooks from running, given its configured
/// `core.hooksPath`; empty when they run.
#[must_use]
pub fn problems_of(repo: &Path, configured: Option<&str>) -> Vec<String> {
    let mut problems: Vec<String> = hooks_path_problem(repo, configured).into_iter().collect();
    let folder = repo.join(".githooks");
    let Ok(entries) = std::fs::read_dir(&folder) else {
        problems.push("no .githooks folder".to_string());
        return problems;
    };
    let hooks: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().into_owned(),
                entry.path(),
            )
        })
        .filter(|(name, _)| GIT_HOOKS.contains(&name.as_str()))
        .collect();
    if !hooks.iter().any(|(name, _)| name == "pre-push") {
        problems.push("no .githooks/pre-push".to_string());
    }
    let mut not_executable: Vec<&str> = hooks
        .iter()
        .filter(|(_, path)| !is_executable(path))
        .map(|(name, _)| name.as_str())
        .collect();
    not_executable.sort_unstable();
    if !not_executable.is_empty() {
        problems.push(format!(
            "not executable: {} (chmod +x, and commit the mode)",
            not_executable.join(", ")
        ));
    }
    problems
}

/// One repository's verdict.
#[must_use]
pub fn inspect(repo: &Path, exemption: Option<&str>) -> Verdict {
    if let Some(reason) = exemption {
        return Verdict::Exempt(reason.to_string());
    }
    let problems = problems_of(repo, configured_hooks_path(repo).as_deref());
    if problems.is_empty() {
        Verdict::Runs
    } else {
        Verdict::Off(problems)
    }
}

/// `clone` for a repository with its own `.git` folder, `worktree` for a linked worktree.
fn kind_of(repo: &Path) -> &'static str {
    if repo.join(".git").is_file() {
        "worktree"
    } else {
        "clone"
    }
}

/// The main checkout when `root` is a linked worktree of a workspace: the working clones live
/// under the main checkout, not under a worktree of it.
#[must_use]
pub fn main_checkout(root: &Path) -> PathBuf {
    let dot_git = root.join(".git");
    let Ok(text) = std::fs::read_to_string(&dot_git) else {
        return root.to_path_buf();
    };
    let Some(own) = text.trim().strip_prefix("gitdir:").map(str::trim) else {
        return root.to_path_buf();
    };
    let own = resolved(&root.join(own));
    let common = std::fs::read_to_string(own.join("commondir"))
        .map_or_else(|_| own.clone(), |dir| resolved(&own.join(dir.trim())));
    match common.parent() {
        Some(main) if main.join("metaphor.yaml").is_file() => main.to_path_buf(),
        _ => root.to_path_buf(),
    }
}

/// The repositories to check: the workspace itself, then each working clone the manifest names
/// that is checked out, in path order.
#[must_use]
pub fn check_workspace(manifest: &Manifest, root: &Path) -> Vec<RepoReport> {
    let mut reports = Vec::new();
    if root.join(".git").exists() {
        reports.push(RepoReport {
            name: "(workspace)".to_string(),
            path: root.to_path_buf(),
            kind: kind_of(root),
            verdict: inspect(root, None),
        });
    }
    let mut projects: Vec<_> = manifest
        .projects
        .iter()
        .filter(|project| project.is_working_clone())
        .map(|project| (project, project.resolved_path(root)))
        .filter(|(_, path)| path.join(".git").exists())
        .collect();
    projects.sort_by(|a, b| a.1.cmp(&b.1));
    for (project, path) in projects {
        reports.push(RepoReport {
            name: project.path.trim_start_matches("./").to_string(),
            kind: kind_of(&path),
            verdict: inspect(&path, project.hooks_exemption()),
            path,
        });
    }
    reports
}

/// The fix for one repository whose hooks are off.
#[must_use]
pub fn fix_for(repo: &Path) -> String {
    format!(
        "git -C {} config core.hooksPath .githooks, then chmod +x each hook in .githooks (and commit the mode)",
        repo.display()
    )
}

#[cfg(test)]
#[path = "git_hooks_tests.rs"]
mod tests;
