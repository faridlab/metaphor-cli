//! `metaphor done`: prove that one tracker issue is finished before an agent says so. An agent's
//! own report ("gate passed, tests pass, screenshots taken") is a claim; this checks it against the
//! branches and prints what is missing. The pure parts live in `done_check`.

use crate::checkpoint;
use crate::cmd_checkpoint::tracker;
use crate::dit_tracker::{self, DitWorkspace};
use crate::done_check::{
    classify_width, fill, is_source, png_size, porcelain_paths, register_names, render,
    repo_name_from_remote, risk_changes, screen_changes, shown, DoneMap, Finding, RepoChecks,
    State, MAP_FILE, RISK_REGISTER,
};
use crate::linked_users::{self, is_test_file, App, Library};
use clap::Args;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant, UNIX_EPOCH};

const DONE_STATUSES: [&str; 2] = ["review", "done"];
const TAIL_LINES: usize = 15;
const COMMAND_TIMEOUT: Duration = Duration::from_mins(30);

#[derive(Debug, Args)]
pub struct DoneArgs {
    /// The tracker issue, '#390'
    pub issue: String,
    /// A checkout of a changed repository (repeat for each; default: the current folder)
    #[arg(long = "repo")]
    pub repos: Vec<PathBuf>,
    /// What the branches are compared to
    #[arg(long, default_value = "origin/main")]
    pub base: String,
    /// The folder of after-screenshots (PNG)
    #[arg(long)]
    pub shots: Option<PathBuf>,
    /// Why a risk-path change needs no risk-register line
    #[arg(long, value_name = "WHY")]
    pub not_risky: Option<String>,
    /// The risk register (default: the workspace's docs/risk-register.md)
    #[arg(long)]
    pub register: Option<PathBuf>,
    /// The map of checks (default: metaphor.done.json beside metaphor.yaml)
    #[arg(long)]
    pub map: Option<PathBuf>,
    /// The DIT workspace checkout (default: the project in metaphor.yaml whose folder holds .dit/config.yaml)
    #[arg(long)]
    pub dit: Option<PathBuf>,
    /// The name `dit -W` knows the workspace by
    #[arg(long)]
    pub dit_workspace: Option<String>,
    /// List the checks, run nothing
    #[arg(long)]
    pub plan: bool,
}

/// One checkout of a changed repository.
#[derive(Debug, Clone)]
pub struct Repo {
    pub path: PathBuf,
    pub name: String,
    pub changed: Vec<String>,
    pub dirty: Vec<String>,
    /// When the branch's newest commit was made, in seconds; screenshots must be newer.
    pub last_commit_time: Option<f64>,
}

fn git(path: &Path, args: &[&str]) -> String {
    dit_tracker::run_text("git", args, path)
}

fn read_repo(path: &Path, base: &str) -> Repo {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let mut name = repo_name_from_remote(&git(&path, &["remote", "get-url", "origin"]));
    if name.is_empty() {
        name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
    }
    let lines = |text: String| -> Vec<String> {
        text.lines()
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect()
    };
    let changed = lines(git(
        &path,
        &["diff", "--name-only", &format!("{base}...HEAD")],
    ));
    let dirty = porcelain_paths(&git(
        &path,
        &["status", "--porcelain", "--untracked-files=normal"],
    ));
    let times = git(&path, &["log", "--format=%ct", &format!("{base}..HEAD")]);
    let last = git(&path, &["log", "-1", "--format=%ct"]);
    let last_commit_time = times
        .split_whitespace()
        .next()
        .or_else(|| Some(last.trim()).filter(|t| !t.is_empty()))
        .and_then(|t| t.parse::<f64>().ok());
    Repo {
        path,
        name,
        changed,
        dirty,
        last_commit_time,
    }
}

fn tail(stdout: &[u8], stderr: &[u8]) -> String {
    let mut both = String::from_utf8_lossy(stdout).into_owned();
    both.push_str(&String::from_utf8_lossy(stderr));
    let lines = crate::commit_guard::split_lines(both.trim());
    lines[lines.len().saturating_sub(TAIL_LINES)..].join("\n")
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut out = Vec::new();
        if let Some(mut pipe) = pipe {
            // A read error leaves what was read; the exit status still decides.
            let _read = pipe.read_to_end(&mut out);
        }
        out
    })
}

