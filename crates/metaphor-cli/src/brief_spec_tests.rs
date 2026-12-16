//! Hook files and the rules page.

use super::*;
use std::collections::BTreeMap;

const HOOK: &str = r#"module: reelay-service
rules:
  - id: R779
    name: an_action_only_moves_forward
    entity: ModerationAction
    assert: "only the status and the lift fields change"
    error_code: moderation_action_transition
    enforced_by: "migrations/2026_a.up.sql::guard, migrations/2026_a.up.sql::other, src/x.rs::f"

  - id: R780
    name: no_code_rule
    enforced_by: "src/y.rs::g"
"#;

const RULES_MD: &str = "# The rules

Preamble that is not a section.

## 1. Start from the scaffold

| Writing | Start from |
|---|---|
| Rust: flow, value object | metaphor make |
| An SDK client area | pnpm make:area |

## 2. Architecture

**Rust (reelay-service and modules)** rust text

**TypeScript apps** ts text

## 3. Size

| Rust file under 300 | ratchet |
| React component under 150 | ratchet |

## 4. Safety

Never read an env file.
";

fn rows() -> RulesMap {
    RulesMap {
        split_section: "2".to_string(),
        split_marker: "**TypeScript apps**".to_string(),
        rows_of: BTreeMap::from([
            (
                "rust".to_string(),
                vec![
                    "Rust: flow, value object".to_string(),
                    "Rust file under".to_string(),
                ],
            ),
            (
                "ts".to_string(),
                vec![
                    "An SDK client area".to_string(),
                    "React component under".to_string(),
                ],
            ),
        ]),
        general_sections: vec!["4".to_string()],
        ..RulesMap::default()
    }
}

fn kinds(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn hook_rules_read_their_fields_and_each_enforcer_once() {
    let rules = parse_hook_rules(HOOK, "moderation.hook.yaml");
    assert_eq!(
        rules.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        ["R779", "R780"]
    );
    assert_eq!(rules[0].error_code, "moderation_action_transition");
    assert_eq!(
        rules[0].assertion,
        "only the status and the lift fields change"
    );
    assert_eq!(
        rules[0].enforced_by,
        ["migrations/2026_a.up.sql", "src/x.rs"]
    );
    assert_eq!(rules[1].error_code, "");
}

#[test]
fn rules_for_files_keep_spec_order() {
    let rules = parse_hook_rules(HOOK, "h.hook.yaml");
    let found = rules_for_files(&rules, &kinds(&["src/y.rs", "src/x.rs"]));
    assert_eq!(
        found.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        ["R779", "R780"]
    );
}

#[test]
fn a_rare_code_cites_its_rule_but_a_common_one_does_not() {
    let rule = |id: &str, code: &str| SpecRule {
        id: id.to_string(),
        error_code: code.to_string(),
        ..SpecRule::default()
    };
    let mut rules = vec![rule("R1", "media_misconfigured")];
    rules.extend((2..6).map(|n| rule(&format!("R{n}"), "not_found")));
    let cited = rules_by_code(
        &rules,
        &kinds(&["R3"]),
        &kinds(&["media_misconfigured", "not_found"]),
    );
    assert_eq!(
        cited.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        ["R1", "R3"]
    );
}

#[test]
fn machines_are_entity_items_with_states_not_rules() {
    let text = "rules:\n  - id: R1\n    entity: NoticeDispatch\n    field: state\nstate_machines:\n  - entity: NoticeDispatch\n    field: state\n    initial: queued\n    states: [queued, sent]\n    transitions:\n      - { from: queued, to: sent, on: send }\n  - entity: Plain\n    field: kind\n  - entity: Order\n    field: status\n    transitions: []\n";
    let found: Vec<(String, String)> = parse_machines(text, "n.hook.yaml")
        .into_iter()
        .map(|m| (m.entity, m.field))
        .collect();
    assert_eq!(
        found,
        [
            ("NoticeDispatch".to_string(), "state".to_string()),
            ("Order".to_string(), "status".to_string())
        ]
    );
}

#[test]
fn machine_tests_match_the_hook_file_and_the_entity() {
    let sources = vec![
        (
            "a_tests.rs".to_string(),
            r#"Machine::load("n.hook.yaml", "NoticeDispatch", "state")"#.to_string(),
        ),
        (
            "b_tests.rs".to_string(),
            r#"Machine::load("other.hook.yaml", "NoticeDispatch", "state")"#.to_string(),
        ),
        (
            "c_tests.rs".to_string(),
            "Machine::load(\n    \"n.hook.yaml\",\n    \"NoticeDispatch\",".to_string(),
        ),
    ];
    let machine = Machine {
        entity: "NoticeDispatch".to_string(),
        field: "state".to_string(),
        hook_file: "n.hook.yaml".to_string(),
    };
    assert_eq!(
        machine_tests(&sources, &machine),
        ["a_tests.rs", "c_tests.rs"]
    );
}

#[test]
fn rules_for_rust_drop_the_typescript_half_and_rows() {
    let text = rules_for_kinds(RULES_MD, &kinds(&["rust"]), &rows());
    for kept in ["Rust: flow, value object", "rust text", "Rust file under"] {
        assert!(text.contains(kept), "{kept}");
    }
    for dropped in [
        "An SDK client area",
        "ts text",
        "React component under",
        "Preamble",
    ] {
        assert!(!text.contains(dropped), "{dropped}");
    }
}

#[test]
fn rules_for_typescript_drop_the_rust_half_and_rows() {
    let text = rules_for_kinds(RULES_MD, &kinds(&["ts"]), &rows());
    for kept in ["## 2. Architecture", "ts text", "An SDK client area"] {
        assert!(text.contains(kept), "{kept}");
    }
    for dropped in ["rust text", "Rust: flow, value object", "Rust file under"] {
        assert!(!text.contains(dropped), "{dropped}");
    }
}

#[test]
fn rules_for_both_kinds_keep_everything() {
    let text = rules_for_kinds(RULES_MD, &kinds(&["rust", "ts"]), &rows());
    for expected in [
        "rust text",
        "ts text",
        "An SDK client area",
        "Rust file under",
    ] {
        assert!(text.contains(expected), "{expected}");
    }
}

#[test]
fn work_with_no_language_gets_the_general_sections_only() {
    let text = rules_for_kinds(RULES_MD, &[], &rows());
    assert_eq!(text, "## 4. Safety\n\nNever read an env file.");
    let all = rules_for_kinds(RULES_MD, &[], &RulesMap::default());
    assert_eq!(all, RULES_MD);
}
