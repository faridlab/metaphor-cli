//! `metaphor checkpoint`: keep where one long task stands in a page of the DIT workspace, so an
//! agent whose context fills, or that hands work to another, loses nothing. The page model lives
//! in `checkpoint`; this file finds the tracker, runs `dit` and commits each write.

use crate::checkpoint::{self, Checkpoint, Question, KIND};
use crate::dit_tracker::{self, DitWorkspace};
use clap::{Args, Subcommand};
use std::path::{Path, PathBuf};

#[derive(Debug, Args)]
pub struct CheckpointArgs {
    /// The DIT workspace checkout (default: the project in metaphor.yaml whose folder holds .dit/config.yaml)
    #[arg(long, global = true)]
    pub dit: Option<PathBuf>,
    /// The name `dit -W` knows the workspace by (default: that project's name, or the folder's)
    #[arg(long, global = true)]
    pub dit_workspace: Option<String>,
    #[command(subcommand)]
    pub command: CheckpointCommand,
}

#[derive(Debug, Subcommand)]
pub enum CheckpointCommand {
    /// Make the page (once) and optionally set the goal
    Start {
        issue: String,
        #[arg(long)]
        goal: Option<String>,
    },
    /// Print where the task stands
    Show {
        issue: String,
        /// The whole page
        #[arg(long)]
        full: bool,
    },
    /// Record a finished step
    Step {
        issue: String,
        did: String,
        /// What shows it is done (a command, a PR, a commit)
        #[arg(long)]
        proof: Option<String>,
        /// The next step
        #[arg(long)]
        next: String,
    },
    /// Change the next step only
    Next { issue: String, text: String },
    /// Record a decision
    Decide {
        issue: String,
        decision: String,
        #[arg(long)]
        why: String,
    },
    /// Record an open question
    Ask { issue: String, question: String },
    /// Answer open question N
    Answer {
        issue: String,
        n: usize,
        answer: String,
    },
    /// Record where the work is: a repository, its checkout, a branch
    Where {
        issue: String,
        repo: String,
        path: String,
        branch: String,
    },
    /// Leave a note for the next agent
    Note { issue: String, text: String },
}

impl CheckpointCommand {
    fn issue(&self) -> &str {
        match self {
            Self::Start { issue, .. }
            | Self::Show { issue, .. }
            | Self::Step { issue, .. }
            | Self::Next { issue, .. }
            | Self::Decide { issue, .. }
            | Self::Ask { issue, .. }
            | Self::Answer { issue, .. }
            | Self::Where { issue, .. }
            | Self::Note { issue, .. } => issue,
        }
    }
}

/// The tracker: `--dit` when given, else the workspace's DIT project.
///
/// # Errors
/// A message when neither names a checkout.
pub fn tracker(dit: Option<&Path>, name: Option<&str>) -> Result<DitWorkspace, String> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut found = match dit {
        Some(dir) => {
            let dir = if dir.is_absolute() {
                dir.to_path_buf()
            } else {
                cwd.join(dir)
            };
            let name = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            DitWorkspace { name, dir }
        }
        None => {
            let (_, root) = metaphor_workspace::find_and_load(&cwd)
                .map_err(|error| format!("cannot find the workspace ({error}); pass --dit"))?;
            dit_tracker::locate(&root)?
        }
    };
    if let Some(name) = name {
        name.clone_into(&mut found.name);
    }
    Ok(found)
}

fn relative(dit: &Path, page: &Path) -> String {
    page.strip_prefix(dit).unwrap_or(page).display().to_string()
}

fn git(dit: &Path, args: &[&str]) -> Result<(), String> {
    let output = dit_tracker::clean_command("git", args, dit)
        .output()
        .map_err(|error| format!("`git {}` failed: {error}", args.join(" ")))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "`git {}` failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// Commit the page alone; whatever else is staged in the DIT repository stays as it was.
fn commit_page(dit: &Path, page: &Path, message: &str) -> Result<(), String> {
    let rel = relative(dit, page);
    git(dit, &["add", "--", &rel])?;
    git(dit, &["commit", "-q", "-m", message, "--", &rel])
}

/// Read the page, change it, write it back and commit it.
fn update(
    ws: &DitWorkspace,
    number: &str,
    change: impl FnOnce(&mut Checkpoint) -> Result<(), String>,
    message: &str,
) -> Result<PathBuf, String> {
    let page = checkpoint::find_page(&ws.dir, number)
        .ok_or_else(|| format!("#{number} has no checkpoint yet; run `start '#{number}'`"))?;
    let text = std::fs::read_to_string(&page)
        .map_err(|error| format!("cannot read {}: {error}", page.display()))?;
    let mut cp = checkpoint::parse(&text, &format!("#{number}"));
    change(&mut cp)?;
    std::fs::write(&page, checkpoint::render(&cp))
        .map_err(|error| format!("cannot write {}: {error}", page.display()))?;
    commit_page(&ws.dir, &page, message)?;
    Ok(page)
}

/// Make the page when the issue has none, then set the goal when one is given.
fn start(ws: &DitWorkspace, number: &str, goal: Option<&str>) -> Result<PathBuf, String> {
    let page = match checkpoint::find_page(&ws.dir, number) {
        Some(page) => page,
        None => {
            // DIT reads a bare number as an issue ref, so it is always asked for '#N'.
            let issue = format!("#{number}");
            let shown =
                dit_tracker::run_text("dit", &["-W", &ws.name, "issue", "show", &issue], &ws.dir);
            let title = dit_tracker::parse_issue(&shown).title;
            if title.is_empty() {
                return Err(format!(
                    "DIT shows no issue #{number}; check the number with \
                     `dit -W {} issue show '#{number}'`",
                    ws.name
                ));
            }
            let name = checkpoint::page_name(number, &title);
            let made = dit_tracker::clean_command(
                "dit",
                &["-W", &ws.name, "docs", "new", KIND, &name],
                &ws.dir,
            )
            .output();
            let page = checkpoint::find_page(&ws.dir, number);
            match (made, page) {
                (Ok(out), Some(page)) if out.status.success() => page,
                (made, _) => {
                    let said = made.map_or_else(
                        |error| error.to_string(),
                        |out| {
                            let err = String::from_utf8_lossy(&out.stderr);
                            if err.trim().is_empty() {
                                String::from_utf8_lossy(&out.stdout).trim().to_string()
                            } else {
                                err.trim().to_string()
                            }
                        },
                    );
                    return Err(format!("`dit docs new {KIND}` failed: {said}"));
                }
            }
        }
    };
    if let Some(goal) = goal {
        let goal = checkpoint::one_line(goal);
        update(
            ws,
            number,
            |cp| {
                cp.goal = goal;
                Ok(())
            },
            &format!("Set the goal in the checkpoint for #{number}"),
        )?;
    }
    Ok(page)
}

fn stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()
}

