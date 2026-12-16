use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Instant, SystemTime};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::TableState;

use crate::exec::{self, BatchResult};
use crate::model::*;
use crate::report::ReportPaths;
use crate::scanner::{self, ScanResult};

pub const HOME_MENU_ITEMS: usize = 4;
pub const HOME_ANIM_INTRO_MS: u128 = 900;

#[derive(Debug, Clone)]
pub enum Screen {
    Home,
    Docs,
    Scanning,
    List,
    Review,
    Confirm,
    Executing,
    Results,
    Error(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocsOrigin {
    Home,
    List,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKey {
    Size,
    Updated,
    Name,
    State,
}

impl SortKey {
    pub fn next(self) -> Self {
        match self {
            SortKey::Size => SortKey::Updated,
            SortKey::Updated => SortKey::Name,
            SortKey::Name => SortKey::State,
            SortKey::State => SortKey::Size,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SortKey::Size => "size",
            SortKey::Updated => "updated",
            SortKey::Name => "name",
            SortKey::State => "state",
        }
    }

    pub fn default_desc(self) -> bool {
        matches!(self, SortKey::Size)
    }

    pub fn direction_label(self, desc: bool) -> &'static str {
        match (self, desc) {
            (SortKey::Size, true) => "largest first",
            (SortKey::Size, false) => "smallest first",
            (SortKey::Updated, false) => "oldest first",
            (SortKey::Updated, true) => "newest first",
            (SortKey::Name, false) => "A→Z",
            (SortKey::Name, true) => "Z→A",
            (SortKey::State, false) => "ready first",
            (SortKey::State, true) => "blocked first",
        }
    }
}

fn state_rank(state: &GitState) -> u8 {
    match state {
        GitState::Synced { .. } => 0,
        GitState::Ahead { .. } => 1,
        GitState::NoGit => 2,
        GitState::Dirty { .. } => 3,
        GitState::NoRemote { .. } => 4,
        GitState::NoUpstream { .. } => 5,
        GitState::Diverged { .. } => 6,
        GitState::Behind { .. } => 7,
        GitState::Stashed { .. } => 8,
        GitState::Detached => 9,
        GitState::Error { .. } => 10,
    }
}

fn compare_modified(
    a: Option<SystemTime>,
    b: Option<SystemTime>,
    desc: bool,
) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a, b) {
        (Some(a), Some(b)) => {
            let ord = a.cmp(&b);
            if desc {
                ord.reverse()
            } else {
                ord
            }
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Synced,
    Ahead,
    Dirty,
    Blocked,
    NoGit,
}

impl Filter {
    pub fn next(self) -> Self {
        match self {
            Filter::All => Filter::Synced,
            Filter::Synced => Filter::Ahead,
            Filter::Ahead => Filter::Dirty,
            Filter::Dirty => Filter::Blocked,
            Filter::Blocked => Filter::NoGit,
            Filter::NoGit => Filter::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "all",
            Filter::Synced => "synced",
            Filter::Ahead => "ahead",
            Filter::Dirty => "dirty",
            Filter::Blocked => "blocked",
            Filter::NoGit => "no git",
        }
    }

    pub fn matches(self, state: &GitState) -> bool {
        match self {
            Filter::All => true,
            Filter::Synced => matches!(state, GitState::Synced { .. }),
            Filter::Ahead => matches!(state, GitState::Ahead { .. }),
            Filter::Dirty => matches!(state, GitState::Dirty { .. }),
            Filter::Blocked => state.is_blocked(),
            Filter::NoGit => state.is_no_git(),
        }
    }
}

pub enum ExecEvent {
    Start {
        index: usize,
        total: usize,
        label: String,
    },
    Outcome(ItemOutcome),
    Done(BatchResult),
}

#[derive(Default)]
pub struct ExecProgress {
    pub total: usize,
    pub current_index: usize,
    pub current_label: String,
    pub log: Vec<String>,
    pub done_count: usize,
}

pub struct App {
    pub roots: Vec<PathBuf>,
    pub max_depth: usize,
    pub screen: Screen,
    pub home_cursor: usize,
    pub home_anim_start: Instant,
    pub home_anim_skipped: bool,
    pub folder_prompt: bool,
    pub folder_input: String,
    pub folder_error: Option<String>,
    pub docs_origin: DocsOrigin,
    pub docs_offset: usize,
    pub projects: Vec<Project>,
    pub scan_total_bytes: u64,
    pub scan_total_files: u64,
    pub scan_duration_ms: u128,
    pub selected: BTreeSet<PathBuf>,
    pub overrides: HashSet<PathBuf>,
    pub cursor: usize,
    pub list_state: TableState,
    pub sort_key: SortKey,
    pub sort_desc: bool,
    pub filter: Filter,
    pub search: String,
    pub search_mode: bool,
    pub status: Option<(String, bool)>,
    pub scan_rx: Option<Receiver<Result<ScanResult, String>>>,
    pub scan_started: Instant,
    pub plan: Vec<PlannedItem>,
    pub pending_snapshot: Vec<Project>,
    pub review_offset: usize,
    pub confirm_input: String,
    pub exec_progress: ExecProgress,
    pub exec_rx: Option<Receiver<ExecEvent>>,
    pub outcomes: Vec<ItemOutcome>,
    pub report_paths: Option<ReportPaths>,
    pub exec_total_freed: u64,
    pub results_offset: usize,
    pub tick: u64,
    pub should_quit: bool,
}

impl App {
    pub fn new(roots: Vec<PathBuf>, max_depth: usize) -> Self {
        Self {
            roots,
            max_depth,
            screen: Screen::Home,
            home_cursor: 0,
            home_anim_start: Instant::now(),
            home_anim_skipped: false,
            folder_prompt: false,
            folder_input: String::new(),
            folder_error: None,
            docs_origin: DocsOrigin::Home,
            docs_offset: 0,
            projects: Vec::new(),
            scan_total_bytes: 0,
            scan_total_files: 0,
            scan_duration_ms: 0,
            selected: BTreeSet::new(),
            overrides: HashSet::new(),
            cursor: 0,
            list_state: TableState::default(),
            sort_key: SortKey::Size,
            sort_desc: true,
            filter: Filter::All,
            search: String::new(),
            search_mode: false,
            status: None,
            scan_rx: None,
            scan_started: Instant::now(),
            plan: Vec::new(),
            pending_snapshot: Vec::new(),
            review_offset: 0,
            confirm_input: String::new(),
            exec_progress: ExecProgress::default(),
            exec_rx: None,
            outcomes: Vec::new(),
            report_paths: None,
            exec_total_freed: 0,
            results_offset: 0,
            tick: 0,
            should_quit: false,
        }
    }

    pub fn home_anim_elapsed_ms(&self) -> u128 {
        if self.home_anim_skipped {
            return 10_000;
        }
        self.home_anim_start.elapsed().as_millis()
    }

    pub fn start_scan(&mut self) {
        self.screen = Screen::Scanning;
        self.folder_prompt = false;
        self.folder_error = None;
        self.scan_started = Instant::now();
        self.search_mode = false;
        self.search.clear();
        self.filter = Filter::All;
        self.selected.clear();
        self.overrides.clear();
        self.cursor = 0;
        self.list_state = TableState::default();
        self.status = None;
        self.plan.clear();
        self.pending_snapshot.clear();
        self.review_offset = 0;
        self.confirm_input.clear();
        self.exec_progress = ExecProgress::default();
        self.outcomes.clear();
        self.report_paths = None;
        self.exec_total_freed = 0;
        self.results_offset = 0;
        self.docs_offset = 0;

        let roots = self.roots.clone();
        let depth = self.max_depth;
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let missing: Vec<String> = roots
                .iter()
                .filter(|r| !r.exists())
                .map(|r| r.display().to_string())
                .collect();
            let result = if missing.len() == roots.len() {
                Err(format!("no root exists: {}", missing.join(", ")))
            } else {
                Ok(scanner::scan(&roots, depth))
            };
            let _ = tx.send(result);
        });
        self.scan_rx = Some(rx);
    }

