//! `metaphor doctor` — diagnostic runner.
//!
//! Coordinates the existing validation primitives (manifest validate, plugin
//! discovery, env schema parse, etc.) and reports per-check `[OK]`/`[WARN]`/
//! `[FAIL]` lines with actionable hints. Exits non-zero iff any check fails.

use crate::ai_consistency;
use crate::cmd_plugins::{self, KNOWN_PLUGINS};
use crate::compose_images;
use anyhow::Result;
use colored::*;
use metaphor_workspace::{Manifest, ProjectType};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    Warn,
    Fail,
}

impl Status {
    fn tag(self) -> ColoredString {
        match self {
            Status::Ok => "[OK]  ".green().bold(),
            Status::Warn => "[WARN]".yellow().bold(),
            Status::Fail => "[FAIL]".red().bold(),
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Ok => "ok",
            Status::Warn => "warn",
            Status::Fail => "fail",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Check {
    pub category: &'static str,
    pub name: String,
    pub status: Status,
    pub detail: Option<String>,
    pub hint: Option<String>,
}

impl Check {
    fn ok(category: &'static str, name: impl Into<String>) -> Self {
        Self {
            category,
            name: name.into(),
            status: Status::Ok,
            detail: None,
            hint: None,
        }
    }
    fn warn(
        category: &'static str,
        name: impl Into<String>,
        detail: impl Into<String>,
        hint: Option<&str>,
    ) -> Self {
        Self {
            category,
            name: name.into(),
            status: Status::Warn,
            detail: Some(detail.into()),
            hint: hint.map(str::to_string),
        }
    }
    fn fail(
        category: &'static str,
        name: impl Into<String>,
        detail: impl Into<String>,
        hint: Option<&str>,
    ) -> Self {
        Self {
            category,
            name: name.into(),
            status: Status::Fail,
            detail: Some(detail.into()),
            hint: hint.map(str::to_string),
        }
    }
}

pub fn cmd_doctor(manifest: &Manifest, workspace_root: &Path, json: bool) -> Result<()> {
    let checks = run_checks(manifest, workspace_root);
    let (ok, warn, fail) = tally(&checks);

    if json {
        print_json(workspace_root, &checks, ok, warn, fail)?;
    } else {
        print_text(workspace_root, &checks, ok, warn, fail);
    }

    if fail > 0 {
        anyhow::bail!("{} check(s) failed", fail);
    }
    Ok(())
}

pub fn run_checks(manifest: &Manifest, workspace_root: &Path) -> Vec<Check> {
    let mut checks = Vec::new();

    // ---- workspace ----
    checks.push(Check::ok(
        "workspace",
        format!("manifest valid ({} project(s))", manifest.projects.len()),
    ));

    if which("git") {
        checks.push(Check::ok("workspace", "git available"));
    } else {
        checks.push(Check::warn(
            "workspace",
            "git not found",
            "`metaphor build` tags with git SHAs and `--affected` needs git diff",
            Some("install git via your package manager"),
        ));
    }

    // Docker is only flagged when at least one project has a Dockerfile.
    let needs_docker = manifest
        .projects
        .iter()
        .any(|p| p.resolved_path(workspace_root).join("Dockerfile").exists());
    if needs_docker {
        if which("docker") {
            checks.push(Check::ok("workspace", "docker available"));
        } else {
            checks.push(Check::warn(
                "workspace",
                "docker not found (Dockerfiles detected)",
                "at least one project has a Dockerfile; `metaphor build` won't work without docker",
                Some("https://docs.docker.com/engine/install/"),
            ));
        }
    }

    // ---- projects ----
    for p in &manifest.projects {
        let root = p.resolved_path(workspace_root);
        let ctx = format!("{}", p.name);
        if !root.is_dir() {
            checks.push(Check::fail(
                "projects",
                format!("{ctx}: directory missing"),
                format!("expected at {}", root.display()),
                Some(missing_project_hint(p)),
            ));
            // Skip per-file checks for missing projects.
            continue;
        }

        // Dockerfile / .dockerignore pair
        if root.join("Dockerfile").exists() && !root.join(".dockerignore").exists() {
            checks.push(Check::warn(
                "projects",
                format!("{ctx}: missing .dockerignore"),
                "Dockerfile present but no .dockerignore — the build context may include stray artifacts (target/, node_modules/, ...)",
                Some("add .dockerignore with: target/ node_modules/ build/ .git/ .metaphor/"),
            ));
        }

        crate_type_check(&mut checks, &ctx, p.project_type, &root);

        // Convention files that parse as YAML
        yaml_parse_check(&mut checks, &ctx, &root, "metaphor.env.yaml");
        yaml_parse_check(&mut checks, &ctx, &root, "metaphor.build.yaml");
        yaml_parse_check(&mut checks, &ctx, &root, "compose.fragment.yml");
    }

    // ---- images ----
    let project_roots: Vec<PathBuf> = manifest
        .projects
        .iter()
        .map(|p| p.resolved_path(workspace_root))
        .collect();
    image_checks(
        &mut checks,
        workspace_root,
        &compose_images::workspace_compose_files(
            workspace_root,
            project_roots.iter().map(PathBuf::as_path),
        ),
    );

    // ---- plugins ----
    for plugin in KNOWN_PLUGINS {
        let name = plugin.name;
        let resolved = cmd_plugins::resolve_installed(name);
        if resolved.is_some() {
            checks.push(Check::ok("plugins", format!("{name} installed")));
        } else {
            checks.push(Check::warn(
                "plugins",
                format!("{name} not installed"),
                "metaphor subcommands that forward to this plugin will fail",
                Some("see docs/plugins.md for install options"),
            ));
        }
    }

    hook_checks(&mut checks, manifest, workspace_root);
    ai_consistency_checks(&mut checks, workspace_root);
    checks
}

/// The AI-consistency setup at the workspace root: one line per piece, a warning for each piece
/// that is missing, and a closing line naming the template to copy the missing pieces from. Only
/// warnings: a workspace made before the setup existed is still a working workspace.
fn ai_consistency_checks(checks: &mut Vec<Check>, workspace_root: &Path) {
    const CATEGORY: &str = "AI consistency";
    let pieces = ai_consistency::evaluate(&ai_consistency::observe(workspace_root));
    let total = pieces.len();
    let mut missing = 0;
    for piece in pieces {
        match piece.gap {
            None => checks.push(Check::ok(CATEGORY, piece.name)),
            Some(gap) => {
                missing += 1;
                checks.push(Check::warn(
                    CATEGORY,
                    piece.name,
                    gap.detail,
                    Some(&gap.hint),
                ));
            }
        }
    }
    if missing > 0 {
        checks.push(Check::warn(
            CATEGORY,
            format!("{missing} of {total} pieces missing"),
            "an AI agent here does not get the rules, guards and gates the other workspaces give it",
            Some(&format!(
                "copy the missing pieces from the template repo {}",
                ai_consistency::TEMPLATE_REPO
            )),
        ));
    }
}

/// One `[FAIL]` per denied image, or one `[OK]` per clean compose file.
/// The workspace and each working clone: whether its git hooks run.
fn hook_checks(checks: &mut Vec<Check>, manifest: &Manifest, workspace_root: &Path) {
    // ---- git hooks ----
    // A working clone whose hooks are off runs none of its commit and push checks. A warning, not
    // a failure: a CI clone installs no hooks.
    let root = crate::git_hooks::main_checkout(workspace_root);
    for report in crate::git_hooks::check_workspace(manifest, &root) {
        match report.verdict {
            crate::git_hooks::Verdict::Runs => {
                checks.push(Check::ok(
                    "git hooks",
                    format!("{} runs its hooks", report.name),
                ));
            }
            crate::git_hooks::Verdict::Exempt(reason) => {
                checks.push(Check::ok(
                    "git hooks",
                    format!("{} is exempt: {reason}", report.name),
                ));
            }
            crate::git_hooks::Verdict::Off(problems) => {
                let fix = crate::git_hooks::fix_for(&report.path);
                checks.push(Check::warn(
                    "git hooks",
                    format!("{} runs no git hooks", report.name),
                    problems.join("; "),
                    Some(&fix),
                ));
            }
        }
    }
}

fn image_checks(checks: &mut Vec<Check>, workspace_root: &Path, files: &[PathBuf]) {
    for file in files {
        let shown = file.strip_prefix(workspace_root).unwrap_or(file).display();
        match compose_images::scan_file(file) {
            Err(e) => checks.push(Check::warn(
                "images",
                format!("{shown}: not checked"),
                e,
                Some("fix the YAML so its images can be checked"),
            )),
            Ok(found) if found.is_empty() => checks.push(Check::ok(
                "images",
                format!("{shown}: images pinned and allowed"),
            )),
            Ok(found) => {
                for f in found {
                    checks.push(Check::fail(
                        "images",
                        format!("{shown}: service `{}` uses `{}`", f.service, f.image),
                        f.reason,
                        Some("pin an exact version of a maintained, open source image"),
                    ));
                }
            }
        }
    }
}

fn yaml_parse_check(checks: &mut Vec<Check>, project_name: &str, project_root: &Path, file: &str) {
    let path = project_root.join(file);
    if !path.exists() {
        return;
    }
    let display = format!("{project_name}: {file}");
    match fs::read_to_string(&path) {
        Err(e) => checks.push(Check::warn(
            "projects",
            format!("{display} unreadable"),
            e.to_string(),
            None,
        )),
        Ok(raw) => {
            if let Err(e) = serde_yaml::from_str::<serde_yaml::Value>(&raw) {
                checks.push(Check::warn(
                    "projects",
                    format!("{display} invalid YAML"),
                    e.to_string(),
                    Some("fix the YAML syntax — commands consuming this file will fail"),
                ));
            }
        }
    }
}

/// A project typed `crate` must be a library. The type picks the CLAUDE.md
/// template `metaphor agent claude init` stamps into the project, so a binary
/// typed `crate` is told it "MUST be a library" and gets the wrong rules; a
/// binary is a `cli-tool`.
fn crate_type_check(
    checks: &mut Vec<Check>,
    project_name: &str,
    project_type: ProjectType,
    project_root: &Path,
) {
    if project_type != ProjectType::Crate {
        return;
    }
    let Ok(raw) = fs::read_to_string(project_root.join("Cargo.toml")) else {
        return;
    };
    match cargo_binaries(&raw, project_root) {
        Err(e) => checks.push(Check::warn(
            "projects",
            format!("{project_name}: Cargo.toml not checked"),
            e,
            Some("fix the TOML so the project type can be checked"),
        )),
        Ok(bins) if bins.is_empty() => {}
        Ok(bins) => checks.push(Check::warn(
            "projects",
            format!("{project_name}: typed `crate` but builds a binary"),
            format!(
                "Cargo.toml builds {}; a `crate` is a library and gets the library CLAUDE.md template",
                bins.join(", ")
            ),
            Some("set `type: cli-tool` for this project in metaphor.yaml"),
        )),
    }
}

/// The binary targets a Cargo package builds: its `[[bin]]` tables, plus the
/// implicit `src/main.rs` target unless `autobins = false`.
fn cargo_binaries(cargo_toml: &str, project_root: &Path) -> Result<Vec<String>, String> {
    let doc: toml::Table = cargo_toml
        .parse()
        .map_err(|e: toml::de::Error| e.to_string())?;
    let mut bins: Vec<String> = doc
        .get("bin")
        .and_then(toml::Value::as_array)
        .map(|tables| {
            tables
                .iter()
                .map(|t| {
                    let name = t.get("name").and_then(toml::Value::as_str).unwrap_or("?");
                    format!("[[bin]] {name}")
                })
                .collect()
        })
        .unwrap_or_default();
    let package = doc.get("package").and_then(toml::Value::as_table);
    let autobins = package
        .and_then(|p| p.get("autobins"))
        .and_then(toml::Value::as_bool)
        .unwrap_or(true);
    if bins.is_empty()
        && package.is_some()
        && autobins
        && project_root.join("src/main.rs").is_file()
    {
        bins.push("src/main.rs".to_string());
    }
    Ok(bins)
}

/// How a missing project directory gets filled: `pull` clones a working clone, `sync` fills a
/// pinned project, and anything without a remote has to be put in place by hand.
fn missing_project_hint(p: &metaphor_workspace::Project) -> &'static str {
    match (&p.remote, p.pin) {
        (Some(_), false) => "run `metaphor pull` to clone it",
        (Some(_), true) => {
            "run `metaphor sync` to fill it (after `metaphor pull` on a fresh clone)"
        }
        (None, _) => "clone the project into place, or update `path:` in metaphor.yaml",
    }
}

pub(crate) fn which(bin: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path) {
        if dir.join(bin).exists() {
            return true;
        }
        // macOS / BSD: also try .exe on Windows (cross-platform safety)
        #[cfg(windows)]
        if dir.join(format!("{bin}.exe")).exists() {
            return true;
        }
    }
    false
}

pub fn tally(checks: &[Check]) -> (usize, usize, usize) {
    // Shared with `overview`, which reports the doctor tally without
    // re-running the binary or re-printing the full check list.
    let mut ok = 0;
    let mut warn = 0;
    let mut fail = 0;
    for c in checks {
        match c.status {
            Status::Ok => ok += 1,
            Status::Warn => warn += 1,
            Status::Fail => fail += 1,
        }
    }
    (ok, warn, fail)
}

fn print_text(workspace_root: &Path, checks: &[Check], ok: usize, warn: usize, fail: usize) {
    println!(
        "metaphor doctor — checking workspace at {}",
        workspace_root.display()
    );
    println!();

    let mut current: &str = "";
    for c in checks {
        if c.category != current {
            if !current.is_empty() {
                println!();
            }
            println!("{}:", c.category);
            current = c.category;
        }
        println!("  {} {}", c.status.tag(), c.name);
        if let Some(d) = &c.detail {
            println!("         {d}");
        }
        if let Some(h) = &c.hint {
            println!("         {} {h}", "hint:".dimmed());
        }
    }
    println!();
    println!(
        "Summary: {} ok / {} warning{} / {} failure{}",
        ok,
        warn,
        if warn == 1 { "" } else { "s" },
        fail,
        if fail == 1 { "" } else { "s" },
    );
}

fn print_json(
    workspace_root: &Path,
    checks: &[Check],
    ok: usize,
    warn: usize,
    fail: usize,
) -> Result<()> {
    let items: Vec<_> = checks
        .iter()
        .map(|c| {
            serde_json::json!({
                "category": c.category,
                "name": c.name,
                "status": c.status.as_str(),
                "detail": c.detail,
                "hint": c.hint,
            })
        })
        .collect();
    let payload = crate::json_envelope(serde_json::json!({
        "workspace_root": workspace_root.display().to_string(),
        "checks": items,
        "summary": { "ok": ok, "warn": warn, "fail": fail },
    }));
    println!("{}", serde_json::to_string_pretty(&payload)?);
    Ok(())
}

// Used only for the `which` fallback; silence the unused warning when we
// never reach the windows-only block in cross-compilation.
#[allow(dead_code)]
fn _unused(_: PathBuf) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_project_is_pointed_at_the_command_that_fills_it() {
        let yaml = "version: 2\nprojects:\n- name: app\n  type: webapp\n  path: apps/app\n  remote: r\n  pin: false\n- name: m\n  type: module\n  path: modules/m\n  remote: r\n- name: local\n  type: crate\n  path: crates/local\n";
        let m: Manifest = serde_yaml::from_str(yaml).unwrap();
        assert!(missing_project_hint(&m.projects[0]).contains("metaphor pull"));
        assert!(missing_project_hint(&m.projects[1]).contains("metaphor sync"));
        assert!(missing_project_hint(&m.projects[2]).contains("path:"));
    }

