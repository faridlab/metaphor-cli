//! The screenshots check against a folder of PNG files.

use super::{shot_findings, Repo};
use crate::done_check::tests::{map, png_bytes};
use crate::done_check::State;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

fn repo(changed: &[&str], last: Option<f64>) -> Repo {
    Repo {
        path: PathBuf::from("."),
        name: "app".to_string(),
        changed: changed.iter().map(|s| (*s).to_string()).collect(),
        dirty: Vec::new(),
        last_commit_time: last,
    }
}

#[test]
fn only_shots_newer_than_the_branch_count() {
    let folder = tempfile::TempDir::new().expect("temp dir");
    let shots = folder.path();
    std::fs::write(shots.join("phone.png"), png_bytes(375, 800)).expect("phone");
    std::fs::write(shots.join("desk.png"), png_bytes(1440, 900)).expect("desk");
    std::fs::write(shots.join("notes.txt"), "not a shot").expect("notes");
    let old = shots.join("old-desk.png");
    std::fs::write(&old, png_bytes(1440, 900)).expect("old");
    let two_hours_ago = SystemTime::now() - Duration::from_secs(7200);
    std::fs::File::options()
        .write(true)
        .open(&old)
        .and_then(|f| f.set_modified(two_hours_ago))
        .expect("age the file");
    let repos = [repo(&["src/a.tsx"], Some(now() - 3600.0))];
    let [finding] = &shot_findings(&repos, Some(shots), &map())[..] else {
        panic!("one finding");
    };
    assert_eq!(finding.state, State::Pass);
    assert!(finding.detail.starts_with("1 desktop, 1 phone in "));
    assert!(finding.detail.contains("1 older"));
    std::fs::remove_file(shots.join("desk.png")).expect("remove");
    let [finding] = &shot_findings(&repos, Some(shots), &map())[..] else {
        panic!("one finding");
    };
    assert_eq!(finding.state, State::Missing);
    assert!(finding.detail.starts_with("no desktop screenshot in "));
}

#[test]
fn no_screen_change_needs_no_shots_and_a_change_without_a_folder_is_missing() {
    let [finding] = &shot_findings(&[repo(&["src/lib/money.ts"], None)], None, &map())[..] else {
        panic!("one finding");
    };
    assert_eq!(finding.state, State::NotNeeded);
    let [finding] = &shot_findings(&[repo(&["src/a.tsx"], None)], None, &map())[..] else {
        panic!("one finding");
    };
    assert_eq!(finding.state, State::Missing);
    assert!(finding
        .detail
        .starts_with("screens changed in app (1 files); pass --shots"));
}

#[test]
#[ignore = "requires the installed DIT CLI"]
fn explicit_dit_checkout_supplies_issue_status() {
    use super::status_finding;
    use crate::dit_tracker::{clean_command, DitWorkspace};

    let folder = tempfile::TempDir::new().expect("temp dir");
    let checkout = folder.path().join("snapshot");
    let registry = folder.path().join("registry");
    std::fs::create_dir(&checkout).expect("create snapshot");
    std::fs::create_dir(&registry).expect("create private registry");

    for args in [
        &["init"][..],
        &["issue", "new", "Synthetic issue"][..],
        &["issue", "set", "#1", "status=review"][..],
    ] {
        let output = clean_command("dit", args, &checkout)
            .env("XDG_CONFIG_HOME", &registry)
            .env_remove("DIT_WORKSPACE")
            .output()
            .expect("run DIT");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let tracker = DitWorkspace {
        name: "unregistered-done-checkout-fixture".to_owned(),
        dir: checkout,
    };
    let finding = status_finding("#1", Some(&tracker), folder.path(), true);
    assert_eq!(finding.state, State::Pass);
    assert_eq!(finding.detail, "#1 is review");
}
