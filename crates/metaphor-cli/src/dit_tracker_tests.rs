//! Reading what `dit issue show` prints.

use super::{parse_issue, status_of};

const SHOWN: &str = "#388  Checkpoint file: a resumable progress file
ref: 1H5ZV0H
type: task  status: review  priority: p2
labels: quality

The body, first line.
Second line.

-- comments --
faridlab 2026-12-15T06:33:12Z (01M9):
  Done. Workspace PR merged
  with proof.
someone 2026-12-16T00:00:00Z (02AB):

-- history --
  2026-12-15 status: backlog -> review
";

#[test]
fn an_issue_reads_into_its_parts() {
    let issue = parse_issue(SHOWN);
    assert_eq!(issue.number, "#388");
    assert_eq!(issue.title, "Checkpoint file: a resumable progress file");
    assert_eq!(issue.status, "review");
    assert_eq!(issue.body, "The body, first line.\nSecond line.");
    assert_eq!(
        issue.comments,
        [
            "faridlab 2026-12-15T06:33:12Z (01M9): Done. Workspace PR merged with proof."
                .to_string(),
            "someone 2026-12-16T00:00:00Z (02AB):".to_string(),
        ]
    );
}

#[test]
fn a_header_without_a_number_is_all_title() {
    let issue = parse_issue("#388\n");
    assert_eq!((issue.number.as_str(), issue.title.as_str()), ("", "#388"));
    assert_eq!(parse_issue("").title, "");
}

#[test]
fn the_status_is_a_whole_word() {
    assert_eq!(status_of(SHOWN).as_deref(), Some("review"));
    assert_eq!(status_of("substatus: x\n"), None);
    assert_eq!(status_of("status:\n"), None);
}

#[test]
fn the_tracker_is_the_project_with_a_dit_config_not_a_code_cache() {
    let tmp = tempfile::TempDir::new().expect("temp dir");
    let root = tmp.path();
    std::fs::write(
        root.join("metaphor.yaml"),
        "version: 1\nprojects:\n  - name: app\n    type: webapp\n    path: apps/app\n  \
         - name: team-dit\n    type: docs-site\n    path: apps/team-dit\n",
    )
    .expect("manifest");
    std::fs::create_dir_all(root.join("apps/app/.dit/code")).expect("code cache");
    std::fs::create_dir_all(root.join("apps/team-dit/.dit")).expect("tracker");
    std::fs::write(
        root.join("apps/team-dit/.dit/config.yaml"),
        "schema_version: 1\n",
    )
    .expect("config");
    let found = super::locate(root).expect("a tracker");
    assert_eq!(found.name, "team-dit");
    assert_eq!(found.dir, root.join("apps/team-dit"));
    std::fs::remove_file(root.join("apps/team-dit/.dit/config.yaml")).expect("remove");
    assert!(super::locate(root).is_err());
}
