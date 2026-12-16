//! The page, built from parts written here.

use super::*;
use crate::brief_map::{parse, Place, StartFrom};
use crate::brief_text::Hit;

const MAP: &str = r#"{
  "apps": {
    "reelay-seller": {"kind": "ts", "ui": true, "checks": ["pnpm build", "pnpm test {tests}"],
      "start_from": [{"text": "a screen: copy `apps/reelay-seller/src/reelay/orders/useOrders.ts`",
                      "covers": ["src/**/*.tsx", "src/**/use*.ts"]}]},
    "reelay-service": {"kind": "rust", "checks": ["scripts/rust-gate.sh --changed"]}
  },
  "rules": {"split_section": "2", "split_marker": "**TS**", "rows_of": {"rust": [], "ts": []},
            "general_sections": ["4"], "tracking_section": "5", "scaffold_section": "1"},
  "tests": {"ts": "`pnpm exec vitest related <files> --run`", "rust": "the sibling `_tests.rs`"},
  "screen_check": "A screen change: screenshots at 375 px and desktop width.",
  "notes": [{"text": "apps/ is empty in a workspace worktree."},
            {"text": "cargo-gate deadlocks when nested.", "kinds": ["rust"]},
            {"text": "a sibling worktree needs pnpm install.", "kinds": ["ts"]}]
}"#;

const RULES: &str = "## 1. Scaffold\n\nstart\n\n## 2. Architecture\n\nrust\n\n**TS** ts\n\n## 4. Safety\n\nsafe\n\n## 5. Change\n\ntrack";

fn map() -> BriefMap {
    parse(MAP).expect("map")
}

fn issue(status: &str) -> Issue {
    Issue {
        number: "#1".to_string(),
        title: "Title".to_string(),
        status: status.to_string(),
        body: "Body".to_string(),
        comments: Vec::new(),
    }
}

fn ctx() -> PageContext {
    PageContext {
        date: "2026-12-16".to_string(),
        tracker: "reelay-dit".to_string(),
        rules_file: "docs/agent/rules.md".to_string(),
        rules_text: RULES.to_string(),
        narrowed: true,
        ..PageContext::default()
    }
}

fn seller(hits: &[&str]) -> Part {
    let mut part = Part::new(
        "reelay-seller",
        PartKind::App,
        map().apps.get("reelay-seller").cloned().expect("seller"),
    );
    part.hits = hits
        .iter()
        .map(|h| Hit::new(*h, "named by the issue"))
        .collect();
    part
}

#[test]
fn named_files_and_guesses_are_apart_with_a_test_command_and_links() {
    let mut part = seller(&["src/a.tsx"]);
    part.guesses = vec![Hit {
        path: "src/b.ts".to_string(),
        line: "4".to_string(),
        note: "B".to_string(),
    }];
    part.links = vec!["reelay-ui".to_string()];
    part.landmarks = vec!["vitest.config.ts".to_string()];
    let page = render(&issue("todo"), &[part], &map(), &ctx());
    assert!(page.contains("### Files the issue names\n\n- `src/a.tsx`: named by the issue"));
    assert!(page.contains("### Guesses from the title's words"));
    assert!(page.contains("- `src/b.ts:4`: B"));
    assert!(page.contains("vitest related"));
    assert!(page.contains("links `reelay-ui`"));
    assert!(page.contains("### Where things live\n\n`vitest.config.ts`"));
    assert!(page.contains("### Start from"));
    assert!(page.contains("(rules section 1)"));
    assert!(page.contains("- A screen change: screenshots at 375 px and desktop width."));
}

#[test]
fn the_header_prints_its_note_not_a_placeholder() {
    let narrowed = render(&issue("todo"), &[seller(&[])], &map(), &ctx());
    assert!(!narrowed.contains("{note}"));
    assert!(!narrowed.contains("every app is shown"));
    assert!(narrowed.contains("by `metaphor brief` from reelay-dit"));
    let wide = render(
        &issue("todo"),
        &[seller(&[])],
        &map(),
        &PageContext {
            narrowed: false,
            ..ctx()
        },
    );
    assert!(!wide.contains("{note}"));
    assert!(wide.contains("**The issue names no app, so every app is shown.**"));
}

#[test]
fn the_status_says_to_claim_work_not_yet_started() {
    assert_eq!(
        status_line("in_progress", Some("5")),
        "Status: `in_progress`. Track it as rules section 5 says."
    );
    assert_eq!(status_line("review", None), "Status: `review`.");
    let backlog = status_line("backlog", Some("5"));
    assert!(backlog.contains("`backlog` when this page was built"));
    assert!(backlog
        .contains("Move it to `in_progress` before the first edit, as rules section 5 says."));
    let page = render(&issue("in_progress"), &[seller(&[])], &map(), &ctx());
    assert!(page.contains("Status: `in_progress`."));
}

