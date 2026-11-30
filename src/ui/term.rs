//! Terminal setup, teardown and frame output.

use super::theme::Theme;
use crate::config::Caret;
use ratatui::Frame;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::{cursor, event, execute, queue, terminal};
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};

static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Ends a synchronized update, and so a frame.
const FRAME_END: &[u8] = b"\x1b[?2026l";

/// Collects a whole frame and hands it to the terminal in one write.
pub struct FrameWriter<W: Write> {
    buf: Vec<u8>,
    out: W,
}

impl<W: Write> FrameWriter<W> {
    pub fn new(out: W) -> Self {
        Self { buf: Vec::with_capacity(64 * 1024), out }
    }
}

impl<W: Write> Write for FrameWriter<W> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(b);
        Ok(b.len())
    }

    /// Backends flush several times per frame; only a finished frame is written.
    fn flush(&mut self) -> io::Result<()> {
        if !self.buf.ends_with(FRAME_END) {
            return Ok(());
        }
        let r = self.out.write_all(&self.buf).and_then(|()| self.out.flush());
        self.buf.clear();
        r
    }
}

pub type Backend<W> = CrosstermBackend<FrameWriter<W>>;
pub type Terminal<W> = ratatui::Terminal<Backend<W>>;

/// Draw one frame inside a synchronized update.
pub fn draw<W: Write>(t: &mut Terminal<W>, f: impl FnOnce(&mut Frame)) -> io::Result<()> {
    queue!(t.backend_mut(), terminal::BeginSynchronizedUpdate)?;
    let drawn = t.draw(f).map(|_| ());
    queue!(t.backend_mut(), terminal::EndSynchronizedUpdate)?;
    Write::flush(t.backend_mut())?;
    drawn
}

/// Cursor shape, cursor color and window background.
pub fn apply<W: Write>(t: &mut Terminal<W>, theme: &Theme, caret: Caret) -> io::Result<()> {
    let w = t.backend_mut();
    match caret {
        Caret::Bar => queue!(w, cursor::SetCursorStyle::SteadyBar)?,
        Caret::Block => queue!(w, cursor::SetCursorStyle::SteadyBlock)?,
        Caret::Underline => queue!(w, cursor::SetCursorStyle::SteadyUnderScore)?,
        Caret::Off => {}
    }
    match &theme.cursor_hex {
        Some(h) => write!(w, "\x1b]12;{h}\x1b\\")?,
        None => write!(w, "\x1b]112\x1b\\")?,
    }
    match &theme.bg_hex {
        Some(h) => write!(w, "\x1b]11;{h}\x1b\\")?,
        None => write!(w, "\x1b]111\x1b\\")?,
    }
    Ok(())
}

/// Puts the terminal back when dropped.
pub struct Guard;

impl Guard {
    pub fn enter() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        ACTIVE.store(true, Ordering::SeqCst);
        let guard = Self;
        execute!(
            io::stdout(),
            terminal::EnterAlternateScreen,
            event::EnableBracketedPaste,
            cursor::Hide,
        )?;
        // The Windows console already tells keys apart.
        #[cfg(not(windows))]
        execute!(
            io::stdout(),
            event::PushKeyboardEnhancementFlags(
                event::KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
            ),
        )?;
        Ok(guard)
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        restore();
    }
}

/// Safe to call more than once, and from a panic hook.
pub fn restore() {
    if !ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    let mut out = io::stdout();
    let _ = write!(out, "\x1b]112\x1b\\\x1b]111\x1b\\");
    #[cfg(not(windows))]
    let _ = execute!(out, event::PopKeyboardEnhancementFlags);
    let _ = execute!(
        out,
        terminal::EndSynchronizedUpdate,
        event::DisableBracketedPaste,
        cursor::SetCursorStyle::DefaultUserShape,
        terminal::LeaveAlternateScreen,
        cursor::Show,
    );
    let _ = terminal::disable_raw_mode();
}

/// Restore before the panic message prints, so it is readable.
pub fn install_panic_hook() {
    let next = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore();
        next(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Count<'a>(&'a mut Vec<usize>);
    impl Write for Count<'_> {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.0.push(b.len());
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn one_write_per_frame() {
        let mut writes = Vec::new();
        {
            let area = ratatui::layout::Rect::new(0, 0, 200, 60);
            let mut t = Terminal::with_options(
                CrosstermBackend::new(FrameWriter::new(Count(&mut writes))),
                ratatui::TerminalOptions { viewport: ratatui::Viewport::Fixed(area) },
            )
            .unwrap();
            for ch in ["a", "b", "c"] {
                draw(&mut t, |f| {
                    f.render_widget(ratatui::widgets::Paragraph::new(ch.repeat(9000)), area);
                    f.set_cursor_position((1, 1));
                })
                .unwrap();
            }
        }
        assert_eq!(writes.len(), 3);
    }
}
