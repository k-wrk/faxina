use std::time::SystemTime;

use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Cell, Clear, Gauge, Paragraph, Row, Table, Wrap};
use ratatui::Frame;

use crate::model::*;
use crate::util;

use super::app::{compact_home_path, now, App, ExecProgress, Filter, Screen};
use super::theme;

const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

const LOGO: [&str; 6] = [
    " ███████╗ █████╗ ██╗  ██╗██╗███╗   ██╗ █████╗ ",
    " ██╔════╝██╔══██╗╚██╗██╔╝██║████╗  ██║██╔══██╗",
    " █████╗  ███████║ ╚███╔╝ ██║██╔██╗ ██║███████║",
    " ██╔══╝  ██╔══██║ ██╔██╗ ██║██║╚██╗██║██╔══██║",
    " ██║     ██║  ██║██╔╝ ██╗██║██║ ╚████║██║  ██║",
    " ╚═╝     ╚═╝  ╚═╝╚═╝  ╚═╝╚═╝╚═╝  ╚═══╝╚═╝  ╚═╝",
];
const LOGO_WIDTH: usize = 46;

const HOME_ITEMS: [(&str, &str); 4] = [
    ("Scan projects", "start scanning the target folder"),
    ("How it works", "states, safety rules & keys"),
    ("Choose folder…", "type a path (~ and Tab supported)"),
    ("Quit", "exit faxina"),
];

pub fn draw(frame: &mut Frame, app: &mut App) {
    let background = Block::default().style(theme::base_style());
    frame.render_widget(background, frame.area());
    match app.screen.clone() {
        Screen::Home => draw_home(frame, app),
        Screen::Docs => draw_docs(frame, app),
        Screen::Scanning => draw_scanning(frame, app),
        Screen::List => draw_list(frame, app),
        Screen::Review => draw_review(frame, app),
        Screen::Confirm => draw_confirm(frame, app),
        Screen::Executing => draw_executing(frame, app),
        Screen::Results => draw_results(frame, app),
        Screen::Error(message) => draw_error(frame, &message),
    }
}

fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let vertical = Layout::vertical([
        Constraint::Percentage((100 - percent_y) / 2),
        Constraint::Percentage(percent_y),
        Constraint::Percentage((100 - percent_y) / 2),
    ])
    .split(area);
    let horizontal = Layout::horizontal([
        Constraint::Percentage((100 - percent_x) / 2),
        Constraint::Percentage(percent_x),
        Constraint::Percentage((100 - percent_x) / 2),
    ])
    .split(vertical[1]);
    horizontal[1]
}

fn centered_fixed(max_w: u16, max_h: u16, area: Rect) -> Rect {
    let width = area.width.min(max_w);
    let height = area.height.min(max_h);
    Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    }
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t)
        .round()
        .clamp(0.0, 255.0) as u8
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    match (a, b) {
        (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) => {
            Color::Rgb(lerp_u8(r1, r2, t), lerp_u8(g1, g2, t), lerp_u8(b1, b2, t))
        }
        _ => a,
    }
}

fn gradient_color(t: f32) -> Color {
    let t = t.rem_euclid(1.0);
    if t < 0.5 {
        lerp_color(theme::MAUVE, theme::BLUE, t * 2.0)
    } else {
        lerp_color(theme::BLUE, theme::SKY, (t - 0.5) * 2.0)
    }
}

fn chip(text: impl Into<String>, bg: Color, fg: Color) -> Span<'static> {
    Span::styled(format!(" {} ", text.into()), Style::default().bg(bg).fg(fg))
}

fn solid_pill(text: impl Into<String>, color: Color) -> Span<'static> {
    Span::styled(format!(" {} ", text.into()), theme::pill_style(color))
}

fn meta_sep() -> Span<'static> {
    Span::styled(" · ", Style::default().fg(theme::SURFACE2))
}

fn meta_stat(label: &str, value: impl Into<String>, color: Color) -> Vec<Span<'static>> {
    vec![
        Span::styled(format!("{label} "), Style::default().fg(theme::OVERLAY1)),
        Span::styled(value.into(), Style::default().fg(color)),
    ]
}

fn keycap(key: &str) -> Span<'static> {
    Span::styled(format!(" {key} "), theme::keycap_style())
}

fn key_hints(items: &[(&str, &str)]) -> Vec<Span<'static>> {
    let mut spans: Vec<Span> = Vec::new();
    for (index, (key, label)) in items.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw("  "));
        }
        spans.push(keycap(key));
        spans.push(Span::styled(
            format!(" {label}"),
            Style::default().fg(theme::OVERLAY0),
        ));
    }
    spans
}

fn key_hint_line(items: &[(&str, &str)]) -> Line<'static> {
    Line::from(key_hints(items))
}

fn state_pill(state: &GitState) -> Span<'static> {
    Span::styled(
        format!(" {} ", state.badge()),
        theme::pill_style(theme::state_color(state)),
    )
}

fn action_pill(action: PlannedAction) -> Span<'static> {
    let color = match action {
        PlannedAction::Trash => theme::GREEN,
        PlannedAction::PushAndTrash => theme::BLUE,
        PlannedAction::OverrideTrash => theme::RED,
    };
    solid_pill(action.label(), color)
}

fn age_color(modified: Option<SystemTime>, now: SystemTime) -> Color {
    let Some(modified) = modified else {
        return theme::OVERLAY1;
    };
    let days = now
        .duration_since(modified)
        .map(|duration| duration.as_secs() / 86_400)
        .unwrap_or(0);
    if days >= 90 {
        theme::PEACH
    } else if days >= 30 {
        theme::YELLOW
    } else {
        theme::SUBTEXT0
    }
}

fn panel_title(text: impl Into<String>, color: Color) -> Line<'static> {
    Line::from(Span::styled(
        format!(" {} ", text.into()),
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    ))
}

