use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GitState {
    Synced {
        branch: String,
        remote: String,
    },
    Ahead {
        branch: String,
        remote: String,
        ahead: usize,
        commits: Vec<String>,
    },
    Dirty {
        branch: Option<String>,
        changes: usize,
    },
    NoGit,
    NoRemote {
        branch: String,
    },
    NoUpstream {
        branch: String,
    },
    Diverged {
        branch: String,
        ahead: usize,
        behind: usize,
    },
    Behind {
        branch: String,
        behind: usize,
    },
    Stashed {
        branch: String,
        count: usize,
    },
    Detached,
    Error {
        message: String,
    },
}

impl GitState {
    pub fn badge(&self) -> String {
        match self {
            GitState::Synced { .. } => "✓ SYNCED".to_string(),
            GitState::Ahead { ahead, .. } => format!("↑ AHEAD {ahead}"),
            GitState::Dirty { changes, .. } => format!("⚠ DIRTY {changes}"),
            GitState::NoGit => "✗ NO_GIT".to_string(),
            GitState::NoRemote { .. } => "✗ NO_REMOTE".to_string(),
            GitState::NoUpstream { .. } => "✗ NO_UPSTREAM".to_string(),
            GitState::Diverged { .. } => "✗ DIVERGED".to_string(),
            GitState::Behind { behind, .. } => format!("✗ BEHIND {behind}"),
            GitState::Stashed { count, .. } => format!("✗ STASHED {count}"),
            GitState::Detached => "✗ DETACHED".to_string(),
            GitState::Error { .. } => "✗ ERROR".to_string(),
        }
    }

    pub fn reason(&self) -> String {
        match self {
            GitState::Synced { branch, remote } => {
                format!("clean and synced with {remote} ({branch}); safe to move to trash")
            }
            GitState::Ahead {
                branch,
                remote,
                ahead,
                ..
            } => format!(
                "{ahead} commit(s) ahead of {remote} ({branch}); will push, verify SHA and then move to trash"
            ),
            GitState::Dirty { changes, .. } => format!(
                "working tree is dirty ({changes} change(s)); blocked — commit and push manually"
            ),
            GitState::NoGit => {
                "not a git repository; blocked — use x to override explicitly".to_string()
            }
            GitState::NoRemote { branch } => {
                format!("branch {branch} has no remote; blocked — configure a remote and push")
            }
            GitState::NoUpstream { branch } => {
                format!("branch {branch} has no upstream; blocked — push with -u")
            }
            GitState::Diverged {
                branch,
                ahead,
                behind,
            } => format!(
                "{branch} diverged from upstream ({ahead} ahead, {behind} behind); blocked — resolve manually"
            ),
            GitState::Behind { branch, behind } => {
                format!("{branch} is {behind} commit(s) behind upstream; blocked — update it first")
            }
            GitState::Stashed { branch, count } => format!(
                "{branch} has {count} local stash(es); blocked — stashes are not pushed"
            ),
            GitState::Detached => {
                "detached HEAD; blocked — checkout or create a branch".to_string()
            }
            GitState::Error { message } => format!("failed to inspect git: {message}"),
        }
    }

    pub fn can_select(&self) -> bool {
        matches!(self, GitState::Synced { .. } | GitState::Ahead { .. })
    }

    pub fn is_blocked(&self) -> bool {
        !self.can_select() && !matches!(self, GitState::NoGit)
    }

    pub fn is_no_git(&self) -> bool {
        matches!(self, GitState::NoGit)
    }
}

#[derive(Debug, Clone)]
pub struct Project {
    pub root: PathBuf,
    pub path: PathBuf,
    pub name: String,
    pub size_bytes: u64,
    pub file_count: u64,
    pub modified: Option<SystemTime>,
    pub git: GitState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlannedAction {
    Trash,
    PushAndTrash,
    OverrideTrash,
}

impl PlannedAction {
    pub fn label(&self) -> &'static str {
        match self {
            PlannedAction::Trash => "TRASH",
            PlannedAction::PushAndTrash => "PUSH+TRASH",
            PlannedAction::OverrideTrash => "TRASH (SEM GIT)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PlannedItem {
    pub project: Project,
    pub action: PlannedAction,
}

pub fn make_plan(
    projects: &[Project],
    selected: &BTreeSet<PathBuf>,
    overrides: &HashSet<PathBuf>,
) -> Vec<PlannedItem> {
    let mut plan = Vec::new();
    for project in projects {
        if !selected.contains(&project.path) {
            continue;
        }
        let action = match &project.git {
            GitState::Synced { .. } => PlannedAction::Trash,
            GitState::Ahead { .. } => PlannedAction::PushAndTrash,
            GitState::NoGit if overrides.contains(&project.path) => PlannedAction::OverrideTrash,
            _ => continue,
        };
        plan.push(PlannedItem {
            project: project.clone(),
            action,
        });
    }
    plan
}

pub fn pending_projects(projects: &[Project], plan: &[PlannedItem]) -> Vec<Project> {
    let planned: HashSet<&Path> = plan
        .iter()
        .map(|item| item.project.path.as_path())
        .collect();
    projects
        .iter()
        .filter(|p| !p.git.can_select() && !planned.contains(p.path.as_path()))
        .cloned()
        .collect()
}

#[derive(Debug, Clone)]
pub enum OutcomeStatus {
    Ok,
    Failed,
}

#[derive(Debug, Clone)]
pub struct ItemOutcome {
    pub project_name: String,
    pub path: PathBuf,
    pub action: PlannedAction,
    pub status: OutcomeStatus,
    pub message: String,
    pub freed_bytes: u64,
    pub sha: Option<String>,
}

impl ItemOutcome {
    pub fn success(&self) -> bool {
        matches!(self.status, OutcomeStatus::Ok)
    }
}

#[derive(Debug, Clone)]
pub struct ExecReport {
    pub started_at: String,
    pub finished_at: String,
    pub outcomes: Vec<ItemOutcome>,
    pub total_freed: u64,
}
