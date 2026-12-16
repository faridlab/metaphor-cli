//! Reading one place for `metaphor brief`: the files an issue names there, their users one step
//! out (`dit code users`), the tests beside both, the spec rules on them, and the users in the
//! apps that link it. The lookups are passed in, so the order and the notes are tested without
//! `dit`.

use crate::brief_files::{
    files_under, landmarks_in, load_machines, load_spec_rules, migrations_named, rust_test_sources,
    spec_files_named,
};
use crate::brief_map::Place;
use crate::brief_page::{Part, PartKind};
use crate::brief_spec::{machine_tests, rules_by_code, rules_for_files, Machine, SpecRule};
use crate::brief_text::{
    after_name, ending_with, is_barrel, is_test_file, parse_explain, parse_users, parse_where,
    test_files_beside, Hit, References,
};
use crate::dit_tracker::run_text;
use crate::linked_users::{self, App, Library};
use std::collections::BTreeMap;
use std::path::Path;

/// At most this many files with one name (or one path ending) are listed.
pub const MAX_SAME_NAME: usize = 3;
/// At most this many users of one file are listed.
pub const MAX_USERS_PER_FILE: usize = 6;

/// A path as an issue writes it, made relative to the place: with or without the place's own
/// name in front, and with or without the leading `src/` an issue often leaves out.
#[must_use]
pub fn resolve_in(dir: &Path, path: &str) -> Option<String> {
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let rel = after_name(path, &name);
    [rel.to_string(), format!("src/{rel}")]
        .into_iter()
        .find(|candidate| dir.join(candidate).is_file())
}

/// How one place answers the questions `named_files` asks.
pub struct Lookup<'a> {
    pub dir: &'a Path,
    /// The file defining a code name, from `dit code explain`.
    pub where_defined: &'a dyn Fn(&str) -> Option<String>,
    /// The files with this name.
    pub find_named: &'a dyn Fn(&str) -> Vec<String>,
    /// The files whose path ends with this partial path.
    pub find_ending: &'a dyn Fn(&str) -> Vec<String>,
}

fn add(hits: &mut Vec<Hit>, path: &str, note: String) {
    if !hits.iter().any(|h| h.path == path) {
        hits.push(Hit::new(path, note));
    }
}

fn by_path(hits: &mut Vec<Hit>, look: &Lookup, path: &str) {
    if let Some(rel) = resolve_in(look.dir, path) {
        add(hits, &rel, "named by the issue".to_string());
        return;
    }
    // A partial path: the issue left out folders above it, not only src/.
    let name = look
        .dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let found = (look.find_ending)(after_name(path, &name));
    for rel in found.iter().take(MAX_SAME_NAME) {
        let note = if found.len() == 1 {
            "named by the issue".to_string()
        } else {
            format!(
                "named by the issue; {} files end with `{path}`",
                found.len()
            )
        };
        add(hits, rel, note);
    }
}

/// The files of one place the issue names: by bare file name, by path, by a migration stamp, as
/// the enforcer of a spec rule it cites, or as the home of a code name it uses. Each once, in that
/// order.
#[must_use]
pub fn named_files(look: &Lookup, refs: &References, named_rules: &[SpecRule]) -> Vec<Hit> {
    let mut hits: Vec<Hit> = Vec::new();
    for file_name in &refs.file_names {
        let found = (look.find_named)(file_name);
        for rel in found.iter().take(MAX_SAME_NAME) {
            let note = if found.len() == 1 {
                "named by the issue".to_string()
            } else {
                format!("named by the issue; {} files have this name", found.len())
            };
            add(&mut hits, rel, note);
        }
    }
    for path in &refs.paths {
        by_path(&mut hits, look, path);
    }
    // Other paths (a script, a doc) only as files: a folder of an app says too little.
    for path in refs
        .other_paths
        .iter()
        .filter(|p| Path::new(p).extension().is_some())
    {
        by_path(&mut hits, look, path);
    }
    for stamp in &refs.migrations {
        for name in migrations_named(look.dir, stamp) {
            add(
                &mut hits,
                &format!("migrations/{name}"),
                "migration named by the issue".to_string(),
            );
        }
    }
    for rule in named_rules {
        for rel in &rule.enforced_by {
            if look.dir.join(rel).is_file() {
                let why = if refs.rule_ids.contains(&rule.id) {
                    "which the issue cites".to_string()
                } else {
                    format!("whose code `{}` the issue names", rule.error_code)
                };
                add(&mut hits, rel, format!("enforces {}, {why}", rule.id));
            }
        }
    }
    for symbol in &refs.symbols {
        let Some(rel) = (look.where_defined)(symbol).filter(|r| !is_barrel(r)) else {
            continue;
        };
        if let Some(hit) = hits.iter_mut().find(|h| h.path == rel) {
            hit.note = format!("{}; defines `{symbol}`", hit.note);
        } else {
            hits.push(Hit::new(
                rel,
                format!("defines `{symbol}`, which the issue names"),
            ));
        }
    }
    hits
}

