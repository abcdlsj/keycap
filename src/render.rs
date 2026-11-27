//! Dual-mode terminal renderer:
//!   1. Pixel Mode (`use_pixel == true`): renders sleek top instrument controls
//!      and bottom telemetry/signal inspector via ratatui while reserving an
//!      exact centered viewport for the 3D PBR pixel keyboard (`src/raster.rs` +
//!      `src/graphics.rs`).
//!   2. Unicode 3D Mode (`use_pixel == false`): universal fallback using
//!      sculpted 3D trapezoid half-blocks (`▐`, `▌`, `▗`, `▖`, `▀`, `▄`) with
//!      sloped side walls, concave dish shading, and full-row physical travel.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use crate::app::{self, App, HitRegion, KeyState, UiAction};
use crate::input::KeyAction;
use crate::layout::{self, Geom, KeyRole, Layout, PlacedKey};
use crate::theme::{self, CapPalette, Theme};

const CASE_PAD_X: u16 = 3;
const CASE_TOP_H: u16 = 3;
const CASE_BOT_H: u16 = 3;
const INSPECTOR_MIN_H: u16 = 3;
const INSPECTOR_MAX_H: u16 = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
enum TravelStage {
    Rest,
    Mid,
    Bottom,
}

impl TravelStage {
    fn from_travel(travel: f32) -> Self {
        if travel >= 0.70 {
            TravelStage::Bottom
        } else if travel >= 0.25 {
            TravelStage::Mid
        } else {
            TravelStage::Rest
        }
    }
}

pub fn draw(f: &mut ratatui::Frame, app: &mut App) {
    let area = f.area();
    let buf = f.buffer_mut();
    let t = app.theme;

    app.hit_regions.clear();
    fill_rect(buf, area, " ", t.panel_ink, t.desk);

    if app.use_pixel {
        draw_pixel_shell(buf, area, app);
    } else {
        app.pixel_viewport = None;
        draw_unicode_keyboard(buf, area, app);
    }
}

// ---------------------------------------------------------------- Pixel mode chrome

fn draw_pixel_shell(buf: &mut Buffer, area: Rect, app: &mut App) {
    let t = app.theme;
    if area.width < 52 || area.height < 16 {
        app.pixel_viewport = None;
        draw_too_small(buf, area, t);
        return;
    }

    // Reserve top control strip (1 row), bottom coverage strip (1 row) + inspector (3..5 rows).
    let inspector_h = if area.height >= 28 { 4 } else { 3 };
    let top_h: u16 = 2; // 1 control bar + 1 subtle margin
    let bot_h: u16 = 1 + 1 + inspector_h; // coverage bar + divider + inspector

    let vp_h = area.height.saturating_sub(top_h + bot_h);
    let vp_w = area.width.saturating_sub(2).min(144);
    let vp_x = area.x + area.width.saturating_sub(vp_w) / 2;
    let vp_y = area.y + top_h;
    let viewport = Rect::new(vp_x, vp_y, vp_w, vp_h);
    app.pixel_viewport = Some(viewport);

    // Top instrument bar aligned cleanly to the keyboard viewport width.
    let bar_rect = Rect::new(vp_x, area.y, vp_w, 1);
    draw_pixel_topbar(buf, bar_rect, app);

    // Coverage + chatter summary strip directly below the pixel chassis.
    let summary_y = viewport.bottom();
    let summary_rect = Rect::new(vp_x, summary_y, vp_w, 1);
    draw_pixel_summary_bar(buf, summary_rect, app);

    // Subtle hairline separator.
    let sep_y = summary_y + 1;
    for x in vp_x..vp_x + vp_w {
        put(buf, x, sep_y, "─", Color::Rgb(42, 44, 50), t.desk);
    }

    // Precision signal inspector below.
    let insp_rect = Rect::new(
        vp_x,
        sep_y + 1,
        vp_w,
        area.bottom().saturating_sub(sep_y + 1),
    );
    draw_inspector(buf, insp_rect, app);
}

fn draw_pixel_topbar(buf: &mut Buffer, area: Rect, app: &mut App) {
    let t = app.theme;
    let btn_bg = Color::Rgb(34, 36, 42);
    let btn_fg = t.panel_ink;

    let theme_label = if area.width >= 96 {
        format!(" {} ", app.theme.name)
    } else {
        format!(" {} ", app.theme.id)
    };
    let buttons = [
        (
            format!(" {} ", app.layout.id.to_ascii_uppercase()),
            UiAction::CycleLayout,
        ),
        (theme_label, UiAction::CycleTheme),
        (
            format!(" ♪ {} ", app.audio.profile().label()),
            UiAction::CycleSound,
        ),
        (" Pixel ".to_string(), UiAction::ToggleRenderMode),
        (" Reset ".to_string(), UiAction::ResetTest),
    ];

    let mut rx = area.right();
    for (label, action) in buttons.into_iter().rev() {
        let w = label.width() as u16;
        if rx.saturating_sub(area.x) < w + 2 {
            break;
        }
        rx -= w;
        let rect = Rect::new(rx, area.y, w, 1);
        put_str(
            buf,
            rect.x,
            rect.y,
            rect.width,
            &label,
            Style::new().fg(btn_fg).bg(btn_bg),
        );
        app.hit_regions.push(HitRegion { rect, action });
        rx = rx.saturating_sub(1);
    }

    let left_budget = rx.saturating_sub(area.x);
    let nkro = app.current_nkro();
    let spans = vec![
        Span::styled(
            "KEYCAP",
            Style::new()
                .fg(t.panel_ink)
                .bg(t.desk)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("  {}  ", app.layout.name),
            Style::new().fg(t.panel_dim).bg(t.desk),
        ),
        Span::styled(
            format!("[{}]", app.input_mode.badge()),
            Style::new().fg(t.panel_accent).bg(t.desk),
        ),
        Span::styled(
            format!("  [{}]", app.graphics_proto.badge()),
            Style::new().fg(t.panel_muted).bg(t.desk),
        ),
        Span::styled(
            format!("  NKRO {nkro}/{}", app.peak_nkro),
            Style::new()
                .fg(if nkro > 0 {
                    t.led_active
                } else {
                    t.panel_muted
                })
                .bg(t.desk),
        ),
    ];
    put_line(buf, area.x, area.y, left_budget, Line::from(spans));
}