    pub fn tick(&mut self) {
        self.tick = self.tick.wrapping_add(1);

        if matches!(self.screen, Screen::Scanning) {
            let received = self.scan_rx.as_ref().and_then(|rx| rx.try_recv().ok());
            if let Some(result) = received {
                self.scan_rx = None;
                match result {
                    Ok(scan) => {
                        self.projects = scan.projects;
                        self.scan_total_bytes = scan.total_bytes;
                        self.scan_total_files = scan.total_files;
                        self.scan_duration_ms = scan.duration_ms;
                        self.cursor = 0;
                        self.list_state = TableState::default();
                        self.screen = Screen::List;
                    }
                    Err(message) => self.screen = Screen::Error(message),
                }
            }
        }

        if matches!(self.screen, Screen::Executing) {
            let mut events = Vec::new();
            if let Some(rx) = &self.exec_rx {
                while let Ok(event) = rx.try_recv() {
                    events.push(event);
                }
            }
            for event in events {
                match event {
                    ExecEvent::Start {
                        index,
                        total,
                        label,
                    } => {
                        self.exec_progress.total = total;
                        self.exec_progress.current_index = index;
                        self.exec_progress.current_label = label.clone();
                        self.exec_progress
                            .log
                            .push(format!("→ [{}/{}] {label}", index + 1, total));
                    }
                    ExecEvent::Outcome(outcome) => {
                        self.exec_progress.done_count += 1;
                        let mark = if outcome.success() { "✓" } else { "✗" };
                        self.exec_progress.log.push(format!(
                            "  {mark} [{}] {} — {}",
                            outcome.action.label(),
                            outcome.project_name,
                            outcome.message
                        ));
                        self.outcomes.push(outcome);
                    }
                    ExecEvent::Done(batch) => {
                        self.outcomes = batch.report.outcomes.clone();
                        self.exec_total_freed = batch.report.total_freed;
                        self.report_paths = Some(batch.report_paths);
                        self.screen = Screen::Results;
                        self.results_offset = 0;
                        self.exec_rx = None;
                    }
                }
            }
        }
    }