fn draw_home(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let card = centered_fixed(70, 23, area);
    let inner_width = card.width.saturating_sub(4) as usize;
    let elapsed_ms = app.home_anim_elapsed_ms();
    let intro_p = (elapsed_ms as f32 / 650.0).clamp(0.0, 1.0);
    let phase = (elapsed_ms as f32 / 1000.0) * 0.15;

    let mut lines: Vec<Line> = Vec::new();

    for row in LOGO {
        let mut spans: Vec<Span> = Vec::new();
        for (x, ch) in row.chars().enumerate() {
            if ch == ' ' {
                spans.push(Span::raw(" "));
                continue;
            }
            let local = ((intro_p * (LOGO_WIDTH as f32 + 6.0) - x as f32) / 6.0).clamp(0.0, 1.0);
            if local <= 0.0 {
                spans.push(Span::raw(" "));
                continue;
            }
            let target = gradient_color(x as f32 / LOGO_WIDTH as f32 + phase);
            let color = lerp_color(theme::SURFACE2, target, local);
            spans.push(Span::styled(
                ch.to_string(),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ));
        }
        lines.push(Line::from(spans).alignment(Alignment::Center));
    }

    lines.push(Line::from(""));
    lines.push(
        Line::from(Span::styled(
            "safe project cleanup",
            Style::default()
                .fg(theme::SUBTEXT0)
                .add_modifier(Modifier::BOLD),
        ))
        .alignment(Alignment::Center),
    );

    let beam_span = 6.0f32;
    let beam_pos =
        ((elapsed_ms % 1700) as f32 / 1700.0) * (LOGO_WIDTH as f32 + beam_span) - beam_span;
    let mut rule_spans = Vec::new();
    for x in 0..LOGO_WIDTH {
        let dist = (x as f32 - beam_pos).abs();
        let style = if dist <= 4.0 {
            Style::default().fg(theme::SKY).add_modifier(Modifier::BOLD)
        } else if dist <= 8.0 {
            Style::default().fg(theme::BLUE)
        } else {
            Style::default().fg(theme::SURFACE2)
        };
        rule_spans.push(Span::styled("━", style));
    }
    lines.push(Line::from(rule_spans).alignment(Alignment::Center));
    lines.push(Line::from(""));

    let mut pill_spans: Vec<Span> = Vec::new();
    let pills = [
        (240u128, "✓ SYNCED", theme::GREEN),
        (380u128, "↑ AHEAD 2", theme::BLUE),
        (520u128, "⚠ DIRTY 3", theme::RED),
    ];
    for (index, (at, text, color)) in pills.iter().enumerate() {
        if index > 0 {
            pill_spans.push(Span::raw("  "));
        }
        if elapsed_ms >= *at {
            pill_spans.push(solid_pill(*text, *color));
        } else {
            pill_spans.push(Span::raw(" ".repeat(text.chars().count() + 2)));
        }
    }
    lines.push(Line::from(pill_spans).alignment(Alignment::Center));
    lines.push(Line::from(""));
    lines.push(
        Line::from(Span::styled(
            "┈".repeat(34),
            Style::default().fg(theme::SURFACE1),
        ))
        .alignment(Alignment::Center),
    );

    let menu_visible = elapsed_ms >= 560 || app.home_anim_skipped;
    if menu_visible {
        let menu_width = 54usize;
        let desc_width = menu_width - 20;
        let pad = inner_width.saturating_sub(menu_width) / 2;
        for (index, (label, description)) in HOME_ITEMS.iter().enumerate() {
            let selected = index == app.home_cursor;
            let mut spans = vec![Span::raw(" ".repeat(pad))];
            if selected {
                spans.push(Span::styled(
                    "▸ ",
                    Style::default()
                        .fg(theme::MAUVE)
                        .bg(theme::SURFACE0)
                        .add_modifier(Modifier::BOLD),
                ));
                spans.push(Span::styled(
                    format!("{label:<18}"),
                    Style::default()
                        .fg(theme::TEXT)
                        .bg(theme::SURFACE0)
                        .add_modifier(Modifier::BOLD),
                ));
                spans.push(Span::styled(
                    format!("{description:<desc_width$}"),
                    Style::default().fg(theme::SUBTEXT0).bg(theme::SURFACE0),
                ));
            } else {
                spans.push(Span::raw("  "));
                spans.push(Span::styled(
                    format!("{label:<18}"),
                    Style::default().fg(theme::SUBTEXT0),
                ));
                spans.push(Span::styled(
                    format!("{description:<desc_width$}"),
                    Style::default().fg(theme::OVERLAY0),
                ));
            }
            lines.push(Line::from(spans));
        }
    } else {
        for _ in 0..HOME_ITEMS.len() {
            lines.push(Line::from(""));
        }
    }

    lines.push(Line::from(""));
    if let Some((message, is_error)) = &app.status {
        lines.push(
            Line::from(Span::styled(
                message.clone(),
                Style::default()
                    .fg(if *is_error { theme::RED } else { theme::GREEN })
                    .add_modifier(Modifier::BOLD),
            ))
            .alignment(Alignment::Center),
        );
    } else {
        let roots = app
            .roots
            .iter()
            .map(|root| compact_home_path(root))
            .collect::<Vec<_>>()
            .join(", ");
        lines.push(
            Line::from(vec![
                Span::styled("target  ", Style::default().fg(theme::OVERLAY1)),
                Span::styled(roots, Style::default().fg(theme::TEXT)),
            ])
            .alignment(Alignment::Center),
        );
    }
    lines.push(Line::from(""));
    lines.push(
        Line::from(key_hints(&[
            ("↑↓", "navigate"),
            ("Enter", "select"),
            ("c", "folder"),
            ("?", "docs"),
            ("q", "quit"),
        ]))
        .alignment(Alignment::Center),
    );

    let paragraph = Paragraph::new(lines).wrap(Wrap { trim: false }).block(
        theme::panel()
            .border_style(Style::default().fg(theme::SURFACE2))
            .title(panel_title("faxina", theme::MAUVE)),
    );
    frame.render_widget(paragraph, card);

    if app.folder_prompt {
        draw_folder_prompt(frame, app);
    }
}