fn draw_pixel_summary_bar(buf: &mut Buffer, area: Rect, app: &App) {
    let t = app.theme;
    let (tested, total) = app.coverage();
    let pct = (tested * 100).checked_div(total).unwrap_or(0);
    let bar_w: usize = if area.width >= 82 { 16 } else { 10 };
    let filled = (tested * bar_w).checked_div(total).unwrap_or(0);

    let left = Line::from(vec![
        Span::styled(
            format!("TESTED {tested}/{total} "),
            Style::new()
                .fg(t.panel_ink)
                .bg(t.desk)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("━".repeat(filled), Style::new().fg(t.tested_led).bg(t.desk)),
        Span::styled(
            "─".repeat(bar_w.saturating_sub(filled)),
            Style::new().fg(t.panel_muted).bg(t.desk),
        ),
        Span::styled(
            format!(" {pct:>3}%"),
            Style::new().fg(t.panel_dim).bg(t.desk),
        ),
    ]);

    let mut right_spans: Vec<Span<'static>> = Vec::new();
    if app.total_chatter > 0 {
        let who = app
            .last_chatter_key
            .map(|k| format!(" ({k})"))
            .unwrap_or_default();
        right_spans.push(Span::styled(
            format!(" ⚠ CHATTER {}{who} ", app.total_chatter),
            Style::new()
                .fg(Color::Rgb(255, 248, 248))
                .bg(t.chatter)
                .add_modifier(Modifier::BOLD),
        ));
    } else {
        right_spans.push(Span::styled(
            "CHATTER 0",
            Style::new().fg(t.panel_muted).bg(t.desk),
        ));
    }
    if let Some(hold) = app.last_hold_ms {
        right_spans.push(Span::styled(
            format!("  ·  HOLD {hold}ms"),
            Style::new().fg(t.panel_dim).bg(t.desk),
        ));
    }
    if let Some(gap) = app.last_gap_ms {
        right_spans.push(Span::styled(
            format!("  ·  GAP {gap}ms"),
            Style::new().fg(t.panel_dim).bg(t.desk),
        ));
    }
    right_spans.push(Span::styled(
        format!("  ·  {} hits", app.total_presses),
        Style::new().fg(t.panel_muted).bg(t.desk),
    ));

    let right = Line::from(right_spans);
    let lw = left.width() as u16;
    let rw = right.width() as u16;
    put_line(buf, area.x, area.y, area.width, left);
    if area.width > lw + rw + 2 {
        put_line(buf, area.right() - rw, area.y, rw, right);
    }
}

// ---------------------------------------------------------------- Unicode 3D mode (upgraded Route A)

struct FramePlan {
    geom: Geom,
    case_rect: Rect,
    plate_rect: Rect,
    inspector_rect: Rect,
}

fn plan_unicode_frame(area: Rect, layout: &Layout) -> Option<FramePlan> {
    if area.width < 46 || area.height < 16 {
        return None;
    }

    let side_pad = if area.width >= 60 { CASE_PAD_X } else { 2 };
    let max_kb_w = area.width.saturating_sub(side_pad * 2 + 2);
    let max_kb_h = area
        .height
        .saturating_sub(CASE_TOP_H + CASE_BOT_H + INSPECTOR_MIN_H + 2);

    let (uw, uh) = layout::fit(layout, max_kb_w, max_kb_h)?;
    let (kb_w, kb_h) = layout::extent(layout, uw, uh);

    let case_w = kb_w + side_pad * 2;
    let case_h = kb_h + CASE_TOP_H + CASE_BOT_H;

    let remaining_h = area.height.saturating_sub(case_h + 1);
    let inspector_h = remaining_h.clamp(INSPECTOR_MIN_H, INSPECTOR_MAX_H);
    let total_h = case_h + 1 + inspector_h;

    let start_y = area.y + area.height.saturating_sub(total_h) / 2;
    let case_x = area.x + area.width.saturating_sub(case_w) / 2;

    let case_rect = Rect::new(case_x, start_y, case_w, case_h);
    let plate_rect = Rect::new(
        case_x + side_pad.saturating_sub(1),
        start_y + CASE_TOP_H,
        kb_w + 2,
        kb_h,
    );
    let geom = Geom {
        uw,
        uh,
        ox: case_x + side_pad,
        oy: start_y + CASE_TOP_H,
    };
    let inspector_rect = Rect::new(
        case_x,
        case_rect.bottom() + 1,
        case_w,
        inspector_h.min(area.bottom().saturating_sub(case_rect.bottom() + 1)),
    );

    Some(FramePlan {
        geom,
        case_rect,
        plate_rect,
        inspector_rect,
    })
}

fn draw_unicode_keyboard(buf: &mut Buffer, area: Rect, app: &mut App) {
    let t = app.theme;
    let Some(plan) = plan_unicode_frame(area, &app.layout) else {
        draw_too_small(buf, area, t);
        return;
    };

    draw_cnc_chassis(buf, &plan, app);

    let placed = plan.geom.place(&app.layout);
    for row in &placed {
        for key in row {
            if key.spec.role == KeyRole::Spacer {
                continue;
            }
            app.hit_regions.push(HitRegion {
                rect: Rect::new(key.x, key.y, key.w, key.h),
                action: UiAction::PressKey(key.spec.id),
            });
            let state = app.key_state(key.spec.id);
            draw_unicode_keycap(buf, *key, state, t);
        }
    }

    draw_inspector(buf, plan.inspector_rect, app);
}

fn draw_too_small(buf: &mut Buffer, area: Rect, t: &Theme) {
    let msg = "Resize terminal (>= 52x18) for keycap CNC view";
    let x = area.x + area.width.saturating_sub(msg.width() as u16) / 2;
    let y = area.y + area.height / 2;
    put_str(buf, x, y, area.width, msg, Style::new().fg(t.panel_accent));
}

fn draw_cnc_chassis(buf: &mut Buffer, plan: &FramePlan, app: &mut App) {
    let t = app.theme;
    let c = plan.case_rect;
    let p = plan.plate_rect;

    if c.width >= 4 {
        put(buf, c.x, c.y, "▗", t.case_body, t.desk);
        for x in c.x + 1..c.right() - 1 {
            put(buf, x, c.y, "▄", t.case_hi, t.desk);
        }
        put(buf, c.right() - 1, c.y, "▖", t.case_body, t.desk);
    }

    let forehead_y = c.y + 1;
    for x in c.x..c.right() {
        put(buf, x, forehead_y, " ", t.case_ink, t.case_body);
    }
    put(buf, c.x, forehead_y, "▎", t.case_hi, t.case_body);
    put(
        buf,
        c.right() - 1,
        forehead_y,
        "▕",
        t.case_shade,
        t.case_body,
    );
    draw_forehead_controls(
        buf,
        Rect::new(c.x + 2, forehead_y, c.width.saturating_sub(4), 1),
        app,
    );

    // Continuous upper inner bevel stepping smoothly into the plate walls.
    let upper_bevel_y = c.y + 2;
    for x in c.x..c.right() {
        if x >= p.x && x < p.right() {
            put(buf, x, upper_bevel_y, "▄", t.plate, t.case_bevel);
        } else if x + 1 == p.x {
            put(buf, x, upper_bevel_y, "▗", t.case_bevel, t.case_body);
        } else if x == p.right() {
            put(buf, x, upper_bevel_y, "▖", t.case_bevel, t.case_body);
        } else {
            put(buf, x, upper_bevel_y, " ", t.case_ink, t.case_body);
        }
    }
    put(buf, c.x, upper_bevel_y, "▎", t.case_hi, t.case_body);
    put(
        buf,
        c.right() - 1,
        upper_bevel_y,
        "▕",
        t.case_shade,
        t.case_body,
    );

    for y in p.y..p.bottom() {
        for x in c.x..p.x {
            let sym = if x == c.x {
                "▎"
            } else if x + 1 == p.x {
                "▐"
            } else {
                " "
            };
            let fg = if x == c.x { t.case_hi } else { t.case_bevel };
            put(buf, x, y, sym, fg, t.case_body);
        }
        for x in p.x..p.right() {
            put(buf, x, y, " ", t.case_ink, t.plate);
        }
        for x in p.right()..c.right() {
            let sym = if x == p.right() {
                "▌"
            } else if x + 1 == c.right() {
                "▕"
            } else {
                " "
            };
            let fg = if x == p.right() {
                t.case_bevel
            } else {
                t.case_shade
            };
            put(buf, x, y, sym, fg, t.case_body);
        }
        if c.right() < buf.area.right() {
            put(buf, c.right(), y, " ", t.desk, t.desk_shadow);
        }
    }

    let lower_bevel_y = p.bottom();
    for x in c.x..c.right() {
        if x >= p.x && x < p.right() {
            put(buf, x, lower_bevel_y, "▀", t.plate, t.case_hi);
        } else if x + 1 == p.x {
            put(buf, x, lower_bevel_y, "▝", t.case_bevel, t.case_body);
        } else if x == p.right() {
            put(buf, x, lower_bevel_y, "▘", t.case_bevel, t.case_body);
        } else {
            put(buf, x, lower_bevel_y, " ", t.case_ink, t.case_body);
        }
    }
    put(buf, c.x, lower_bevel_y, "▎", t.case_hi, t.case_body);
    put(
        buf,
        c.right() - 1,
        lower_bevel_y,
        "▕",
        t.case_shade,
        t.case_body,
    );
    if c.right() < buf.area.right() {
        put(buf, c.right(), lower_bevel_y, " ", t.desk, t.desk_shadow);
    }

    let chin_y = p.bottom() + 1;
    for x in c.x..c.right() {
        put(buf, x, chin_y, " ", t.case_ink, t.case_body);
    }
    put(buf, c.x, chin_y, "▎", t.case_hi, t.case_body);
    put(buf, c.right() - 1, chin_y, "▕", t.case_shade, t.case_body);
    draw_chin_telemetry(
        buf,
        Rect::new(c.x + 2, chin_y, c.width.saturating_sub(4), 1),
        app,
    );
    if c.right() < buf.area.right() {
        put(buf, c.right(), chin_y, " ", t.desk, t.desk_shadow);
    }

    let bot_y = p.bottom() + 2;
    if c.width >= 4 {
        put(buf, c.x, bot_y, "▝", t.case_shade, t.desk);
        for x in c.x + 1..c.right() - 1 {
            put(buf, x, bot_y, "▀", t.case_shade, t.desk_shadow);
        }
        put(buf, c.right() - 1, bot_y, "▘", t.case_shade, t.desk_shadow);
    }
}

fn draw_forehead_controls(buf: &mut Buffer, area: Rect, app: &mut App) {
    let t = app.theme;
    let theme_label = if area.width >= 104 {
        format!(" {} ", app.theme.name)
    } else {
        format!(" {} ", app.theme.id)
    };
    let buttons = [
        (
            format!(" {} ", app.layout.id.to_ascii_uppercase()),
            UiAction::CycleLayout,
        ),
        (theme_label, UiAction::CycleTheme),
        (
            format!(" ♪ {} ", app.audio.profile().label()),
            UiAction::CycleSound,
        ),
        (" ANSI ".to_string(), UiAction::ToggleRenderMode),
        (" Reset ".to_string(), UiAction::ResetTest),
    ];

    let mut rx = area.right();
    for (label, action) in buttons.into_iter().rev() {
        let w = label.width() as u16;
        if rx.saturating_sub(area.x) < w + 2 {
            break;
        }
        rx -= w;
        let rect = Rect::new(rx, area.y, w, 1);
        put_str(
            buf,
            rect.x,
            rect.y,
            rect.width,
            &label,
            Style::new().fg(t.pill_fg).bg(t.pill_bg),
        );
        app.hit_regions.push(HitRegion { rect, action });
        rx = rx.saturating_sub(1);
    }

    let left_budget = rx.saturating_sub(area.x);
    let caps_color = if app.caps_lock { t.led_caps } else { t.led_off };
    let nkro = app.current_nkro();
    let nkro_color = if nkro > 0 { t.led_active } else { t.led_off };

    let spans = vec![
        Span::styled(
            "KEYCAP",
            Style::new()
                .fg(t.case_ink)
                .bg(t.case_body)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" · {}", app.layout.name),
            Style::new().fg(t.case_ink_dim).bg(t.case_body),
        ),
        Span::styled("   ", Style::new().bg(t.case_body)),
        Span::styled("●", Style::new().fg(caps_color).bg(t.well)),
        Span::styled(
            " CAPS  ",
            Style::new()
                .fg(if app.caps_lock {
                    t.case_ink
                } else {
                    t.case_ink_dim
                })
                .bg(t.case_body),
        ),
        Span::styled("●", Style::new().fg(nkro_color).bg(t.well)),
        Span::styled(
            format!(" NKRO {nkro}/{}", app.peak_nkro),
            Style::new()
                .fg(if nkro > 0 { t.case_ink } else { t.case_ink_dim })
                .bg(t.case_body),
        ),
        Span::styled(
            format!("  [{}]", app.input_mode.badge()),
            Style::new().fg(t.case_ink_dim).bg(t.case_body),
        ),
    ];
    put_line(buf, area.x, area.y, left_budget, Line::from(spans));
}

