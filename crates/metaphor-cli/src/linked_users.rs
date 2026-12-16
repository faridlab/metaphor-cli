//! Which files of the apps that link a TypeScript library import one of its files.
//!
//! An app links a sibling library with a `link:../<library>` dependency in its `package.json`, so
//! a change to the library reaches the app without a release. A changed library file is used by an
//! app file that imports it by its path (directly or through the library's `exports` map), or that
//! takes one of the names it exports through a barrel (`index.ts`).

use fancy_regex::Regex;
use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// The suffixes of TypeScript and JavaScript source files.
pub const SOURCE_SUFFIXES: [&str; 5] = [".ts", ".tsx", ".mts", ".js", ".mjs"];
/// Files that only re-export other files.
pub const BARREL_NAMES: [&str; 6] = [
    "mod.rs",
    "mod.ext.rs",
    "lib.rs",
    "main.rs",
    "index.ts",
    "index.tsx",
];
const SKIP_FOLDERS: [&str; 7] = [
    "node_modules",
    "dist",
    "build",
    "coverage",
    ".git",
    "generated",
    "target",
];

/// The names one import takes; `*` for a namespace or default import.
pub type Names = BTreeSet<String>;
/// Each import of a library in a module: the subpath after the library's name (empty for the
/// root) and the names it takes.
pub type Imports = Vec<(String, Names)>;

/// The `exports` map of a `package.json`, its keys in the order the file writes them (the first
/// wildcard pattern that matches wins, as in Node).
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Exports {
    #[default]
    None,
    Map(Vec<(String, Value)>),
}

impl<'de> Deserialize<'de> for Exports {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Ordered;
        impl<'de> Visitor<'de> for Ordered {
            type Value = Exports;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("any JSON value")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Exports, A::Error> {
                let mut pairs = Vec::new();
                while let Some((key, value)) = map.next_entry::<String, Value>()? {
                    pairs.push((key, value));
                }
                Ok(Exports::Map(pairs))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Exports, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Exports::None)
            }
            fn visit_bool<E>(self, _: bool) -> Result<Exports, E> {
                Ok(Exports::None)
            }
            fn visit_i64<E>(self, _: i64) -> Result<Exports, E> {
                Ok(Exports::None)
            }
            fn visit_u64<E>(self, _: u64) -> Result<Exports, E> {
                Ok(Exports::None)
            }
            fn visit_f64<E>(self, _: f64) -> Result<Exports, E> {
                Ok(Exports::None)
            }
            fn visit_str<E>(self, _: &str) -> Result<Exports, E> {
                Ok(Exports::None)
            }
            fn visit_unit<E>(self) -> Result<Exports, E> {
                Ok(Exports::None)
            }
        }
        deserializer.deserialize_any(Ordered)
    }
}

#[derive(Debug, Default, Deserialize)]
struct PackageJson {
    #[serde(default)]
    exports: Exports,
    #[serde(default)]
    dependencies: BTreeMap<String, Value>,
    #[serde(default, rename = "devDependencies")]
    dev_dependencies: BTreeMap<String, Value>,
}

fn compile(pattern: &str) -> Option<Regex> {
    Regex::new(pattern).ok()
}

static DECLARED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    compile(
        r"(?m)^export\s+(?:declare\s+)?(?:default\s+)?(?:async\s+)?(?:abstract\s+)?(?:const|let|var|function\*?|class|type|interface|enum)\s+([A-Za-z_$][\w$]*)",
    )
});
static LISTED: LazyLock<Option<Regex>> =
    LazyLock::new(|| compile(r"(?m)^export\s+(?:type\s+)?\{([^}]*)\}"));
static TYPE_WORD: LazyLock<Option<Regex>> = LazyLock::new(|| compile(r"^\s*type\s+"));
static BRACES: LazyLock<Option<Regex>> = LazyLock::new(|| compile(r"\{([^}]*)\}"));
static PLAIN_CLAUSE: LazyLock<Option<Regex>> =
    LazyLock::new(|| compile(r"^\s*(\*|[A-Za-z_$][\w$]*\s*(,|$))"));

fn without_type(item: &str) -> String {
    TYPE_WORD
        .as_ref()
        .map_or_else(|| item.to_string(), |re| re.replace(item, "").into_owned())
        .trim()
        .to_string()
}

fn group(re: Option<&Regex>, text: &str, index: usize) -> Vec<String> {
    re.map(|re| {
        re.captures_iter(text)
            .filter_map(Result::ok)
            .map(|caps| caps.get(index).map_or("", |m| m.as_str()).to_string())
            .collect()
    })
    .unwrap_or_default()
}