fn draw_folder_prompt(frame: &mut Frame, app: &App) {
    let modal = centered_fixed(72, 10, frame.area());
    frame.render_widget(Clear, modal);
    let current = app
        .roots
        .iter()
        .map(|root| compact_home_path(root))
        .collect::<Vec<_>>()
        .join(", ");
    let mut lines = vec![
        Line::from(vec![
            Span::styled("Current: ", Style::default().fg(theme::OVERLAY1)),
            Span::styled(current, Style::default().fg(theme::SUBTEXT0)),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "Folder path (Tab completes, ~ supported):",
            Style::default()
                .fg(theme::TEXT)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(vec![
            Span::styled(
                "› ",
                Style::default()
                    .fg(theme::MAUVE)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                app.folder_input.clone(),
                Style::default()
                    .fg(theme::TEAL)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled("▌", Style::default().fg(theme::MAUVE)),
        ]),
    ];
    if let Some(error) = &app.folder_error {
        lines.push(Line::from(Span::styled(
            error.clone(),
            Style::default().fg(theme::RED).add_modifier(Modifier::BOLD),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(key_hints(&[
        ("Tab", "complete"),
        ("Enter", "confirm"),
        ("Esc", "cancel"),
    ])));
    let paragraph = Paragraph::new(lines).wrap(Wrap { trim: false }).block(
        theme::panel()
            .border_style(Style::default().fg(theme::SKY))
            .title(panel_title("choose folder", theme::SKY)),
    );
    frame.render_widget(paragraph, modal);
}

fn section_heading(text: &str) -> Line<'static> {
    Line::from(Span::styled(
        text.to_string(),
        Style::default()
            .fg(theme::MAUVE)
            .add_modifier(Modifier::BOLD),
    ))
}

fn text_line(text: &str) -> Line<'static> {
    Line::from(Span::styled(
        text.to_string(),
        Style::default().fg(theme::SUBTEXT0),
    ))
}

fn help_state_line(state: &GitState, description: &str) -> Line<'static> {
    Line::from(vec![
        Span::raw("  "),
        state_pill(state),
        Span::raw("  "),
        Span::styled(
            description.to_string(),
            Style::default().fg(theme::SUBTEXT0),
        ),
    ])
}

fn key_bullet(key: &str, description: &str) -> Line<'static> {
    Line::from(vec![
        Span::raw("  "),
        keycap(key),
        Span::raw(" "),
        Span::styled(
            description.to_string(),
            Style::default().fg(theme::SUBTEXT0),
        ),
    ])
}

fn key_combo_line(items: &[(&str, &str)]) -> Line<'static> {
    let mut spans = vec![Span::raw("  ")];
    for (index, (key, label)) in items.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw("   "));
        }
        spans.push(keycap(key));
        spans.push(Span::styled(
            format!(" {label}"),
            Style::default().fg(theme::SUBTEXT0),
        ));
    }
    Line::from(spans)
}

fn docs_lines() -> Vec<Line<'static>> {
    let synced = GitState::Synced {
        branch: String::new(),
        remote: String::new(),
    };
    let ahead = GitState::Ahead {
        branch: String::new(),
        remote: String::new(),
        ahead: 2,
        commits: Vec::new(),
    };
    let dirty = GitState::Dirty {
        branch: None,
        changes: 3,
    };
    let no_git = GitState::NoGit;
    vec![
        section_heading("OVERVIEW"),
        text_line(
            "  faxina scans folders for projects, shows their git state and safely cleans them up.",
        ),
        text_line(
            "  Clean projects go to the system trash. Repos ahead of upstream are pushed and verified first.",
        ),
        Line::from(""),
        section_heading("WORKFLOW"),
        Line::from(Span::styled(
            "  HOME ─▶ SCAN ─▶ SELECT ─▶ REVIEW (dry-run) ─▶ CONFIRM (type DELETE) ─▶ EXECUTE ─▶ RESULTS",
            Style::default().fg(theme::LAVENDER),
        )),
        text_line(
            "  From HOME you can also read this documentation or choose another target folder.",
        ),
        Line::from(""),
        section_heading("STATES"),
        help_state_line(&synced, "clean and synced → move to trash"),
        help_state_line(
            &ahead,
            "commits ahead of upstream → push + SHA verification + trash",
        ),
        help_state_line(
            &dirty,
            "working tree has uncommitted/untracked changes → blocked; listed in pending report",
        ),
        help_state_line(
            &no_git,
            "not a git repository → blocked; press x to override explicitly",
        ),
        text_line(
            "  blocked: NO_REMOTE · NO_UPSTREAM · DIVERGED · BEHIND · STASHED · DETACHED · ERROR",
        ),
        Line::from(""),
        section_heading("SAFETY"),
        text_line("  · nothing is deleted without the review screen + typing DELETE"),
        text_line("  · if push fails or the state changed since scan, the project is NOT deleted"),
        text_line("  · everything moves to the OS trash, never rm -rf"),
        text_line(
            "  · guards refuse /, home/ancestors, symlinks and paths outside configured roots",
        ),
        Line::from(""),
        section_heading("UPDATED TIME & SORTING"),
        text_line(
            "  UPDATED = time since the last file modification (ignores .git and artifact folders)",
        ),
        key_bullet("o", "cycles size → updated → name → state"),
        key_bullet("O", "reverses the current sort direction"),
        Line::from(""),
        section_heading("KEYS"),
        key_combo_line(&[
            ("↑↓ / j/k", "move"),
            ("Enter", "select / confirm"),
            ("space", "mark"),
        ]),
        key_combo_line(&[
            ("S / a", "select ready"),
            ("c", "clear selection / change folder"),
            ("x", "override NO_GIT"),
        ]),
        key_combo_line(&[
            ("/", "search"),
            ("f", "filter"),
            ("r", "rescan"),
            ("q", "quit"),
        ]),
        text_line(
            "  review: j/k scroll · Enter confirm · Esc back   |   docs: j/k scroll · PgUp/PgDn · g/G · Esc back",
        ),
        Line::from(""),
        section_heading("REPORTS & AUDIT"),
        text_line(
            "  ~/.faxina/reports/execution-*.md  ·  ~/.faxina/reports/pending-*.md",
        ),
        text_line("  ~/.faxina/audit.jsonl"),
        text_line("  FAXINA_HOME overrides the ~/.faxina base directory"),
    ]
}

