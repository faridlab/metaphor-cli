//! `metaphor brief '#N'`: one short page per tracker issue for an AI agent to read before it
//! starts. It gathers only what that issue needs from sources that already exist (the issue, the
//! code map, the spec hook files, the rules page) and the workspace's map, `metaphor.brief.json`.
//! `--check` holds the map to the rules page and the checkouts instead.

use crate::brief_check;
use crate::brief_page::{render, PageContext, Part, PartKind};
use crate::brief_read::{holds_reference, read_place, ReadContext};
use crate::brief_text::{apps_named, places_named, references_in, search_words, References};
pub use crate::brief_workspace::{workspace_part, Workspace};
use crate::checkpoint;
use crate::cmd_checkpoint::tracker;
use crate::dit_tracker::{self, DitWorkspace};
use clap::Args;
use std::path::PathBuf;

/// How many guesses `--guesses` lists per place.
const GUESSES: usize = 3;
/// How many title words are searched by default.
const SEARCH_WORDS: usize = 6;

#[derive(Debug, Args)]
pub struct BriefArgs {
    /// The tracker issue, '#386'
    #[arg(required_unless_present = "check")]
    pub issue: Option<String>,
    /// An app or framework repo to read (full name or alias; the workspace's own name for its
    /// folders); repeat for more. Default: the places the issue names
    #[arg(long = "app")]
    pub apps: Vec<String>,
    /// Search words for --guesses; default: from the issue title
    #[arg(long, num_args = 1..)]
    pub words: Vec<String>,
    /// Write the brief here instead of printing it
    #[arg(long)]
    pub out: Option<PathBuf>,
    /// Also list three files the code map ranks for the title's words (off by default: on real
    /// tasks they were mostly wrong)
    #[arg(long)]
    pub guesses: bool,
    /// The map (default: metaphor.brief.json beside metaphor.yaml)
    #[arg(long)]
    pub map: Option<PathBuf>,
    /// The DIT workspace checkout (default: the project in metaphor.yaml whose folder holds .dit/config.yaml)
    #[arg(long)]
    pub dit: Option<PathBuf>,
    /// The name `dit -W` knows the workspace by
    #[arg(long)]
    pub dit_workspace: Option<String>,
    /// Check the map against the rules page and the checkouts; build no brief
    #[arg(long)]
    pub check: bool,
}

/// Which places a brief shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choice {
    pub apps: Vec<String>,
    pub upstream: Vec<String>,
    /// Whether the workspace's own section is shown.
    pub workspace: bool,
    /// False when every app is shown because the issue named none.
    pub narrowed: bool,
    /// Apps named by name whose sections are left out: the work is elsewhere.
    pub named_elsewhere: Vec<String>,
}

/// What an issue says about where its work is, for `choose`.
#[derive(Debug, Clone, Default)]
pub struct Signals {
    /// Apps the issue names by name or alias.
    pub named: Vec<String>,
    /// The apps in `named` that only a short alias in the title names ('console gate'): a weaker
    /// signal than a full name, because an alias is an ordinary word too.
    pub aliased: Vec<String>,
    /// Apps that hold something the issue names exactly.
    pub referenced: Vec<String>,
    /// Framework repos the issue names.
    pub upstream: Vec<String>,
    /// Whether the issue names files of the workspace's own folders (not only context).
    pub outside: bool,
    /// Whether it names any workspace file at all, context included.
    pub workspace: bool,
}

/// The places shown, without `--app`: the places the named files live in. Work outside the apps
/// (the workspace's folders, a framework repo) shows only the apps that hold a named file; apps
/// named only by name are mentioned. App work keeps the apps it names, else those it references,
/// else every app. When an app is named only by an alias, the apps holding what the issue names
/// are shown beside it.
#[must_use]
pub fn choose(all_apps: &[String], s: &Signals) -> Choice {
    if s.outside {
        let named_elsewhere = s
            .named
            .iter()
            .filter(|n| !s.referenced.contains(n))
            .cloned()
            .collect();
        return Choice {
            apps: s.referenced.clone(),
            upstream: s.upstream.clone(),
            workspace: s.workspace,
            narrowed: true,
            named_elsewhere,
        };
    }
    // An alias is an ordinary word too ('the console gate'), so an app it names may not be where
    // the named files are: show the apps holding them as well, never instead.
    let weak = s.named.iter().any(|n| s.aliased.contains(n));
    let apps: Vec<String> = if s.named.is_empty() {
        s.referenced.clone()
    } else if weak {
        all_apps
            .iter()
            .filter(|a| s.named.contains(a) || s.referenced.contains(a))
            .cloned()
            .collect()
    } else {
        s.named.clone()
    };
    let narrowed = !apps.is_empty() || !s.upstream.is_empty();
    Choice {
        apps: if narrowed { apps } else { all_apps.to_vec() },
        upstream: s.upstream.clone(),
        workspace: s.workspace,
        narrowed,
        named_elsewhere: Vec::new(),
    }
}