/// The workspace packages a `package.json` links: dependencies written `link:../<name>`.
#[must_use]
pub fn links_of(package_json: &str) -> Vec<String> {
    let Ok(package) = serde_json::from_str::<PackageJson>(package_json) else {
        return Vec::new();
    };
    let mut deps = package.dependencies;
    deps.extend(package.dev_dependencies);
    deps.into_iter()
        .filter(|(_, spec)| spec.as_str().is_some_and(|s| s.starts_with("link:../")))
        .map(|(name, _)| name)
        .collect()
}

/// The names a TypeScript module exports by declaration or by an export list.
#[must_use]
pub fn exported_names(source: &str) -> Names {
    let mut names: Names = group(DECLARED.as_ref(), source, 1).into_iter().collect();
    for listed in group(LISTED.as_ref(), source, 1) {
        for item in listed.split(',') {
            let item = without_type(item);
            if !item.is_empty() {
                let shown = item.rsplit(" as ").next().unwrap_or_default();
                names.insert(shown.trim().to_string());
            }
        }
    }
    names
}

/// Each import or re-export of a package in a module.
#[must_use]
pub fn imports_from(source: &str, package: &str) -> Imports {
    let pattern = format!(
        r#"(?:import|export)\s+(?:type\s+)?([^;'"]*?)\s*from\s*['"]{}(?:/([^'"]*))?['"]"#,
        fancy_regex::escape(package)
    );
    let Some(re) = compile(&pattern) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for caps in re.captures_iter(source).filter_map(Result::ok) {
        let clause = caps.get(1).map_or("", |m| m.as_str());
        let subpath = caps.get(2).map_or("", |m| m.as_str()).to_string();
        let mut names = Names::new();
        let braces = BRACES
            .as_ref()
            .and_then(|re| re.captures(clause).ok().flatten())
            .and_then(|caps| caps.get(1).map(|m| m.as_str().to_string()));
        if let Some(inner) = &braces {
            for item in inner.split(',') {
                let item = without_type(item);
                if !item.is_empty() {
                    let taken = item.split(" as ").next().unwrap_or_default();
                    names.insert(taken.trim().to_string());
                }
            }
        }
        let plain = PLAIN_CLAUSE
            .as_ref()
            .is_some_and(|re| re.is_match(clause).unwrap_or(false));
        if braces.is_none() || plain {
            names.insert("*".to_string());
        }
        found.push((subpath, names));
    }
    found
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn target(value: &Value) -> Option<String> {
    let value = match value {
        Value::Object(map) => ["import", "default", "types"]
            .iter()
            .find_map(|key| map.get(*key).filter(|v| truthy(v)))?,
        other => other,
    };
    value
        .as_str()
        .map(|s| s.strip_prefix("./").unwrap_or(s).to_string())
}

/// The file a package subpath names through its `exports` map, relative to the package (an empty
/// subpath is the root); `None` without a map or a matching key.
#[must_use]
pub fn resolve_export(exports: &Exports, subpath: &str) -> Option<String> {
    let Exports::Map(pairs) = exports else {
        return None;
    };
    let key = if subpath.is_empty() {
        ".".to_string()
    } else {
        format!("./{subpath}")
    };
    if let Some((_, value)) = pairs.iter().find(|(k, _)| *k == key) {
        return target(value);
    }
    for (pattern, value) in pairs {
        if pattern.matches('*').count() != 1 {
            continue;
        }
        let (head, tail) = pattern.split_once('*').unwrap_or_default();
        if key.starts_with(head) && key.ends_with(tail) && key.len() >= head.len() + tail.len() {
            let middle = &key[head.len()..key.len() - tail.len()];
            return target(value).map(|resolved| resolved.replace('*', middle));
        }
    }
    None
}

fn file_name(path: &str) -> &str {
    Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
}

/// Whether one import of a library reaches one of its files: the import names the file itself,
/// or it goes through a barrel and takes a name the file exports.
#[must_use]
pub fn uses_file(
    lib_file: &str,
    lib_names: &Names,
    subpath: &str,
    names: &Names,
    exports: &Exports,
) -> bool {
    let mut resolved = resolve_export(exports, subpath);
    if resolved.is_none() && !subpath.is_empty() {
        let stem = Path::new("src").join(subpath).display().to_string();
        resolved = Some(
            SOURCE_SUFFIXES
                .iter()
                .map(|suffix| format!("{stem}{suffix}"))
                .find(|candidate| candidate == lib_file)
                .unwrap_or(stem),
        );
    }
    if resolved.as_deref() == Some(lib_file) {
        return true;
    }
    let through_barrel = resolved
        .as_deref()
        .is_none_or(|r| BARREL_NAMES.contains(&file_name(r)));
    through_barrel && (names.contains("*") || !names.is_disjoint(lib_names))
}

/// Whether a path is a test file by the workspace's naming rules, or one in a top-level `tests/`
/// folder.
#[must_use]
pub fn is_test_file(path: &str) -> bool {
    let p = Path::new(path);
    let name = file_name(path);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    ["_tests", ".test", ".spec"]
        .iter()
        .any(|end| stem.ends_with(end))
        || name.contains(".test.")
        || p.components()
            .next()
            .is_some_and(|c| c.as_os_str() == "tests")
}

fn has_source_suffix(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| SOURCE_SUFFIXES.iter().any(|s| &s[1..] == e))
}