fn draw_chin_telemetry(buf: &mut Buffer, area: Rect, app: &App) {
    let t = app.theme;
    let (tested, total) = app.coverage();
    let pct = (tested * 100).checked_div(total).unwrap_or(0);
    let bar_w: usize = if area.width >= 76 { 14 } else { 8 };
    let filled = (tested * bar_w).checked_div(total).unwrap_or(0);

    let left_line = Line::from(vec![
        Span::styled(
            format!("TESTED {tested}/{total} "),
            Style::new()
                .fg(t.case_ink)
                .bg(t.case_body)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "━".repeat(filled),
            Style::new().fg(t.tested_led).bg(t.case_body),
        ),
        Span::styled(
            "─".repeat(bar_w.saturating_sub(filled)),
            Style::new().fg(t.case_ink_dim).bg(t.case_body),
        ),
        Span::styled(
            format!(" {pct:>3}%"),
            Style::new().fg(t.case_ink).bg(t.case_body),
        ),
    ]);

    let mut right_spans: Vec<Span<'static>> = Vec::new();
    if app.total_chatter > 0 {
        let who = app
            .last_chatter_key
            .map(|k| format!(" ({k})"))
            .unwrap_or_default();
        right_spans.push(Span::styled(
            format!(" ⚠ CHATTER {}{who} ", app.total_chatter),
            Style::new()
                .fg(Color::Rgb(255, 248, 248))
                .bg(t.chatter)
                .add_modifier(Modifier::BOLD),
        ));
    } else {
        right_spans.push(Span::styled(
            "CHATTER 0",
            Style::new().fg(t.case_ink_dim).bg(t.case_body),
        ));
    }
    if let Some(hold) = app.last_hold_ms {
        right_spans.push(Span::styled(
            format!("  ·  HOLD {hold}ms"),
            Style::new().fg(t.case_ink_dim).bg(t.case_body),
        ));
    }
    if let Some(gap) = app.last_gap_ms {
        right_spans.push(Span::styled(
            format!("  ·  GAP {gap}ms"),
            Style::new().fg(t.case_ink_dim).bg(t.case_body),
        ));
    }
    right_spans.push(Span::styled(
        format!("  ·  {} hits", app.total_presses),
        Style::new().fg(t.case_ink_dim).bg(t.case_body),
    ));

    let right_line = Line::from(right_spans);
    let rw = right_line.width() as u16;
    let lw = left_line.width() as u16;
    put_line(buf, area.x, area.y, area.width, left_line);
    if area.width > lw + rw + 2 {
        put_line(buf, area.right() - rw, area.y, rw, right_line);
    }
}

