//! Which files of a linking app import a changed library file.

use super::{
    exported_names, imports_from, is_test_file, links_of, resolve_export, uses_file, App, Exports,
    Library, Names,
};

fn names(items: &[&str]) -> Names {
    items.iter().map(|s| (*s).to_string()).collect()
}

fn exports() -> Exports {
    serde_json::from_str(
        r#"{
        ".": "./src/index.ts",
        "./react/*": "./src/react/*.tsx",
        "./bb/words": "./src/bb/words.ts",
        "./scripts/stateWords": {"types": "./scripts/stateWords.d.mts",
                                 "default": "./scripts/stateWords.mjs"}
    }"#,
    )
    .expect("exports parse")
}

#[test]
fn links_are_link_dependencies_only() {
    let package = r#"{"dependencies": {"reelay-ui": "link:../reelay-ui", "react": "^19"},
        "devDependencies": {"reelay-sdk-web": "link:../reelay-sdk-web"}}"#;
    let mut found = links_of(package);
    found.sort();
    assert_eq!(found, ["reelay-sdk-web", "reelay-ui"]);
    assert_eq!(links_of("not json"), Vec::<String>::new());
}

#[test]
fn exported_names_by_declaration_and_list() {
    let source = "export const ROLE_LABEL = {};\nexport function onlyRoles() {}\n\
                  export type StoreRole = string;\nexport interface Word {}\n\
                  const hidden = 1;\nexport { hidden as shown, type Other };\n";
    assert_eq!(
        exported_names(source),
        names(&[
            "ROLE_LABEL",
            "onlyRoles",
            "StoreRole",
            "Word",
            "shown",
            "Other"
        ])
    );
}

#[test]
fn imports_read_names_subpaths_and_multiline_clauses() {
    let source = "import { a } from 'react';\n\
                  import {\n  ROLE_LABEL,\n  type StoreRole,\n  onlyRoles as only,\n} from 'reelay-ui';\n\
                  import Pill from 'reelay-ui/react/Pill';\n\
                  import * as ui from \"reelay-ui\";\n\
                  export { dayLabel } from 'reelay-ui';\n\
                  import { x } from 'reelay-ui-extra';\n";
    assert_eq!(
        imports_from(source, "reelay-ui"),
        vec![
            (
                String::new(),
                names(&["ROLE_LABEL", "StoreRole", "onlyRoles"])
            ),
            ("react/Pill".to_string(), names(&["*"])),
            (String::new(), names(&["*"])),
            (String::new(), names(&["dayLabel"])),
        ]
    );
}

#[test]
fn exports_resolve_exact_wildcard_conditional_and_missing() {
    let e = exports();
    assert_eq!(resolve_export(&e, "").as_deref(), Some("src/index.ts"));
    assert_eq!(
        resolve_export(&e, "react/Pill").as_deref(),
        Some("src/react/Pill.tsx")
    );
    assert_eq!(
        resolve_export(&e, "bb/words").as_deref(),
        Some("src/bb/words.ts")
    );
    assert_eq!(
        resolve_export(&e, "scripts/stateWords").as_deref(),
        Some("scripts/stateWords.mjs")
    );
    assert_eq!(resolve_export(&e, "nowhere/else"), None);
    assert_eq!(resolve_export(&Exports::None, ""), None);
}

#[test]
fn a_file_is_used_by_its_path_or_by_a_name_through_the_barrel() {
    let e = exports();
    let lib = names(&["ROLE_LABEL", "onlyRoles"]);
    let labels = "src/labels.ts";
    assert!(uses_file(labels, &lib, "", &names(&["ROLE_LABEL"]), &e));
    assert!(!uses_file(labels, &lib, "", &names(&["formatMinor"]), &e));
    assert!(uses_file(
        "src/react/Pill.tsx",
        &Names::new(),
        "react/Pill",
        &names(&["*"]),
        &e
    ));
    // A deep import of another file does not reach labels.ts, whatever names it takes.
    assert!(!uses_file(
        labels,
        &lib,
        "bb/words",
        &names(&["ROLE_LABEL"]),
        &e
    ));
    // Without an exports map a subpath is read under src/.
    assert!(uses_file(
        "src/timeline/timeline.ts",
        &Names::new(),
        "timeline/timeline",
        &names(&["x"]),
        &Exports::None
    ));
}

#[test]
fn test_files_by_name_or_folder() {
    assert!(is_test_file("src/a.test.ts"));
    assert!(is_test_file("src/a_tests.rs"));
    assert!(is_test_file("src/a.spec.tsx"));
    assert!(is_test_file("tests/flow.rs"));
    assert!(!is_test_file("src/tests.ts"));
    assert!(!is_test_file("src/latest.ts"));
}

#[test]
fn the_users_of_a_changed_file_come_from_the_linking_apps_sources_first() {
    let tmp = tempfile::TempDir::new().expect("temp dir");
    let root = tmp.path();
    let write = |rel: &str, text: &str| {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, text).expect("write");
    };
    write(
        "lib/package.json",
        r#"{"name": "lib", "exports": {".": "./src/index.ts"}}"#,
    );
    write("lib/src/index.ts", "export * from './labels';\n");
    write("lib/src/labels.ts", "export const ROLE_LABEL = {};\n");
    write(
        "app/package.json",
        r#"{"dependencies": {"lib": "link:../lib"}}"#,
    );
    write("app/src/a.tsx", "import { ROLE_LABEL } from 'lib';\n");
    write("app/src/a.test.tsx", "import { ROLE_LABEL } from 'lib';\n");
    write("app/src/b.ts", "import { other } from 'lib';\n");
    write(
        "app/node_modules/lib/x.ts",
        "import { ROLE_LABEL } from 'lib';\n",
    );
    write(
        "other/package.json",
        r#"{"dependencies": {"react": "^19"}}"#,
    );
    let apps = [
        App {
            name: "other".to_string(),
            dir: root.join("other"),
        },
        App {
            name: "app".to_string(),
            dir: root.join("app"),
        },
    ];
    let linking = super::linking_apps(&apps, "lib");
    assert_eq!(linking.len(), 1);
    let index = super::import_index(&linking[0].dir, "lib");
    let library = Library::open(&root.join("lib"));
    assert_eq!(
        library.users_of("src/labels.ts", &index),
        ["src/a.tsx", "src/a.test.tsx"]
    );
    assert_eq!(
        library.users_of("src/index.ts", &index),
        Vec::<String>::new()
    );
}