/// The source files of an app, relative to it, without dependencies, builds and generated code.
#[must_use]
pub fn source_files(app_dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = walkdir::WalkDir::new(app_dir)
        .into_iter()
        .filter_entry(|entry| {
            entry.depth() == 0
                || !entry.file_type().is_dir()
                || !entry
                    .file_name()
                    .to_str()
                    .is_some_and(|n| SKIP_FOLDERS.contains(&n))
        })
        .filter_map(Result::ok)
        .filter(|entry| !entry.file_type().is_dir() && has_source_suffix(entry.path()))
        .filter_map(|entry| {
            entry
                .path()
                .strip_prefix(app_dir)
                .ok()
                .map(Path::to_path_buf)
        })
        .collect();
    found.sort();
    found
}

/// An app that links libraries: its name (the folder name its siblings link it by) and checkout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub name: String,
    pub dir: PathBuf,
}

/// The apps among `apps` whose `package.json` links `library`.
#[must_use]
pub fn linking_apps<'a>(apps: &'a [App], library: &str) -> Vec<&'a App> {
    let mut found: Vec<&App> = apps
        .iter()
        .filter(|app| {
            std::fs::read_to_string(app.dir.join("package.json"))
                .is_ok_and(|text| links_of(&text).iter().any(|l| l == library))
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// Every file of an app that imports a package, with what it imports. Build it once per app and
/// library and pass it to [`users_of`] for each changed file.
#[must_use]
pub fn import_index(app_dir: &Path, package: &str) -> Vec<(String, Imports)> {
    source_files(app_dir)
        .into_iter()
        .filter_map(|rel| {
            let bytes = std::fs::read(app_dir.join(&rel)).ok()?;
            let text = String::from_utf8_lossy(&bytes);
            if !text.contains(package) {
                return None;
            }
            let found = imports_from(&text, package);
            (!found.is_empty()).then(|| (rel.display().to_string(), found))
        })
        .collect()
}

/// A library checkout read for one search: its exports map and the changed file's names.
pub struct Library {
    pub dir: PathBuf,
    exports: Exports,
}

impl Library {
    #[must_use]
    pub fn open(dir: &Path) -> Self {
        let exports = std::fs::read_to_string(dir.join("package.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<PackageJson>(&text).ok())
            .map(|p| p.exports)
            .unwrap_or_default();
        Self {
            dir: dir.to_path_buf(),
            exports,
        }
    }

    /// The files of one app's import index that use `lib_file`, sources first, then tests.
    #[must_use]
    pub fn users_of(&self, lib_file: &str, index: &[(String, Imports)]) -> Vec<String> {
        let source = self.dir.join(lib_file);
        let name = file_name(lib_file);
        if !has_source_suffix(&source) || !source.is_file() || BARREL_NAMES.contains(&name) {
            return Vec::new();
        }
        let text = std::fs::read(&source)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        let names = exported_names(&text);
        let mut users: Vec<String> = index
            .iter()
            .filter(|(_, imports)| {
                imports
                    .iter()
                    .any(|(sub, taken)| uses_file(lib_file, &names, sub, taken, &self.exports))
            })
            .map(|(path, _)| path.clone())
            .collect();
        // Source files first: they are the callers to keep working; their tests come below.
        users.sort_by(|a, b| (is_test_file(a), a).cmp(&(is_test_file(b), b)));
        users
    }
}

#[cfg(test)]
#[path = "linked_users_tests.rs"]
mod tests;
