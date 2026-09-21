//! Drawing: keycaps, header and footer.
//!
//! Everything is written straight into ratatui's cell buffer so a keycap can be
//! positioned to the exact cell. The two tricks that make it look like a physical
//! keyboard rather than a grid of boxes:
//!
//!   * quadrant blocks (`▘▝▖▗`) round the corners using the background colour,
//!     which buys sub-cell resolution the character grid does not have;
//!   * the 1-cell gutter below each keycap is painted as a shadow, and a pressed
//!     key shifts down into it — that reads as travel instead of a colour swap.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use crate::app::{self, App};
use crate::layout::{self, Class, Geom, Layout, Placed};

pub struct Theme {
    pub panel: Color,
    pub key: Color,
    pub key_mod: Color,
    pub key_accent: Color,
    pub pressed: Color,
    pub pressed_text: Color,
    pub text: Color,
    pub dim: Color,
    pub shadow: Color,
    pub accent: Color,
    pub muted: Color,
    pub warn: Color,
}

pub const DARK: Theme = Theme {
    panel: Color::Rgb(22, 23, 29),
    key: Color::Rgb(43, 47, 59),
    key_mod: Color::Rgb(52, 58, 74),
    key_accent: Color::Rgb(62, 70, 90),
    pressed: Color::Rgb(125, 211, 252),
    pressed_text: Color::Rgb(10, 20, 30),
    text: Color::Rgb(203, 213, 225),
    dim: Color::Rgb(100, 116, 139),
    shadow: Color::Rgb(12, 13, 17),
    accent: Color::Rgb(94, 234, 212),
    muted: Color::Rgb(100, 116, 139),
    warn: Color::Rgb(248, 113, 113),
};

const HEADER_H: u16 = 1;
const GAP: u16 = 1;

struct Zones {
    header: Rect,
    keyboard: Rect,
    footer: Rect,
}

