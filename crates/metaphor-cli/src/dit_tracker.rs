//! The DIT issue tracker as the task tools see it: where its checkout is, how to call the `dit`
//! command, and how to read what `dit issue show` prints.
//!
//! A workspace keeps its DIT checkout as one of its projects; the project whose folder holds
//! `.dit/config.yaml` is the tracker, and its name is the name `dit -W` knows it by. (Code
//! repositories hold a `.dit/` folder too, the cache of `dit code`, but no config.)

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The tracker checkout and the name `dit -W` takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DitWorkspace {
    pub name: String,
    pub dir: PathBuf,
}

/// A command with git's `GIT_*` variables removed. A git hook runs with `GIT_DIR` and
/// `GIT_INDEX_FILE` set; a git command started from it in another folder would otherwise act on the
/// repository being pushed, not on the folder it runs in.
#[must_use]
pub fn clean_command(program: &str, args: &[&str], cwd: &Path) -> Command {
    let mut command = Command::new(program);
    command.args(args).current_dir(cwd);
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    command
}

/// Whether a folder is a DIT workspace checkout.
#[must_use]
pub fn is_tracker(dir: &Path) -> bool {
    dir.join(".dit").join("config.yaml").is_file()
}

/// Run a command and return what it printed; empty when it cannot start or fails.
#[must_use]
pub fn run_text(program: &str, args: &[&str], cwd: &Path) -> String {
    match clean_command(program, args, cwd).output() {
        Ok(Output { status, stdout, .. }) if status.success() => {
            String::from_utf8_lossy(&stdout).into_owned()
        }
        _ => String::new(),
    }
}

/// The folder a project's checkout lives in. In a git worktree of the workspace the app folders
/// are empty (each app is its own repository), so the main checkout's copy is used instead.
#[must_use]
pub fn checkout_of(root: &Path, relative: &str) -> PathBuf {
    let local = root.join(relative);
    if is_tracker(&local) || local.join(".git").exists() {
        return local;
    }
    let common = run_text(
        "git",
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        root,
    );
    let common = common.trim();
    if common.is_empty() {
        return local;
    }
    match Path::new(common).parent() {
        Some(main) if main.join(relative).is_dir() => main.join(relative),
        _ => local,
    }
}

/// The tracker of the workspace at `root`: the manifest project whose checkout is a DIT workspace.
///
/// # Errors
/// A message for the reader when the manifest cannot be read or names no tracker.
pub fn locate(root: &Path) -> Result<DitWorkspace, String> {
    let manifest = metaphor_workspace::load(root)
        .map_err(|error| format!("cannot read metaphor.yaml in {} ({error})", root.display()))?;
    manifest
        .projects
        .iter()
        .map(|project| (project.name.clone(), checkout_of(root, &project.path)))
        .find(|(_, dir)| is_tracker(dir))
        .map(|(name, dir)| DitWorkspace { name, dir })
        .ok_or_else(|| {
            format!(
                "no project in {}/metaphor.yaml holds a DIT workspace (.dit/config.yaml); pass --dit",
                root.display()
            )
        })
}

/// What `dit issue show` prints, read into its parts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Issue {
    pub number: String,
    pub title: String,
    pub status: String,
    pub body: String,
    pub comments: Vec<String>,
}

fn status_in(line: &str) -> Option<&str> {
    let mut rest = line;
    while let Some(at) = rest.find("status:") {
        let word_start = at == 0
            || !rest[..at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_');
        let after = rest[at + "status:".len()..].trim_start();
        if word_start {
            let value = after.split_whitespace().next();
            if value.is_some() {
                return value;
            }
        }
        rest = &rest[at + "status:".len()..];
    }
    None
}

/// The status `dit issue show` prints (`status: review`), when there is one.
#[must_use]
pub fn status_of(text: &str) -> Option<String> {
    text.lines().find_map(status_in).map(str::to_string)
}

fn header(first: &str) -> (String, String) {
    let first = first.trim();
    let digits = first
        .strip_prefix('#')
        .map(|rest| rest.chars().take_while(char::is_ascii_digit).count())
        .unwrap_or(0);
    if digits > 0 {
        let number = &first[..=digits];
        let rest = &first[1 + digits..];
        if rest.starts_with(char::is_whitespace) {
            return (number.to_string(), rest.trim().to_string());
        }
    }
    (String::new(), first.to_string())
}

/// Read the text `dit issue show` prints: a header, the body, comments, then history.
#[must_use]
pub fn parse_issue(text: &str) -> Issue {
    let lines = crate::commit_guard::split_lines(text);
    let (number, title) = lines.first().map(|l| header(l)).unwrap_or_default();
    let status = lines
        .iter()
        .take(6)
        .filter_map(|l| status_in(l))
        .last()
        .unwrap_or_default()
        .to_string();
    let mut body: Vec<&str> = Vec::new();
    let mut comments: Vec<Vec<String>> = Vec::new();
    let mut part = "header";
    for line in lines.iter().skip(1) {
        match line.trim() {
            "-- comments --" => {
                part = "comments";
                continue;
            }
            "-- history --" => break,
            _ => {}
        }
        match part {
            "header" => {
                if line.trim().is_empty() {
                    part = "body";
                }
            }
            "body" => body.push(line),
            _ => {
                if !line.is_empty() && !line.starts_with(' ') {
                    comments.push(vec![line.trim().to_string()]);
                } else if let Some(last) = comments.last_mut() {
                    last.push(line.trim().to_string());
                }
            }
        }
    }
    let comments = comments
        .into_iter()
        .map(|mut parts| {
            let head = parts.remove(0);
            let text = parts.join(" ");
            let text = text.trim();
            if text.is_empty() {
                head
            } else {
                format!("{head} {text}")
            }
        })
        .collect();
    Issue {
        number,
        title,
        status,
        body: body.join("\n").trim().to_string(),
        comments,
    }
}

#[cfg(test)]
#[path = "dit_tracker_tests.rs"]
mod tests;
