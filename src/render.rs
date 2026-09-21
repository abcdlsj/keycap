//! Drawing: keycaps, header and footer.
//!
//! Everything is written straight into ratatui's cell buffer so a keycap can be
//! positioned to the exact cell. A keycap here is a one-cell outline, not a
//! filled block: the interior is the same colour as the page, so the keyboard
//! reads as a drawing of a keyboard instead of a grid of tiles.
//!
//!   * the outline, the legend and every other mark on screen share one ink, so
//!     the shape carries the design and nothing has to be distinguished by hue;
//!   * a pressed cap fills that interior with the ink and inverts its legend —
//!     the cap does not move, because an outline that shifts a row reads as a
//!     glitch rather than as travel.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use crate::app::{self, App};
use crate::layout::{self, Class, Geom, Layout, Placed};

pub struct Theme {
    /// The page, and therefore the inside of every keycap.
    pub panel: Color,
    /// The one ink: keycap outlines, legends, and the pressed fill.
    pub ink: Color,
    /// A legend drawn on top of the pressed fill.
    pub on_ink: Color,
    /// Chrome that should stay behind the keyboard.
    pub dim: Color,
    pub muted: Color,
    pub warn: Color,
}

pub const DARK: Theme = Theme {
    panel: Color::Rgb(11, 14, 20),
    ink: Color::Rgb(198, 168, 116),
    on_ink: Color::Rgb(11, 14, 20),
    dim: Color::Rgb(120, 110, 88),
    muted: Color::Rgb(78, 78, 72),
    warn: Color::Rgb(198, 96, 96),
};

const HEADER_H: u16 = 1;
const GAP: u16 = 1;

struct Zones {
    header: Rect,
    keyboard: Rect,
    footer: Rect,
}

fn zones(area: Rect, kb_h: u16, footer_h: u16) -> Zones {
    let top = area.y + HEADER_H + GAP;
    // The footer is anchored to the bottom; whatever sits between it and the
    // header belongs to the keyboard, which is centred there — a keyboard that
    // stops short of the bottom edge looks broken unless the slack is split.
    let bottom = area.bottom().saturating_sub(footer_h);
    let avail = bottom.saturating_sub(top);
    let kb_h = kb_h.min(avail);
    let kb_y = top + (avail - kb_h) / 2;
    Zones {
        header: Rect {
            y: area.y,
            height: HEADER_H,
            ..area
        },
        keyboard: Rect {
            y: kb_y,
            height: kb_h,
            ..area
        },
        footer: Rect {
            y: bottom,
            height: footer_h,
            ..area
        },
    }
}

/// Smallest footer worth drawing: the pill row plus one event.
const MIN_FOOTER: u16 = 2;
/// Tallest useful footer: the pill row plus the whole history buffer.
const MAX_FOOTER: u16 = 1 + app::HISTORY_LEN as u16;

/// Rows left for the keyboard once the header, the gaps and the footer are paid.
fn kb_h(area: Rect, footer_h: u16) -> u16 {
    area.height.saturating_sub(HEADER_H + GAP + GAP + footer_h)
}

/// The keyboard is capped at this share of the terminal, so it reads as an
/// object sitting on the page instead of as the page itself. Height is the
/// binding constraint: a 60% is five rows, so a row taken from the height is a
/// row taken from every keycap.
const COMFORT_NUM: u16 = 4;
const COMFORT_DEN: u16 = 5;

/// Reserve the header, then grow the footer into whatever the keyboard does not
/// need. The keyboard gets the largest keycaps that fit inside the comfort
/// budget — never more than the terminal can hold, so a small window still
/// draws a keyboard — because a cap that fits both legends is worth more than
/// extra history rows.
fn fit_zones(area: Rect, layout: &Layout) -> Option<(Geom, u16)> {
    let room = kb_h(area, MIN_FOOTER);
    let best = layout::fit(layout, area.width, room)?;
    let bw = area.width * COMFORT_NUM / COMFORT_DEN;
    let pick = |f: u16| layout::fit(layout, bw, kb_h(area, f) * COMFORT_NUM / COMFORT_DEN);
    let (uw, uh) = pick(MIN_FOOTER).unwrap_or(best);
    let footer_h = (MIN_FOOTER..=MAX_FOOTER.min(area.height / 2))
        .take_while(|&f| pick(f) == Some((uw, uh)))
        .last()
        .unwrap_or(MIN_FOOTER);
    Some((
        Geom {
            uw,
            uh,
            ox: 0,
            oy: 0,
        },
        footer_h,
    ))
}