    pub fn visible_indices(&self) -> Vec<usize> {
        let query = self.search.to_lowercase();
        let mut indices: Vec<usize> = self
            .projects
            .iter()
            .enumerate()
            .filter(|(_, project)| {
                self.filter.matches(&project.git)
                    && (query.is_empty()
                        || project.name.to_lowercase().contains(&query)
                        || project
                            .path
                            .to_string_lossy()
                            .to_lowercase()
                            .contains(&query))
            })
            .map(|(index, _)| index)
            .collect();
        indices.sort_by(|&a, &b| {
            let pa = &self.projects[a];
            let pb = &self.projects[b];
            let ord = match self.sort_key {
                SortKey::Size => pa.size_bytes.cmp(&pb.size_bytes),
                SortKey::Updated => compare_modified(pa.modified, pb.modified, self.sort_desc),
                SortKey::Name => pa.name.to_lowercase().cmp(&pb.name.to_lowercase()),
                SortKey::State => state_rank(&pa.git).cmp(&state_rank(&pb.git)),
            };
            let ord = if self.sort_key != SortKey::Updated && self.sort_desc {
                ord.reverse()
            } else {
                ord
            };
            ord.then_with(|| pa.path.cmp(&pb.path))
        });
        indices
    }

    pub fn sort_label(&self) -> String {
        format!(
            "{} ({})",
            self.sort_key.label(),
            self.sort_key.direction_label(self.sort_desc)
        )
    }

    fn apply_sort(&mut self, key: SortKey, desc: bool) {
        let anchor = self.cursor_project().map(|project| project.path.clone());
        self.sort_key = key;
        self.sort_desc = desc;
        if let Some(path) = anchor {
            if let Some(pos) = self
                .visible_indices()
                .iter()
                .position(|&index| self.projects[index].path == path)
            {
                self.cursor = pos;
            }
        }
        self.clamp_cursor();
        self.list_state = TableState::default();
        self.list_state
            .select(if self.visible_indices().is_empty() {
                None
            } else {
                Some(self.cursor)
            });
    }