fn draw_docs(frame: &mut Frame, app: &App) {
    let chunks = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(5),
        Constraint::Length(1),
    ])
    .split(frame.area());

    let header = vec![
        Line::from(vec![
            Span::styled(
                "How faxina works",
                Style::default()
                    .fg(theme::TEXT)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            chip("DOCS", theme::MAUVE, theme::CRUST),
        ]),
        Line::from(Span::styled(
            "Everything faxina does, the states it detects and the safety rules it enforces",
            Style::default().fg(theme::OVERLAY1),
        )),
    ];
    frame.render_widget(Paragraph::new(header), chunks[0]);

    let lines = docs_lines();
    let max_scroll = lines.len().saturating_sub(1);
    let scroll = app.docs_offset.min(max_scroll) as u16;
    let body = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .scroll((scroll, 0))
        .block(theme::panel().title(panel_title("documentation", theme::MAUVE)));
    frame.render_widget(body, chunks[1]);

    let footer = key_hint_line(&[
        ("j/k", "scroll"),
        ("PgUp/PgDn", "page"),
        ("g/G", "top/bottom"),
        ("Esc", "back"),
    ]);
    frame.render_widget(Paragraph::new(footer), chunks[2]);
}

fn draw_scanning(frame: &mut Frame, app: &App) {
    let spinner = SPINNER[(app.tick as usize / 2) % SPINNER.len()];
    let elapsed = app.scan_started.elapsed().as_secs();
    let roots = app
        .roots
        .iter()
        .map(|root| root.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let lines = vec![
        Line::from(vec![
            Span::styled(
                spinner.to_string(),
                Style::default()
                    .fg(theme::MAUVE)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "  Scanning projects",
                Style::default()
                    .fg(theme::TEXT)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            format!("roots: {roots}"),
            Style::default().fg(theme::SUBTEXT0),
        )),
        Line::from(Span::styled(
            format!("max depth: {}", app.max_depth),
            Style::default().fg(theme::OVERLAY1),
        )),
        Line::from(""),
        Line::from(chip(
            format!("{elapsed}s"),
            theme::SURFACE0,
            theme::LAVENDER,
        )),
        Line::from(Span::styled(
            "calculating sizes and git state...",
            Style::default().fg(theme::OVERLAY1),
        )),
    ];
    let paragraph = Paragraph::new(lines).alignment(Alignment::Center).block(
        theme::panel()
            .border_style(Style::default().fg(theme::MAUVE))
            .title(panel_title("faxina", theme::MAUVE)),
    );
    let rect = centered_rect(72, 36, frame.area());
    frame.render_widget(paragraph, rect);
}

fn draw_list(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    let now_time = now();
    let chunks = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(5),
        Constraint::Length(2),
    ])
    .split(area);

    let roots = app
        .roots
        .iter()
        .map(|root| compact_home_path(root))
        .collect::<Vec<_>>()
        .join(", ");
    let ready = app
        .projects
        .iter()
        .filter(|project| project.git.can_select())
        .count();
    let mut line2: Vec<Span> = Vec::new();
    line2.extend(meta_stat(
        "projects",
        app.projects.len().to_string(),
        theme::TEXT,
    ));
    line2.push(meta_sep());
    line2.extend(meta_stat(
        "total",
        util::format_bytes(app.scan_total_bytes),
        theme::SUBTEXT1,
    ));
    line2.push(meta_sep());
    line2.extend(meta_stat("ready", ready.to_string(), theme::GREEN));
    line2.push(meta_sep());
    if app.selected.is_empty() {
        line2.extend(meta_stat("selected", "0", theme::OVERLAY2));
    } else {
        line2.extend(meta_stat(
            "selected",
            format!(
                "{} · {}",
                app.selected_count(),
                util::format_bytes(app.selected_bytes())
            ),
            theme::GREEN,
        ));
    }
    line2.push(meta_sep());
    line2.extend(meta_stat(
        "filter",
        app.filter.label(),
        if app.filter == Filter::All {
            theme::SUBTEXT0
        } else {
            theme::LAVENDER
        },
    ));
    line2.push(meta_sep());
    line2.extend(meta_stat("sort", app.sort_label(), theme::BLUE));
    if !app.search.is_empty() || app.search_mode {
        line2.push(meta_sep());
        line2.extend(meta_stat(
            "search",
            format!("{}{}", app.search, if app.search_mode { "▌" } else { "" }),
            theme::TEAL,
        ));
    }

    let header_chunks =
        Layout::vertical([Constraint::Length(1), Constraint::Length(2)]).split(chunks[0]);
    let title_line = Line::from(vec![
        Span::styled(
            " faxina ",
            Style::default()
                .bg(theme::MAUVE)
                .fg(theme::CRUST)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled("safe project cleanup", Style::default().fg(theme::SUBTEXT0)),
        Span::raw("   "),
        Span::styled(
            format!("roots: {roots}"),
            Style::default().fg(theme::OVERLAY0),
        ),
    ]);
    frame.render_widget(Paragraph::new(title_line), header_chunks[0]);
    frame.render_widget(
        Paragraph::new(Line::from(line2)).wrap(Wrap { trim: false }),
        header_chunks[1],
    );

    let wide = area.width >= 110;
    let (table_area, detail_area) = if wide {
        let split =
            Layout::horizontal([Constraint::Min(50), Constraint::Length(40)]).split(chunks[1]);
        (split[0], split[1])
    } else {
        let split = Layout::vertical([Constraint::Min(5), Constraint::Length(8)]).split(chunks[1]);
        (split[0], split[1])
    };

    let visible = app.visible_indices();
    if visible.is_empty() {
        let message = if app.projects.is_empty() {
            "No projects found in the configured roots."
        } else {
            "No projects match the current filter/search."
        };
        let paragraph = Paragraph::new(vec![
            Line::from(Span::styled(
                "∅",
                Style::default()
                    .fg(theme::SURFACE2)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(Span::styled(message, Style::default().fg(theme::SUBTEXT0))),
            Line::from(""),
            Line::from(Span::styled(
                "adjust filter/search or press r to rescan",
                Style::default().fg(theme::OVERLAY0),
            )),
        ])
        .alignment(Alignment::Center)
        .block(theme::panel().title(panel_title("projects", theme::MAUVE)));
        frame.render_widget(paragraph, table_area);
    } else {
        let max_size = visible
            .iter()
            .map(|&index| app.projects[index].size_bytes)
            .max()
            .unwrap_or(0);
        let rows: Vec<Row> = visible
            .iter()
            .map(|&index| project_row(app, &app.projects[index], now_time, max_size, wide))
            .collect();
        let header = Row::new(vec!["", "PROJECT", "SIZE", "UPDATED", "STATE"]).style(
            Style::default()
                .bg(theme::MANTLE)
                .fg(theme::OVERLAY1)
                .add_modifier(Modifier::BOLD),
        );
        let widths: Vec<Constraint> = if wide {
            vec![
                Constraint::Length(2),
                Constraint::Min(16),
                Constraint::Length(18),
                Constraint::Length(10),
                Constraint::Length(15),
            ]
        } else {
            vec![
                Constraint::Length(2),
                Constraint::Min(10),
                Constraint::Length(9),
                Constraint::Length(10),
                Constraint::Length(15),
            ]
        };
        let table = Table::new(rows, widths)
            .header(header)
            .column_spacing(1)
            .block(theme::panel().title(panel_title(
                format!("projects ({})", visible.len()),
                theme::MAUVE,
            )))
            .highlight_symbol("▌ ")
            .row_highlight_style(Style::default().bg(theme::SURFACE0));
        let clamped = app.cursor.min(visible.len().saturating_sub(1));
        app.list_state.select(Some(clamped));
        frame.render_stateful_widget(table, table_area, &mut app.list_state);
    }

    let detail_block = || theme::panel().title(panel_title("details", theme::MAUVE));
    let detail = if let Some(project) = app.cursor_project() {
        Paragraph::new(detail_lines(app, project, now_time))
            .wrap(Wrap { trim: false })
            .block(detail_block())
    } else {
        Paragraph::new(Line::from(Span::styled(
            "select a project to see details",
            Style::default().fg(theme::OVERLAY1),
        )))
        .block(detail_block())
    };
    frame.render_widget(detail, detail_area);

    let status_line = if let Some((message, is_error)) = &app.status {
        Line::from(Span::styled(
            message.clone(),
            Style::default()
                .fg(if *is_error { theme::RED } else { theme::GREEN })
                .add_modifier(Modifier::BOLD),
        ))
    } else if app.search_mode {
        Line::from(vec![
            Span::styled(
                "search ",
                Style::default()
                    .fg(theme::TEAL)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("{}▌", app.search), Style::default().fg(theme::TEXT)),
        ])
    } else {
        Line::from(Span::styled(
            "● selected   ○ ready   × blocked   ? no git (x = override)",
            Style::default().fg(theme::OVERLAY0),
        ))
    };
    let keys = key_hint_line(&[
        ("space", "mark"),
        ("S", "ready"),
        ("/", "search"),
        ("f", "filter"),
        ("o", "sort"),
        ("O", "reverse"),
        ("Enter", "review"),
        ("?", "docs"),
        ("q", "quit"),
    ]);
    frame.render_widget(Paragraph::new(vec![status_line, keys]), chunks[2]);
}

fn project_row(
    app: &App,
    project: &Project,
    now_time: SystemTime,
    max_size: u64,
    wide: bool,
) -> Row<'static> {
    let selected = app.selected.contains(&project.path);
    let marker = if selected {
        "●"
    } else if project.git.is_no_git() {
        "?"
    } else if project.git.can_select() {
        "○"
    } else {
        "×"
    };
    let marker_style = if selected {
        Style::default()
            .fg(theme::GREEN)
            .add_modifier(Modifier::BOLD)
    } else if project.git.is_no_git() {
        Style::default().fg(theme::MAUVE)
    } else if project.git.is_blocked() {
        Style::default().fg(theme::OVERLAY0)
    } else {
        Style::default().fg(theme::OVERLAY2)
    };
    let name_color = if project.git.is_blocked() {
        theme::OVERLAY1
    } else if project.git.is_no_git() {
        theme::SUBTEXT0
    } else {
        theme::TEXT
    };
    let name_style = if selected {
        Style::default()
            .fg(theme::GREEN)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(name_color)
    };

    let mut size_spans = vec![Span::styled(
        format!("{:>9}", util::format_bytes(project.size_bytes)),
        Style::default().fg(theme::TEXT),
    )];
    if wide {
        let bar_width = 7usize;
        let filled = if max_size > 0 && project.size_bytes > 0 {
            ((project.size_bytes as f64 / max_size as f64) * bar_width as f64)
                .round()
                .max(1.0) as usize
        } else {
            0
        }
        .min(bar_width);
        size_spans.push(Span::raw(" "));
        size_spans.push(Span::styled(
            "█".repeat(filled),
            Style::default().fg(theme::LAVENDER),
        ));
        size_spans.push(Span::styled(
            "░".repeat(bar_width - filled),
            Style::default().fg(theme::SURFACE2),
        ));
    }

    Row::new(vec![
        Cell::from(Span::styled(marker, marker_style)),
        Cell::from(Span::styled(project.name.clone(), name_style)),
        Cell::from(Line::from(size_spans).alignment(Alignment::Right)),
        Cell::from(Span::styled(
            util::format_age(project.modified, now_time),
            Style::default().fg(age_color(project.modified, now_time)),
        )),
        Cell::from(state_pill(&project.git)),
    ])
    .style(Style::default().bg(theme::BASE).fg(theme::TEXT))
}

fn detail_lines(app: &App, project: &Project, now_time: SystemTime) -> Vec<Line<'static>> {
    let action = match &project.git {
        GitState::Synced { .. } => ("trash", theme::GREEN),
        GitState::Ahead { .. } => ("push + verify + trash", theme::BLUE),
        GitState::NoGit if app.overrides.contains(&project.path) => {
            ("trash (no-git override)", theme::RED)
        }
        GitState::NoGit => ("blocked — x to override", theme::MAUVE),
        _ => ("blocked", theme::YELLOW),
    };
    let mut lines = vec![
        Line::from(Span::styled(
            project.path.display().to_string(),
            Style::default()
                .fg(theme::TEXT)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(vec![
            Span::styled(
                util::format_bytes(project.size_bytes),
                Style::default().fg(theme::TEXT),
            ),
            meta_sep(),
            Span::styled(
                format!("{} files", project.file_count),
                Style::default().fg(theme::SUBTEXT0),
            ),
            meta_sep(),
            Span::styled(
                format!(
                    "updated {}",
                    util::format_age_phrase(project.modified, now_time)
                ),
                Style::default().fg(age_color(project.modified, now_time)),
            ),
        ]),
        Line::from(vec![
            state_pill(&project.git),
            Span::raw(" "),
            Span::styled(
                action.0,
                Style::default().fg(action.1).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(Span::styled(
            project.git.reason(),
            Style::default().fg(theme::SUBTEXT0),
        )),
    ];
    if let GitState::Ahead { commits, .. } = &project.git {
        if !commits.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                "commits ahead:",
                Style::default()
                    .fg(theme::OVERLAY1)
                    .add_modifier(Modifier::BOLD),
            )));
            for commit in commits.iter().take(4) {
                lines.push(Line::from(Span::styled(
                    format!("  {commit}"),
                    Style::default().fg(theme::SUBTEXT0),
                )));
            }
            if commits.len() > 4 {
                lines.push(Line::from(Span::styled(
                    "  …",
                    Style::default().fg(theme::OVERLAY0),
                )));
            }
        }
    }
    lines
}

fn review_lines(app: &App) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    for (index, item) in app.plan.iter().enumerate() {
        let project = &item.project;
        lines.push(Line::from(vec![
            Span::styled(
                format!("[{}] ", index + 1),
                Style::default().fg(theme::OVERLAY1),
            ),
            action_pill(item.action),
            Span::raw("  "),
            Span::styled(
                project.name.clone(),
                Style::default()
                    .fg(theme::TEXT)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("  {}", util::format_bytes(project.size_bytes)),
                Style::default().fg(theme::SUBTEXT0),
            ),
        ]));
        match &project.git {
            GitState::Ahead {
                branch,
                remote,
                ahead,
                commits,
            } => {
                lines.push(Line::from(Span::styled(
                    format!(
                        "    push {branch} → {remote} ({ahead} commit(s) ahead), verify remote SHA and move to trash"
                    ),
                    Style::default().fg(theme::SUBTEXT0),
                )));
                for commit in commits.iter().take(5) {
                    lines.push(Line::from(Span::styled(
                        format!("      {commit}"),
                        Style::default().fg(theme::OVERLAY0),
                    )));
                }
                if commits.len() > 5 {
                    lines.push(Line::from(Span::styled(
                        "      …",
                        Style::default().fg(theme::OVERLAY0),
                    )));
                }
            }
            GitState::Synced { .. } => {
                lines.push(Line::from(Span::styled(
                    format!("    move to trash: {}", project.path.display()),
                    Style::default().fg(theme::SUBTEXT0),
                )));
            }
            GitState::NoGit => {
                lines.push(Line::from(Span::styled(
                    format!(
                        "    ⚠ NO GIT (explicit override) — content will be lost: {}",
                        project.path.display()
                    ),
                    Style::default().fg(theme::RED).add_modifier(Modifier::BOLD),
                )));
            }
            _ => {}
        }
        lines.push(Line::from(""));
    }
    if lines.is_empty() {
        lines.push(Line::from("nothing planned"));
    }
    lines
}

fn plan_counts(app: &App) -> (usize, usize, usize) {
    let mut pushes = 0;
    let mut trashes = 0;
    let mut overrides = 0;
    for item in &app.plan {
        match item.action {
            PlannedAction::PushAndTrash => pushes += 1,
            PlannedAction::Trash => trashes += 1,
            PlannedAction::OverrideTrash => overrides += 1,
        }
    }
    (pushes, trashes, overrides)
}

fn review_summary(
    app: &App,
    pushes: usize,
    trashes: usize,
    overrides: usize,
    plan_bytes: u64,
) -> Vec<Span<'static>> {
    let mut spans: Vec<Span> = Vec::new();
    spans.extend(meta_stat(
        "projects",
        app.plan.len().to_string(),
        theme::TEXT,
    ));
    spans.push(meta_sep());
    spans.extend(meta_stat(
        "size",
        util::format_bytes(plan_bytes),
        theme::SUBTEXT1,
    ));
    spans.push(meta_sep());
    spans.extend(meta_stat("push + trash", pushes.to_string(), theme::BLUE));
    spans.push(meta_sep());
    spans.extend(meta_stat("trash", trashes.to_string(), theme::GREEN));
    spans.push(meta_sep());
    spans.extend(meta_stat(
        "override (no git)",
        overrides.to_string(),
        if overrides > 0 {
            theme::RED
        } else {
            theme::OVERLAY2
        },
    ));
    spans.push(meta_sep());
    spans.extend(meta_stat(
        "pending",
        app.pending_snapshot.len().to_string(),
        if app.pending_snapshot.is_empty() {
            theme::SUBTEXT0
        } else {
            theme::YELLOW
        },
    ));
    spans
}

