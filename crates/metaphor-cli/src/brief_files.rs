//! Reading the files of one place for `metaphor brief`: a walk that skips dependencies and builds,
//! the hook files and Rust test sources, migrations by stamp, spec files by word, landmarks, and
//! the main checkout of a worktree.

use crate::brief_spec::{parse_hook_rules, parse_machines, Machine, SpecRule};
use crate::brief_text::is_test_file;
use crate::dit_tracker::run_text;
use std::path::{Path, PathBuf};

const SKIP_FOLDERS: [&str; 7] = [
    "node_modules",
    "dist",
    "build",
    "coverage",
    ".git",
    "generated",
    "target",
];

/// Whether a path's extension is exactly this one.
fn has_extension(path: &str, extension: &str) -> bool {
    Path::new(path).extension().is_some_and(|e| e == extension)
}

/// Every file under a folder, relative to it and sorted, never entering a skipped folder (a
/// dependency, a build) or one of `skip_top` at the top level (the app checkouts inside the
/// workspace). A link to a folder is not followed.
#[must_use]
pub fn files_under(dir: &Path, skip_top: &[String]) -> Vec<String> {
    let mut found: Vec<String> = walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            entry.depth() == 0
                || !entry.file_type().is_dir()
                || !(SKIP_FOLDERS.contains(&name.as_ref())
                    || (entry.depth() == 1 && skip_top.iter().any(|s| *s == name)))
        })
        .filter_map(Result::ok)
        .filter(|entry| !entry.path().is_dir())
        .filter_map(|entry| {
            entry
                .path()
                .strip_prefix(dir)
                .ok()
                .map(|p| p.display().to_string())
        })
        .collect();
    found.sort();
    found
}

/// The migrations whose file name starts with a stamp, sorted.
#[must_use]
pub fn migrations_named(dir: &Path, stamp: &str) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(dir.join("migrations"))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|name| name.starts_with(&format!("{stamp}_")))
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found
}

fn hook_files(dir: &Path) -> Vec<(String, String)> {
    let mut names: Vec<String> = std::fs::read_dir(dir.join("schema").join("hooks"))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".hook.yaml"))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
        .into_iter()
        .filter_map(|name| {
            let text =
                std::fs::read_to_string(dir.join("schema").join("hooks").join(&name)).ok()?;
            Some((name, text))
        })
        .collect()
}

/// The spec rules of a place's hook files, in file order.
#[must_use]
pub fn load_spec_rules(dir: &Path) -> Vec<SpecRule> {
    hook_files(dir)
        .iter()
        .flat_map(|(name, text)| parse_hook_rules(text, name))
        .collect()
}

/// The state machines of a place's hook files.
#[must_use]
pub fn load_machines(dir: &Path) -> Vec<Machine> {
    hook_files(dir)
        .iter()
        .flat_map(|(name, text)| parse_machines(text, name))
        .collect()
}

/// The Rust test files of a place and their text.
#[must_use]
pub fn rust_test_sources(dir: &Path, files: &[String]) -> Vec<(String, String)> {
    files
        .iter()
        .filter(|rel| has_extension(rel, "rs") && (is_test_file(rel) || rel.ends_with("/tests.rs")))
        .filter_map(|rel| Some((rel.clone(), std::fs::read_to_string(dir.join(rel)).ok()?)))
        .collect()
}

/// Hook and workflow files whose file name holds one of the search words.
#[must_use]
pub fn spec_files_named(dir: &Path, words: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for folder in ["hooks", "workflows"] {
        let mut names: Vec<String> = std::fs::read_dir(dir.join("schema").join(folder))
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| has_extension(n, "yaml"))
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        for name in names {
            let lower = name.to_lowercase();
            if lower
                .split(['-', '_', '.'])
                .any(|w| words.iter().any(|x| x == w))
            {
                found.push(format!("schema/{folder}/{name}"));
            }
        }
    }
    found
}

/// The landmark files and folders this place has.
#[must_use]
pub fn landmarks_in(dir: &Path, candidates: &[String]) -> Vec<String> {
    candidates
        .iter()
        .filter(|rel| dir.join(rel.trim_end_matches('/')).exists())
        .cloned()
        .collect()
}

/// The main checkout of the repository at `root` (itself when it is not a worktree).
#[must_use]
pub fn main_checkout(root: &Path) -> PathBuf {
    let common = run_text(
        "git",
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        root,
    );
    let common = common.trim();
    match Path::new(common).parent() {
        Some(main) if !common.is_empty() && main.is_dir() => main.to_path_buf(),
        _ => root.to_path_buf(),
    }
}