pub fn draw(f: &mut ratatui::Frame, app: &App) {
    let area = f.area();
    let buf = f.buffer_mut();

    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            put(buf, x, y, " ", DARK.ink, DARK.panel);
        }
    }

    let (geom, footer_h) = match fit_zones(area, &app.layout) {
        Some(v) => v,
        None => {
            too_small(buf, area);
            return;
        }
    };

    let z = zones(area, geom_kb_h(&app.layout, geom), footer_h);
    let ox = area.x + (area.width.saturating_sub(kb_w(&app.layout, geom))) / 2;
    let geom = Geom {
        ox,
        oy: z.keyboard.y,
        ..geom
    };
    let placed = geom.place(&app.layout);

    header(buf, z.header, app);
    keyboard(buf, &placed, app);
    footer(buf, z.footer, app);
}

fn kb_w(layout: &Layout, g: Geom) -> u16 {
    layout::extent(layout, g.uw, g.uh).0
}

fn geom_kb_h(layout: &Layout, g: Geom) -> u16 {
    layout::extent(layout, g.uw, g.uh).1
}

fn too_small(buf: &mut Buffer, area: Rect) {
    let msg = "terminal too small — need at least 30x12";
    let x = area.x + area.width.saturating_sub(msg.width() as u16) / 2;
    let y = area.y + area.height / 2;
    buf.set_string(x, y, msg, Style::new().fg(DARK.warn));
}

// ---------------------------------------------------------------- header