/// Whether a place holds anything the issue names exactly: a cited rule, a migration, a path.
#[must_use]
pub fn holds_reference(dir: &Path, refs: &References) -> bool {
    let ids: Vec<String> = load_spec_rules(dir).into_iter().map(|r| r.id).collect();
    if refs.rule_ids.iter().any(|id| ids.contains(id)) {
        return true;
    }
    let exact = References {
        migrations: refs.migrations.clone(),
        paths: refs.paths.clone(),
        other_paths: refs.other_paths.clone(),
        ..References::default()
    };
    let files = std::cell::OnceCell::new();
    let ending = |partial: &str| -> Vec<String> {
        ending_with(files.get_or_init(|| files_under(dir, &[])), partial)
    };
    let look = Lookup {
        dir,
        where_defined: &|_| None,
        find_named: &|_| Vec::new(),
        find_ending: &|partial| {
            // Only an other path (a script, a doc) is looked for by its ending here: a source path
            // that does not resolve exactly does not choose the app.
            if exact.other_paths.iter().any(|p| p.ends_with(partial)) {
                ending(partial)
            } else {
                Vec::new()
            }
        },
    };
    !named_files(&look, &exact, &[]).is_empty()
}

/// What `read_place` needs to know besides the place itself.
pub struct ReadContext<'a> {
    pub refs: &'a References,
    pub words: &'a [String],
    /// How many word-search guesses to list (0 runs no search).
    pub guesses: usize,
    pub landmarks: &'a [String],
    /// The apps that may link this place, for users across repositories.
    pub apps: &'a [App],
}

fn dit_lines(args: &[&str], dir: &Path) -> String {
    run_text("dit", args, dir)
}

/// Read one app or framework repo.
#[must_use]
pub fn read_place(
    name: &str,
    kind: PartKind,
    place: &Place,
    dir: &Path,
    ctx: &ReadContext,
) -> Part {
    let files = files_under(dir, &[]);
    let all_rules = load_spec_rules(dir);
    let named_rules = rules_by_code(&all_rules, &ctx.refs.rule_ids, &ctx.refs.codes);
    let where_defined = |symbol: &str| parse_explain(&dit_lines(&["code", "explain", symbol], dir));
    let find_named = |file_name: &str| -> Vec<String> {
        files
            .iter()
            .filter(|rel| Path::new(rel).file_name().is_some_and(|n| n == file_name))
            .cloned()
            .collect()
    };
    let find_ending = |partial: &str| ending_with(&files, partial);
    let look = Lookup {
        dir,
        where_defined: &where_defined,
        find_named: &find_named,
        find_ending: &find_ending,
    };
    let named = named_files(&look, ctx.refs, &named_rules);
    let mut part = Part::new(name, kind, place.clone());
    if ctx.guesses > 0 {
        let mut args = vec!["code", "where"];
        args.extend(ctx.words.iter().map(String::as_str));
        args.extend(["--limit", "20"]);
        part.guesses = parse_where(&dit_lines(&args, dir))
            .into_iter()
            .filter(|h| !named.iter().any(|n| n.path == h.path) && !is_test_file(&h.path))
            .take(ctx.guesses)
            .collect();
    }
    let mut hits = named.clone();
    let held_by = machines_named(dir, &files, &ctx.refs.types, &mut hits);
    part.users = users_of(&hits, dir);
    part.tests = tests_of(&hits, &part.users, held_by, dir);
    part.spec_rules = rules_for_files(
        &all_rules,
        &named.iter().map(|h| h.path.clone()).collect::<Vec<_>>(),
    )
    .into_iter()
    .filter(|r| !named_rules.contains(r))
    .collect();
    part.named_rules = named_rules;
    part.spec_files = spec_files_named(dir, ctx.words);
    (part.linked_users, part.linked_tests) = linked(name, dir, &hits, ctx.apps);
    part.links = std::fs::read_to_string(dir.join("package.json"))
        .map(|text| linked_users::links_of(&text))
        .unwrap_or_default();
    part.landmarks = landmarks_in(dir, ctx.landmarks);
    part.hits = hits;
    part
}

