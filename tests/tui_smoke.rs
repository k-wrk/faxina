mod common;

use std::fs;
use std::thread;
use std::time::{Duration, Instant};

use common::*;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use faxina::model::{GitState, ItemOutcome, OutcomeStatus, PlannedAction, Project};
use faxina::report::ReportPaths;
use faxina::tui::app::{App, ExecProgress, Filter, Screen};
use faxina::tui::ui;
use ratatui::backend::TestBackend;
use ratatui::Terminal;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn sample_project(root: &std::path::Path, name: &str, size: u64, git: GitState) -> Project {
    Project {
        root: root.to_path_buf(),
        path: root.join(name),
        name: name.to_string(),
        size_bytes: size,
        file_count: 1,
        modified: None,
        git,
    }
}

fn draw_all_screens(app: &mut App) {
    for (width, height) in [(120, 40), (62, 16)] {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| ui::draw(frame, app)).unwrap();
    }
}

#[test]
fn draws_every_screen_without_panicking() {
    let root = std::path::PathBuf::from("/tmp/faxina-roots");
    let mut app = App::new(vec![root.clone()], 4);

    app.screen = Screen::Scanning;
    draw_all_screens(&mut app);

    app.screen = Screen::Home;
    app.home_anim_skipped = true;
    draw_all_screens(&mut app);
    app.folder_prompt = true;
    app.folder_input = "~/Proj".into();
    app.folder_error = Some("path does not exist".into());
    draw_all_screens(&mut app);
    app.folder_prompt = false;
    app.folder_error = None;
    app.screen = Screen::Docs;
    draw_all_screens(&mut app);

    app.filter = Filter::All;
    app.projects = vec![
        sample_project(
            &root,
            "ahead",
            2_000_000,
            GitState::Ahead {
                branch: "main".into(),
                remote: "origin/main".into(),
                ahead: 2,
                commits: vec!["abc123 primeiro".into(), "def456 segundo".into()],
            },
        ),
        sample_project(
            &root,
            "synced",
            1_000_000,
            GitState::Synced {
                branch: "main".into(),
                remote: "origin/main".into(),
            },
        ),
        sample_project(
            &root,
            "dirty",
            500_000,
            GitState::Dirty {
                branch: Some("main".into()),
                changes: 3,
            },
        ),
        sample_project(&root, "nogit", 100_000, GitState::NoGit),
    ];
    app.scan_total_bytes = 3_600_000;
    app.scan_total_files = 4;
    app.screen = Screen::List;
    draw_all_screens(&mut app);

    // filter and search
    app.on_key(key(KeyCode::Char('f')));
    assert_ne!(app.filter, Filter::All);
    app.on_key(key(KeyCode::Char('/')));
    for ch in "dirty".chars() {
        app.on_key(key(KeyCode::Char(ch)));
    }
    app.on_key(key(KeyCode::Enter));
    assert!(!app.search_mode);
    app.on_key(key(KeyCode::Esc));
    app.on_key(key(KeyCode::Esc));
    assert_eq!(app.filter, Filter::All);
    assert!(app.search.is_empty());

    // docs
    app.on_key(key(KeyCode::Char('?')));
    assert!(matches!(app.screen, Screen::Docs));
    draw_all_screens(&mut app);
    app.on_key(key(KeyCode::Esc));
    assert!(matches!(app.screen, Screen::List));

    // space on a blocked item does not select; S selects only ready items
    app.selected.clear();
    app.on_key(key(KeyCode::Char('S')));
    assert_eq!(app.selected.len(), 2);

    // on NO_GIT items, space is blocked and x overrides
    app.selected.clear();
    let nogit_pos = app
        .visible_indices()
        .iter()
        .position(|&i| app.projects[i].name == "nogit")
        .unwrap();
    app.cursor = nogit_pos;
    app.on_key(key(KeyCode::Char(' ')));
    assert!(app.selected.is_empty());
    app.on_key(key(KeyCode::Char('x')));
    assert_eq!(app.selected.len(), 1);
    assert_eq!(app.overrides.len(), 1);

    // review and confirmation (without executing)
    app.on_key(key(KeyCode::Enter));
    assert!(matches!(app.screen, Screen::Review));
    draw_all_screens(&mut app);
    app.on_key(key(KeyCode::Char('j')));
    app.on_key(key(KeyCode::Char('k')));
    app.on_key(key(KeyCode::Enter));
    assert!(matches!(app.screen, Screen::Confirm));
    draw_all_screens(&mut app);
    app.on_key(key(KeyCode::Esc));
    assert!(matches!(app.screen, Screen::Review));
    app.on_key(key(KeyCode::Esc));
    assert!(matches!(app.screen, Screen::List));

    // execution (UI state)
    app.screen = Screen::Executing;
    app.plan = vec![faxina::model::PlannedItem {
        project: app.projects[0].clone(),
        action: PlannedAction::PushAndTrash,
    }];
    app.exec_progress = ExecProgress {
        total: 1,
        current_index: 0,
        current_label: "PUSH+TRASH — ahead".into(),
        log: vec!["→ [1/1] PUSH+TRASH — ahead".into()],
        done_count: 0,
    };
    draw_all_screens(&mut app);

    app.screen = Screen::Results;
    app.outcomes = vec![
        ItemOutcome {
            project_name: "ahead".into(),
            path: root.join("ahead"),
            action: PlannedAction::PushAndTrash,
            status: OutcomeStatus::Ok,
            message: "push verified; moved to trash".into(),
            freed_bytes: 2_000_000,
            sha: Some("abc123".into()),
        },
        ItemOutcome {
            project_name: "dirty".into(),
            path: root.join("dirty"),
            action: PlannedAction::Trash,
            status: OutcomeStatus::Failed,
            message: "state changed; project was NOT deleted".into(),
            freed_bytes: 0,
            sha: None,
        },
    ];
    app.exec_total_freed = 2_000_000;
    app.report_paths = Some(ReportPaths {
        exec: Some(root.join("execucao.md")),
        pending: Some(root.join("pendencias.md")),
        errors: vec!["exemplo de erro".into()],
    });
    draw_all_screens(&mut app);

    app.screen = Screen::Error("nenhuma raiz existe".into());
    draw_all_screens(&mut app);
}