/// The places `--app` names; an unknown one is an error.
fn chosen_by_flag(ws: &Workspace, names: &[String]) -> Result<Choice, String> {
    let mut choice = Choice {
        narrowed: true,
        ..Choice::default()
    };
    let mut unknown = Vec::new();
    for raw in names {
        let name = ws
            .map
            .aliases
            .get(raw)
            .cloned()
            .unwrap_or_else(|| raw.clone());
        if ws.map.apps.contains(&name) {
            choice.apps.push(name);
        } else if ws.map.upstream_repos().iter().any(|(n, _)| *n == name) {
            choice.upstream.push(name);
        } else if name == ws.name || name == "workspace" {
            choice.workspace = true;
        } else {
            unknown.push(name);
        }
    }
    if unknown.is_empty() {
        return Ok(choice);
    }
    let known: Vec<&str> = ws
        .map
        .apps
        .keys()
        .chain(ws.map.upstream_repos().iter().map(|(n, _)| n.as_str()))
        .chain([ws.name.as_str()])
        .collect();
    Err(format!(
        "unknown app {}; known: {}",
        unknown.join(", "),
        known.join(", ")
    ))
}

/// The checkpoint page's summary, when an agent has already worked on the issue: the next agent
/// starts from there.
fn standing(tracker: Option<&DitWorkspace>, number: &str) -> String {
    let number = number.trim_start_matches('#');
    let Some(ws) = tracker else {
        return String::new();
    };
    let Some(page) = checkpoint::find_page(&ws.dir, number) else {
        return String::new();
    };
    let Ok(text) = std::fs::read_to_string(&page) else {
        return String::new();
    };
    let cp = checkpoint::parse(&text, &format!("#{number}"));
    let shown = page
        .strip_prefix(&ws.dir)
        .unwrap_or(&page)
        .display()
        .to_string();
    let summary = checkpoint::summary(&cp, &shown);
    let rest = summary.splitn(3, '\n').nth(2).unwrap_or("");
    format!(
        "## Where this task stands\n\nAn agent has worked on this issue before you. Carry on from \
         its next step, and keep the page current with `metaphor checkpoint`.\n\n{rest}"
    )
}

struct Built {
    page: String,
    places: Vec<String>,
    words: Vec<String>,
}

fn signals(
    ws: &Workspace,
    refs: &References,
    title: &str,
    body: &str,
    workspace: Option<&Part>,
) -> Signals {
    let aliases: Vec<(String, String)> = ws.map.aliases.0.clone();
    let upstream = ws
        .map
        .upstream_repos()
        .iter()
        .map(|(n, p)| (n.as_str(), p.phrases.as_slice()));
    let named = apps_named(title, body, ws.map.apps.keys(), &aliases);
    let in_full = apps_named(title, body, ws.map.apps.keys(), &[]);
    Signals {
        aliased: named
            .iter()
            .filter(|n| !in_full.contains(n))
            .cloned()
            .collect(),
        named,
        referenced: ws
            .apps
            .iter()
            .filter(|(_, dir)| holds_reference(dir, refs))
            .map(|(n, _)| n.clone())
            .collect(),
        upstream: places_named(title, body, upstream),
        outside: workspace.is_some_and(|p| p.kind == PartKind::Workspace),
        workspace: workspace.is_some(),
    }
}