/// The hook file of each state machine the issue names joins the hits; the tests that load those
/// machines are returned.
fn machines_named(
    dir: &Path,
    files: &[String],
    types: &[String],
    hits: &mut Vec<Hit>,
) -> Vec<String> {
    let machines: Vec<Machine> = load_machines(dir)
        .into_iter()
        .filter(|m| types.contains(&m.entity))
        .collect();
    let mut held_by: Vec<String> = Vec::new();
    if machines.is_empty() {
        return held_by;
    }
    let sources = rust_test_sources(dir, files);
    for machine in &machines {
        let rel = format!("schema/hooks/{}", machine.hook_file);
        let note = format!(
            "declares the `{}.{}` state machine, which the issue names",
            machine.entity, machine.field
        );
        if let Some(hit) = hits.iter_mut().find(|h| h.path == rel) {
            hit.note = format!("{}; {note}", hit.note);
        } else {
            hits.push(Hit::new(rel, note));
        }
        for test in machine_tests(&sources, machine) {
            if !held_by.contains(&test) {
                held_by.push(test);
            }
        }
    }
    held_by
}

fn users_of(hits: &[Hit], dir: &Path) -> Vec<(String, Vec<String>)> {
    hits.iter()
        .filter_map(|hit| {
            let mut found = parse_users(&dit_lines(&["code", "users", &hit.path], dir), &hit.path);
            found.truncate(MAX_USERS_PER_FILE);
            (!found.is_empty()).then(|| (hit.path.clone(), found))
        })
        .collect()
}

fn tests_of(
    hits: &[Hit],
    users: &[(String, Vec<String>)],
    held_by: Vec<String>,
    dir: &Path,
) -> Vec<String> {
    let mut tests = held_by;
    let paths = hits
        .iter()
        .map(|h| &h.path)
        .chain(users.iter().flat_map(|(_, us)| us.iter()));
    for path in paths {
        for test in test_files_beside(path, |rel| dir.join(rel).is_file()) {
            if !tests.contains(&test) {
                tests.push(test);
            }
        }
    }
    tests
}

/// A test of a linking app, listed once; the app gets a row with its first test.
fn add_test(tests: &mut Vec<(String, Vec<String>)>, app: &str, test: String) {
    match tests.iter_mut().find(|(c, _)| c == app) {
        Some((_, listed)) if !listed.contains(&test) => listed.push(test),
        Some(_) => {}
        None => tests.push((app.to_string(), vec![test])),
    }
}

type Linked = (
    Vec<(String, BTreeMap<String, Vec<String>>)>,
    Vec<(String, Vec<String>)>,
);

/// For a library's named files, the files of each linking app that import them, and the tests
/// beside those.
fn linked(library: &str, dir: &Path, hits: &[Hit], apps: &[App]) -> Linked {
    let consumers = linked_users::linking_apps(apps, library);
    if consumers.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let lib = Library::open(dir);
    let mut indexes: BTreeMap<String, Vec<(String, linked_users::Imports)>> = BTreeMap::new();
    let mut users: Vec<(String, BTreeMap<String, Vec<String>>)> = Vec::new();
    let mut tests: Vec<(String, Vec<String>)> = Vec::new();
    for hit in hits {
        for app in &consumers {
            let index = indexes
                .entry(app.name.clone())
                .or_insert_with(|| linked_users::import_index(&app.dir, library));
            let files = lib.users_of(&hit.path, index);
            if files.is_empty() {
                continue;
            }
            for path in &files {
                for test in test_files_beside(path, |rel| app.dir.join(rel).is_file()) {
                    add_test(&mut tests, &app.name, test);
                }
            }
            match users.iter_mut().find(|(p, _)| *p == hit.path) {
                Some((_, by_app)) => {
                    by_app.insert(app.name.clone(), files);
                }
                None => users.push((
                    hit.path.clone(),
                    BTreeMap::from([(app.name.clone(), files)]),
                )),
            }
        }
    }
    (users, tests)
}

/// A workspace path the issue names, if it is a file or folder outside the app checkouts.
#[must_use]
pub fn workspace_hit(root: &Path, path: &str, skip_top: &[String]) -> Option<Hit> {
    let rel = path.trim_start_matches("./").trim_end_matches('/');
    let top = rel.split('/').next().unwrap_or("");
    if rel.is_empty() || skip_top.iter().any(|s| s == top) || rel.split('/').any(|p| p == "..") {
        return None;
    }
    let full = root.join(rel);
    if full.is_file() {
        Some(Hit::new(rel, "named by the issue"))
    } else if full.is_dir() {
        Some(Hit::new(rel, "folder named by the issue"))
    } else {
        None
    }
}

/// The users and tests of the workspace files the issue names, read like an app's.
#[must_use]
pub fn workspace_users_and_tests(
    root: &Path,
    hits: &[Hit],
) -> (Vec<(String, Vec<String>)>, Vec<String>) {
    let files: Vec<Hit> = hits
        .iter()
        .filter(|h| root.join(&h.path).is_file())
        .cloned()
        .collect();
    let users = users_of(&files, root);
    let tests = tests_of(&files, &users, Vec::new(), root);
    (users, tests)
}

#[cfg(test)]
#[path = "brief_read_tests.rs"]
mod tests;
