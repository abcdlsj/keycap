//! keycap — photorealistic 3D CNC mechanical keyboard tester in the terminal.
//!
//! Automatically uses true pixel-level 3D PBR rendering inside terminals that
//! support the Kitty Graphics Protocol (Ghostty, Kitty, WezTerm) or iTerm2
//! inline images, with a sculpted Unicode 3D half-block fallback everywhere
//! else. Combines physical press/rebound travel, NKRO, switch chatter
//! diagnostics, procedural CoreAudio switch sound, raw byte inspection, and
//! optional macOS IOHIDManager capture.

mod app;
mod audio;
mod font;
mod graphics;
mod hid;
mod input;
mod layout;
mod raster;
mod render;
mod theme;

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
use ratatui::layout::Rect;

use crate::app::{App, DEFAULT_CHATTER_MS, RenderPref};
use crate::audio::SoundProfile;
use crate::graphics::GraphicsPresenter;
use crate::input::InputEvent;
use crate::raster::KeyboardCanvas;

const USAGE: &str = "\
keycap — photorealistic 3D mechanical keyboard tester for the terminal

usage: keycap [options]

options:
  -l, --layout <name>     75 (default), 60, mac, tkl
  -t, --theme <name>      9009 (default), dolch, hhkb, olive
  -s, --sound <profile>   thock (default), clicky, off
  -r, --render <mode>     auto (default), pixel, unicode
      --chatter-ms <ms>   double-click bounce threshold in ms (default: 45)
      --hid               enable direct macOS IOHIDManager hardware capture
  -h, --help              show this help

controls:
  ctrl+l   cycle layout        ctrl+t   cycle theme
  ctrl+s   cycle sound         ctrl+g   toggle pixel / unicode mode
  ctrl+r   reset coverage      ctrl+q / ctrl+c   quit
  mouse    click top pills or directly press/hold any keycap
";

/// Restores terminal state and clears graphics placements no matter how `main` exits.
struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let mut out = io::stdout();
        let _ = out.write_all(b"\x1b_Ga=d,d=A,q=2\x1b\\\x1b[?1006l\x1b[?1000l");
        let _ = execute!(out, PopKeyboardEnhancementFlags, LeaveAlternateScreen, Show);
        let _ = out.flush();
        let _ = disable_raw_mode();
    }
}