fn build(args: &BriefArgs, issue_arg: &str) -> Result<Built, String> {
    let ws = Workspace::open(args.map.as_deref())?;
    let tracker = tracker(args.dit.as_deref(), args.dit_workspace.as_deref()).ok();
    let tracker_name = tracker
        .as_ref()
        .map_or_else(String::new, |t| t.name.clone());
    let show = |issue: &str| {
        dit_tracker::run_text(
            "dit",
            &["-W", &tracker_name, "issue", "show", issue],
            &ws.root,
        )
    };
    let text = show(issue_arg);
    if text.trim().is_empty() {
        return Err(format!(
            "{tracker_name} has no issue {issue_arg} (or dit failed)"
        ));
    }
    let mut issue = dit_tracker::parse_issue(&text);
    let refs = references_in(&format!("{}\n{}", issue.title, issue.body));
    let mut workspace = workspace_part(&ws, &refs, &issue.title, &issue.body);
    let choice = if args.apps.is_empty() {
        let all: Vec<String> = ws.map.apps.keys().map(str::to_string).collect();
        choose(
            &all,
            &signals(&ws, &refs, &issue.title, &issue.body, workspace.as_ref()),
        )
    } else {
        chosen_by_flag(&ws, &args.apps)?
    };
    if !choice.workspace {
        workspace = None;
    }
    let words: Vec<String> = if args.words.is_empty() {
        search_words(&issue.title, SEARCH_WORDS)
    } else {
        args.words.iter().map(|w| w.to_lowercase()).collect()
    };
    let parts = read_parts(&ws, &choice, &refs, &words, args.guesses, workspace);
    // Read the status again now: the brief takes seconds, and an agent claims the issue as it starts.
    if let Some(status) = dit_tracker::status_of(&show(&issue.number)) {
        issue.status = status;
    }
    let stale = crate::brief_check::stale_pointers(&ws, &parts);
    for path in &stale {
        eprintln!("brief: the page names {path}, which no checkout here has");
    }
    let ctx = PageContext {
        date: chrono::Local::now().format("%Y-%m-%d").to_string(),
        tracker: tracker_name,
        rules_file: ws.map.rules.file().to_string(),
        rules_text: ws.rules_text.clone(),
        narrowed: choice.narrowed,
        standing: standing(tracker.as_ref(), &issue.number),
        named_elsewhere: choice.named_elsewhere.clone(),
        stale,
    };
    let page = render(&issue, &parts, &ws.map, &ctx);
    let places = parts.iter().map(|p| p.name.clone()).collect();
    Ok(Built {
        page,
        places,
        words,
    })
}

fn read_parts(
    ws: &Workspace,
    choice: &Choice,
    refs: &References,
    words: &[String],
    guesses: bool,
    workspace: Option<Part>,
) -> Vec<Part> {
    let read = ReadContext {
        refs,
        words,
        guesses: if guesses { GUESSES } else { 0 },
        landmarks: &ws.map.landmarks,
        apps: &ws.linking,
    };
    let mut parts: Vec<Part> = Vec::new();
    for name in &choice.apps {
        let (Some(place), Some(dir)) = (ws.map.apps.get(name), ws.app_dir(name)) else {
            continue;
        };
        parts.push(read_place(name, PartKind::App, place, dir, &read));
    }
    parts.extend(workspace);
    for name in &choice.upstream {
        let Some(place) = ws
            .map
            .upstream_repos()
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, p)| p)
        else {
            continue;
        };
        let dir = ws.upstream_dir(name);
        if !dir.is_dir() {
            eprintln!(
                "brief: {name} is not checked out at {}; set BRIEF_UPSTREAM_ROOT",
                dir.display()
            );
            continue;
        }
        let read = ReadContext {
            landmarks: &place.landmarks,
            ..read
        };
        parts.push(read_place(name, PartKind::Upstream, place, &dir, &read));
    }
    parts
}

/// Build the brief (or check the map); the exit status is 0 done, 1 the map check found
/// problems, 2 not run.
#[must_use]
pub fn run(args: &BriefArgs) -> i32 {
    if args.check {
        return match Workspace::open(args.map.as_deref()) {
            Ok(ws) => brief_check::report(&ws),
            Err(message) => {
                eprintln!("brief: {message}");
                2
            }
        };
    }
    let issue = args.issue.clone().unwrap_or_default();
    let issue = format!("#{}", issue.trim_start_matches('#'));
    let built = match build(args, &issue) {
        Ok(built) => built,
        Err(message) => {
            eprintln!("brief: {message}");
            return 2;
        }
    };
    if let Some(out) = &args.out {
        if let Err(error) = std::fs::write(out, &built.page) {
            eprintln!("brief: cannot write {} ({error})", out.display());
            return 2;
        }
    } else {
        print!("{}", built.page);
    }
    let lines = built.page.matches('\n').count();
    let tokens = built.page.chars().count() / 4;
    eprintln!(
        "brief: {lines} lines, about {tokens} tokens, apps {}, words {}",
        built.places.join(", "),
        built.words.join(" ")
    );
    0
}

#[cfg(test)]
#[path = "cmd_brief_tests.rs"]
mod tests;