    fn cycle_sort(&mut self) {
        let key = self.sort_key.next();
        self.apply_sort(key, key.default_desc());
        self.status = Some((format!("sort: {}", self.sort_label()), false));
    }

    fn reverse_sort(&mut self) {
        let desc = !self.sort_desc;
        self.apply_sort(self.sort_key, desc);
        self.status = Some((format!("sort: {}", self.sort_label()), false));
    }

    pub fn cursor_project(&self) -> Option<&Project> {
        let visible = self.visible_indices();
        visible
            .get(self.cursor)
            .and_then(|&index| self.projects.get(index))
    }

    fn clamp_cursor(&mut self) {
        let len = self.visible_indices().len();
        if len == 0 {
            self.cursor = 0;
        } else if self.cursor >= len {
            self.cursor = len - 1;
        }
        self.list_state
            .select(if len == 0 { None } else { Some(self.cursor) });
    }

    fn move_cursor(&mut self, delta: isize) {
        let len = self.visible_indices().len();
        if len == 0 {
            self.cursor = 0;
            return;
        }
        let next = self.cursor as isize + delta;
        self.cursor = next.clamp(0, len as isize - 1) as usize;
    }

    pub fn selected_count(&self) -> usize {
        self.selected.len()
    }

    pub fn selected_bytes(&self) -> u64 {
        self.projects
            .iter()
            .filter(|p| self.selected.contains(&p.path))
            .map(|p| p.size_bytes)
            .sum()
    }

    fn toggle_selection(&mut self) {
        let Some(project) = self.cursor_project().cloned() else {
            return;
        };
        match &project.git {
            GitState::Synced { .. } | GitState::Ahead { .. } => {
                if !self.selected.remove(&project.path) {
                    self.selected.insert(project.path.clone());
                }
                self.status = None;
            }
            GitState::NoGit => {
                self.status = Some(("no git: press x for explicit override".to_string(), true));
            }
            other => {
                self.status = Some((format!("blocked: {}", other.reason()), true));
            }
        }
    }

    fn select_ready_visible(&mut self) {
        let visible = self.visible_indices();
        let mut added = 0usize;
        for index in visible {
            let project = &self.projects[index];
            if project.git.can_select() && self.selected.insert(project.path.clone()) {
                added += 1;
            }
        }
        self.status = Some((
            format!("{added} ready project(s) selected in current view"),
            false,
        ));
    }

    fn clear_selection(&mut self) {
        self.selected.clear();
        self.overrides.clear();
        self.status = Some(("selection cleared".to_string(), false));
    }

    fn toggle_override(&mut self) {
        let Some(project) = self.cursor_project().cloned() else {
            return;
        };
        if !project.git.is_no_git() {
            self.status = Some((
                "override (x) only applies to NO_GIT items".to_string(),
                true,
            ));
            return;
        }
        if self.overrides.remove(&project.path) {
            self.selected.remove(&project.path);
            self.status = Some(("override removed".to_string(), false));
        } else {
            self.overrides.insert(project.path.clone());
            self.selected.insert(project.path.clone());
            self.status = Some((
                format!(
                    "OVERRIDE ACTIVE: '{}' will be deleted without git after confirmation",
                    project.name
                ),
                true,
            ));
        }
    }

    fn open_review(&mut self) {
        if self.selected.is_empty() {
            self.status = Some(("nothing selected — use space to mark".to_string(), true));
            return;
        }
        let plan = make_plan(&self.projects, &self.selected, &self.overrides);
        if plan.is_empty() {
            self.status = Some(("no selected item is eligible for action".to_string(), true));
            return;
        }
        self.pending_snapshot = pending_projects(&self.projects, &plan);
        self.plan = plan;
        self.review_offset = 0;
        self.screen = Screen::Review;
        self.status = None;
    }