fn main() -> io::Result<()> {
    let mut layout_name = "75".to_string();
    let mut theme_name = "9009".to_string();
    let mut sound_name = "thock".to_string();
    let mut render_name = "auto".to_string();
    let mut chatter_ms = DEFAULT_CHATTER_MS;
    let mut use_hid = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--layout" | "-l" => layout_name = next_val(&mut args, "--layout"),
            "--theme" | "-t" => theme_name = next_val(&mut args, "--theme"),
            "--sound" | "-s" => sound_name = next_val(&mut args, "--sound"),
            "--render" | "-r" => render_name = next_val(&mut args, "--render"),
            "--chatter-ms" => {
                let raw = next_val(&mut args, "--chatter-ms");
                chatter_ms = raw.parse().unwrap_or_else(|_| {
                    eprintln!("invalid --chatter-ms value: {raw}");
                    std::process::exit(2);
                });
            }
            "--hid" => use_hid = true,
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
    let theme = theme::by_name(&theme_name).unwrap_or_else(|| {
        eprintln!("unknown theme: {theme_name}\n\n{USAGE}");
        std::process::exit(2);
    });
    let sound = SoundProfile::by_name(&sound_name).unwrap_or_else(|| {
        eprintln!("unknown sound profile: {sound_name}\n\n{USAGE}");
        std::process::exit(2);
    });
    let render_pref = RenderPref::by_name(&render_name).unwrap_or_else(|| {
        eprintln!("unknown render mode: {render_name}\n\n{USAGE}");
        std::process::exit(2);
    });

    let detected_proto = graphics::detect_from_env();

    enable_raw_mode()?;
    let _guard = TerminalGuard;

    let mut out = io::stdout();
    let _ = execute!(out, EnterAlternateScreen, Hide);
    let _ = out.write_all(b"\x1b[2J\x1b[H");
    let _ = out.flush();

    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;

    let (tx, rx) = mpsc::channel();
    input::spawn(tx.clone());
    if use_hid {
        hid::spawn(tx);
    }

    // Enable button-only SGR mouse reporting, full Kitty keyboard protocol, and
    // probe Kitty graphics + keyboard capabilities after Terminal::new finishes.
    let enhancement = KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
        | KeyboardEnhancementFlags::REPORT_EVENT_TYPES
        | KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS
        | KeyboardEnhancementFlags::REPORT_ALL_KEYS_AS_ESCAPE_CODES;
    let _ = execute!(out, PushKeyboardEnhancementFlags(enhancement));
    let _ =
        out.write_all(b"\x1b[?1000h\x1b[?1006h\x1b[?u\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\");
    let _ = out.flush();

    let mut app = App::with_graphics(
        layout,
        theme,
        sound,
        chatter_ms,
        render_pref,
        detected_proto,
    );
    run(&mut terminal, &mut app, rx)
}

fn next_val(args: &mut impl Iterator<Item = String>, flag: &str) -> String {
    args.next().unwrap_or_else(|| {
        eprintln!("{flag} requires a value");
        std::process::exit(2);
    })
}

fn run(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
    rx: mpsc::Receiver<InputEvent>,
) -> io::Result<()> {
    let mut last_size = size()?;
    let mut last_draw = Instant::now() - Duration::from_millis(20);
    let frame_step = Duration::from_millis(16);
    let mut presenter = GraphicsPresenter::new();
    let mut stdout = io::stdout();

    loop {
        let mut had_event = false;
        while let Ok(ev) = rx.try_recv() {
            app.handle(ev);
            had_event = true;
            if app.quit {
                return Ok(());
            }
        }

        if !had_event {
            match rx.recv_timeout(frame_step) {
                Ok(ev) => {
                    app.handle(ev);
                    had_event = true;
                    if app.quit {
                        return Ok(());
                    }
                    while let Ok(more) = rx.try_recv() {
                        app.handle(more);
                        if app.quit {
                            return Ok(());
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
        }

        let now = Instant::now();
        let was_animating = app.is_animating();
        app.tick(now);
        let still_animating = app.is_animating();

        let cur_size = size()?;
        let resized = cur_size != last_size;
        if resized {
            last_size = cur_size;
            terminal.autoresize()?;
            app.force_pixel_redraw = true;
        }

        if app.needs_graphics_clear {
            presenter.clear_all(app.graphics_proto, &mut stdout)?;
            app.needs_graphics_clear = false;
            // Use `resize` instead of `clear` so ratatui resets its back buffer
            // without querying cursor position (which would race our /dev/tty reader).
            terminal.resize(Rect::new(0, 0, cur_size.0, cur_size.1))?;
        }

        let should_draw = had_event
            || resized
            || app.force_pixel_redraw
            || ((was_animating || still_animating) && now.duration_since(last_draw) >= frame_step);

        if should_draw {
            last_draw = now;
            terminal.draw(|f| render::draw(f, app))?;

            if app.use_pixel
                && let Some(vp) = app.pixel_viewport
                && vp.width > 0
                && vp.height > 0
            {
                let need_rebuild = match app.pixel_canvas.as_ref() {
                    Some(c) => !c.matches(vp.width, vp.height, app.layout.id, app.theme.id),
                    None => true,
                };
                if need_rebuild {
                    let (cw, ch) = graphics::cell_pixel_size();
                    presenter.clear_all(app.graphics_proto, &mut stdout)?;
                    app.pixel_canvas = Some(KeyboardCanvas::new(
                        vp.width,
                        vp.height,
                        cw,
                        ch,
                        &app.layout,
                        app.theme,
                    ));
                    app.force_pixel_redraw = true;
                }

                let force = app.force_pixel_redraw;
                app.force_pixel_redraw = false;

                // Temporarily take canvas to satisfy borrow checker while reading `app`.
                if let Some(mut canvas) = app.pixel_canvas.take() {
                    let dirty = canvas.sync(app, force);
                    if !dirty.is_empty() {
                        presenter.present(app.graphics_proto, &canvas, vp, &dirty, &mut stdout)?;
                    }
                    app.pixel_canvas = Some(canvas);
                }
            }
        }
    }
}
