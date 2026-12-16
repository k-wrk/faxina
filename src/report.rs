use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;

use crate::git;
use crate::model::*;
use crate::util;

pub struct ReportPaths {
    pub exec: Option<PathBuf>,
    pub pending: Option<PathBuf>,
    pub errors: Vec<String>,
}

struct PendingEntry {
    name: String,
    path: PathBuf,
    git: GitState,
    note: Option<String>,
}

pub fn write_reports(report: &ExecReport, blocked: &[Project]) -> ReportPaths {
    let mut paths = ReportPaths {
        exec: None,
        pending: None,
        errors: Vec::new(),
    };
    let dir = util::reports_dir();
    if let Err(err) = std::fs::create_dir_all(&dir) {
        paths
            .errors
            .push(format!("could not create {}: {err}", dir.display()));
        return paths;
    }
    let ts = util::timestamp();

    let exec_path = dir.join(format!("execution-{ts}.md"));
    match std::fs::write(&exec_path, render_exec_report(report)) {
        Ok(()) => paths.exec = Some(exec_path),
        Err(err) => paths
            .errors
            .push(format!("failed to write execution report: {err}")),
    }

    let entries = build_pending_entries(blocked, &report.outcomes);
    if !entries.is_empty() {
        let pending_path = dir.join(format!("pending-{ts}.md"));
        match std::fs::write(&pending_path, render_pending_report(&entries)) {
            Ok(()) => paths.pending = Some(pending_path),
            Err(err) => paths
                .errors
                .push(format!("failed to write pending report: {err}")),
        }
    }

    if let Err(err) = append_audit(report) {
        paths
            .errors
            .push(format!("failed to write audit log: {err}"));
    }

    paths
}

fn build_pending_entries(blocked: &[Project], outcomes: &[ItemOutcome]) -> Vec<PendingEntry> {
    let mut entries: Vec<PendingEntry> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    for project in blocked {
        seen.insert(project.path.clone());
        entries.push(PendingEntry {
            name: project.name.clone(),
            path: project.path.clone(),
            git: project.git.clone(),
            note: None,
        });
    }

    for outcome in outcomes.iter().filter(|o| !o.success()) {
        if let Some(existing) = entries.iter_mut().find(|e| e.path == outcome.path) {
            existing.note = Some(outcome.message.clone());
            seen.insert(outcome.path.clone());
            continue;
        }
        if seen.contains(&outcome.path) {
            continue;
        }
        seen.insert(outcome.path.clone());
        let git = if outcome.path.exists() {
            git::preflight(&outcome.path)
        } else {
            GitState::Error {
                message: "path no longer exists".to_string(),
            }
        };
        entries.push(PendingEntry {
            name: outcome.project_name.clone(),
            path: outcome.path.clone(),
            git,
            note: Some(outcome.message.clone()),
        });
    }

    entries
}

fn render_pending_report(entries: &[PendingEntry]) -> String {
    let mut out = String::new();
    out.push_str("# Pending actions — faxina\n\n");
    out.push_str(&format!("Generated at: {}\n\n", util::timestamp_iso()));
    out.push_str("These projects were NOT deleted and need manual action:\n\n");

    for entry in entries {
        out.push_str(&format!("## {}\n\n", entry.name));
        out.push_str(&format!("- **Path:** `{}`\n", entry.path.display()));
        out.push_str(&format!(
            "- **State:** `{}` — {}\n",
            entry.git.badge(),
            entry.git.reason()
        ));
        if let Some(note) = &entry.note {
            out.push_str(&format!("- **Note:** {note}\n"));
        }
        out.push('\n');

        if !matches!(entry.git, GitState::NoGit) && entry.path.exists() {
            let status = git::status_porcelain(&entry.path);
            if !status.is_empty() {
                out.push_str("Current status (`git status --porcelain`):\n\n```text\n");
                out.push_str(&status);
                out.push_str("\n```\n\n");
            }
        }

        out.push_str("Suggestion:\n\n```bash\n");
        out.push_str(&suggestions(entry));
        out.push_str("\n```\n\n---\n\n");
    }

    out
}

fn suggestions(entry: &PendingEntry) -> String {
    let cd = format!("cd {}", util::shell_quote(&entry.path));
    match &entry.git {
        GitState::Dirty { .. } => {
            format!("{cd}\ngit status\ngit add -A\ngit commit -m \"wip\"\ngit push")
        }
        GitState::NoRemote { branch } => {
            format!("{cd}\ngit remote add origin <remote-url>\ngit push -u origin {branch}")
        }
        GitState::NoUpstream { branch } => format!("{cd}\ngit push -u origin {branch}"),
        GitState::Diverged { .. } => format!("{cd}\ngit pull --rebase\ngit push"),
        GitState::Behind { .. } => format!("{cd}\ngit pull --ff-only"),
        GitState::Stashed { .. } => format!(
            "{cd}\ngit stash list\ngit stash pop\ngit add -A\ngit commit -m \"wip\"\ngit push"
        ),
        GitState::Detached => {
            format!("{cd}\ngit switch -c my-branch   # or: git switch <existing-branch>")
        }
        GitState::NoGit => {
            "Folder without a git repository. To delete it anyway, open the TUI, select it with `x` (override) and confirm the deletion.".to_string()
        }
        GitState::Ahead { .. } | GitState::Synced { .. } | GitState::Error { .. } => {
            format!("{cd}\ngit status")
        }
    }
}

fn render_exec_report(report: &ExecReport) -> String {
    let ok_count = report.outcomes.iter().filter(|o| o.success()).count();
    let fail_count = report.outcomes.len() - ok_count;
    let mut out = String::new();
    out.push_str("# Execution report — faxina\n\n");
    out.push_str(&format!("Started: {}\n", report.started_at));
    out.push_str(&format!("Finished: {}\n", report.finished_at));
    out.push_str(&format!(
        "Total freed: {} ({} OK, {} failure(s))\n\n",
        util::format_bytes(report.total_freed),
        ok_count,
        fail_count
    ));
    out.push_str("## Results\n\n");
    for outcome in &report.outcomes {
        let mark = if outcome.success() { "✓" } else { "✗" };
        out.push_str(&format!(
            "- {mark} [{}] `{}` — {}\n  - path: `{}`\n",
            outcome.action.label(),
            outcome.project_name,
            outcome.message,
            outcome.path.display()
        ));
    }
    out
}

fn append_audit(report: &ExecReport) -> Result<(), String> {
    let path = util::audit_log_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| e.to_string())?;
    let ts = util::timestamp_iso();
    for outcome in &report.outcomes {
        let line = serde_json::json!({
            "ts": ts,
            "action": outcome.action.label(),
            "name": outcome.project_name,
            "path": outcome.path,
            "success": outcome.success(),
            "message": outcome.message,
            "freed_bytes": outcome.freed_bytes,
            "sha": outcome.sha,
        });
        writeln!(file, "{line}").map_err(|e| e.to_string())?;
    }
    Ok(())
}