    fn begin_execution(&mut self) {
        if self.plan.is_empty() {
            self.screen = Screen::List;
            return;
        }
        self.screen = Screen::Executing;
        self.exec_progress = ExecProgress::default();
        self.outcomes.clear();
        self.report_paths = None;
        self.exec_total_freed = 0;

        let items = self.plan.clone();
        let pending = self.pending_snapshot.clone();
        let roots = self.roots.clone();
        let (tx, rx) = mpsc::channel();
        let tx_start = tx.clone();
        let tx_outcome = tx.clone();
        thread::spawn(move || {
            let batch = exec::execute_batch(
                &items,
                &pending,
                &roots,
                |index, total, item| {
                    let _ = tx_start.send(ExecEvent::Start {
                        index,
                        total,
                        label: format!("{} — {}", item.action.label(), item.project.name),
                    });
                },
                |outcome| {
                    let _ = tx_outcome.send(ExecEvent::Outcome(outcome.clone()));
                },
            );
            let _ = tx.send(ExecEvent::Done(batch));
        });
        self.exec_rx = Some(rx);
    }

    fn open_docs(&mut self, origin: DocsOrigin) {
        self.docs_origin = origin;
        self.docs_offset = 0;
        self.screen = Screen::Docs;
        self.status = None;
    }

    fn open_folder_prompt(&mut self) {
        self.folder_prompt = true;
        self.folder_input.clear();
        self.folder_error = None;
        self.status = None;
    }