fn header(buf: &mut Buffer, area: Rect, app: &App) {
    let mut left = vec![
        Span::styled(
            "keycap",
            Style::new().fg(DARK.ink).add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ", Style::new()),
        Span::styled(app.layout.name, Style::new().fg(DARK.dim)),
        Span::styled(
            format!(
                "  {} {}",
                app.total,
                if app.total == 1 { "key" } else { "keys" }
            ),
            Style::new().fg(DARK.muted),
        ),
    ];
    if app.unknown > 0 {
        left.push(Span::styled(
            format!("  {} unmapped", app.unknown),
            Style::new().fg(DARK.warn),
        ));
    }
    put_line(buf, area.x, area.y, area.width, Line::from(left));

    // Right-aligned on its own, so it can never swallow the left half.
    let hint = "ctrl+c quits";
    let hx = area.right().saturating_sub(hint.width() as u16);
    put_str(
        buf,
        hx,
        area.y,
        hint.width() as u16,
        hint,
        Style::new().fg(DARK.muted),
    );
}

// ---------------------------------------------------------------- keyboard

fn keyboard(buf: &mut Buffer, placed: &[Vec<Placed>], app: &App) {
    let now = std::time::Instant::now();
    for row in placed {
        for k in row {
            if k.spec.class == Class::Spacer {
                continue;
            }
            draw_key(buf, *k, app, now);
        }
    }
}

fn draw_key(buf: &mut Buffer, k: Placed, app: &App, now: std::time::Instant) {
    if k.spec.class == Class::Spacer {
        return;
    }
    // An outline needs a border on all four sides plus one cell that can hold a
    // legend; below that the cap would be a smudge rather than a key.
    if k.w < 3 || k.h < 3 {
        return;
    }

    let stat = app.stat(k.spec.id);
    let pressed = stat.map(|s| s.is_lit(now)).unwrap_or(false);
    let decay = stat.map(|s| s.decay(now)).unwrap_or(1.0);
    let r = Rect {
        x: k.x,
        y: k.y,
        width: k.w,
        height: k.h,
    };

    // The interior is filled only while the key is held, fading out over the
    // flash window; at rest it is the page colour, which is what makes the cap
    // read as an outline.
    let fill = if pressed {
        lerp_color(DARK.panel, DARK.ink, 1.0 - decay)
    } else {
        DARK.panel
    };
    for y in r.y + 1..r.y + r.height - 1 {
        for x in r.x + 1..r.x + r.width - 1 {
            put(buf, x, y, " ", DARK.ink, fill);
        }
    }
    frame(buf, r, DARK.ink);

    // One legend, centred in the interior: horizontally inside the border and
    // vertically in the middle of the whole cap, which is exact for both 3- and
    // 4-cell-tall caps. A cap too narrow for the full legend falls back to the
    // short one before it starts clipping.
    let inner = r.width - 2;
    let label = if k.spec.label.width() as u16 <= inner {
        k.spec.label.to_string()
    } else {
        truncate(k.spec.short.unwrap_or(k.spec.label), inner as usize)
    };
    if !label.is_empty() {
        let lw = label.width() as u16;
        let lx = r.x + 1 + inner.saturating_sub(lw) / 2;
        let ly = r.y + r.height / 2;
        let fg = if pressed { DARK.on_ink } else { DARK.ink };
        put_str(buf, lx, ly, inner, &label, Style::new().fg(fg));
    }
}

/// A one-cell outline: corners first, then the straight runs between them.
fn frame(buf: &mut Buffer, r: Rect, fg: Color) {
    let (x1, y1) = (r.x + r.width - 1, r.y + r.height - 1);
    for (x, y, sym) in [
        (r.x, r.y, "┌"),
        (x1, r.y, "┐"),
        (r.x, y1, "└"),
        (x1, y1, "┘"),
    ] {
        put(buf, x, y, sym, fg, DARK.panel);
    }
    for x in r.x + 1..x1 {
        put(buf, x, r.y, "─", fg, DARK.panel);
        put(buf, x, y1, "─", fg, DARK.panel);
    }
    for y in r.y + 1..y1 {
        put(buf, r.x, y, "│", fg, DARK.panel);
        put(buf, x1, y, "│", fg, DARK.panel);
    }
}

/// Clip a legend to the cells a keycap actually has. A legend is a word, so a
/// clipped `Hom` reads better than an elided `Ho…`.
fn truncate(s: &str, max: usize) -> String {
    let mut out = String::new();
    let mut w = 0usize;
    for c in s.chars() {
        let cw = c.to_string().width();
        if w + cw > max {
            break;
        }
        out.push(c);
        w += cw;
    }
    out
}

// ---------------------------------------------------------------- footer

fn footer(buf: &mut Buffer, area: Rect, app: &App) {
    // Row 0: modifier pills. Remaining rows: newest events first.
    let mut x = area.x;
    for (name, on) in app.mod_pills() {
        let label = format!(" {name} ");
        let style = if on {
            Style::new()
                .fg(DARK.on_ink)
                .bg(DARK.ink)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(DARK.muted)
        };
        let w = label.width() as u16;
        if x + w > area.right() {
            break;
        }
        put_str(buf, x, area.y, w, &label, style);
        x += w + 1;
    }
    let rows = area.height.saturating_sub(1) as usize;
    for (i, e) in app.history.iter().take(rows).enumerate() {
        let y = area.y + 1 + i as u16;
        let name = app::label(e);
        let hex = app::entry_hex(e);
        let spans = vec![
            Span::styled(
                format!("{:>7}  ", app::fmt_ms(e.at_ms)),
                Style::new().fg(DARK.muted),
            ),
            Span::styled(
                format!("{name:<16}"),
                if e.id.is_empty() {
                    Style::new().fg(DARK.warn)
                } else {
                    Style::new().fg(DARK.dim)
                },
            ),
            Span::styled(hex, Style::new().fg(DARK.ink)),
        ];
        put_line(buf, area.x, y, area.width, Line::from(spans));
    }
}

// ---------------------------------------------------------------- cell helpers

fn put(buf: &mut Buffer, x: u16, y: u16, sym: &str, fg: Color, bg: Color) {
    if x >= buf.area.width || y >= buf.area.height {
        return;
    }
    let cell = &mut buf[(x, y)];
    cell.set_symbol(sym);
    cell.set_fg(fg);
    cell.set_bg(bg);
}

fn put_str(buf: &mut Buffer, x: u16, y: u16, max_w: u16, s: &str, style: Style) {
    let s = truncate(s, max_w as usize);
    if s.is_empty() {
        return;
    }
    buf.set_string(x, y, s, style);
}

fn put_line(buf: &mut Buffer, x: u16, y: u16, max_w: u16, line: Line<'_>) {
    let w = line.width() as u16;
    if w > max_w {
        // Keep the tail (the hex dump) when the line does not fit.
        let keep = max_w as usize;
        let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        let start = text.width().saturating_sub(keep);
        buf.set_string(
            x,
            y,
            text.chars().skip(start).collect::<String>(),
            Style::new().fg(DARK.muted),
        );
        return;
    }
    let mut cx = x;
    for span in line.spans {
        buf.set_string(cx, y, span.content.as_ref(), span.style);
        cx += span.content.width() as u16;
    }
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    match (a, b) {
        (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) => Color::Rgb(
            (r1 as f32 + (r2 as f32 - r1 as f32) * t).round() as u8,
            (g1 as f32 + (g2 as f32 - g1 as f32) * t).round() as u8,
            (b1 as f32 + (b2 as f32 - b1 as f32) * t).round() as u8,
        ),
        _ => b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::input::{Event, Mods};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn bg_of(buf: &Buffer, x: u16, y: u16) -> Color {
        buf[(x, y)].bg
    }

    fn count_bg(buf: &Buffer, want: Color) -> usize {
        let mut n = 0;
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                if bg_of(buf, x, y) == want {
                    n += 1;
                }
            }
        }
        n
    }

    fn render(app: &App, w: u16, h: u16) -> Buffer {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| draw(f, app)).unwrap();
        t.backend().buffer().clone()
    }

    fn press(app: &mut App, id: &'static str) {
        app.handle(Event::Key {
            id,
            mods: Mods::default(),
            bytes: vec![b'x'],
        });
    }

    /// Geometry `draw` settles on for this terminal size, so a test can point at
    /// one specific keycap.
    fn geom_of(app: &App, w: u16, h: u16) -> Geom {
        let area = Rect::new(0, 0, w, h);
        let (g, footer_h) = fit_zones(area, &app.layout).unwrap();
        let z = zones(area, geom_kb_h(&app.layout, g), footer_h);
        let ox = area.width.saturating_sub(kb_w(&app.layout, g)) / 2;
        Geom {
            ox,
            oy: z.keyboard.y,
            ..g
        }
    }

    fn keycap(app: &App, w: u16, h: u16, id: &str) -> Placed {
        geom_of(app, w, h)
            .place(&app.layout)
            .into_iter()
            .flatten()
            .find(|p| p.spec.id == id)
            .unwrap()
    }

    #[test]
    fn idle_frame_uses_only_theme_colours() {
        let app = App::new(layout::by_name("60").unwrap());
        let buf = render(&app, 100, 30);
        // Nothing is filled at rest: every background is the page, so the
        // keyboard is a drawing rather than a grid of tiles.
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                assert_eq!(bg_of(&buf, x, y), DARK.panel, "cell ({x},{y}) is filled");
            }
        }
        // Every glyph is drawn in the one ink or a dimmer chrome tone.
        let inks = [DARK.ink, DARK.dim, DARK.muted, DARK.warn];
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                let c = &buf[(x, y)];
                if c.symbol() != " " {
                    assert!(
                        inks.contains(&c.fg),
                        "cell ({x},{y}) glyph {:?} is {:?}",
                        c.symbol(),
                        c.fg
                    );
                }
            }
        }
    }

    #[test]
    fn a_pressed_key_lights_up() {
        let mut app = App::new(layout::by_name("60").unwrap());
        let before = render(&app, 100, 30);

        press(&mut app, "k");
        let after = render(&app, 100, 30);

        // A pressed cap fills its interior and inverts the legend; the outline
        // stays put, so exactly the interior changes colour.
        let k = keycap(&app, 100, 30, "k");
        let want = usize::from(k.w - 2) * usize::from(k.h - 2);
        let lit = (0..after.area.height)
            .flat_map(|y| (0..after.area.width).map(move |x| (x, y)))
            .filter(|&(x, y)| bg_of(&after, x, y) != DARK.panel)
            .count();
        assert_eq!(
            lit, want,
            "pressed keycap did not fill exactly its interior"
        );
        assert_eq!(
            count_bg(&before, DARK.ink),
            0,
            "an idle frame should have nothing filled"
        );
    }

    #[test]
    fn a_released_key_returns_to_an_outline() {
        let mut app = App::new(layout::by_name("60").unwrap());
        press(&mut app, "k");
        let during = render(&app, 100, 30);
        // The flash window is what keeps the fill up; once it lapses the cap is
        // an outline again.
        while app
            .stat("k")
            .is_some_and(|s| s.is_lit(std::time::Instant::now()))
        {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let after = render(&app, 100, 30);
        let filled = |b: &Buffer| {
            (0..b.area.height)
                .flat_map(|y| (0..b.area.width).map(move |x| (x, y)))
                .filter(|&(x, y)| bg_of(b, x, y) != DARK.panel)
                .count()
        };
        assert!(filled(&during) > 0, "press never filled the cap");
        assert_eq!(filled(&after), 0, "cap stayed filled after release");
    }

    #[test]
    fn layout_rows_do_not_overlap_and_line_up() {
        for layout in [
            layout::by_name("60").unwrap(),
            layout::by_name("tkl").unwrap(),
        ] {
            let g = Geom {
                uw: 5,
                uh: 3,
                ox: 0,
                oy: 0,
            };
            let placed = g.place(&layout);
            let widths: Vec<u16> = placed
                .iter()
                .map(|row| {
                    let last = row.last().unwrap();
                    last.x + last.w - row.first().unwrap().x
                })
                .collect();
            assert!(
                widths.windows(2).all(|p| p[0] == p[1]),
                "{}: ragged rows {widths:?}",
                layout.name
            );
            for row in &placed {
                for pair in row.windows(2) {
                    assert!(
                        pair[0].x + pair[0].w < pair[1].x,
                        "{}: {:?} overlaps {:?}",
                        layout.name,
                        pair[0].spec.id,
                        pair[1].spec.id
                    );
                }
            }
        }
    }

    #[test]
    fn unit_keys_always_get_the_same_number_of_cells() {
        // Row stretching rounds each key's share of the available cells. Two
        // 1u keys sitting next to each other must not disagree about it: a
        // letter key one cell wider than its neighbour reads as a mistake, not
        // as a measurement. Wider keys may absorb the rounding — at a tight
        // unit width there simply are not enough cells to split evenly, which
        // is why the guarantee stops at 3 cells: `fit` never picks fewer.
        for layout in [
            layout::by_name("60").unwrap(),
            layout::by_name("tkl").unwrap(),
        ] {
            for uw in [3u16, 4, 5] {
                let g = Geom {
                    uw,
                    uh: 3,
                    ox: 0,
                    oy: 0,
                };
                for row in g.place(&layout) {
                    let cells: Vec<u16> = row
                        .iter()
                        .filter(|k| k.spec.width == 4)
                        .map(|k| k.w)
                        .collect();
                    assert!(
                        cells.windows(2).all(|p| p[0] == p[1]),
                        "{} uw={uw}: 1u keys got {cells:?}",
                        layout.name
                    );
                }
            }
        }
    }

    #[test]
    fn every_row_sums_to_the_same_width_in_quarter_units() {
        for name in ["60", "tkl"] {
            let layout = layout::by_name(name).unwrap();
            let totals: Vec<u16> = layout
                .rows
                .iter()
                .map(|r| r.iter().map(|k| k.width).sum())
                .collect();
            assert!(
                totals.windows(2).all(|p| p[0] == p[1]),
                "{name}: rows disagree {totals:?}"
            );
        }
    }
}