/// Run one check; `Ok` with a line saying what ran, `Err` with why it did not pass.
fn run_check(
    argv: &[String],
    cwd: &Path,
    env: &BTreeMap<String, String>,
    label: &str,
) -> Result<String, String> {
    let Some((program, rest)) = argv.split_first() else {
        return Err(format!("`{label}`: empty command"));
    };
    let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
    let mut command = dit_tracker::clean_command(program, &rest, cwd);
    command
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!("`{label}`: command not found"));
        }
        Err(error) => return Err(format!("`{label}`: could not start ({error})")),
    };
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() < COMMAND_TIMEOUT => {
                std::thread::sleep(Duration::from_millis(100));
            }
            _ => {
                // Past the limit (or unreadable): stop it; the report says so.
                let _killed = child.kill();
                let _reaped = child.wait();
                break None;
            }
        }
    };
    let out = stdout.join().unwrap_or_default();
    let err = stderr.join().unwrap_or_default();
    match status {
        None => Err(format!(
            "`{label}`: still running after {} s",
            COMMAND_TIMEOUT.as_secs()
        )),
        Some(status) if status.success() => Ok(format!("`{label}`")),
        Some(status) => {
            let code = exit_code(status);
            Err(format!(
                "`{label}` exited {code}\n\n```\n{}\n```",
                tail(&out, &err)
            ))
        }
    }
}

/// The exit code as Python's subprocess gives it: a negative signal number for a killed command.
fn exit_code(status: std::process::ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return format!("-{signal}");
        }
    }
    status
        .code()
        .map_or_else(|| "on a signal".to_string(), |c| c.to_string())
}

fn ran(
    label: String,
    cmd: &[String],
    argv: &[String],
    cwd: &Path,
    env: &BTreeMap<String, String>,
) -> Finding {
    match run_check(cmd, cwd, env, &shown(argv)) {
        Ok(mut detail) => {
            if cmd.len() > argv.len() {
                detail.extend(format!(" on {} files", cmd.len() - argv.len() + 1).chars());
            }
            Finding::new(label, State::Pass, detail)
        }
        Err(detail) => Finding::new(label, State::Missing, detail),
    }
}

fn checks_of(repo: &Repo, entry: &RepoChecks, task: &str, plan: bool) -> Vec<Finding> {
    let sources: Vec<String> = repo
        .changed
        .iter()
        .filter(|p| is_source(p) && repo.path.join(p).is_file())
        .cloned()
        .collect();
    let env: BTreeMap<String, String> = entry
        .env
        .iter()
        .map(|(k, v)| (k.clone(), v.replace("{task}", task)))
        .collect();
    let mut findings = Vec::new();
    for argv in &entry.run {
        let label = format!("{}: {}", repo.name, shown(argv));
        match fill(argv, &[("changed_sources", &sources)], task) {
            None => findings.push(Finding::new(
                label,
                State::NotNeeded,
                "no changed source files",
            )),
            Some(_) if plan => {
                findings.push(Finding::new(label, State::Missing, "not run (--plan)"));
            }
            Some(cmd) => findings.push(ran(label, &cmd, argv, &repo.path, &env)),
        }
    }
    if !plan {
        for argv in &entry.after {
            let cmd = fill(argv, &[], task)
                .filter(|c| !c.is_empty())
                .unwrap_or_else(|| argv.clone());
            // A clean-up step: its outcome is not part of the proof.
            let _cleaned = run_check(&cmd, &repo.path, &env, &shown(argv));
        }
    }
    findings
}

/// The apps of the workspace that could link a library: every project with a `package.json`,
/// named by its folder.
fn workspace_apps(root: &Path) -> Vec<App> {
    let Ok(manifest) = metaphor_workspace::load(root) else {
        return Vec::new();
    };
    manifest
        .projects
        .iter()
        .filter_map(|project| {
            let dir = dit_tracker::checkout_of(root, &project.path);
            let name = dir.file_name()?.to_string_lossy().into_owned();
            dir.join("package.json")
                .is_file()
                .then_some(App { name, dir })
        })
        .collect()
}

