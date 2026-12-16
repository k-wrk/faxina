pub mod app;
pub mod theme;
pub mod ui;

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use crossterm::event::{self, Event, KeyEventKind};

use crate::scanner;

pub fn run(roots: Vec<PathBuf>, max_depth: usize, auto_scan: bool) -> io::Result<()> {
    let mut terminal = ratatui::init();
    let result = run_loop(&mut terminal, roots, max_depth, auto_scan);
    ratatui::restore();
    result
}

fn run_loop(
    terminal: &mut ratatui::DefaultTerminal,
    roots: Vec<PathBuf>,
    max_depth: usize,
    auto_scan: bool,
) -> io::Result<()> {
    let mut app = app::App::new(roots, max_depth);
    if auto_scan {
        app.start_scan();
    }

    loop {
        app.tick();
        terminal.draw(|frame| ui::draw(frame, &mut app))?;

        if event::poll(Duration::from_millis(50))? {
            match event::read()? {
                Event::Key(key) if key.kind != KeyEventKind::Release => app.on_key(key),
                _ => {}
            }
        }
        if app.should_quit {
            return Ok(());
        }
    }
}

pub fn suggested_roots() -> Vec<PathBuf> {
    scanner::default_roots()
}