fn zones(area: Rect, kb_h: u16, footer_h: u16) -> Zones {
    let kb_y = area.y + HEADER_H + GAP;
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
        // Anchored to the bottom: the keyboard cannot always grow to fill the
        // terminal, and trailing slack below the footer looks like a bug.
        footer: Rect {
            y: area.bottom() - footer_h,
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

/// Reserve the header, then grow the footer into whatever the keyboard does not
/// need. The keyboard always gets the keycap size the *smallest* footer allows,
/// because a 3-cell-tall cap that fits both legends is worth more than extra
/// history rows.
fn fit_zones(area: Rect, layout: &Layout) -> Option<(Geom, u16)> {
    let best = layout::fit(layout, area.width, kb_h(area, MIN_FOOTER))?;
    let footer_h = (MIN_FOOTER..=MAX_FOOTER.min(area.height / 2))
        .take_while(|&f| layout::fit(layout, area.width, kb_h(area, f)) == Some(best))
        .last()
        .unwrap_or(MIN_FOOTER);
    Some((
        Geom {
            uw: best.0,
            uh: best.1,
            ox: 0,
            oy: 0,
        },
        footer_h,
    ))
}

pub fn draw(f: &mut ratatui::Frame, app: &App) {
    let area = f.area();
    let buf = f.buffer_mut();

    paint(buf, area, DARK.panel);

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
    keyboard(buf, z.keyboard, &placed, app);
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
    let mut spans = vec![
        Span::styled(
            " keycap ",
            Style::new().fg(DARK.accent).add_modifier(Modifier::BOLD),
        ),
        Span::styled("· ", Style::new().fg(DARK.muted)),
        Span::styled(app.layout.name, Style::new().fg(DARK.text)),
        Span::styled(
            format!("  ·  {} keys", app.total),
            Style::new().fg(DARK.muted),
        ),
    ];
    if app.unknown > 0 {
        spans.push(Span::styled(
            format!("  ·  {} unmapped", app.unknown),
            Style::new().fg(DARK.warn),
        ));
    }
    spans.push(Span::styled(
        "  ·  ctrl+c quits",
        Style::new().fg(DARK.muted),
    ));
    put_line(buf, area.x, area.y, area.width, Line::from(spans));
}

// ---------------------------------------------------------------- keyboard

fn keyboard(buf: &mut Buffer, area: Rect, placed: &[Vec<Placed>], app: &App) {
    let now = std::time::Instant::now();
    for row in placed {
        for k in row {
            if k.spec.class == Class::Spacer {
                continue;
            }
            draw_key(buf, *k, app, now);
        }
    }
    let _ = area;
}

fn draw_key(buf: &mut Buffer, k: Placed, app: &App, now: std::time::Instant) {
    if k.w < 2 || k.h < 1 {
        return;
    }
    let stat = app.stat(k.spec.id);
    let decay = stat.map(|s| s.decay(now)).unwrap_or(1.0);
    let pressed = stat.map(|s| s.is_lit(now)).unwrap_or(false);

    // A pressed key sinks into the gutter row that normally carries its shadow.
    let off = u16::from(pressed);
    let h = k.h.saturating_sub(off);
    if h == 0 {
        return;
    }

    let base = match k.spec.class {
        Class::Normal => DARK.key,
        Class::Modifier => DARK.key_mod,
        Class::Accent => DARK.key_accent,
        Class::Spacer => return,
    };
    let fill = if pressed {
        // Fade from the accent back to the resting shade over the flash window.
        lerp_color(base, DARK.pressed, 1.0 - decay)
    } else {
        base
    };
    let fg = if pressed {
        DARK.pressed_text
    } else {
        DARK.text
    };

    let y0 = k.y + off;
    let r = Rect {
        x: k.x,
        y: y0,
        width: k.w,
        height: h,
    };

    paint(buf, r, fill);

    // Rounded corners: the quadrant glyph is drawn in the fill colour over the
    // panel, which removes a quarter-cell and leaves a soft corner.
    if k.w >= 5 && h >= 2 {
        let corners = [
            (r.x, r.y, "▘"),
            (r.x + r.width - 1, r.y, "▝"),
            (r.x, r.y + r.height - 1, "▖"),
            (r.x + r.width - 1, r.y + r.height - 1, "▗"),
        ];
        for (cx, cy, sym) in corners {
            put(buf, cx, cy, sym, fill, DARK.panel);
        }
    }

    // Shadow lives in the gutter row; a pressed key consumes it.
    if !pressed {
        let sy = k.y + k.h;
        for col in 0..k.w {
            put(buf, k.x + col, sy, " ", DARK.shadow, DARK.shadow);
        }
    }

    // Legends: shifted symbol top-left, primary label centred.
    let sub_row = r.y;
    let primary_row = r.y + r.height / 2;
    if let Some(sub) = k.spec.sub
        && r.width > 3
    {
        put_str(
            buf,
            r.x + 1,
            sub_row,
            r.width - 2,
            sub,
            Style::new().fg(DARK.dim),
        );
    }
    let label = truncate(k.spec.label, r.width as usize);
    if !label.is_empty() {
        let lw = label.width() as u16;
        let lx = r.x + r.width.saturating_sub(lw) / 2;
        let style = if pressed {
            Style::new().fg(fg).add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(fg)
        };
        put_str(buf, lx, primary_row, r.width, &label, style);
    }

    // Press count badge on the keycap's bottom-left, once it has history.
    if let Some(s) = stat
        && s.count > 1
        && r.width >= 5
        && r.height >= 3
    {
        let badge = if s.count > 99 {
            "99+".to_string()
        } else {
            s.count.to_string()
        };
        put_str(
            buf,
            r.x + 1,
            r.y + r.height - 1,
            r.width - 2,
            &badge,
            Style::new().fg(DARK.dim),
        );
    }
}

fn truncate(s: &str, max: usize) -> String {
    if max == 0 {
        return String::new();
    }
    if s.width() <= max {
        return s.to_string();
    }
    if max == 1 {
        return s.chars().next().map(|c| c.to_string()).unwrap_or_default();
    }
    let mut out = String::new();
    let mut w = 0usize;
    for c in s.chars() {
        let cw = c.to_string().width();
        if w + cw > max - 1 {
            break;
        }
        out.push(c);
        w += cw;
    }
    out.push('…');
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
                .fg(DARK.pressed_text)
                .bg(DARK.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(DARK.dim).bg(DARK.key)
        };
        let w = label.width() as u16;
        if x + w > area.right() {
            break;
        }
        put_str(buf, x, area.y, w, &label, style);
        x += w + 1;
    }
    if x + 22 < area.right() {
        put_str(
            buf,
            x + 1,
            area.y,
            area.right().saturating_sub(x + 1),
            "modifiers are inferred from the key itself",
            Style::new().fg(DARK.muted),
        );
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
                    Style::new().fg(DARK.text)
                },
            ),
            Span::styled(hex, Style::new().fg(DARK.accent)),
        ];
        put_line(buf, area.x, y, area.width, Line::from(spans));
    }
}

// ---------------------------------------------------------------- cell helpers

fn paint(buf: &mut Buffer, r: Rect, color: Color) {
    for y in r.y..r.y.saturating_add(r.height) {
        for x in r.x..r.x.saturating_add(r.width) {
            put(buf, x, y, " ", color, color);
        }
    }
}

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
        let themed = [
            DARK.panel,
            DARK.key,
            DARK.key_mod,
            DARK.key_accent,
            DARK.shadow,
        ];
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                assert!(
                    themed.contains(&bg_of(&buf, x, y)),
                    "cell ({x},{y}) has unexpected bg {:?}",
                    bg_of(&buf, x, y)
                );
            }
        }
    }

    #[test]
    fn a_pressed_key_lights_up() {
        let mut app = App::new(layout::by_name("60").unwrap());
        let before = render(&app, 100, 30);
        let idle = count_bg(&before, DARK.key);

        press(&mut app, "k");
        let after = render(&app, 100, 30);

        // A pressed keycap sinks into its shadow gutter and loses a row, and its
        // four corner cells are erased to the panel — so exactly the interior of
        // the shrunken cap changes to the pressed shade.
        let k = keycap(&app, 100, 30, "k");
        let want = usize::from(k.w - 2) * usize::from(k.h - 1);
        let lit: usize = (0..after.area.height)
            .flat_map(|y| (0..after.area.width).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let c = bg_of(&after, x, y);
                c != DARK.panel && c != DARK.shadow && c != bg_of(&before, x, y)
            })
            .count();
        assert_eq!(
            lit, want,
            "pressed keycap did not light exactly its interior"
        );
        assert!(
            count_bg(&after, DARK.key) < idle,
            "pressed key did not lose its resting shade"
        );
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