/// For a changed library, the apps that import the changed files: their checks, run from a
/// checkout of the app beside this one, which links this branch through `link:../<library>`.
fn linked_user_findings(
    repo: &Repo,
    apps: &[App],
    checks: &[Vec<String>],
    task: &str,
    plan: bool,
) -> Vec<Finding> {
    let library = Library::open(&repo.path);
    let consumers = linked_users::linking_apps(apps, &repo.name);
    let mut users: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut indexes: BTreeMap<String, Vec<(String, linked_users::Imports)>> = BTreeMap::new();
    for path in &repo.changed {
        if !is_source(path) || is_test_file(path) {
            continue;
        }
        for app in &consumers {
            let index = indexes
                .entry(app.name.clone())
                .or_insert_with(|| linked_users::import_index(&app.dir, &repo.name));
            let found = library.users_of(path, index);
            if !found.is_empty() {
                users.entry(app.name.clone()).or_default().extend(found);
            }
        }
    }
    let mut findings = Vec::new();
    let parent = repo.path.parent().unwrap_or(&repo.path);
    for (consumer, files) in &users {
        let sibling = parent.join(consumer);
        let label = format!("{consumer} (links {})", repo.name);
        if !sibling.join("package.json").is_file() {
            findings.push(Finding::new(
                label,
                State::Missing,
                format!(
                    "{} files import the changed files; check out {consumer} beside this branch \
                     ({}) so its link resolves here, then run this again",
                    files.len(),
                    sibling.display()
                ),
            ));
            continue;
        }
        let present: Vec<String> = files
            .iter()
            .filter(|f| sibling.join(f).is_file())
            .cloned()
            .collect();
        for argv in checks {
            let Some(cmd) = fill(argv, &[("users", &present)], task) else {
                continue;
            };
            let line = format!("{label}: {}", shown(argv));
            if plan {
                findings.push(Finding::new(line, State::Missing, "not run (--plan)"));
            } else {
                findings.push(ran(line, &cmd, argv, &sibling, &BTreeMap::new()));
            }
        }
    }
    findings
}

fn modified(path: &Path) -> f64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0.0, |d| d.as_secs_f64())
}

/// The screenshots check: a repository that draws screens and changed one needs PNGs newer than
/// its last commit, at phone and at desktop width.
#[must_use]
pub fn shot_findings(repos: &[Repo], shots: Option<&Path>, map: &DoneMap) -> Vec<Finding> {
    let screens: Vec<(&Repo, Vec<String>)> = repos
        .iter()
        .filter(|r| map.screen_apps.contains(&r.name))
        .map(|r| {
            (
                r,
                screen_changes(&r.changed, &map.screen_suffixes, &map.screen_path_words),
            )
        })
        .filter(|(_, files)| !files.is_empty())
        .collect();
    if screens.is_empty() {
        return vec![Finding::new(
            "Screenshots",
            State::NotNeeded,
            "no screen change",
        )];
    }
    let changed = screens
        .iter()
        .map(|(r, files)| format!("{} ({} files)", r.name, files.len()))
        .collect::<Vec<_>>()
        .join(", ");
    let Some(shots) = shots.filter(|s| s.is_dir()) else {
        return vec![Finding::new(
            "Screenshots",
            State::Missing,
            format!(
                "screens changed in {changed}; pass --shots <folder> with PNGs at phone width \
                 (≤ {} px) and desktop width (≥ {} px)",
                map.phone_max_width, map.desktop_min_width
            ),
        )];
    };
    let since = screens
        .iter()
        .map(|(r, _)| r.last_commit_time.unwrap_or(0.0))
        .fold(0.0_f64, f64::max);
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    let mut stale = 0;
    let entries = std::fs::read_dir(shots)
        .map(|dir| dir.filter_map(Result::ok).collect::<Vec<_>>())
        .unwrap_or_default();
    for entry in entries {
        let path = entry.path();
        if !entry.file_name().to_string_lossy().ends_with(".png") || !path.is_file() {
            continue;
        }
        let mut head = [0_u8; 24];
        let read = std::fs::File::open(&path)
            .and_then(|mut f| f.read(&mut head))
            .unwrap_or(0);
        let Some((width, _)) = png_size(&head[..read]) else {
            continue;
        };
        if modified(&path) < since {
            stale += 1;
            continue;
        }
        if let Some(kind) = classify_width(width, map.phone_max_width, map.desktop_min_width) {
            *kinds.entry(kind).or_default() += 1;
        }
    }
    let lacking: Vec<&str> = ["phone", "desktop"]
        .into_iter()
        .filter(|k| !kinds.contains_key(k))
        .collect();
    let mut found = kinds
        .iter()
        .map(|(k, n)| format!("{n} {k}"))
        .collect::<Vec<_>>()
        .join(", ");
    if found.is_empty() {
        found = "none".to_string();
    }
    let note = if stale > 0 {
        format!("; {stale} older than the branch's last commit, not counted")
    } else {
        String::new()
    };
    if lacking.is_empty() {
        vec![Finding::new(
            "Screenshots",
            State::Pass,
            format!("{found} in {}{note}", shots.display()),
        )]
    } else {
        vec![Finding::new(
            "Screenshots",
            State::Missing,
            format!(
                "no {} screenshot in {} (found {found}{note})",
                lacking.join(" or "),
                shots.display()
            ),
        )]
    }
}