    pub fn on_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && matches!(key.code, KeyCode::Char('c')) {
            if !matches!(self.screen, Screen::Executing) {
                self.should_quit = true;
            }
            return;
        }
        match self.screen.clone() {
            Screen::Home => {
                if self.folder_prompt {
                    self.handle_folder_prompt_key(key);
                } else {
                    self.handle_home_key(key);
                }
            }
            Screen::Docs => self.handle_docs_key(key),
            Screen::List => {
                if self.search_mode {
                    self.handle_search_key(key);
                } else {
                    self.handle_list_key(key);
                }
            }
            Screen::Review => self.handle_review_key(key),
            Screen::Confirm => self.handle_confirm_key(key),
            Screen::Results => self.handle_results_key(key),
            Screen::Error(_) => self.handle_error_key(key),
            Screen::Scanning | Screen::Executing => {}
        }
    }

    fn handle_home_key(&mut self, key: KeyEvent) {
        if !self.home_anim_skipped && self.home_anim_elapsed_ms() < HOME_ANIM_INTRO_MS {
            self.home_anim_skipped = true;
            return;
        }
        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char('j') | KeyCode::Down => {
                self.home_cursor = (self.home_cursor + 1) % HOME_MENU_ITEMS;
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.home_cursor = (self.home_cursor + HOME_MENU_ITEMS - 1) % HOME_MENU_ITEMS;
            }
            KeyCode::Char('c') => self.open_folder_prompt(),
            KeyCode::Char('?') => self.open_docs(DocsOrigin::Home),
            KeyCode::Enter => match self.home_cursor {
                0 => self.start_scan(),
                1 => self.open_docs(DocsOrigin::Home),
                2 => self.open_folder_prompt(),
                _ => self.should_quit = true,
            },
            _ => {}
        }
    }

    fn handle_folder_prompt_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char(c) => {
                self.folder_input.push(c);
                self.folder_error = None;
            }
            KeyCode::Backspace => {
                self.folder_input.pop();
                self.folder_error = None;
            }
            KeyCode::Tab => self.complete_folder_input(),
            KeyCode::Enter => match resolve_folder_input(&self.folder_input) {
                Ok(path) => {
                    self.status = Some((
                        format!(
                            "target set to {} — press Enter to scan",
                            compact_home_path(&path)
                        ),
                        false,
                    ));
                    self.roots = vec![path];
                    self.folder_prompt = false;
                    self.folder_error = None;
                    self.home_cursor = 0;
                }
                Err(message) => self.folder_error = Some(message),
            },
            KeyCode::Esc => {
                self.folder_prompt = false;
                self.folder_error = None;
            }
            _ => {}
        }
    }

    fn complete_folder_input(&mut self) {
        let trimmed = self.folder_input.trim();
        let expanded = if trimmed.is_empty() {
            dirs::home_dir().unwrap_or_default()
        } else {
            expand_tilde(trimmed)
        };
        let (parent, prefix) = if trimmed.is_empty() || trimmed.ends_with('/') || expanded.is_dir()
        {
            (expanded, String::new())
        } else {
            let parent = expanded
                .parent()
                .map(|p| p.to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| PathBuf::from("."));
            let prefix = expanded
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            (parent, prefix)
        };
        let Ok(entries) = fs::read_dir(&parent) else {
            return;
        };
        let mut matches: Vec<String> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                if !path.is_dir() {
                    return None;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                if !prefix.starts_with('.') && name.starts_with('.') {
                    return None;
                }
                if name.starts_with(&prefix) {
                    Some(name)
                } else {
                    None
                }
            })
            .collect();
        matches.sort();
        if matches.is_empty() {
            return;
        }
        let (completion, is_full) = if matches.len() == 1 {
            (matches[0].clone(), true)
        } else {
            (longest_common_prefix(&matches), false)
        };
        if completion.is_empty() || completion == prefix {
            return;
        }
        let new_path = parent.join(&completion);
        let mut display = compact_home_path(&new_path);
        if is_full {
            display.push('/');
        }
        self.folder_input = display;
        self.folder_error = None;
    }

    fn handle_docs_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => self.docs_offset += 1,
            KeyCode::Char('k') | KeyCode::Up => {
                self.docs_offset = self.docs_offset.saturating_sub(1);
            }
            KeyCode::PageDown => self.docs_offset += 10,
            KeyCode::PageUp => self.docs_offset = self.docs_offset.saturating_sub(10),
            KeyCode::Char('g') | KeyCode::Home => self.docs_offset = 0,
            KeyCode::Char('G') | KeyCode::End => {
                self.docs_offset = self.docs_offset.saturating_add(1000)
            }
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('?') => {
                self.screen = match self.docs_origin {
                    DocsOrigin::Home => Screen::Home,
                    DocsOrigin::List => Screen::List,
                };
                self.status = None;
            }
            _ => {}
        }
    }

    fn handle_search_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char(c) => {
                self.search.push(c);
                self.clamp_cursor();
            }
            KeyCode::Backspace => {
                self.search.pop();
                self.clamp_cursor();
            }
            KeyCode::Enter => {
                self.search_mode = false;
            }
            KeyCode::Esc => {
                self.search_mode = false;
                self.search.clear();
                self.clamp_cursor();
            }
            _ => {}
        }
    }

    fn handle_list_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char('j') | KeyCode::Down => self.move_cursor(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_cursor(-1),
            KeyCode::Char('g') | KeyCode::Home => {
                self.cursor = 0;
            }
            KeyCode::Char('G') | KeyCode::End => {
                let len = self.visible_indices().len();
                self.cursor = len.saturating_sub(1);
            }
            KeyCode::PageDown => self.move_cursor(10),
            KeyCode::PageUp => self.move_cursor(-10),
            KeyCode::Char(' ') => self.toggle_selection(),
            KeyCode::Char('S') | KeyCode::Char('a') => self.select_ready_visible(),
            KeyCode::Char('c') => self.clear_selection(),
            KeyCode::Char('x') => self.toggle_override(),
            KeyCode::Char('/') => {
                self.search_mode = true;
                self.status = None;
            }
            KeyCode::Char('f') => {
                self.filter = self.filter.next();
                self.clamp_cursor();
                self.status = Some((format!("filter: {}", self.filter.label()), false));
            }
            KeyCode::Char('o') => self.cycle_sort(),
            KeyCode::Char('O') => self.reverse_sort(),
            KeyCode::Char('r') => self.start_scan(),
            KeyCode::Char('?') => self.open_docs(DocsOrigin::List),
            KeyCode::Enter => self.open_review(),
            KeyCode::Esc => {
                if !self.search.is_empty() {
                    self.search.clear();
                    self.clamp_cursor();
                } else if self.filter != Filter::All {
                    self.filter = Filter::All;
                    self.clamp_cursor();
                }
            }
            _ => {}
        }
    }

    fn handle_review_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => self.review_offset += 1,
            KeyCode::Char('k') | KeyCode::Up => {
                self.review_offset = self.review_offset.saturating_sub(1);
            }
            KeyCode::PageDown => self.review_offset += 10,
            KeyCode::PageUp => self.review_offset = self.review_offset.saturating_sub(10),
            KeyCode::Char('g') | KeyCode::Home => self.review_offset = 0,
            KeyCode::Enter => {
                self.confirm_input.clear();
                self.screen = Screen::Confirm;
                self.status = None;
            }
            KeyCode::Esc => {
                self.screen = Screen::List;
                self.status = None;
            }
            _ => {}
        }
    }

    fn handle_confirm_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char(c) => self.confirm_input.push(c),
            KeyCode::Backspace => {
                self.confirm_input.pop();
            }
            KeyCode::Enter => {
                if self.confirm_input.trim() == "DELETE" {
                    self.begin_execution();
                } else {
                    self.status = Some(("type DELETE (uppercase) to confirm".to_string(), true));
                }
            }
            KeyCode::Esc => {
                self.confirm_input.clear();
                self.screen = Screen::Review;
                self.status = None;
            }
            _ => {}
        }
    }

    fn handle_results_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.should_quit = true,
            KeyCode::Char('r') => self.start_scan(),
            KeyCode::Char('j') | KeyCode::Down => self.results_offset += 1,
            KeyCode::Char('k') | KeyCode::Up => {
                self.results_offset = self.results_offset.saturating_sub(1);
            }
            KeyCode::PageDown => self.results_offset += 10,
            KeyCode::PageUp => self.results_offset = self.results_offset.saturating_sub(10),
            KeyCode::Char('g') | KeyCode::Home => self.results_offset = 0,
            _ => {}
        }
    }

    fn handle_error_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('r') => self.start_scan(),
            KeyCode::Char('q') | KeyCode::Esc => self.should_quit = true,
            _ => {}
        }
    }
}

