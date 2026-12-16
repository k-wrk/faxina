mod common;

use common::*;
use faxina::git;
use faxina::model::{ExecReport, ItemOutcome, OutcomeStatus, PlannedAction, Project};
use faxina::report;
use std::fs;
use std::time::SystemTime;

#[test]
fn writes_exec_pending_and_audit_files() {
    let temp = TempDir::new("reports");
    let faxina_home = temp.path.join("faxina-home");
    std::env::set_var("FAXINA_HOME", &faxina_home);

    let repo = temp.path.join("dirtyproj");
    init_repo(&repo);
    commit_file(&repo, "a.txt", "a", "init");
    fs::write(repo.join("novo.txt"), "untracked").unwrap();
    let state = git::preflight(&repo);
    let blocked = Project {
        root: temp.path.clone(),
        path: repo.clone(),
        name: "dirtyproj".to_string(),
        size_bytes: 42,
        file_count: 2,
        modified: Some(SystemTime::now()),
        git: state,
    };

    let report_data = ExecReport {
        started_at: "2026-01-01T10:00:00-03:00".to_string(),
        finished_at: "2026-01-01T10:00:05-03:00".to_string(),
        outcomes: vec![
            ItemOutcome {
                project_name: "okproj".to_string(),
                path: temp.path.join("okproj"),
                action: PlannedAction::Trash,
                status: OutcomeStatus::Ok,
                message: "moved to trash".to_string(),
                freed_bytes: 2048,
                sha: None,
            },
            ItemOutcome {
                project_name: "failproj".to_string(),
                path: temp.path.join("failproj"),
                action: PlannedAction::PushAndTrash,
                status: OutcomeStatus::Failed,
                message: "git push failed: rejected; project was NOT deleted".to_string(),
                freed_bytes: 0,
                sha: None,
            },
        ],
        total_freed: 2048,
    };

    let paths = report::write_reports(&report_data, &[blocked]);
    assert!(paths.errors.is_empty(), "erros: {:?}", paths.errors);

    let exec_path = paths.exec.expect("relatório de execução");
    let exec_text = fs::read_to_string(&exec_path).unwrap();
    assert!(exec_text.contains("moved to trash"));
    assert!(exec_text.contains("2.0 KB"));
    assert!(exec_text.contains("1 failure"));

    let pending_path = paths.pending.expect("relatório de pendências");
    let pending_text = fs::read_to_string(&pending_path).unwrap();
    assert!(pending_text.contains("dirtyproj"));
    assert!(pending_text.contains("DIRTY"));
    assert!(pending_text.contains("git add -A"));
    assert!(pending_text.contains("failproj"));
    assert!(pending_text.contains("project was NOT deleted"));
    assert!(pending_text.contains("Current status"));

    let audit_path = faxina_home.join("audit.jsonl");
    let audit_text = fs::read_to_string(&audit_path).unwrap();
    let lines: Vec<&str> = audit_text.lines().collect();
    assert_eq!(lines.len(), 2);
    for line in lines {
        let value: serde_json::Value = serde_json::from_str(line).unwrap();
        assert!(value.get("ts").is_some());
        assert!(value.get("success").is_some());
    }

    std::env::remove_var("FAXINA_HOME");
}