#[test]
fn start_from_shows_only_when_a_scaffold_covers_a_named_file() {
    let none = render(&issue("todo"), &[seller(&[])], &map(), &ctx());
    assert!(!none.contains("### Start from"));
    let util = render(
        &issue("todo"),
        &[seller(&["src/lib/format.ts", "src/x.test.tsx"])],
        &map(),
        &ctx(),
    );
    assert!(!util.contains("### Start from"));
    let screen = render(
        &issue("todo"),
        &[seller(&["src/reelay/orders/OrderList.tsx"])],
        &map(),
        &ctx(),
    );
    assert!(screen.contains("### Start from"));
    assert!(matches!(
        map().apps.get("reelay-seller").expect("s").start_from[0],
        StartFrom::Covered { .. }
    ));
}

#[test]
fn no_check_points_at_tests_when_none_are_listed() {
    let page = render(&issue("todo"), &[seller(&["src/a.tsx"])], &map(), &ctx());
    assert!(!page.contains("pnpm test"));
    assert!(!page.contains("listed above"));
    assert!(!page.contains("Tests beside the files"));
    let mut part = seller(&["src/a.tsx"]);
    part.tests = vec!["src/a.test.tsx".to_string()];
    let page = render(&issue("todo"), &[part], &map(), &ctx());
    assert!(page.contains("- pnpm test `src/a.test.tsx`"));
    assert!(
        page.contains("- Tests beside the files the issue names and their users: `src/a.test.tsx`")
    );
}

#[test]
fn practical_notes_follow_the_kinds_of_the_work() {
    let ts = render(&issue("todo"), &[seller(&[])], &map(), &ctx());
    assert!(ts.contains("## Practical notes\n\n- apps/ is empty in a workspace worktree.\n- a sibling worktree needs pnpm install."));
    assert!(!ts.contains("cargo-gate deadlocks"));
    let service = Part::new(
        "reelay-service",
        PartKind::App,
        map().apps.get("reelay-service").cloned().expect("svc"),
    );
    let rust = render(&issue("todo"), &[service], &map(), &ctx());
    assert!(rust.contains("cargo-gate deadlocks when nested."));
    assert!(!rust.contains("pnpm install"));
}

#[test]
fn work_outside_the_apps_gets_its_own_checks_one_done_repo_and_the_general_rules() {
    let place = Place {
        checks: vec!["`metaphor shell check --changed`".to_string()],
        ..Place::default()
    };
    let mut ws = Part::new("reelay-workspace", PartKind::Workspace, place);
    ws.hits = vec![Hit::new(
        "deployment/media-worker/app.py",
        "named by the issue",
    )];
    let page = render(&issue("todo"), &[ws], &map(), &ctx());
    assert!(page.contains(
        "## reelay-workspace\n\n### Files the issue names\n\n- `deployment/media-worker/app.py`"
    ));
    assert!(page.contains("Run `metaphor done '#1' --repo <your reelay-workspace checkout>`"));
    assert!(!page.contains("rust-gate") && !page.contains("pnpm"));
    assert!(page.contains("## The rules that apply (general)"));
    assert!(page.contains("## 4. Safety") && !page.contains("## 2. Architecture"));
}

#[test]
fn context_files_are_listed_without_checks_and_upstream_repos_are_not_done_repos() {
    let mut context = Part::new(
        "reelay-workspace",
        PartKind::Context,
        Place {
            checks: vec!["x".to_string()],
            ..Place::default()
        },
    );
    context.hits = vec![Hit::new("docs/agent/rules.md", "named by the issue")];
    let upstream = Part::new(
        "metaphor-plugin-schema",
        PartKind::Upstream,
        Place {
            kind: Some("rust".to_string()),
            ..Place::default()
        },
    );
    let page = render(
        &issue("todo"),
        &[seller(&[]), context, upstream],
        &map(),
        &ctx(),
    );
    assert!(page.contains("_Named for context:"));
    assert!(page.contains("_A framework repo outside this workspace"));
    assert!(page.contains("--repo <your reelay-seller checkout>`"));
    assert!(!page.contains("--repo <your reelay-workspace checkout>"));
    assert!(!page.contains("--repo <your metaphor-plugin-schema checkout>"));
}

#[test]
fn apps_named_elsewhere_and_stale_pointers_are_said() {
    let context = PageContext {
        named_elsewhere: vec!["reelay-service".to_string()],
        stale: vec!["scripts/scaffold-guard.py".to_string()],
        ..ctx()
    };
    let page = render(&issue("todo"), &[seller(&[])], &map(), &context);
    assert!(page
        .contains("The issue also names `reelay-service`, but the files it names are elsewhere"));
    assert!(page.contains("**Stale pointers:** this page names `scripts/scaffold-guard.py`"));
}