/// Apply one write command and return the page it changed.
fn write(ws: &DitWorkspace, number: &str, command: &CheckpointCommand) -> Result<PathBuf, String> {
    let one = checkpoint::one_line;
    let (message, change): (&str, Box<dyn FnOnce(&mut Checkpoint) -> Result<(), String>>) =
        match command {
            CheckpointCommand::Step {
                did, proof, next, ..
            } => (
                "Record a step in",
                Box::new(move |cp| {
                    let proof = proof
                        .as_deref()
                        .filter(|p| !p.is_empty())
                        .map(|p| format!(" ({})", one(p)))
                        .unwrap_or_default();
                    cp.done.push(format!("{} {}{proof}", stamp(), one(did)));
                    cp.next_step = one(next);
                    Ok(())
                }),
            ),
            CheckpointCommand::Next { text, .. } => (
                "Change the next step in",
                Box::new(move |cp| {
                    cp.next_step = one(text);
                    Ok(())
                }),
            ),
            CheckpointCommand::Decide { decision, why, .. } => (
                "Record a decision in",
                Box::new(move |cp| {
                    cp.decisions
                        .push(format!("{}: {}", one(decision), one(why)));
                    Ok(())
                }),
            ),
            CheckpointCommand::Ask { question, .. } => (
                "Record an open question in",
                Box::new(move |cp| {
                    cp.questions.push(Question::open(&one(question)));
                    Ok(())
                }),
            ),
            CheckpointCommand::Answer { n, answer, .. } => (
                "Answer a question in",
                Box::new(move |cp| {
                    let count = cp.questions.len();
                    let question = n
                        .checked_sub(1)
                        .and_then(|i| cp.questions.get_mut(i))
                        .ok_or_else(|| format!("there is no question {n} ({count} recorded)"))?;
                    question.answer = one(answer);
                    Ok(())
                }),
            ),
            CheckpointCommand::Where {
                repo, path, branch, ..
            } => (
                "Record where the work is in",
                Box::new(move |cp| {
                    let prefix = format!("{repo}:");
                    cp.where_.retain(|w| !w.starts_with(&prefix));
                    cp.where_.push(format!("{repo}: {path} on {branch}"));
                    Ok(())
                }),
            ),
            CheckpointCommand::Note { text, .. } => (
                "Leave a note in",
                Box::new(move |cp| {
                    cp.notes.push(one(text));
                    Ok(())
                }),
            ),
            CheckpointCommand::Start { .. } | CheckpointCommand::Show { .. } => {
                return Err("not a write command".to_string());
            }
        };
    update(
        ws,
        number,
        change,
        &format!("{message} the checkpoint for #{number}"),
    )
}

fn show(ws: &DitWorkspace, number: &str, full: bool) -> Result<i32, String> {
    let Some(page) = checkpoint::find_page(&ws.dir, number) else {
        println!("#{number} has no checkpoint.");
        return Ok(1);
    };
    let text = std::fs::read_to_string(&page)
        .map_err(|error| format!("cannot read {}: {error}", page.display()))?;
    if full {
        print!("{text}");
    } else {
        let cp = checkpoint::parse(&text, &format!("#{number}"));
        print!("{}", checkpoint::summary(&cp, &relative(&ws.dir, &page)));
    }
    Ok(0)
}

fn dispatch(args: &CheckpointArgs) -> Result<i32, String> {
    let number = checkpoint::number_of(args.command.issue())?;
    let ws = tracker(args.dit.as_deref(), args.dit_workspace.as_deref())?;
    let page = match &args.command {
        CheckpointCommand::Show { full, .. } => return show(&ws, &number, *full),
        CheckpointCommand::Start { goal, .. } => start(&ws, &number, goal.as_deref())?,
        command => write(&ws, &number, command)?,
    };
    println!("{}", relative(&ws.dir, &page));
    Ok(0)
}

/// Run one checkpoint command; the exit status is 0 done, 1 refused or failed.
#[must_use]
pub fn run(args: &CheckpointArgs) -> i32 {
    match dispatch(args) {
        Ok(status) => status,
        Err(message) => {
            eprintln!("checkpoint: {message}");
            1
        }
    }
}