fn risk_findings(
    issue: &str,
    repos: &[Repo],
    map: &DoneMap,
    register: &Path,
    register_shown: &str,
    waive: Option<&str>,
) -> Finding {
    let touched: Vec<(&str, Vec<String>)> = repos
        .iter()
        .filter(|r| map.risk_repos.contains(&r.name))
        .map(|r| (r.name.as_str(), risk_changes(&r.changed, &map.risk_paths)))
        .filter(|(_, paths)| !paths.is_empty())
        .collect();
    if touched.is_empty() {
        return Finding::new(
            "Risk register",
            State::NotNeeded,
            "no money, auth, permission, order or privacy path",
        );
    }
    let sample = touched
        .iter()
        .map(|(name, paths)| {
            let more = if paths.len() > 3 { " …" } else { "" };
            format!("{name}: {}{more}", paths[..paths.len().min(3)].join(", "))
        })
        .collect::<Vec<_>>()
        .join("; ");
    if let Some(why) = waive.filter(|w| !w.is_empty()) {
        return Finding::new(
            "Risk register",
            State::Pass,
            format!("waived: {why} (paths: {sample})"),
        );
    }
    let text = std::fs::read(register)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    if register_names(&text, issue) {
        let name = register
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        return Finding::new(
            "Risk register",
            State::Pass,
            format!("{name} has a line naming {issue}"),
        );
    }
    Finding::new(
        "Risk register",
        State::Missing,
        format!(
            "paths touched ({sample}); add a line naming {issue} to {register_shown}, or pass \
             --not-risky '<why not>'"
        ),
    )
}

/// A task with a checkpoint page is not done while a question on it is still open.
fn checkpoint_finding(issue: &str, ws: Option<&DitWorkspace>) -> Finding {
    let number = issue.trim_start_matches('#');
    let Some(page) = ws.and_then(|ws| checkpoint::find_page(&ws.dir, number)) else {
        return Finding::new("Checkpoint", State::NotNeeded, "no checkpoint page");
    };
    let text = std::fs::read_to_string(&page).unwrap_or_default();
    let cp = checkpoint::parse(&text, issue);
    let open = cp.open_questions();
    let name = page
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if open.is_empty() {
        return Finding::new(
            "Checkpoint",
            State::Pass,
            format!("no open question in {name}"),
        );
    }
    let listed = open
        .iter()
        .map(|(i, q)| format!("{i}. {}", q.text))
        .collect::<Vec<_>>()
        .join("; ");
    Finding::new(
        "Checkpoint",
        State::Missing,
        format!("open questions: {listed} (answer with `metaphor checkpoint answer '{issue}' N`)"),
    )
}

fn status_finding(
    issue: &str,
    ws: Option<&DitWorkspace>,
    root: &Path,
    explicit_checkout: bool,
) -> Finding {
    let status = ws.and_then(|ws| {
        if explicit_checkout {
            let actual = dit_tracker::clean_command("dit", &["issue", "show", issue], &ws.dir)
                .env_remove("DIT_WORKSPACE")
                .output()
                .ok()
                .filter(|output| output.status.success())?;
            dit_tracker::status_of(&String::from_utf8_lossy(&actual.stdout))
        } else {
            dit_tracker::status_of(&dit_tracker::run_text(
                "dit",
                &["-W", &ws.name, "issue", "show", issue],
                root,
            ))
        }
    });
    let finished = status
        .as_deref()
        .is_some_and(|s| DONE_STATUSES.contains(&s));
    let mut detail = format!("{issue} is {}", status.as_deref().unwrap_or("unreadable"));
    if !finished {
        detail.push_str("; move it to review");
    }
    Finding::new(
        "Issue status",
        if finished {
            State::Pass
        } else {
            State::Missing
        },
        detail,
    )
}

