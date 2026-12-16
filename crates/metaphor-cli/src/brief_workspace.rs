//! The workspace as `metaphor brief` reads it: its root and main checkout, its map and rules
//! page, the checkouts of its apps, and the section for its own folders (outside the apps) that
//! an issue names by path or by an area's phrase.

use crate::brief_files::main_checkout;
use crate::brief_map::{self, BriefMap, Place};
use crate::brief_page::{Part, PartKind};
use crate::brief_read::{workspace_hit, workspace_users_and_tests};
use crate::brief_text::{places_named, Hit, References};
use crate::dit_tracker;
use crate::done_check::repo_name_from_remote;
use crate::linked_users::App;
use std::path::{Path, PathBuf};

/// The workspace as the brief reads it.
pub struct Workspace {
    pub root: PathBuf,
    pub main: PathBuf,
    pub name: String,
    pub map: BriefMap,
    pub rules_text: String,
    /// The map's apps and their checkouts, in map order.
    pub apps: Vec<(String, PathBuf)>,
    /// Every project with a `package.json`, for users across repositories.
    pub linking: Vec<App>,
    /// The top-level folders holding project checkouts (`apps`, `modules`).
    pub project_tops: Vec<String>,
}

fn absolute(cwd: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    }
}

impl Workspace {
    /// Find the workspace from the current folder and read its map and rules page.
    ///
    /// # Errors
    /// A message when there is no workspace, or its map or rules page cannot be read.
    pub fn open(map: Option<&Path>) -> Result<Self, String> {
        let cwd =
            std::env::current_dir().map_err(|error| format!("no current folder ({error})"))?;
        let (manifest, root) = metaphor_workspace::find_and_load(&cwd)
            .map_err(|error| format!("cannot find the workspace ({error})"))?;
        let map_path = map.map_or_else(|| root.join(brief_map::MAP_FILE), |m| absolute(&cwd, m));
        let text = std::fs::read_to_string(&map_path)
            .map_err(|error| format!("cannot read {} ({error})", map_path.display()))?;
        let map = brief_map::parse(&text)
            .map_err(|error| format!("cannot read {} ({error})", map_path.display()))?;
        let rules_path = root.join(map.rules.file());
        let rules_text = std::fs::read_to_string(&rules_path)
            .map_err(|error| format!("cannot read {} ({error})", rules_path.display()))?;
        let checkout = |name: &str| -> PathBuf {
            let project = manifest.projects.iter().find(|p| {
                p.name == name || Path::new(&p.path).file_name().is_some_and(|f| f == name)
            });
            dit_tracker::checkout_of(&root, project.map_or(name, |p| p.path.as_str()))
        };
        let apps = map
            .apps
            .keys()
            .map(|name| (name.to_string(), checkout(name)))
            .collect();
        let linking = manifest
            .projects
            .iter()
            .filter_map(|project| {
                let dir = dit_tracker::checkout_of(&root, &project.path);
                let name = dir.file_name()?.to_string_lossy().into_owned();
                dir.join("package.json")
                    .is_file()
                    .then_some(App { name, dir })
            })
            .collect();
        let mut project_tops: Vec<String> = manifest
            .projects
            .iter()
            .filter_map(|p| p.path.split('/').next().map(str::to_string))
            .filter(|top| !top.is_empty() && top != "." && top != "..")
            .collect();
        project_tops.sort();
        project_tops.dedup();
        let main = main_checkout(&root);
        let mut name = repo_name_from_remote(&dit_tracker::run_text(
            "git",
            &["remote", "get-url", "origin"],
            &root,
        ));
        if name.is_empty() {
            name = main
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
        }
        Ok(Self {
            root,
            main,
            name,
            map,
            rules_text,
            apps,
            linking,
            project_tops,
        })
    }

    #[must_use]
    pub fn app_dir(&self, name: &str) -> Option<&Path> {
        self.apps
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, d)| d.as_path())
    }

    /// Where a framework repo is checked out: `BRIEF_UPSTREAM_ROOT`, else the map's root taken
    /// from the workspace's main checkout.
    #[must_use]
    pub fn upstream_dir(&self, name: &str) -> PathBuf {
        let root = std::env::var_os("BRIEF_UPSTREAM_ROOT").map_or_else(
            || {
                self.main
                    .join(self.map.upstream.as_ref().map_or("", |u| u.root.as_str()))
            },
            PathBuf::from,
        );
        root.canonicalize().unwrap_or(root).join(name)
    }
}

/// The workspace's own folders the issue names: the files and folders outside the app checkouts,
/// and the areas it names by a phrase.
#[must_use]
pub fn workspace_part(ws: &Workspace, refs: &References, title: &str, body: &str) -> Option<Part> {
    let mut hits: Vec<Hit> = Vec::new();
    for path in refs.paths.iter().chain(&refs.other_paths) {
        if let Some(hit) = workspace_hit(&ws.root, path, &ws.project_tops) {
            if !hits.iter().any(|h| h.path == hit.path) {
                hits.push(hit);
            }
        }
    }
    let Some(map) = ws.map.workspace.as_ref() else {
        return (!hits.is_empty())
            .then(|| context_part(ws, hits, &Place::default(), PartKind::Workspace));
    };
    let areas = map
        .areas
        .iter()
        .map(|(name, area)| (name, area.phrases.as_slice()));
    for area in places_named(title, body, areas) {
        let under = |h: &Hit| h.path == area || h.path.starts_with(&format!("{area}/"));
        if !hits.iter().any(under) && ws.root.join(&area).is_dir() {
            let text = format!("{title} {body}").to_lowercase();
            let phrases = map
                .areas
                .get(&area)
                .map_or(&[][..], |a| a.phrases.as_slice());
            let phrase = phrases
                .iter()
                .find(|p| text.contains(&p.to_lowercase()))
                .map_or_else(|| area.clone(), Clone::clone);
            hits.push(Hit::new(
                &area,
                format!("folder named by the issue as `{phrase}`"),
            ));
        }
    }
    if hits.is_empty() {
        return None;
    }
    let context = hits.iter().all(|h| {
        map.context
            .iter()
            .any(|glob| brief_map::glob_match(glob, &h.path))
    });
    let mut place = Place {
        checks: map.checks.clone(),
        ..Place::default()
    };
    for (folder, area) in map.areas.iter() {
        let applies = hits
            .iter()
            .any(|h| h.path == folder || h.path.starts_with(&format!("{folder}/")));
        if !applies {
            continue;
        }
        for check in &area.checks {
            if !place.checks.contains(check) {
                place.checks.push(check.clone());
            }
        }
        place.kind = place.kind.or_else(|| area.kind.clone());
        place.tests = place.tests.or_else(|| area.tests.clone());
        place.start_from.extend(area.start_from.iter().cloned());
    }
    let kind = if context {
        PartKind::Context
    } else {
        PartKind::Workspace
    };
    Some(context_part(ws, hits, &place, kind))
}

fn context_part(ws: &Workspace, hits: Vec<Hit>, place: &Place, kind: PartKind) -> Part {
    let mut part = Part::new(ws.name.clone(), kind, place.clone());
    if kind != PartKind::Context {
        (part.users, part.tests) = workspace_users_and_tests(&ws.root, &hits);
    }
    part.hits = hits;
    part
}