fn draw_review(frame: &mut Frame, app: &App) {
    let chunks = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(5),
        Constraint::Length(2),
    ])
    .split(frame.area());

    let (pushes, trashes, overrides) = plan_counts(app);
    let plan_bytes: u64 = app.plan.iter().map(|item| item.project.size_bytes).sum();
    let header = vec![
        Line::from(vec![
            Span::styled(
                "Review plan",
                Style::default()
                    .fg(theme::TEXT)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            solid_pill("DRY-RUN", theme::YELLOW),
        ]),
        Line::from(review_summary(app, pushes, trashes, overrides, plan_bytes)),
    ];
    frame.render_widget(Paragraph::new(header), chunks[0]);

    let lines = review_lines(app);
    let max_scroll = lines.len().saturating_sub(1);
    let scroll = app.review_offset.min(max_scroll) as u16;
    let body = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .scroll((scroll, 0))
        .block(theme::panel().title(panel_title("plan", theme::MAUVE)));
    frame.render_widget(body, chunks[1]);

    let status_line = if let Some((message, is_error)) = &app.status {
        Line::from(Span::styled(
            message.clone(),
            Style::default().fg(if *is_error { theme::RED } else { theme::GREEN }),
        ))
    } else {
        Line::from(Span::styled(
            "nothing runs before confirmation",
            Style::default().fg(theme::OVERLAY0),
        ))
    };
    let keys = key_hint_line(&[("j/k", "scroll"), ("Enter", "confirm"), ("Esc", "back")]);
    frame.render_widget(Paragraph::new(vec![status_line, keys]), chunks[2]);
}

