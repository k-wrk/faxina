use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Block, BorderType, Borders, Padding};

use crate::model::GitState;

pub const BASE: Color = Color::Rgb(0x1e, 0x1e, 0x2e);
pub const MANTLE: Color = Color::Rgb(0x18, 0x18, 0x25);
pub const CRUST: Color = Color::Rgb(0x11, 0x11, 0x1b);
pub const SURFACE0: Color = Color::Rgb(0x31, 0x32, 0x44);
pub const SURFACE1: Color = Color::Rgb(0x45, 0x47, 0x5a);
pub const SURFACE2: Color = Color::Rgb(0x58, 0x5b, 0x70);
pub const OVERLAY0: Color = Color::Rgb(0x6c, 0x70, 0x86);
pub const OVERLAY1: Color = Color::Rgb(0x7f, 0x84, 0x9c);
pub const OVERLAY2: Color = Color::Rgb(0x93, 0x99, 0xb2);
pub const SUBTEXT0: Color = Color::Rgb(0xa6, 0xad, 0xc8);
pub const SUBTEXT1: Color = Color::Rgb(0xba, 0xc2, 0xde);
pub const TEXT: Color = Color::Rgb(0xcd, 0xd6, 0xf4);
pub const MAUVE: Color = Color::Rgb(0xcb, 0xa6, 0xf7);
pub const PINK: Color = Color::Rgb(0xf5, 0xc2, 0xe7);
pub const RED: Color = Color::Rgb(0xf3, 0x8b, 0xa8);
pub const PEACH: Color = Color::Rgb(0xfa, 0xb3, 0x87);
pub const YELLOW: Color = Color::Rgb(0xf9, 0xe2, 0xaf);
pub const GREEN: Color = Color::Rgb(0xa6, 0xe3, 0xa1);
pub const TEAL: Color = Color::Rgb(0x94, 0xe2, 0xd5);
pub const SKY: Color = Color::Rgb(0x89, 0xdc, 0xeb);
pub const BLUE: Color = Color::Rgb(0x89, 0xb4, 0xfa);
pub const LAVENDER: Color = Color::Rgb(0xb4, 0xbe, 0xfe);
pub const SAPPHIRE: Color = Color::Rgb(0x74, 0xc7, 0xec);

pub fn base_style() -> Style {
    Style::default().bg(BASE).fg(TEXT)
}

pub fn panel_style() -> Style {
    Style::default().bg(MANTLE).fg(TEXT)
}

pub fn panel() -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(SURFACE0))
        .padding(Padding::horizontal(1))
        .style(panel_style())
}

pub fn keycap_style() -> Style {
    Style::default().bg(SURFACE0).fg(SUBTEXT1)
}

pub fn pill_style(color: Color) -> Style {
    Style::default()
        .bg(color)
        .fg(CRUST)
        .add_modifier(Modifier::BOLD)
}

pub fn state_color(state: &GitState) -> Color {
    match state {
        GitState::Synced { .. } => GREEN,
        GitState::Ahead { .. } => BLUE,
        GitState::NoGit => MAUVE,
        GitState::Dirty { .. } => RED,
        GitState::Error { .. } => RED,
        _ => YELLOW,
    }
}

pub fn state_style(state: &GitState) -> Style {
    Style::default().fg(state_color(state))
}
