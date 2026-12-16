use super::*;
use std::os::unix::fs::PermissionsExt;

fn hook(repo: &Path, name: &str, executable: bool) {
    let folder = repo.join(".githooks");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    std::fs::write(&path, "#!/bin/sh\n").unwrap();
    let mode = if executable { 0o755 } else { 0o644 };
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn a_repo_with_its_hooks_on_has_no_problems() {
    let repo = tempfile::tempdir().unwrap();
    hook(repo.path(), "pre-push", true);
    hook(repo.path(), "commit-msg", true);
    hook(repo.path(), "commit-guard.sh", false); // a sourced helper need not be executable
    assert_eq!(
        problems_of(repo.path(), Some(".githooks")),
        Vec::<String>::new()
    );
    let absolute = repo.path().join(".githooks");
    assert_eq!(
        problems_of(repo.path(), Some(absolute.to_str().unwrap())),
        Vec::<String>::new()
    );
}

#[test]
fn an_unset_or_other_hooks_path_is_reported() {
    let repo = tempfile::tempdir().unwrap();
    hook(repo.path(), "pre-push", true);
    assert_eq!(
        problems_of(repo.path(), None),
        vec!["core.hooksPath is not set".to_string()]
    );
    assert_eq!(
        problems_of(repo.path(), Some(".husky")),
        vec!["core.hooksPath is '.husky', not .githooks".to_string()]
    );
}

#[test]
fn a_missing_folder_or_pre_push_is_reported() {
    let repo = tempfile::tempdir().unwrap();
    assert_eq!(
        problems_of(repo.path(), Some(".githooks")),
        vec!["no .githooks folder".to_string()]
    );
    hook(repo.path(), "commit-msg", true);
    assert_eq!(
        problems_of(repo.path(), Some(".githooks")),
        vec!["no .githooks/pre-push".to_string()]
    );
}

#[test]
fn hooks_git_runs_must_be_executable_and_are_listed_in_order() {
    let repo = tempfile::tempdir().unwrap();
    hook(repo.path(), "pre-push", false);
    hook(repo.path(), "commit-msg", false);
    assert_eq!(
        problems_of(repo.path(), Some(".githooks")),
        vec!["not executable: commit-msg, pre-push (chmod +x, and commit the mode)".to_string()]
    );
}

#[test]
fn an_exempt_repo_is_not_inspected() {
    let repo = tempfile::tempdir().unwrap();
    assert_eq!(
        inspect(repo.path(), Some("the tracker commits on its own")),
        Verdict::Exempt("the tracker commits on its own".to_string())
    );
}

#[test]
fn a_linked_worktree_points_at_its_main_checkout() {
    let main = tempfile::tempdir().unwrap();
    std::fs::write(main.path().join("metaphor.yaml"), "version: 1\n").unwrap();
    let own = main.path().join(".git/worktrees/wt");
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(own.join("commondir"), "../..\n").unwrap();
    let worktree = tempfile::tempdir().unwrap();
    std::fs::write(
        worktree.path().join(".git"),
        format!("gitdir: {}\n", own.display()),
    )
    .unwrap();
    assert_eq!(
        main_checkout(worktree.path()),
        main.path().canonicalize().unwrap()
    );
    assert_eq!(main_checkout(main.path()), main.path().to_path_buf());
}

#[test]
fn only_checked_out_working_clones_are_checked_with_their_exemption() {
    let root = tempfile::tempdir().unwrap();
    for dir in ["apps/web", "apps/tracker", "modules/core"] {
        std::fs::create_dir_all(root.path().join(dir).join(".git")).unwrap();
    }
    let manifest: Manifest = serde_yaml::from_str(
        "version: 1\nprojects:\n\
         - {name: web, type: webapp, path: apps/web}\n\
         - {name: tracker, type: docs-site, path: apps/tracker, pin: false, git_hooks: {exempt: commits on its own}}\n\
         - {name: core, type: module, path: modules/core}\n\
         - {name: gone, type: webapp, path: apps/gone}\n",
    )
    .unwrap();
    let reports = check_workspace(&manifest, root.path());
    let seen: Vec<(&str, &Verdict)> = reports
        .iter()
        .map(|r| (r.name.as_str(), &r.verdict))
        .collect();
    assert_eq!(seen.len(), 2);
    assert_eq!(
        seen[0],
        (
            "apps/tracker",
            &Verdict::Exempt("commits on its own".to_string())
        )
    );
    assert_eq!(seen[1].0, "apps/web");
    assert!(matches!(seen[1].1, Verdict::Off(_)));
}