    #[test]
    fn a_crate_with_a_bin_table_or_main_rs_is_a_binary() {
        let dir = tempfile::tempdir().unwrap();
        let none: Vec<String> = Vec::new();
        let lib_only = "[package]\nname = \"a\"\n\n[lib]\npath = \"src/lib.rs\"\n";
        assert_eq!(cargo_binaries(lib_only, dir.path()).unwrap(), none);

        let with_bin =
            "[package]\nname = \"a\"\n\n[[bin]]\nname = \"tool\"\npath = \"src/main.rs\"\n";
        assert_eq!(
            cargo_binaries(with_bin, dir.path()).unwrap(),
            vec!["[[bin]] tool"]
        );

        std::fs::create_dir(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/main.rs"), "fn main() {}").unwrap();
        assert_eq!(
            cargo_binaries(lib_only, dir.path()).unwrap(),
            vec!["src/main.rs"]
        );

        let no_autobins = "[package]\nname = \"a\"\nautobins = false\n";
        assert_eq!(cargo_binaries(no_autobins, dir.path()).unwrap(), none);

        let virtual_workspace = "[workspace]\nmembers = [\"a\"]\n";
        assert_eq!(cargo_binaries(virtual_workspace, dir.path()).unwrap(), none);
    }

    #[test]
    fn only_a_crate_typed_binary_is_flagged() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("Cargo.toml"),
            "[package]\nname = \"a\"\n\n[[bin]]\nname = \"tool\"\n",
        )
        .unwrap();
        let mut checks = Vec::new();
        crate_type_check(&mut checks, "p", ProjectType::CliTool, dir.path());
        assert!(checks.is_empty());
        crate_type_check(&mut checks, "p", ProjectType::Crate, dir.path());
        assert_eq!(checks.len(), 1);
        assert_eq!(checks[0].status, Status::Warn);
        assert!(checks[0]
            .hint
            .as_deref()
            .unwrap_or_default()
            .contains("cli-tool"));
    }

    #[test]
    fn a_workspace_without_the_setup_gets_warnings_and_the_template_hint_last() {
        let dir = tempfile::tempdir().unwrap();
        let mut checks = Vec::new();
        ai_consistency_checks(&mut checks, dir.path());
        assert_eq!(checks.len(), 9);
        assert!(checks.iter().all(|c| c.category == "AI consistency"));
        assert!(checks.iter().all(|c| c.status == Status::Warn));
        let last = checks.last().unwrap();
        assert_eq!(last.name, "8 of 8 pieces missing");
        assert!(last
            .hint
            .as_deref()
            .unwrap_or_default()
            .contains("faridlab/metaphor-workspace"));
    }

    #[test]
    fn which_finds_sh_on_unix_like_systems() {
        // `sh` is guaranteed on any unix host we care about.
        #[cfg(unix)]
        assert!(which("sh"));
    }

    #[test]
    fn which_returns_false_for_obvious_nonexistent_binary() {
        assert!(!which("this-binary-does-not-exist-metaphor-xyz"));
    }

    #[test]
    fn tally_counts_statuses() {
        let checks = vec![
            Check::ok("x", "one"),
            Check::warn("x", "two", "d", None),
            Check::fail("x", "three", "d", None),
            Check::ok("x", "four"),
        ];
        assert_eq!(tally(&checks), (2, 1, 1));
    }
}
