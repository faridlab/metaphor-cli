//! The checkpoint page: parsing a template page, writing it back, questions, the summary and the
//! page name.

use super::{
    items, number_of, page_name, parse, parse_question, render, split_sections, summary,
    Checkpoint, Question,
};

const TEMPLATE_PAGE: &str = "---
kind: checkpoint
title: 388 Checkpoint file
---
# 388 Checkpoint file

*Written and read by `metaphor checkpoint`.*

## Goal

*One line: what finished looks like.*

## Next step

*One line: the very next thing to do.*

## Done

## Decisions

## Open questions

## Where the work is

## Notes for the next agent
";

fn answered(text: &str, answer: &str) -> Question {
    Question {
        text: text.to_string(),
        answer: answer.to_string(),
    }
}

fn filled() -> Checkpoint {
    let mut cp = parse(TEMPLATE_PAGE, "#388");
    cp.goal = "Agents resume long work from a page".to_string();
    cp.next_step = "Write the tests".to_string();
    cp.done = vec!["2026-12-15 14:00 Wrote the template (dit docs templates)".to_string()];
    cp.decisions = vec!["The page lives in reelay-dit: owner, for consistency".to_string()];
    cp.questions = vec![
        answered("Push after every step?", "No, dit sync pushes"),
        Question::open("Show it in the brief?"),
    ];
    cp.where_ = vec!["reelay-workspace: /tmp/ws-cp on feat/checkpoint-file".to_string()];
    cp.notes = vec!["The chaos gate restarts postgres".to_string()];
    cp
}

#[test]
fn a_fresh_template_page_parses_empty() {
    let cp = parse(TEMPLATE_PAGE, "#388");
    assert_eq!(cp.title, "388 Checkpoint file");
    assert_eq!((cp.goal.as_str(), cp.next_step.as_str()), ("", ""));
    assert_eq!(cp.done.len() + cp.questions.len() + cp.where_.len(), 0);
}

#[test]
fn render_then_parse_gives_the_same_checkpoint() {
    let cp = filled();
    let again = parse(&render(&cp), "#388");
    assert_eq!(
        again,
        Checkpoint {
            front: again.front.clone(),
            ..cp.clone()
        }
    );
    assert_eq!(render(&again), render(&cp));
}

#[test]
fn an_empty_section_renders_a_placeholder_that_parses_back_empty() {
    let page = render(&parse(TEMPLATE_PAGE, "#388"));
    assert!(page.contains("*None yet.*"));
    assert_eq!(parse(&page, "#388").done, Vec::<String>::new());
}

#[test]
fn questions_are_open_or_answered() {
    assert_eq!(parse_question("[ ] Push?"), Question::open("Push?"));
    assert_eq!(parse_question("[x] Push? → no"), answered("Push?", "no"));
    assert_eq!(parse_question("[x] Push?").answer, "(answered)");
    assert_eq!(parse_question("no box"), Question::open("no box"));
    let open: Vec<usize> = filled().open_questions().iter().map(|(i, _)| *i).collect();
    assert_eq!(open, [2]);
}

#[test]
fn a_wrapped_list_line_joins_its_item() {
    let (_, sections) = split_sections("## Done\n\n- first part\n  second part\n- next\n");
    assert_eq!(
        items(&sections[0].1),
        ["first part second part".to_string(), "next".to_string()]
    );
}

#[test]
fn the_summary_leads_with_the_next_step_and_open_questions() {
    let text = summary(&filled(), "docs/checkpoints/388-x.md");
    assert!(text.contains("**Next step:** Write the tests"));
    assert!(text.contains("**Open questions:** 2. Show it in the brief?"));
    let before_decisions = text.split("Decisions").next().unwrap_or_default();
    assert!(!before_decisions.contains("Push after every step"));
}

#[test]
fn the_summary_shows_only_the_last_eight_steps() {
    let mut cp = filled();
    cp.done = (1..=10).map(|i| format!("step {i}")).collect();
    let text = summary(&cp, "p.md");
    assert!(text.contains("Done (10 steps, the last 8):"));
    assert!(!text.contains("- step 2\n"));
    assert!(text.contains("- step 3\n"));
}

#[test]
fn the_page_name_is_short() {
    assert_eq!(
        page_name("388", "Checkpoint file: a resumable progress file per task"),
        "388 Checkpoint file"
    );
    assert_eq!(
        page_name(
            "7",
            "Seller's English words (role, day) for agents and more"
        ),
        "7 Seller s English words"
    );
    assert_eq!(
        page_name("9", "one two three four five six seven eight"),
        "9 one two three four five six"
    );
}

#[test]
fn number_of_refuses_a_non_number() {
    assert_eq!(number_of("#388"), Ok("388".to_string()));
    assert_eq!(number_of(" 388 "), Ok("388".to_string()));
    assert!(number_of("checkpoint").is_err());
    assert!(number_of("#").is_err());
}