pub fn now() -> SystemTime {
    SystemTime::now()
}

pub fn selected_summary(app: &App) -> String {
    let count = app.selected_count();
    let bytes = crate::util::format_bytes(app.selected_bytes());
    format!("{count} selected · {bytes}")
}

pub fn expand_tilde(input: &str) -> PathBuf {
    let trimmed = input.trim();
    if trimmed == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from("~"));
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(trimmed)
}

pub fn compact_home_path(path: &Path) -> String {
    if let Some(home) = dirs::home_dir() {
        let home = fs::canonicalize(&home).unwrap_or(home);
        let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if canon == home {
            return "~".to_string();
        }
        if let Ok(rest) = canon.strip_prefix(&home) {
            return format!("~/{}", rest.to_string_lossy());
        }
    }
    path.display().to_string()
}

pub fn resolve_folder_input(input: &str) -> Result<PathBuf, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("path is empty".to_string());
    }
    let expanded = expand_tilde(trimmed);
    if !expanded.exists() {
        return Err(format!("path does not exist: {}", expanded.display()));
    }
    if !expanded.is_dir() {
        return Err(format!("not a directory: {}", expanded.display()));
    }
    fs::canonicalize(&expanded).map_err(|err| format!("could not resolve path: {err}"))
}

fn longest_common_prefix(items: &[String]) -> String {
    let Some(first) = items.first() else {
        return String::new();
    };
    let mut count = first.chars().count();
    for item in &items[1..] {
        let common = first
            .chars()
            .zip(item.chars())
            .take_while(|(a, b)| a == b)
            .count();
        count = count.min(common);
        if count == 0 {
            break;
        }
    }
    first.chars().take(count).collect()
}