#[test]
fn sorts_by_size_updated_name_and_state() {
    use faxina::tui::app::SortKey;
    use std::time::{Duration, SystemTime};

    let root = std::path::PathBuf::from("/tmp/faxina-sort");
    let now = SystemTime::now();

    let mut mid = sample_project(
        &root,
        "mid",
        100,
        GitState::Synced {
            branch: "main".into(),
            remote: "origin/main".into(),
        },
    );
    mid.modified = Some(now - Duration::from_secs(10 * 86_400));

    let mut oldest = sample_project(&root, "oldest", 10, GitState::NoGit);
    oldest.modified = Some(now - Duration::from_secs(30 * 86_400));

    let mut newest = sample_project(
        &root,
        "newest",
        1000,
        GitState::Ahead {
            branch: "main".into(),
            remote: "origin/main".into(),
            ahead: 1,
            commits: vec!["abc msg".into()],
        },
    );
    newest.modified = Some(now - Duration::from_secs(86_400));

    let mut none = sample_project(
        &root,
        "none",
        500,
        GitState::Dirty {
            branch: Some("main".into()),
            changes: 1,
        },
    );
    none.modified = None;

    let mut app = App::new(vec![root], 4);
    app.projects = vec![mid, oldest, newest, none];
    app.screen = Screen::List;

    let names = |app: &App| -> Vec<String> {
        app.visible_indices()
            .into_iter()
            .map(|index| app.projects[index].name.clone())
            .collect()
    };

    // default: size (largest first)
    assert_eq!(app.sort_key, SortKey::Size);
    assert_eq!(names(&app), vec!["newest", "none", "mid", "oldest"]);

    // o -> updated (oldest first), missing mtime last
    app.on_key(key(KeyCode::Char('o')));
    assert_eq!(app.sort_key, SortKey::Updated);
    assert_eq!(names(&app), vec!["oldest", "mid", "newest", "none"]);

    // O -> reverse: updated (newest first), missing mtime last
    app.on_key(key(KeyCode::Char('O')));
    assert_eq!(app.sort_key, SortKey::Updated);
    assert_eq!(names(&app), vec!["newest", "mid", "oldest", "none"]);

    // o -> name A-Z
    app.on_key(key(KeyCode::Char('o')));
    assert_eq!(app.sort_key, SortKey::Name);
    assert_eq!(names(&app), vec!["mid", "newest", "none", "oldest"]);

    // o -> state (ready first)
    app.on_key(key(KeyCode::Char('o')));
    assert_eq!(app.sort_key, SortKey::State);
    assert_eq!(names(&app), vec!["mid", "newest", "oldest", "none"]);

    // o -> back to size (largest first)
    app.on_key(key(KeyCode::Char('o')));
    assert_eq!(app.sort_key, SortKey::Size);
    assert!(app.sort_desc);
    assert_eq!(names(&app), vec!["newest", "none", "mid", "oldest"]);
}

