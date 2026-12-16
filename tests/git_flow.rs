mod common;

use common::*;
use faxina::exec;
use faxina::git;
use faxina::model::{GitState, PlannedAction, PlannedItem, Project};
use std::fs;
use std::path::Path;
use std::time::SystemTime;

fn project_for(path: &Path, git_state: GitState) -> Project {
    Project {
        root: path.parent().map(|p| p.to_path_buf()).unwrap_or_default(),
        path: path.to_path_buf(),
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        size_bytes: 100,
        file_count: 1,
        modified: Some(SystemTime::now()),
        git: git_state,
    }
}

#[test]
fn no_git_directory() {
    let temp = TempDir::new("nogit");
    let dir = temp.path.join("plain");
    fs::create_dir_all(&dir).unwrap();
    assert_eq!(git::preflight(&dir), GitState::NoGit);

    let nested_repo = temp.path.join("repo");
    init_repo(&nested_repo);
    commit_file(&nested_repo, "a.txt", "a", "init");
    let nested = nested_repo.join("sub");
    fs::create_dir_all(&nested).unwrap();
    assert_eq!(
        git::preflight(&nested),
        GitState::NoGit,
        "subfolder of a repo must not be treated as its own repo"
    );
}

#[test]
fn classifies_states_and_verifies_push() {
    let temp = TempDir::new("states");
    let remote = temp.path.join("remote.git");
    init_bare_remote(&remote);
    let repo = temp.path.join("repo");
    init_repo(&repo);
    commit_file(&repo, "README.md", "hello\n", "init");

    assert!(
        matches!(git::preflight(&repo), GitState::NoRemote { .. }),
        "sem remote deve ser NoRemote"
    );

    git(
        &repo,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    assert!(
        matches!(git::preflight(&repo), GitState::NoUpstream { .. }),
        "com remote mas sem upstream deve ser NoUpstream"
    );

    git(&repo, &["push", "-u", "origin", "main"]);
    match git::preflight(&repo) {
        GitState::Synced { branch, remote } => {
            assert_eq!(branch, "main");
            assert_eq!(remote, "origin/main");
        }
        other => panic!("esperado Synced, veio {other:?}"),
    }

    commit_file(&repo, "second.txt", "two\n", "segundo commit");
    match git::preflight(&repo) {
        GitState::Ahead {
            branch,
            ahead,
            commits,
            ..
        } => {
            assert_eq!(branch, "main");
            assert_eq!(ahead, 1);
            assert_eq!(commits.len(), 1);
            assert!(commits[0].contains("segundo commit"));
        }
        other => panic!("esperado Ahead, veio {other:?}"),
    }

    let push = git::push_and_verify(&repo).expect("push deve funcionar");
    let local_sha = git(&repo, &["rev-parse", "HEAD"]);
    assert_eq!(push.sha, local_sha);
    assert_eq!(push.branch, "main");
    assert_eq!(push.remote, "origin");
    assert_eq!(push.branch_ref, "refs/heads/main");

    let remote_sha = git(&remote, &["rev-parse", "refs/heads/main"]);
    assert_eq!(remote_sha, local_sha);
    assert!(matches!(git::preflight(&repo), GitState::Synced { .. }));

    // dirty tree
    fs::write(repo.join("novo.txt"), "untracked\n").unwrap();
    match git::preflight(&repo) {
        GitState::Dirty { changes, .. } => assert_eq!(changes, 1),
        other => panic!("esperado Dirty, veio {other:?}"),
    }
    fs::remove_file(repo.join("novo.txt")).unwrap();

    // local stash blocks
    fs::write(repo.join("README.md"), "modificado\n").unwrap();
    git(&repo, &["stash", "push", "-m", "wip"]);
    match git::preflight(&repo) {
        GitState::Stashed { count, .. } => assert_eq!(count, 1),
        other => panic!("esperado Stashed, veio {other:?}"),
    }
    git(&repo, &["stash", "pop"]);
    assert!(matches!(git::preflight(&repo), GitState::Dirty { .. }));
    git(&repo, &["checkout", "--", "README.md"]);
    assert!(matches!(git::preflight(&repo), GitState::Synced { .. }));

    // detached HEAD
    git(&repo, &["checkout", "--detach", "HEAD"]);
    assert_eq!(git::preflight(&repo), GitState::Detached);
    git(&repo, &["checkout", "main"]);
}

#[test]
fn push_failure_does_not_delete_project() {
    let temp = TempDir::new("pushfail");
    let (repo, remote) = synced_repo(&temp, "repo");
    commit_file(&repo, "local.txt", "local\n", "local commit");
    let state = git::preflight(&repo);
    assert!(matches!(state, GitState::Ahead { .. }));

    fs::remove_dir_all(&remote).unwrap();

    let item = PlannedItem {
        project: project_for(&repo, state),
        action: PlannedAction::PushAndTrash,
    };
    let outcome = exec::execute_item(&item, std::slice::from_ref(&temp.path));
    assert!(!outcome.success());
    assert!(repo.exists(), "project must not be deleted if push fails");
    assert!(outcome.message.contains("NOT deleted"));
    assert_eq!(outcome.freed_bytes, 0);
}

#[test]
fn state_change_before_delete_aborts() {
    let temp = TempDir::new("race");
    let (repo, _remote) = synced_repo(&temp, "repo");
    let state = git::preflight(&repo);
    assert!(matches!(state, GitState::Synced { .. }));

    // becomes dirty between scan and execution
    fs::write(repo.join("novo.txt"), "x").unwrap();

    let item = PlannedItem {
        project: project_for(&repo, state),
        action: PlannedAction::Trash,
    };
    let outcome = exec::execute_item(&item, std::slice::from_ref(&temp.path));
    assert!(!outcome.success());
    assert!(repo.exists());
    assert!(outcome.message.contains("state changed"));
}

#[test]
fn override_aborts_if_folder_became_git_repo() {
    let temp = TempDir::new("override");
    let dir = temp.path.join("plain");
    fs::create_dir_all(&dir).unwrap();
    let item = PlannedItem {
        project: project_for(&dir, GitState::NoGit),
        action: PlannedAction::OverrideTrash,
    };
    init_repo(&dir);
    commit_file(&dir, "a.txt", "a", "init");
    let outcome = exec::execute_item(&item, std::slice::from_ref(&temp.path));
    assert!(!outcome.success());
    assert!(dir.exists());
    assert!(outcome.message.contains("now contains a git repository"));
}

#[test]
#[ignore = "moves a temporary directory to the real system trash"]
fn real_trash_moves_to_system_trash() {
    let temp = TempDir::new("realtrash");
    let dir = temp.path.join("project");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("file.txt"), "x").unwrap();
    exec::safe_trash(&dir, std::slice::from_ref(&temp.path)).expect("should move to trash");
    assert!(!dir.exists());
}

#[test]
fn safe_trash_guards() {
    let temp = TempDir::new("guards");
    let outside = TempDir::new("outside");
    let dir = temp.path.join("project");
    fs::create_dir_all(&dir).unwrap();

    let err = exec::safe_trash(&dir, std::slice::from_ref(&outside.path)).unwrap_err();
    assert!(err.contains("outside configured roots"), "erro: {err}");
    assert!(dir.exists());

    #[cfg(unix)]
    {
        let link = temp.path.join("link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        let err = exec::safe_trash(&link, std::slice::from_ref(&temp.path)).unwrap_err();
        assert!(err.contains("symlink"), "erro: {err}");
        assert!(dir.exists());
    }

    if let Some(home) = dirs::home_dir() {
        let err = exec::safe_trash(&home, &[std::path::PathBuf::from("/")]).unwrap_err();
        assert!(err.contains("home"), "erro: {err}");
    }
}