fn palette_for(role: KeyRole, state: Option<&KeyState>, t: &Theme) -> CapPalette {
    let mut pal = match role {
        KeyRole::Alpha | KeyRole::Spacer => t.alpha,
        KeyRole::Modifier => t.modifier,
        KeyRole::AccentEsc => t.accent_esc,
        KeyRole::AccentEnter => t.accent_enter,
    };

    let chatter = state.is_some_and(|s| s.chatter_count > 0);
    let tested = state.is_some_and(|s| s.tested);

    if chatter {
        pal.top_hi = theme::blend(pal.top_hi, t.chatter, 0.45);
        pal.face = theme::blend(pal.face, t.chatter, 0.34);
        pal.side_light = theme::blend(pal.side_light, t.chatter, 0.35);
        pal.pressed_top = theme::blend(pal.pressed_top, t.chatter, 0.45);
        pal.pressed_face = theme::blend(pal.pressed_face, t.chatter, 0.38);
    } else if tested {
        pal.top_hi = theme::blend(pal.top_hi, t.tested_tint, 0.28);
        pal.face = theme::blend(pal.face, t.tested_tint, 0.20);
        pal.side_light = theme::blend(pal.side_light, t.tested_tint, 0.22);
        pal.skirt_hi = theme::blend(pal.skirt_hi, t.tested_tint, 0.14);
    }

    pal
}