fn absolute(cwd: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    }
}

fn load_map(path: &Path) -> Result<DoneMap, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {} ({error})", path.display()))?;
    serde_json::from_str(&text).map_err(|error| format!("cannot read {} ({error})", path.display()))
}

fn repo_findings(
    repos: &[Repo],
    map: &DoneMap,
    map_shown: &str,
    apps: &[App],
    args: &DoneArgs,
    task: &str,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    for repo in repos {
        if !repo.dirty.is_empty() {
            findings.push(Finding::new(
                format!("{}: committed", repo.name),
                State::Missing,
                format!(
                    "{} uncommitted: {}",
                    repo.dirty.len(),
                    repo.dirty[..repo.dirty.len().min(5)].join(", ")
                ),
            ));
        }
        if repo.changed.is_empty() {
            findings.push(Finding::new(
                format!("{}: changes", repo.name),
                State::Missing,
                format!("nothing changed against {}", args.base),
            ));
            continue;
        }
        let Some(entry) = map.repos.get(&repo.name) else {
            findings.push(Finding::new(
                format!("{}: checks", repo.name),
                State::Missing,
                format!("no entry in {map_shown}"),
            ));
            continue;
        };
        findings.extend(checks_of(repo, entry, task, args.plan));
        findings.extend(linked_user_findings(
            repo,
            apps,
            &map.linked_user_checks,
            task,
            args.plan,
        ));
    }
    findings
}

fn check(args: &DoneArgs) -> Result<i32, String> {
    let cwd = std::env::current_dir().map_err(|error| format!("no current folder ({error})"))?;
    let (_, root) = metaphor_workspace::find_and_load(&cwd)
        .map_err(|error| format!("cannot find the workspace ({error})"))?;
    let shown_in = |path: &Path| {
        path.strip_prefix(&root)
            .unwrap_or(path)
            .display()
            .to_string()
    };
    let map_path = args
        .map
        .as_ref()
        .map_or_else(|| root.join(MAP_FILE), |m| absolute(&cwd, m));
    let map = load_map(&map_path)?;
    let issue = format!("#{}", args.issue.trim_start_matches('#'));
    let task = format!("done{}", issue.trim_start_matches('#'));
    let ws = tracker(args.dit.as_deref(), args.dit_workspace.as_deref()).ok();
    let apps = workspace_apps(&root);

    let paths = if args.repos.is_empty() {
        vec![cwd.clone()]
    } else {
        args.repos.iter().map(|p| absolute(&cwd, p)).collect()
    };
    let repos: Vec<Repo> = paths.iter().map(|p| read_repo(p, &args.base)).collect();
    let mut findings = repo_findings(&repos, &map, &shown_in(&map_path), &apps, args, &task);
    let register = args
        .register
        .as_ref()
        .map_or_else(|| root.join(RISK_REGISTER), |r| absolute(&cwd, r));
    findings.push(risk_findings(
        &issue,
        &repos,
        &map,
        &register,
        &shown_in(&register),
        args.not_risky.as_deref(),
    ));
    findings.extend(shot_findings(&repos, args.shots.as_deref(), &map));
    findings.push(checkpoint_finding(&issue, ws.as_ref()));
    findings.push(status_finding(
        &issue,
        ws.as_ref(),
        &root,
        args.dit.is_some(),
    ));

    print!("{}", render(&issue, &findings));
    Ok(i32::from(
        findings.iter().any(|f| f.state == State::Missing),
    ))
}

/// Run the done check; the exit status is 0 done, 1 something missing, 2 not run.
#[must_use]
pub fn run(args: &DoneArgs) -> i32 {
    match check(args) {
        Ok(status) => status,
        Err(message) => {
            eprintln!("done: {message}");
            2
        }
    }
}

#[cfg(test)]
#[path = "cmd_done_tests.rs"]
mod tests;
