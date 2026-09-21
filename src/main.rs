//! keycap — a terminal keyboard tester with a rendered keycap layout.
//!
//! Reads raw bytes from the controlling terminal so it can show exactly what the
//! keyboard sent, not just what a parser decided it meant.

mod app;
mod input;
mod layout;
mod render;

use std::io::{self, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use crossterm::cursor::{Hide, Show};
use crossterm::event::{
    KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode, size,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use crate::app::App;
use crate::input::Event;

const USAGE: &str = "\
keycap — terminal keyboard tester

usage: keycap [--layout <name>] [--help]

layouts:
  60   60% (default)
  tkl  tenkeyless, 87 keys
";

/// Restores the terminal no matter how we leave `run`.
struct Guard;

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let mut out = io::stdout();
        let _ = execute!(out, LeaveAlternateScreen, Show);
        let _ = out.flush();
    }
}

fn main() -> io::Result<()> {
    let mut layout_name = "60".to_string();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--layout" | "-l" => match args.next() {
                Some(v) => layout_name = v,
                None => {
                    eprintln!("--layout needs a value");
                    std::process::exit(2);
                }
            },
            "--help" | "-h" => {
                print!("{USAGE}");
                return Ok(());
            }
            other => {
                eprintln!("unknown argument: {other}\n\n{USAGE}");
                std::process::exit(2);
            }
        }
    }

    let layout = layout::by_name(&layout_name).unwrap_or_else(|| {
        eprintln!("unknown layout: {layout_name}\n\n{USAGE}");
        std::process::exit(2);
    });

    enable_raw_mode()?;
    let _guard = Guard;

    let mut out = io::stdout();
    // Ask the terminal to disambiguate the sequences that are otherwise identical
    // (Ctrl+I vs Tab, plain Escape vs the start of a sequence).
    let _ = execute!(
        out,
        EnterAlternateScreen,
        Hide,
        PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
    );

    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let (tx, rx) = mpsc::channel();
    input::spawn(tx);

    let mut app = App::new(layout);
    let result = run(&mut terminal, &mut app, rx);

    let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
    result
}

fn run(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
    rx: mpsc::Receiver<Event>,
) -> io::Result<()> {
    let mut last_size = size()?;
    let mut last_draw = Instant::now();
    loop {
        // Drain everything already queued so a burst of keypresses is handled
        // before we spend a frame drawing.
        let mut got = false;
        while let Ok(ev) = rx.try_recv() {
            app.handle(ev);
            got = true;
            if app.quit {
                return Ok(());
            }
        }

        // Nothing queued: block for the next event, but never longer than a frame
        // so the press flash keeps decaying smoothly while idle.
        if !got {
            match rx.recv_timeout(Duration::from_millis(16)) {
                Ok(ev) => {
                    app.handle(ev);
                    if app.quit {
                        return Ok(());
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
        }

        let now = Instant::now();
        if size()? != last_size {
            last_size = size()?;
            terminal.autoresize()?;
        }

        if now.duration_since(last_draw) >= Duration::from_millis(16) {
            last_draw = now;
            terminal.draw(|f| render::draw(f, app))?;
        }
    }
}