fn draw_unicode_keycap(buf: &mut Buffer, k: PlacedKey, state: Option<&KeyState>, t: &Theme) {
    if k.w < 2 || k.h < 2 {
        return;
    }

    let pal = palette_for(k.spec.role, state, t);
    let travel = state.map(|s| s.travel).unwrap_or(0.0);
    let stage = TravelStage::from_travel(travel);
    let tested = state.is_some_and(|s| s.tested);
    let chatter = state.is_some_and(|s| s.chatter_count > 0);
    let legend = fit_legend(k.spec.label, k.spec.short, k.w);

    match k.h {
        h if h >= 4 => draw_cap_h4(buf, k, pal, stage, &legend, tested, chatter, t),
        3 => draw_cap_h3(buf, k, pal, stage, &legend, tested, chatter, t),
        _ => draw_cap_h2(buf, k, pal, stage, &legend, tested, chatter, t),
    }
}

/// Sculpted 4-cell Unicode 3D keycap with visible half-cell trapezoidal side walls (`▐`/`▌`).
#[allow(clippy::too_many_arguments)]
fn draw_cap_h4(
    buf: &mut Buffer,
    k: PlacedKey,
    pal: CapPalette,
    stage: TravelStage,
    legend: &str,
    tested: bool,
    chatter: bool,
    t: &Theme,
) {
    let (x0, y0, w) = (k.x, k.y, k.w);
    let is_space = k.spec.id == "space";
    let dish_lip = if is_space {
        pal.face
    } else {
        theme::blend(pal.face, pal.top_hi, 0.30)
    };
    let face_row1 = if is_space {
        theme::blend(pal.face, pal.top_hi, 0.25)
    } else {
        pal.face
    };

    match stage {
        TravelStage::Rest => {
            draw_top_bevel(
                buf,
                x0,
                y0,
                w,
                pal.top_hi,
                pal.face,
                pal.side_light,
                pal.side_dark,
                t.plate,
            );
            draw_sloped_face_row(buf, x0, y0 + 1, w, face_row1, pal.side_light, pal.side_dark);
            draw_legend(
                buf,
                x0,
                y0 + 1,
                w,
                legend,
                pal.legend,
                face_row1,
                k.spec.homing,
            );
            draw_status_pip(buf, x0, y0 + 1, w, legend, face_row1, tested, chatter, t);

            for dx in 0..w {
                let (fg, bg) = if dx == 0 {
                    (pal.skirt_hi, pal.side_light)
                } else if dx + 1 == w {
                    (pal.skirt_lo, pal.side_dark)
                } else {
                    (pal.skirt_hi, dish_lip)
                };
                put(buf, x0 + dx, y0 + 2, "▄", fg, bg);
            }

            let right_skirt = theme::blend(pal.skirt_lo, t.well, 0.35);
            for dx in 0..w {
                let fg = if dx + 1 == w {
                    right_skirt
                } else {
                    pal.skirt_lo
                };
                put(buf, x0 + dx, y0 + 3, "▀", fg, t.well);
            }
        }
        TravelStage::Mid => {
            let mid_top = theme::blend(pal.top_hi, pal.pressed_top, 0.5);
            let mid_face = theme::blend(pal.face, pal.pressed_face, 0.5);
            let mid_left = theme::blend(pal.side_light, pal.pressed_skirt, 0.4);
            let mid_right = theme::blend(pal.side_dark, pal.pressed_skirt, 0.4);

            for dx in 0..w {
                put(buf, x0 + dx, y0, "▄", mid_top, t.well);
            }
            draw_sloped_face_row(buf, x0, y0 + 1, w, mid_face, mid_left, mid_right);
            draw_legend(
                buf,
                x0,
                y0 + 1,
                w,
                legend,
                pal.legend,
                mid_face,
                k.spec.homing,
            );
            draw_sloped_face_row(buf, x0, y0 + 2, w, mid_face, mid_left, mid_right);
            for dx in 0..w {
                put(buf, x0 + dx, y0 + 3, "▀", pal.skirt_lo, t.well);
            }
        }
        TravelStage::Bottom => {
            let top_rim = theme::blend(t.well, t.actuation_glow, 0.30);
            for dx in 0..w {
                if dx > 0 && dx + 1 < w {
                    put(buf, x0 + dx, y0, "▁", top_rim, t.well);
                } else {
                    put(buf, x0 + dx, y0, " ", t.well, t.well);
                }
            }
            draw_top_bevel(
                buf,
                x0,
                y0 + 1,
                w,
                pal.pressed_top,
                pal.pressed_face,
                pal.pressed_skirt,
                pal.pressed_skirt,
                t.well,
            );
            let right_recess = theme::blend(pal.pressed_skirt, t.well, 0.45);
            draw_sloped_face_row(
                buf,
                x0,
                y0 + 2,
                w,
                pal.pressed_face,
                pal.pressed_skirt,
                right_recess,
            );
            draw_legend(
                buf,
                x0,
                y0 + 2,
                w,
                legend,
                pal.pressed_legend,
                pal.pressed_face,
                k.spec.homing,
            );
            let glow_rim = theme::blend(t.well, t.actuation_glow, 0.72);
            for dx in 0..w {
                let bg = if dx > 0 && dx + 1 < w {
                    glow_rim
                } else {
                    t.well
                };
                put(buf, x0 + dx, y0 + 3, "▀", pal.pressed_skirt, bg);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_cap_h3(
    buf: &mut Buffer,
    k: PlacedKey,
    pal: CapPalette,
    stage: TravelStage,
    legend: &str,
    tested: bool,
    chatter: bool,
    t: &Theme,
) {
    let (x0, y0, w) = (k.x, k.y, k.w);
    match stage {
        TravelStage::Rest => {
            draw_top_bevel(
                buf,
                x0,
                y0,
                w,
                pal.top_hi,
                pal.face,
                pal.side_light,
                pal.side_dark,
                t.plate,
            );
            draw_sloped_face_row(buf, x0, y0 + 1, w, pal.face, pal.side_light, pal.side_dark);
            draw_legend(
                buf,
                x0,
                y0 + 1,
                w,
                legend,
                pal.legend,
                pal.face,
                k.spec.homing,
            );
            draw_status_pip(buf, x0, y0 + 1, w, legend, pal.face, tested, chatter, t);
            let right_skirt = theme::blend(pal.skirt_lo, t.well, 0.30);
            for dx in 0..w {
                let fg = if dx + 1 == w {
                    right_skirt
                } else {
                    pal.skirt_lo
                };
                put(buf, x0 + dx, y0 + 2, "▀", fg, t.well);
            }
        }
        TravelStage::Mid => {
            let mid_top = theme::blend(pal.top_hi, pal.pressed_top, 0.5);
            let mid_face = theme::blend(pal.face, pal.pressed_face, 0.5);
            for dx in 0..w {
                put(buf, x0 + dx, y0, "▄", mid_top, t.well);
            }
            draw_sloped_face_row(buf, x0, y0 + 1, w, mid_face, pal.side_light, pal.side_dark);
            draw_legend(
                buf,
                x0,
                y0 + 1,
                w,
                legend,
                pal.legend,
                mid_face,
                k.spec.homing,
            );
            for dx in 0..w {
                put(buf, x0 + dx, y0 + 2, "▀", mid_face, pal.skirt_lo);
            }
        }
        TravelStage::Bottom => {
            let top_rim = theme::blend(t.well, t.actuation_glow, 0.42);
            for dx in 0..w {
                if dx > 0 && dx + 1 < w {
                    put(buf, x0 + dx, y0, "▁", top_rim, t.well);
                } else {
                    put(buf, x0 + dx, y0, " ", t.well, t.well);
                }
            }
            draw_top_bevel(
                buf,
                x0,
                y0 + 1,
                w,
                pal.pressed_top,
                pal.pressed_face,
                pal.pressed_skirt,
                pal.pressed_skirt,
                t.well,
            );
            let side_glow = theme::blend(pal.pressed_skirt, t.actuation_glow, 0.55);
            draw_sloped_face_row(buf, x0, y0 + 2, w, pal.pressed_face, side_glow, side_glow);
            draw_legend(
                buf,
                x0,
                y0 + 2,
                w,
                legend,
                pal.pressed_legend,
                pal.pressed_face,
                k.spec.homing,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_cap_h2(
    buf: &mut Buffer,
    k: PlacedKey,
    pal: CapPalette,
    stage: TravelStage,
    legend: &str,
    tested: bool,
    chatter: bool,
    t: &Theme,
) {
    let (x0, y0, w) = (k.x, k.y, k.w);
    match stage {
        TravelStage::Rest => {
            draw_sloped_face_row(buf, x0, y0, w, pal.face, pal.side_light, pal.side_dark);
            draw_legend(buf, x0, y0, w, legend, pal.legend, pal.face, k.spec.homing);
            draw_status_pip(buf, x0, y0, w, legend, pal.face, tested, chatter, t);
            for dx in 0..w {
                put(buf, x0 + dx, y0 + 1, "▀", pal.skirt_lo, t.well);
            }
        }
        TravelStage::Mid | TravelStage::Bottom => {
            let rim = theme::blend(pal.pressed_top, t.actuation_glow, 0.35);
            for dx in 0..w {
                put(buf, x0 + dx, y0, "▄", rim, t.well);
            }
            draw_sloped_face_row(
                buf,
                x0,
                y0 + 1,
                w,
                pal.pressed_face,
                pal.pressed_skirt,
                t.well,
            );
            draw_legend(
                buf,
                x0,
                y0 + 1,
                w,
                legend,
                pal.pressed_legend,
                pal.pressed_face,
                k.spec.homing,
            );
        }
    }
}

/// Tapered trapezoid top bevel (`▗` / `▖` corners into dark plate).
#[allow(clippy::too_many_arguments)]
fn draw_top_bevel(
    buf: &mut Buffer,
    x0: u16,
    y: u16,
    w: u16,
    top_hi: Color,
    face: Color,
    left_c: Color,
    right_c: Color,
    outside: Color,
) {
    if w >= 4 {
        put(buf, x0, y, "▗", left_c, outside);
        for dx in 1..w - 1 {
            put(buf, x0 + dx, y, "▀", top_hi, face);
        }
        put(buf, x0 + w - 1, y, "▖", right_c, outside);
    } else {
        for dx in 0..w {
            put(buf, x0 + dx, y, "▀", top_hi, face);
        }
    }
}

/// Dish row flanked by crisp half-cell 3D sloped side walls (`▐` left, `▌` right).
fn draw_sloped_face_row(
    buf: &mut Buffer,
    x0: u16,
    y: u16,
    w: u16,
    face: Color,
    left_wall: Color,
    right_wall: Color,
) {
    for dx in 0..w {
        put(buf, x0 + dx, y, " ", face, face);
    }
    if w >= 5 {
        put(buf, x0, y, "▐", face, left_wall);
        put(buf, x0 + w - 1, y, "▌", face, right_wall);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_legend(
    buf: &mut Buffer,
    x0: u16,
    y: u16,
    w: u16,
    legend: &str,
    fg: Color,
    bg: Color,
    homing: bool,
) {
    if legend.is_empty() {
        return;
    }
    let lw = legend.width() as u16;
    let lx = x0 + w.saturating_sub(lw) / 2;
    let mut style = Style::new().fg(fg).bg(bg).add_modifier(Modifier::BOLD);
    if homing {
        style = style.add_modifier(Modifier::UNDERLINED);
    }
    put_str(buf, lx, y, w, legend, style);
}

#[allow(clippy::too_many_arguments)]
fn draw_status_pip(
    buf: &mut Buffer,
    x0: u16,
    y: u16,
    w: u16,
    legend: &str,
    bg: Color,
    tested: bool,
    chatter: bool,
    t: &Theme,
) {
    if w < 5 || (!tested && !chatter) {
        return;
    }
    let lw = legend.width() as u16;
    let lx = x0 + w.saturating_sub(lw) / 2;
    let pip_x = x0 + w - 2;
    if pip_x < lx + lw {
        return;
    }
    if chatter {
        put(buf, pip_x, y, "!", t.chatter, bg);
    } else {
        put(buf, pip_x, y, "·", t.tested_led, bg);
    }
}

fn fit_legend(label: &str, short: Option<&str>, cap_w: u16) -> String {
    let inner = if cap_w >= 5 { cap_w - 2 } else { cap_w };
    if label.width() as u16 <= inner {
        return label.to_string();
    }
    if let Some(s) = short {
        if s.width() as u16 <= inner {
            return s.to_string();
        }
        return truncate(s, inner as usize);
    }
    truncate(label, inner as usize)
}

// ---------------------------------------------------------------- signal inspector

fn draw_inspector(buf: &mut Buffer, area: Rect, app: &App) {
    if area.height == 0 || area.width < 20 {
        return;
    }
    let t = app.theme;

    let left_w = (area.width * 48 / 100).max(40).min(area.width);
    let right_x = area.x + left_w + 2;
    let right_w = area.right().saturating_sub(right_x);

    // Left Row 0: modifier status pills.
    let mut mx = area.x;
    for (name, on) in app.mod_indicators() {
        let label = format!(" {name} ");
        let w = label.width() as u16;
        if mx + w > area.x + left_w {
            break;
        }
        let style = if on {
            Style::new()
                .fg(t.desk)
                .bg(if name == "CAPS" {
                    t.led_caps
                } else {
                    t.panel_accent
                })
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(t.panel_muted).bg(Color::Rgb(28, 30, 34))
        };
        put_str(buf, mx, area.y, w, &label, style);
        mx += w + 1;
    }

    // Left Row 1: selected key deep telemetry.
    if area.height >= 2 {
        let detail = if let Some(ref notice) = app.hid_notice {
            Line::from(vec![
                Span::styled(
                    "HID: ",
                    Style::new().fg(t.chatter).add_modifier(Modifier::BOLD),
                ),
                Span::styled(notice.as_str(), Style::new().fg(t.panel_dim)),
            ])
        } else if let Some(id) = app.selected_key {
            if let Some(st) = app.key_state(id) {
                let hold = st
                    .last_hold_ms
                    .map(|m| format!("{m}ms"))
                    .unwrap_or_else(|| "--".to_string());
                let min_gap = st
                    .min_gap_ms
                    .map(|m| format!("{m}ms"))
                    .unwrap_or_else(|| "--".to_string());
                Line::from(vec![
                    Span::styled(
                        format!("KEY {}", id.to_ascii_uppercase()),
                        Style::new().fg(t.panel_accent).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("  hits {}  hold {hold}  min {min_gap}", st.press_count),
                        Style::new().fg(t.panel_dim),
                    ),
                    if st.chatter_count > 0 {
                        Span::styled(
                            format!("  chatter {}", st.chatter_count),
                            Style::new().fg(t.chatter).add_modifier(Modifier::BOLD),
                        )
                    } else {
                        Span::raw("")
                    },
                ])
            } else {
                Line::from(Span::styled(
                    "Press any key or click a keycap to test",
                    Style::new().fg(t.panel_muted),
                ))
            }
        } else {
            Line::from(Span::styled(
                "Press any key or click a keycap to test",
                Style::new().fg(t.panel_muted),
            ))
        };
        put_line(buf, area.x, area.y + 1, left_w, detail);
    }

    // Left Row 2: concise non-clipped shortcut bar.
    if area.height >= 3 {
        let hint = "^L layout · ^T theme · ^S sound · ^G gfx · ^R reset · ^Q quit";
        let short_hint = "^L layout · ^T theme · ^S sound · ^G gfx · ^Q quit";
        let text = if (hint.width() as u16) <= left_w {
            hint
        } else {
            short_hint
        };
        put_str(
            buf,
            area.x,
            area.y + 2,
            left_w,
            text,
            Style::new().fg(t.panel_muted),
        );
    }

    if right_w >= 24 {
        let div_x = area.x + left_w;
        for y in area.y..area.bottom() {
            put(buf, div_x, y, "│", t.panel_muted, t.desk);
        }

        if app.history.is_empty() {
            put_str(
                buf,
                right_x,
                area.y,
                right_w,
                "RAW SIGNAL STREAM — waiting for input...",
                Style::new().fg(t.panel_muted),
            );
        } else {
            for (i, rec) in app.history.iter().take(area.height as usize).enumerate() {
                let y = area.y + i as u16;
                let (arrow, arrow_color) = match rec.action {
                    KeyAction::Press => (
                        "↓",
                        if rec.is_chatter {
                            t.chatter
                        } else {
                            t.panel_accent
                        },
                    ),
                    KeyAction::Release => ("↑", t.panel_dim),
                    KeyAction::Repeat => ("↻", t.panel_muted),
                };
                let label = app::format_record_label(rec);
                let hex = app::format_record_bytes(rec);
                let metric = if rec.is_chatter {
                    format!("!{}ms", rec.gap_ms.unwrap_or(0))
                } else if let Some(h) = rec.hold_ms {
                    format!("{h}ms")
                } else if let Some(g) = rec.gap_ms {
                    format!("+{g}ms")
                } else {
                    String::new()
                };

                let spans = vec![
                    Span::styled(
                        format!("{:>6} ", app::fmt_ms(rec.at_ms)),
                        Style::new().fg(t.panel_muted),
                    ),
                    Span::styled(
                        format!("{arrow} "),
                        Style::new().fg(arrow_color).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("{label:<11} "),
                        Style::new().fg(if rec.id.is_empty() || rec.is_chatter {
                            t.chatter
                        } else {
                            t.panel_ink
                        }),
                    ),
                    Span::styled(
                        format!("{metric:<7} "),
                        Style::new().fg(if rec.is_chatter {
                            t.chatter
                        } else {
                            t.panel_dim
                        }),
                    ),
                    Span::styled(hex, Style::new().fg(t.panel_accent)),
                ];
                put_line(buf, right_x, y, right_w, Line::from(spans));
            }
        }
    }
}

// ---------------------------------------------------------------- cell helpers

fn fill_rect(buf: &mut Buffer, r: Rect, sym: &str, fg: Color, bg: Color) {
    for y in r.y..r.bottom() {
        for x in r.x..r.right() {
            put(buf, x, y, sym, fg, bg);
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
    if y >= buf.area.height || x >= buf.area.width || max_w == 0 {
        return;
    }
    let clipped = truncate(s, max_w.min(buf.area.width.saturating_sub(x)) as usize);
    if !clipped.is_empty() {
        buf.set_string(x, y, clipped, style);
    }
}

fn put_line(buf: &mut Buffer, x: u16, y: u16, max_w: u16, line: Line<'_>) {
    if y >= buf.area.height || x >= buf.area.width || max_w == 0 {
        return;
    }
    let mut cx = x;
    let limit = x.saturating_add(max_w).min(buf.area.width);
    for span in line.spans {
        if cx >= limit {
            break;
        }
        let rem = limit.saturating_sub(cx);
        let text = truncate(span.content.as_ref(), rem as usize);
        let w = text.width() as u16;
        if w > 0 {
            buf.set_string(cx, y, &text, span.style);
            cx += w;
        }
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::SoundProfile;
    use crate::input::{InputEvent, KeyAction, Mods, SignalSource};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use std::time::Instant;

    fn render_frame(app: &mut App, w: u16, h: u16) -> Buffer {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| draw(f, app)).unwrap();
        t.backend().buffer().clone()
    }

    #[test]
    fn pressing_a_key_physically_moves_its_legend_down_one_row() {
        let mut app = App::new(
            layout::seventy_five(),
            &theme::RETRO_9009,
            SoundProfile::Off,
            45,
        );
        let rest_buf = render_frame(&mut app, 130, 38);
        let plan = plan_unicode_frame(Rect::new(0, 0, 130, 38), &app.layout).unwrap();
        let placed = plan.geom.place(&app.layout);
        let key_k = placed
            .iter()
            .flatten()
            .find(|p| p.spec.id == "k")
            .copied()
            .unwrap();
        assert!(key_k.h >= 3);

        let rest_row1: String = (key_k.x..key_k.x + key_k.w)
            .map(|x| rest_buf[(x, key_k.y + 1)].symbol())
            .collect();
        assert!(
            rest_row1.contains('K'),
            "rest row 1 missing K: {rest_row1:?}"
        );

        app.handle(InputEvent::Key {
            id: "k",
            action: KeyAction::Press,
            mods: Mods::default(),
            bytes: b"\x1b[107;1:1u".to_vec(),
            source: SignalSource::Kitty,
            at: Instant::now(),
        });
        let pressed_buf = render_frame(&mut app, 130, 38);
        let pressed_row2: String = (key_k.x..key_k.x + key_k.w)
            .map(|x| pressed_buf[(x, key_k.y + 2)].symbol())
            .collect();
        assert!(
            pressed_row2.contains('K'),
            "pressed row 2 should contain K after downward travel: {pressed_row2:?}"
        );
        assert_eq!(pressed_buf[(key_k.x, key_k.y)].bg, theme::RETRO_9009.well);
    }

    #[test]
    fn renders_cleanly_across_all_layouts_themes_and_sizes() {
        for layout_id in layout::LAYOUT_IDS {
            for th in theme::ALL {
                let mut app = App::new(
                    layout::by_name(layout_id).unwrap(),
                    th,
                    SoundProfile::Off,
                    45,
                );
                for (w, h) in [(140, 42), (105, 30), (80, 24), (40, 14)] {
                    let _ = render_frame(&mut app, w, h);
                }
            }
        }
    }
}
