use std::fs;
use std::path::{Path, PathBuf};

use crate::git;
use crate::model::*;
use crate::report::{self, ReportPaths};
use crate::util;

pub struct BatchResult {
    pub report: ExecReport,
    pub report_paths: ReportPaths,
}

pub fn execute_batch(
    items: &[PlannedItem],
    pending: &[Project],
    roots: &[PathBuf],
    on_start: impl Fn(usize, usize, &PlannedItem),
    on_outcome: impl Fn(&ItemOutcome),
) -> BatchResult {
    let started_at = util::timestamp_iso();
    let mut outcomes = Vec::new();
    for (index, item) in items.iter().enumerate() {
        on_start(index, items.len(), item);
        let outcome = execute_item(item, roots);
        on_outcome(&outcome);
        outcomes.push(outcome);
    }
    let total_freed = outcomes
        .iter()
        .filter(|o| o.success())
        .map(|o| o.freed_bytes)
        .sum();
    let report = ExecReport {
        started_at,
        finished_at: util::timestamp_iso(),
        outcomes,
        total_freed,
    };
    let report_paths = report::write_reports(&report, pending);
    BatchResult {
        report,
        report_paths,
    }
}

pub fn execute_item(item: &PlannedItem, roots: &[PathBuf]) -> ItemOutcome {
    let project = &item.project;
    let outcome = |status: OutcomeStatus,
                   message: String,
                   freed_bytes: u64,
                   sha: Option<String>|
     -> ItemOutcome {
        ItemOutcome {
            project_name: project.name.clone(),
            path: project.path.clone(),
            action: item.action,
            status,
            message,
            freed_bytes,
            sha,
        }
    };

    match item.action {
        PlannedAction::PushAndTrash => match git::push_and_verify(&project.path) {
            Ok(push) => match safe_trash(&project.path, roots) {
                Ok(()) => outcome(
                    OutcomeStatus::Ok,
                    format!(
                        "pushed {} → {} and verified ({}); moved to trash",
                        push.branch,
                        push.remote,
                        util::short_sha(&push.sha)
                    ),
                    project.size_bytes,
                    Some(push.sha),
                ),
                Err(err) => outcome(
                    OutcomeStatus::Failed,
                    format!(
                        "push OK ({}), but moving to trash failed: {err}",
                        util::short_sha(&push.sha)
                    ),
                    0,
                    Some(push.sha),
                ),
            },
            Err(err) => outcome(
                OutcomeStatus::Failed,
                format!("{err}; project was NOT deleted"),
                0,
                None,
            ),
        },
        PlannedAction::Trash => match git::preflight(&project.path) {
            GitState::Synced { .. } => match safe_trash(&project.path, roots) {
                Ok(()) => outcome(
                    OutcomeStatus::Ok,
                    "state revalidated (synced); moved to trash".to_string(),
                    project.size_bytes,
                    None,
                ),
                Err(err) => outcome(
                    OutcomeStatus::Failed,
                    format!("failed to move to trash: {err}"),
                    0,
                    None,
                ),
            },
            other => outcome(
                OutcomeStatus::Failed,
                format!(
                    "state changed since scan ({}); NOT deleted — rescan",
                    other.reason()
                ),
                0,
                None,
            ),
        },
        PlannedAction::OverrideTrash => match git::preflight(&project.path) {
            GitState::NoGit => match safe_trash(&project.path, roots) {
                Ok(()) => outcome(
                    OutcomeStatus::Ok,
                    "no-git override confirmed; moved to trash".to_string(),
                    project.size_bytes,
                    None,
                ),
                Err(err) => outcome(
                    OutcomeStatus::Failed,
                    format!("failed to move to trash: {err}"),
                    0,
                    None,
                ),
            },
            other => outcome(
                OutcomeStatus::Failed,
                format!(
                    "folder now contains a git repository ({}); NOT deleted — rescan",
                    other.reason()
                ),
                0,
                None,
            ),
        },
    }
}

pub fn safe_trash(path: &Path, roots: &[PathBuf]) -> Result<(), String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|err| format!("could not access {}: {err}", path.display()))?;
    if meta.file_type().is_symlink() {
        return Err("path is a symlink".to_string());
    }
    if !meta.is_dir() {
        return Err("path is not a directory".to_string());
    }
    let canon = fs::canonicalize(path).map_err(|err| format!("could not resolve path: {err}"))?;
    if canon == Path::new("/") {
        return Err("refusing to delete filesystem root".to_string());
    }
    if let Some(home) = dirs::home_dir() {
        let home = fs::canonicalize(&home).unwrap_or(home);
        if canon == home || home.starts_with(&canon) {
            return Err("refusing to delete home or an ancestor".to_string());
        }
    }
    let inside_root = roots.iter().any(|root| {
        let rc = fs::canonicalize(root).unwrap_or_else(|_| root.clone());
        canon == rc || canon.starts_with(&rc)
    });
    if !inside_root {
        return Err("path is outside configured roots".to_string());
    }
    trash::delete(&canon).map_err(|err| format!("failed to move to trash: {err}"))?;
    Ok(())
}
