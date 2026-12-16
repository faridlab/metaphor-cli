//! What an issue names, and what `dit code` prints.

use super::*;

#[test]
fn search_words_drop_short_stop_and_repeated_words() {
    assert_eq!(
        search_words(
            "Freeze applied_at in the moderation action guard, the guard",
            6
        ),
        ["freeze", "applied", "moderation", "action", "guard"]
    );
}

#[test]
fn apps_are_named_by_full_name_anywhere_and_by_alias_only_in_the_title() {
    let apps = ["reelay-service", "reelay-webapp", "reelay-seller"];
    let aliases = [
        ("webapp".to_string(), "reelay-webapp".to_string()),
        ("seller".to_string(), "reelay-seller".to_string()),
        ("service".to_string(), "reelay-service".to_string()),
    ];
    assert_eq!(
        apps_named(
            "Seller words",
            "reelay-webapp too",
            apps.into_iter(),
            &aliases
        ),
        ["reelay-webapp", "reelay-seller"]
    );
    assert_eq!(
        apps_named(
            "Rule check split",
            "may call the service",
            apps.into_iter(),
            &aliases
        ),
        Vec::<String>::new()
    );
}

#[test]
fn places_are_named_by_name_or_phrase() {
    let codegen = vec!["metaphor make".to_string()];
    let schema = vec!["metaphor schema".to_string()];
    let repos = || {
        [
            ("metaphor-plugin-codegen", codegen.as_slice()),
            ("metaphor-plugin-schema", schema.as_slice()),
        ]
        .into_iter()
    };
    assert_eq!(
        places_named("Print examples", "after `metaphor make <cmd>`", repos()),
        ["metaphor-plugin-codegen"]
    );
    assert_eq!(
        places_named("metaphor-plugin-schema bump", "", repos()),
        ["metaphor-plugin-schema"]
    );
    assert_eq!(
        places_named("Fix the cart", "metaphorically", repos()),
        Vec::<String>::new()
    );
}

#[test]
fn references_find_rule_ids_migrations_and_paths() {
    let refs = references_in(
        "The guard in migration 20261215600100 does not freeze applied_at. R779 says only the \
         status changes. See src/domain/entities/moderation.rs. R779 again.",
    );
    assert_eq!(refs.rule_ids, ["R779"]);
    assert_eq!(refs.migrations, ["20261215600100"]);
    assert_eq!(refs.paths, ["src/domain/entities/moderation.rs"]);
}

#[test]
fn references_find_code_names_but_not_words_or_paths() {
    let refs = references_in(
        "Give onlyRoles, ROLE_LABEL, dayLabel and checkout_mode an English path; ChatMessage too. \
         Not src/a_b.ts, not English, not R779.",
    );
    assert_eq!(
        refs.symbols,
        [
            "onlyRoles",
            "ROLE_LABEL",
            "dayLabel",
            "checkout_mode",
            "ChatMessage"
        ]
    );
}

#[test]
fn references_find_bare_file_names_but_not_paths() {
    let refs = references_in(
        "metrics.test.tsx fails; see calendar.locale.test.tsx and src/a/b.ts, not v1.2.",
    );
    assert_eq!(
        refs.file_names,
        ["metrics.test.tsx", "calendar.locale.test.tsx"]
    );
    assert_eq!(refs.paths, ["src/a/b.ts"]);
}

#[test]
fn references_find_codes_and_type_names_with_a_field() {
    let refs = references_in(
        "Refused as push_provider_invalid. NoticeDispatch.state moves; `Promo` too, and \
         PromoEvent. Not Button.tsx or Done.",
    );
    assert!(refs.codes.contains(&"push_provider_invalid".to_string()));
    assert_eq!(refs.types, ["NoticeDispatch", "PromoEvent", "Promo"]);
}

#[test]
fn references_find_paths_of_any_kind_outside_the_app_suffixes() {
    // A Python service, a folder and a shell script: the brief said "names no file" for these.
    let refs = references_in(
        "deployment/media-worker/app.py is Python; write the compose file into deployment/chaos. \
         Run scripts/weekly-mutants.sh, not https://github.com/x/y.md or ~/.local/bin/cargo-gate.",
    );
    assert_eq!(
        refs.other_paths,
        [
            "deployment/media-worker/app.py",
            "deployment/chaos",
            "scripts/weekly-mutants.sh"
        ]
    );
    assert_eq!(refs.paths, Vec::<String>::new());
}

#[test]
fn parse_where_leaves_out_barrel_files() {
    let hits = parse_where(
        "src/domain/entities/mod.rs:95  cart, checkout\nsrc/application/services/cart_service.rs:7  CartService\nsrc/index.ts:3  everything\n",
    );
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].path, "src/application/services/cart_service.rs");
    assert_eq!(hits[0].line, "7");
    assert_eq!(hits[0].note, "CartService");
}

#[test]
fn parse_users_leaves_out_the_file_itself_and_barrels() {
    assert_eq!(
        parse_users(
            "src/a.rs:170\nsrc/mod.rs:7\nsrc/b.rs:31\nsrc/b.rs:40\n3 user(s)\n",
            "src/a.rs"
        ),
        ["src/b.rs"]
    );
}

#[test]
fn parse_explain_reads_the_defining_file_or_none() {
    assert_eq!(
        parse_explain("onlyRoles in src/labels.ts\n  exports a, b\n").as_deref(),
        Some("src/labels.ts")
    );
    assert_eq!(
        parse_explain("dit: no indexed file or symbol named `x`"),
        None
    );
    assert_eq!(parse_explain(""), None);
}

#[test]
fn test_files_beside_follow_the_naming_rules() {
    let present = [
        "src/a_tests.rs",
        "src/c.test.tsx",
        "lib/test_app.py",
        "x/run.test.sh",
    ];
    let exists = |p: &str| present.contains(&p);
    assert_eq!(test_files_beside("src/a.rs", exists), ["src/a_tests.rs"]);
    assert_eq!(test_files_beside("src/c.tsx", exists), ["src/c.test.tsx"]);
    assert_eq!(
        test_files_beside("src/a_tests.rs", exists),
        ["src/a_tests.rs"]
    );
    assert_eq!(test_files_beside("lib/app.py", exists), ["lib/test_app.py"]);
    assert_eq!(test_files_beside("x/run.sh", exists), ["x/run.test.sh"]);
    assert_eq!(
        test_files_beside("src/none.rs", exists),
        Vec::<String>::new()
    );
    assert_eq!(
        test_files_beside("src/test_support.rs", exists),
        Vec::<String>::new()
    );
}

#[test]
fn ending_with_matches_whole_folder_names() {
    let files: Vec<String> = [
        "src/reelay/orders/stages.ts",
        "src/reelay/preorders/stages.ts",
        "src/orders/stages.ts.snap",
        "orders/stages.ts",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect();
    assert_eq!(
        ending_with(&files, "orders/stages.ts"),
        ["src/reelay/orders/stages.ts", "orders/stages.ts"]
    );
    assert_eq!(ending_with(&files, "missing/x.ts"), Vec::<String>::new());
}

#[test]
fn a_test_file_by_name_or_top_level_tests_folder() {
    for path in [
        "src/a_tests.rs",
        "src/b.test.ts",
        "src/c.property.test.ts",
        "tests/x_db.rs",
    ] {
        assert!(is_test_file(path), "{path}");
    }
    for path in ["src/a.rs", "src/testing.ts", "src/contest/x.ts"] {
        assert!(!is_test_file(path), "{path}");
    }
}
