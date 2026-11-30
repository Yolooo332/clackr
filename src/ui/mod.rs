//! Drawing.

pub mod bench;
pub mod console;
pub mod history;
pub mod picker;
pub mod results;
pub mod settings;
pub mod stage;
pub mod term;
pub mod theme;
pub mod typing;

use ratatui::buffer::Buffer;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::symbols::Marker;
use ratatui::text::Span;
use ratatui::widgets::{Dataset, GraphType};

/// `height` rows of `area`, from row `y` on, as far as it goes.
pub fn rows(area: Rect, y: u16, height: u16) -> Rect {
    Rect { y: area.y.saturating_add(y), height, ..area }.intersection(area)
}

/// Draw one character at a place in `area`, if that is inside it.
fn put(buf: &mut Buffer, area: Rect, (x, y): (u16, u16), c: char, style: Style) {
    if x < area.width
        && y < area.height
        && let Some(cell) = buf.cell_mut((area.x + x, area.y + y))
    {
        cell.set_char(c).set_style(style);
    }
}

/// One line of a chart.
fn curve(data: &[(f64, f64)], style: Style) -> Dataset<'_> {
    let set = Dataset::default().marker(Marker::Braille).graph_type(GraphType::Line);
    set.style(style).data(data)
}

/// A whole number on an axis.
fn tick(v: f64, style: Style) -> Span<'static> {
    Span::styled(format!("{v:.0}"), style)
}

/// Keys that move in a list, and how far.
pub fn moves(code: KeyCode) -> Option<isize> {
    match code {
        KeyCode::Down | KeyCode::Tab => Some(1),
        KeyCode::Up | KeyCode::BackTab => Some(-1),
        KeyCode::PageDown => Some(8),
        KeyCode::PageUp => Some(-8),
        _ => None,
    }
}