#[test]
fn home_animation_skip_and_folder_selection() {
    let temp = TempDir::new("home");
    let dir = temp.path.join("choice");
    fs::create_dir_all(&dir).unwrap();
    fs::create_dir_all(dir.join("onlyone")).unwrap();

    // first key during the animation only skips the intro
    let mut app = App::new(vec![temp.path.clone()], 4);
    assert!(matches!(app.screen, Screen::Home));
    assert!(!app.home_anim_skipped);
    app.on_key(key(KeyCode::Char('q')));
    assert!(app.home_anim_skipped);
    assert!(!app.should_quit);
    app.on_key(key(KeyCode::Char('q')));
    assert!(app.should_quit);

    // menu: navigate to Choose folder and confirm
    let mut app = App::new(vec![temp.path.clone()], 4);
    app.home_anim_skipped = true;
    app.on_key(key(KeyCode::Down));
    app.on_key(key(KeyCode::Down));
    assert_eq!(app.home_cursor, 2);
    app.on_key(key(KeyCode::Enter));
    assert!(app.folder_prompt);

    // invalid path shows an error
    for ch in "/definitely/not/here".chars() {
        app.on_key(key(KeyCode::Char(ch)));
    }
    app.on_key(key(KeyCode::Enter));
    assert!(app.folder_prompt);
    assert!(app.folder_error.is_some());

    // clear and test Tab completion
    for _ in 0.."/definitely/not/here".len() {
        app.on_key(key(KeyCode::Backspace));
    }
    for ch in dir.to_string_lossy().chars() {
        app.on_key(key(KeyCode::Char(ch)));
    }
    for ch in "/on".chars() {
        app.on_key(key(KeyCode::Char(ch)));
    }
    app.on_key(key(KeyCode::Tab));
    assert!(
        app.folder_input.ends_with("onlyone/"),
        "input: {}",
        app.folder_input
    );
    app.on_key(key(KeyCode::Enter));
    assert!(!app.folder_prompt, "error: {:?}", app.folder_error);
    assert_eq!(
        app.roots,
        vec![fs::canonicalize(dir.join("onlyone")).unwrap()]
    );
    assert_eq!(app.home_cursor, 0);

    // Esc cancels the prompt
    app.on_key(key(KeyCode::Char('c')));
    assert!(app.folder_prompt);
    app.on_key(key(KeyCode::Esc));
    assert!(!app.folder_prompt);
}

#[test]
fn scan_thread_reaches_list() {
    let temp = TempDir::new("tui-scan");
    let root = temp.path.join("root");
    let project = root.join("alpha");
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join("Cargo.toml"), "x").unwrap();

    let mut app = App::new(vec![root], 4);
    app.start_scan();
    let deadline = Instant::now() + Duration::from_secs(5);
    while matches!(app.screen, Screen::Scanning) && Instant::now() < deadline {
        app.tick();
        thread::sleep(Duration::from_millis(20));
    }
    assert!(
        matches!(app.screen, Screen::List),
        "screen: {:?}",
        app.screen
    );
    assert_eq!(app.projects.len(), 1);
    assert_eq!(app.projects[0].name, "alpha");
    draw_all_screens(&mut app);
}

#[test]
fn execution_failure_flow_keeps_project_and_writes_reports() {
    let temp = TempDir::new("tui-exec");
    let faxina_home = temp.path.join("home");
    std::env::set_var("FAXINA_HOME", &faxina_home);

    let repo = temp.path.join("proj");
    init_repo(&repo);
    commit_file(&repo, "a.txt", "a", "init");

    let mut app = App::new(vec![temp.path.clone()], 4);
    // snapshot says Synced, but the real repository is NoRemote -> execution must fail and keep it
    app.projects = vec![sample_project(
        &temp.path,
        "proj",
        10,
        GitState::Synced {
            branch: "main".into(),
            remote: "origin/main".into(),
        },
    )];
    app.screen = Screen::List;

    app.on_key(key(KeyCode::Char(' ')));
    assert_eq!(app.selected.len(), 1);
    app.on_key(key(KeyCode::Enter));
    assert!(matches!(app.screen, Screen::Review));
    app.on_key(key(KeyCode::Enter));
    assert!(matches!(app.screen, Screen::Confirm));
    for ch in "DELETE".chars() {
        app.on_key(key(KeyCode::Char(ch)));
    }
    app.on_key(key(KeyCode::Enter));
    assert!(matches!(app.screen, Screen::Executing));

    let deadline = Instant::now() + Duration::from_secs(10);
    while matches!(app.screen, Screen::Executing) && Instant::now() < deadline {
        app.tick();
        thread::sleep(Duration::from_millis(20));
    }
    assert!(
        matches!(app.screen, Screen::Results),
        "screen: {:?}",
        app.screen
    );
    assert_eq!(app.outcomes.len(), 1);
    assert!(!app.outcomes[0].success());
    assert!(repo.exists(), "project must not be deleted after a failure");
    assert_eq!(app.exec_total_freed, 0);

    let paths = app.report_paths.as_ref().expect("relatórios");
    assert!(paths.errors.is_empty(), "erros: {:?}", paths.errors);
    assert!(paths.exec.as_ref().unwrap().exists());
    assert!(paths.pending.as_ref().unwrap().exists());
    assert!(faxina_home.join("audit.jsonl").exists());

    draw_all_screens(&mut app);
    app.on_key(key(KeyCode::Char('q')));
    assert!(app.should_quit);
    std::env::remove_var("FAXINA_HOME");
}