fn draw_confirm(frame: &mut Frame, app: &App) {
    let modal = centered_rect(78, 80, frame.area());
    frame.render_widget(Clear, modal);
    let inner_height = modal.height.saturating_sub(2) as usize;
    let (pushes, trashes, overrides) = plan_counts(app);
    let plan_bytes: u64 = app.plan.iter().map(|item| item.project.size_bytes).sum();

    let mut lines: Vec<Line<'static>> = Vec::new();
    lines.push(Line::from(Span::styled(
        "Actions that will run:",
        Style::default()
            .fg(theme::TEXT)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(vec![
        chip(
            format!("{} projects", app.plan.len()),
            theme::SURFACE0,
            theme::SUBTEXT1,
        ),
        Span::raw(" "),
        chip(
            util::format_bytes(plan_bytes),
            theme::SURFACE0,
            theme::SUBTEXT1,
        ),
        Span::raw(" "),
        chip(
            format!("push + trash: {pushes}"),
            theme::SURFACE1,
            theme::BLUE,
        ),
        Span::raw(" "),
        chip(format!("trash: {trashes}"), theme::SURFACE1, theme::GREEN),
    ]));
    if overrides > 0 {
        lines.push(Line::from(chip(
            format!(
                "WARNING: {overrides} project(s) WITHOUT GIT will be deleted — unversioned content will be lost"
            ),
            theme::RED,
            theme::CRUST,
        )));
    }
    lines.push(Line::from(""));

    let reserve = 7 + usize::from(overrides > 0);
    let max_items = inner_height.saturating_sub(reserve).clamp(1, 8);
    for (index, item) in app.plan.iter().take(max_items).enumerate() {
        lines.push(Line::from(vec![
            Span::styled(
                format!("[{}] ", index + 1),
                Style::default().fg(theme::OVERLAY1),
            ),
            action_pill(item.action),
            Span::raw("  "),
            Span::styled(
                item.project.name.clone(),
                Style::default()
                    .fg(theme::TEXT)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("  — {}", util::format_bytes(item.project.size_bytes)),
                Style::default().fg(theme::SUBTEXT0),
            ),
        ]));
    }
    if app.plan.len() > max_items {
        lines.push(Line::from(Span::styled(
            format!("… and {} more project(s)", app.plan.len() - max_items),
            Style::default().fg(theme::OVERLAY1),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Type DELETE (uppercase) and press Enter to confirm:",
        Style::default()
            .fg(theme::TEXT)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(vec![
        Span::styled(
            "› ",
            Style::default()
                .fg(theme::MAUVE)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            app.confirm_input.clone(),
            Style::default()
                .fg(theme::TEAL)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("▌", Style::default().fg(theme::MAUVE)),
    ]));
    if let Some((message, is_error)) = &app.status {
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default()
                .fg(if *is_error { theme::RED } else { theme::GREEN })
                .add_modifier(Modifier::BOLD),
        )));
    }
    lines.push(key_hint_line(&[
        ("Enter", "confirm"),
        ("Backspace", "erase"),
        ("Esc", "back"),
    ]));

    let paragraph = Paragraph::new(lines).wrap(Wrap { trim: false }).block(
        theme::panel()
            .border_style(Style::default().fg(theme::MAUVE))
            .title(panel_title("confirm", theme::MAUVE)),
    );
    frame.render_widget(paragraph, modal);
}

fn draw_executing(frame: &mut Frame, app: &App) {
    let chunks = Layout::vertical([
        Constraint::Length(2),
        Constraint::Length(3),
        Constraint::Min(3),
        Constraint::Length(1),
    ])
    .split(frame.area());

    let spinner = SPINNER[(app.tick as usize / 2) % SPINNER.len()];
    let progress: &ExecProgress = &app.exec_progress;
    let total = app.plan.len().max(1);
    let header = vec![
        Line::from(vec![
            Span::styled(
                spinner.to_string(),
                Style::default()
                    .fg(theme::MAUVE)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "  Executing",
                Style::default()
                    .fg(theme::TEXT)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            Span::styled(
                if progress.current_label.is_empty() {
                    "—".to_string()
                } else {
                    progress.current_label.clone()
                },
                Style::default().fg(theme::SUBTEXT0),
            ),
        ]),
        Line::from(vec![
            chip(
                format!("{}/{} done", progress.done_count, progress.total.max(total)),
                theme::SURFACE0,
                theme::SUBTEXT1,
            ),
            Span::raw(" "),
            chip("do not close the terminal", theme::SURFACE1, theme::YELLOW),
        ]),
    ];
    frame.render_widget(Paragraph::new(header), chunks[0]);

    let ratio = (progress.done_count as f64 / total as f64).clamp(0.0, 1.0);
    let gauge = Gauge::default()
        .block(theme::panel().title(panel_title("progress", theme::MAUVE)))
        .gauge_style(
            Style::default()
                .fg(theme::MAUVE)
                .bg(theme::SURFACE1)
                .add_modifier(Modifier::BOLD),
        )
        .ratio(ratio)
        .label(format!(
            "{}/{}",
            progress.done_count,
            progress.total.max(total)
        ));
    frame.render_widget(gauge, chunks[1]);

    let start = progress.log.len().saturating_sub(12);
    let log_lines: Vec<Line> = progress.log[start..]
        .iter()
        .map(|line| {
            let style = if line.contains('✓') {
                Style::default().fg(theme::GREEN)
            } else if line.contains('✗') {
                Style::default().fg(theme::RED)
            } else {
                Style::default().fg(theme::SUBTEXT0)
            };
            Line::from(Span::styled(line.clone(), style))
        })
        .collect();
    let log = Paragraph::new(log_lines)
        .wrap(Wrap { trim: false })
        .block(theme::panel().title(panel_title("log", theme::MAUVE)));
    frame.render_widget(log, chunks[2]);

    let footer = Line::from(Span::styled(
        "please wait — push and verification can take a while",
        Style::default().fg(theme::OVERLAY0),
    ));
    frame.render_widget(Paragraph::new(footer), chunks[3]);
}

fn results_lines(app: &App) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    for outcome in &app.outcomes {
        let (mark, style) = if outcome.success() {
            ("✓", Style::default().fg(theme::GREEN))
        } else {
            ("✗", Style::default().fg(theme::RED))
        };
        lines.push(Line::from(vec![
            Span::styled(format!("{mark} "), style.add_modifier(Modifier::BOLD)),
            action_pill(outcome.action),
            Span::raw("  "),
            Span::styled(
                outcome.project_name.clone(),
                Style::default()
                    .fg(theme::TEXT)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            Span::styled(
                outcome.message.clone(),
                Style::default().fg(theme::SUBTEXT0),
            ),
        ]));
        lines.push(Line::from(Span::styled(
            format!("  path: {}", outcome.path.display()),
            Style::default().fg(theme::OVERLAY0),
        )));
        lines.push(Line::from(""));
    }

    lines.push(Line::from(Span::styled(
        "Reports",
        Style::default()
            .fg(theme::TEXT)
            .add_modifier(Modifier::BOLD),
    )));
    if let Some(paths) = &app.report_paths {
        if let Some(exec) = &paths.exec {
            lines.push(Line::from(vec![
                chip("execution", theme::SURFACE1, theme::LAVENDER),
                Span::raw(" "),
                Span::styled(
                    exec.display().to_string(),
                    Style::default().fg(theme::SUBTEXT0),
                ),
            ]));
        }
        if let Some(pending) = &paths.pending {
            lines.push(Line::from(vec![
                chip("pending", theme::YELLOW, theme::CRUST),
                Span::raw(" "),
                Span::styled(
                    pending.display().to_string(),
                    Style::default().fg(theme::YELLOW),
                ),
            ]));
        } else {
            lines.push(Line::from(solid_pill(
                "pending: none — nothing blocked or failed",
                theme::GREEN,
            )));
        }
        for error in &paths.errors {
            lines.push(Line::from(Span::styled(
                format!("error: {error}"),
                Style::default().fg(theme::RED),
            )));
        }
    } else {
        lines.push(Line::from(Span::styled(
            "(reports unavailable)",
            Style::default().fg(theme::OVERLAY1),
        )));
    }
    lines
}

fn draw_results(frame: &mut Frame, app: &App) {
    let chunks = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(5),
        Constraint::Length(1),
    ])
    .split(frame.area());

    let ok_count = app
        .outcomes
        .iter()
        .filter(|outcome| outcome.success())
        .count();
    let fail_count = app.outcomes.len() - ok_count;
    let header = vec![
        Line::from(Span::styled(
            "Results",
            Style::default()
                .fg(theme::TEXT)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(vec![
            chip(format!("{ok_count} OK"), theme::GREEN, theme::CRUST),
            Span::raw(" "),
            if fail_count > 0 {
                chip(format!("{fail_count} failure(s)"), theme::RED, theme::CRUST)
            } else {
                chip("0 failures", theme::SURFACE0, theme::OVERLAY2)
            },
            Span::raw(" "),
            chip(
                format!("freed {}", util::format_bytes(app.exec_total_freed)),
                theme::TEAL,
                theme::CRUST,
            ),
        ]),
    ];
    frame.render_widget(Paragraph::new(header), chunks[0]);

    let lines = results_lines(app);
    let max_scroll = lines.len().saturating_sub(1);
    let scroll = app.results_offset.min(max_scroll) as u16;
    let body = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .scroll((scroll, 0))
        .block(theme::panel().title(panel_title("results", theme::MAUVE)));
    frame.render_widget(body, chunks[1]);

    let footer = key_hint_line(&[("j/k", "scroll"), ("r", "rescan"), ("q", "quit")]);
    frame.render_widget(Paragraph::new(footer), chunks[2]);
}

fn draw_error(frame: &mut Frame, message: &str) {
    let lines = vec![
        Line::from(chip("SCAN ERROR", theme::RED, theme::CRUST)),
        Line::from(""),
        Line::from(Span::styled(
            message.to_string(),
            Style::default().fg(theme::TEXT),
        )),
        Line::from(""),
        key_hint_line(&[("r", "try again"), ("q", "quit")]),
    ];
    let paragraph = Paragraph::new(lines)
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true })
        .block(
            theme::panel()
                .border_style(Style::default().fg(theme::RED))
                .title(panel_title("faxina", theme::RED)),
        );
    let rect = centered_rect(64, 32, frame.area());
    frame.render_widget(paragraph, rect);
}
