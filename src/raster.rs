//! Photorealistic 2.5D PBR-inspired pixel rasterizer for custom CNC mechanical keyboards.
//!
//! Renders a brushed anodized aluminum chassis on a textured desk mat with soft
//! cast shadows, embedded glowing hardware LEDs, recessed switch plate bevels,
//! and sculpted 3D PBT keycaps with concave finger dishes, convex spacebar
//! shading, 3D homing bars, anti-aliased doubleshot legends, and continuous
//! sub-pixel physical travel into darkened switch cavities.
//!
//! Supports fast incremental dirty-region re-rasterization: static desk + CNC
//! case + plate are cached in `base_rgb`, so pressing or rebounding a key only
//! redraws that keycap's padded bounding box (~0.2ms).

use ratatui::style::Color;

use crate::app::{App, KeyState};
use crate::font;
use crate::layout::{KeyRole, KeySpec, Layout};
use crate::theme::{self, CapPalette, Theme};

#[derive(Clone, Copy, Debug)]
pub struct PixelKeyRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Padded dirty/clip region (covers cast shadow + switch well + glow).
    pub dirty_x0: usize,
    pub dirty_y0: usize,
    pub dirty_x1: usize,
    pub dirty_y1: usize,
    pub spec: KeySpec,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct RenderedKeySnap {
    /// Quantized travel (0..=20 steps) so idle keys never re-rasterize.
    travel_q: u8,
    tested: bool,
    chatter: bool,
}

pub struct KeyboardCanvas {
    pub width: usize,
    pub height: usize,
    pub cols: u16,
    pub rows: u16,
    pub tile_px_w: usize,
    pub tile_px_h: usize,
    pub rgb: Vec<u8>,
    base_rgb: Vec<u8>,
    pub keys: Vec<PixelKeyRect>,
    snaps: Vec<RenderedKeySnap>,
    layout_id: &'static str,
    theme_id: &'static str,
    last_caps: bool,
    last_nkro: bool,
    caps_led: (f32, f32, f32),
    nkro_led: (f32, f32, f32),
    led_dirty_rect: (usize, usize, usize, usize),
}

impl KeyboardCanvas {
    pub fn new(
        cols: u16,
        rows: u16,
        cell_px_w: u16,
        cell_px_h: u16,
        layout: &Layout,
        t: &Theme,
    ) -> Self {
        // Choose crisp per-cell pixel dimensions matching the terminal's true
        // cell aspect ratio while capping total width around ~1280px for speed.
        let aspect = if cell_px_w > 0 && cell_px_h > 0 {
            f32::from(cell_px_h) / f32::from(cell_px_w)
        } else {
            2.0
        }
        .clamp(1.4, 2.6);

        let max_w = 1280.0f32;
        let max_h = 560.0f32;
        let mut tw = (max_w / f32::from(cols.max(1))).floor().clamp(6.0, 12.0);
        let mut th = (tw * aspect).round().clamp(12.0, 26.0);
        if th * f32::from(rows) > max_h {
            th = (max_h / f32::from(rows.max(1))).floor().clamp(10.0, 24.0);
            tw = (th / aspect).round().clamp(5.0, 12.0);
        }

        let tile_px_w = tw as usize;
        let tile_px_h = th as usize;
        let width = usize::from(cols) * tile_px_w;
        let height = usize::from(rows) * tile_px_h;

        let mut canvas = Self {
            width,
            height,
            cols,
            rows,
            tile_px_w,
            tile_px_h,
            rgb: vec![0; width * height * 3],
            base_rgb: vec![0; width * height * 3],
            keys: Vec::new(),
            snaps: Vec::new(),
            layout_id: layout.id,
            theme_id: t.id,
            last_caps: false,
            last_nkro: false,
            caps_led: (0.0, 0.0, 0.0),
            nkro_led: (0.0, 0.0, 0.0),
            led_dirty_rect: (0, 0, 0, 0),
        };
        canvas.rebuild_static(layout, t);
        canvas
    }

    pub fn matches(&self, cols: u16, rows: u16, layout_id: &str, theme_id: &str) -> bool {
        self.cols == cols
            && self.rows == rows
            && self.layout_id == layout_id
            && self.theme_id == theme_id
    }

    /// Hit-test a terminal cell click `(rel_col, rel_row)` against exact pixel keycaps.
    pub fn hit_test(&self, rel_col: u16, rel_row: u16) -> Option<&'static str> {
        let px = (f32::from(rel_col) + 0.5) * self.tile_px_w as f32;
        let py = (f32::from(rel_row) + 0.5) * self.tile_px_h as f32;
        self.keys
            .iter()
            .find(|k| px >= k.x && px <= k.x + k.w && py >= k.y && py <= k.y + k.h)
            .map(|k| k.spec.id)
    }

    /// Rebuild the static desk mat + CNC aluminum chassis + switch plate cache.
    fn rebuild_static(&mut self, layout: &Layout, t: &Theme) {
        let w = self.width as f32;
        let h = self.height as f32;

        let total_u_x = f32::from(layout.width_q()) / 4.0;
        let num_rows = layout.rows.len() as f32;
        let f_gap_u = if layout.has_f_row_gap { 0.24 } else { 0.0 };
        let total_u_y = num_rows + f_gap_u;

        // Margin proportions (in key units `1u`).
        let bezel_x_u = 0.36;
        let bezel_top_u = 0.54;
        let bezel_bot_u = 0.34;
        let plate_pad_u = 0.12;
        let desk_pad_x_u = 0.28;
        let desk_pad_y_u = 0.24;

        let span_x_u = total_u_x + (bezel_x_u + plate_pad_u + desk_pad_x_u) * 2.0;
        let span_y_u =
            total_u_y + bezel_top_u + bezel_bot_u + plate_pad_u * 2.0 + desk_pad_y_u * 2.0;

        let unit = (w / span_x_u).min(h / span_y_u).max(20.0);

        let plate_w = total_u_x * unit + plate_pad_u * 2.0 * unit;
        let plate_h = total_u_y * unit + plate_pad_u * 2.0 * unit;
        let case_w = plate_w + bezel_x_u * 2.0 * unit;
        let case_h = plate_h + (bezel_top_u + bezel_bot_u) * unit;

        let case_x = (w - case_w) * 0.5;
        let case_y = (h - case_h) * 0.5 - unit * 0.04;
        let case_r = (unit * 0.24).clamp(8.0, 18.0);

        let plate_x = case_x + bezel_x_u * unit;
        let plate_y = case_y + bezel_top_u * unit;
        let plate_r = (unit * 0.11).clamp(4.0, 9.0);

        let desk = to_rgb(t.desk);
        let desk_shadow = to_rgb(t.desk_shadow);
        let case_hi = to_rgb(t.case_hi);
        let case_body = to_rgb(t.case_body);
        let case_bevel = to_rgb(t.case_bevel);
        let case_shade = to_rgb(t.case_shade);
        let plate_c = to_rgb(t.plate);

        let case_cx = case_x + case_w * 0.5;
        let case_cy = case_y + case_h * 0.5;
        let case_hx = case_w * 0.5;
        let case_hy = case_h * 0.5;

        let plate_cx = plate_x + plate_w * 0.5;
        let plate_cy = plate_y + plate_h * 0.5;
        let plate_hx = plate_w * 0.5;
        let plate_hy = plate_h * 0.5;

        let bevel_w = (unit * 0.08).clamp(2.5, 6.0);
        let shadow_ox = unit * 0.06;
        let shadow_oy = unit * 0.16;
        let shadow_blur = (unit * 0.28).max(6.0);

        // Render desk mat, soft cast shadow, CNC anodized aluminum chassis, and recessed plate.
        for py in 0..self.height {
            let fy = py as f32 + 0.5;
            for px in 0..self.width {
                let fx = px as f32 + 0.5;
                let grain = (hash_noise(px as u32, py as u32) - 0.5) * 3.0;

                // 1. Desk mat + multi-layer soft cast shadow under the CNC chassis.
                let d_shadow = sd_rounded_box(
                    fx - (case_cx + shadow_ox),
                    fy - (case_cy + shadow_oy),
                    case_hx + 1.0,
                    case_hy + 1.0,
                    case_r,
                );
                let mut col = add_grain(desk, grain * 0.7);
                if d_shadow < shadow_blur * 2.2 {
                    let s = if d_shadow <= 0.0 {
                        0.88
                    } else {
                        0.88 * (-d_shadow / (shadow_blur * 0.65)).exp()
                    };
                    col = lerp_rgb(col, desk_shadow, s);
                }

                // 2. CNC Anodized Aluminum Chassis.
                let d_case = sd_rounded_box(fx - case_cx, fy - case_cy, case_hx, case_hy, case_r);
                if d_case < 1.0 {
                    let cov = (0.5 - d_case).clamp(0.0, 1.0);
                    let u_norm = (fx - case_x) / case_w;
                    let v_norm = (fy - case_y) / case_h;

                    // Studio top-left to bottom-right anodized lighting gradient + horizontal brush grain.
                    let brush = (hash_noise((px / 3) as u32, py as u32) - 0.5) * 3.4;
                    let grad = (1.0 - (u_norm * 0.35 + v_norm * 0.65)).clamp(0.0, 1.0);
                    let mut c_col = lerp_rgb(
                        lerp_rgb(case_body, case_shade, 0.25),
                        lerp_rgb(case_body, case_hi, 0.24),
                        grad,
                    );
                    c_col = add_grain(c_col, brush);

                    // Outer chamfered rim: bright top/left catchlight, shaded bottom/right lip.
                    if d_case > -bevel_w {
                        let rim_t = ((d_case + bevel_w) / bevel_w).clamp(0.0, 1.0);
                        let nx = (fx - case_cx) / case_hx.max(1.0);
                        let ny = (fy - case_cy) / case_hy.max(1.0);
                        // Light direction from top-left (-0.5, -0.86)
                        let light = -(nx * 0.45 + ny * 0.88);
                        if light > 0.0 {
                            c_col =
                                lerp_rgb(c_col, case_hi, (rim_t * light * 0.82).clamp(0.0, 0.85));
                        } else {
                            c_col = lerp_rgb(
                                c_col,
                                case_shade,
                                (rim_t * (-light) * 0.78).clamp(0.0, 0.85),
                            );
                        }
                    }

                    // 3. Recessed Switch Plate Cutout (inverse inner CNC chamfer!).
                    let d_plate =
                        sd_rounded_box(fx - plate_cx, fy - plate_cy, plate_hx, plate_hy, plate_r);
                    let inner_chamfer = (unit * 0.075).clamp(2.5, 5.0);
                    if d_plate < inner_chamfer {
                        if d_plate < 0.0 {
                            // Inside the dark recessed mounting plate.
                            let p_cov = (-d_plate).clamp(0.0, 1.0);
                            let mut p_col = add_grain(plate_c, grain * 0.45);
                            // Subtle top inner shadow cast by the aluminum forehead onto the plate.
                            let top_ao = ((fy - plate_y) / (unit * 0.22)).clamp(0.0, 1.0);
                            p_col = lerp_rgb(to_rgb(t.well), p_col, 0.35 + 0.65 * top_ao);
                            c_col = lerp_rgb(c_col, p_col, p_cov);
                        } else {
                            // Inverse bevel: top/left inner wall is in shadow, bottom/right catches light!
                            let b_t = 1.0 - (d_plate / inner_chamfer).clamp(0.0, 1.0);
                            let nx = (fx - plate_cx) / plate_hx.max(1.0);
                            let ny = (fy - plate_cy) / plate_hy.max(1.0);
                            let inv_light = nx * 0.35 + ny * 0.92;
                            if inv_light > 0.0 {
                                c_col = lerp_rgb(
                                    c_col,
                                    case_hi,
                                    (b_t * inv_light * 0.65).clamp(0.0, 0.7),
                                );
                            } else {
                                c_col = lerp_rgb(
                                    c_col,
                                    case_bevel,
                                    (b_t * (-inv_light) * 0.85).clamp(0.0, 0.88),
                                );
                            }
                        }
                    }

                    col = lerp_rgb(col, c_col, cov);
                }

                let idx = (py * self.width + px) * 3;
                self.base_rgb[idx] = col[0];
                self.base_rgb[idx + 1] = col[1];
                self.base_rgb[idx + 2] = col[2];
            }
        }

        // Forehead CNC engraving: model badge + accent brass/anodized inlay + LED labels.
        let forehead_h = bezel_top_u * unit;
        let badge_h = (forehead_h * 0.42).clamp(8.0, 14.0);
        let badge_y = case_y + (forehead_h - badge_h) * 0.52;
        let badge_x = plate_x + unit * 0.06;
        let badge_text = format!("KEYCAP  ·  {}", layout.name.to_ascii_uppercase());
        // Subtle 1px catchlight below engraved text for real CNC milled depth.
        font::draw_text(
            &mut self.base_rgb,
            self.width,
            self.height,
            (0, 0, self.width, self.height),
            badge_x,
            badge_y + 1.0,
            badge_h,
            (badge_h * 0.13).clamp(1.1, 2.0),
            &badge_text,
            case_hi,
            0.35,
        );
        font::draw_text(
            &mut self.base_rgb,
            self.width,
            self.height,
            (0, 0, self.width, self.height),
            badge_x,
            badge_y,
            badge_h,
            (badge_h * 0.13).clamp(1.1, 2.0),
            &badge_text,
            to_rgb(t.case_ink),
            0.78,
        );

        // Decorative anodized accent bar on the forehead (like Mode / Kohaku / Braun hardware).
        let bar_w = (unit * 1.15).clamp(32.0, 88.0);
        let bar_h = (forehead_h * 0.18).clamp(3.0, 6.0);
        let bar_x = case_cx - bar_w * 0.5;
        let bar_y = case_y + (forehead_h - bar_h) * 0.5;
        draw_recessed_bar(
            &mut self.base_rgb,
            self.width,
            self.height,
            bar_x,
            bar_y,
            bar_w,
            bar_h,
            to_rgb(t.accent_esc.face),
            case_hi,
            case_bevel,
        );

        // Embedded hardware LED positions on right forehead (CAPS & NKRO).
        let led_r = (forehead_h * 0.15).clamp(2.8, 5.2);
        let led_y = case_y + forehead_h * 0.50;
        let nkro_x = plate_x + plate_w - unit * 0.22;
        let caps_x = nkro_x - unit * 1.15;
        self.caps_led = (caps_x, led_y, led_r);
        self.nkro_led = (nkro_x, led_y, led_r);

        let led_lbl_h = (forehead_h * 0.32).clamp(7.0, 11.0);
        let led_lbl_y = case_y + (forehead_h - led_lbl_h) * 0.54;
        let caps_w = font::measure_text("CAPS", led_lbl_h);
        let nkro_w = font::measure_text("NKRO", led_lbl_h);
        font::draw_text(
            &mut self.base_rgb,
            self.width,
            self.height,
            (0, 0, self.width, self.height),
            caps_x - led_r - 5.0 - caps_w,
            led_lbl_y,
            led_lbl_h,
            (led_lbl_h * 0.13).clamp(1.0, 1.6),
            "CAPS",
            to_rgb(t.case_ink_dim),
            0.85,
        );
        font::draw_text(
            &mut self.base_rgb,
            self.width,
            self.height,
            (0, 0, self.width, self.height),
            nkro_x - led_r - 5.0 - nkro_w,
            led_lbl_y,
            led_lbl_h,
            (led_lbl_h * 0.13).clamp(1.0, 1.6),
            "NKRO",
            to_rgb(t.case_ink_dim),
            0.85,
        );

        let led_pad = (led_r * 3.8).ceil() as usize;
        let lx0 = ((caps_x as usize).saturating_sub(led_pad)).min(self.width);
        let ly0 = ((led_y as usize).saturating_sub(led_pad)).min(self.height);
        let lx1 = ((nkro_x as usize) + led_pad).min(self.width);
        let ly1 = ((led_y as usize) + led_pad).min(self.height);
        self.led_dirty_rect = (lx0, ly0, lx1.saturating_sub(lx0), ly1.saturating_sub(ly0));

        // Compute exact pixel rects for every keycap on the layout.
        self.keys.clear();
        self.snaps.clear();
        let gap = (unit * 0.055).clamp(2.0, 4.0);
        let key_ox = plate_x + plate_pad_u * unit;
        let mut cur_y = plate_y + plate_pad_u * unit;

        for (ri, row) in layout.rows.iter().enumerate() {
            if ri == 1 && layout.has_f_row_gap {
                cur_y += f_gap_u * unit;
            }
            let mut cur_x = key_ox;
            for spec in row {
                let slot_w = (f32::from(spec.width) / 4.0) * unit;
                if spec.role != KeyRole::Spacer {
                    let kx = cur_x + gap * 0.5;
                    let ky = cur_y + gap * 0.5;
                    let kw = (slot_w - gap).max(8.0);
                    let kh = (unit - gap).max(8.0);
                    let pad = (unit * 0.18).ceil() as usize;
                    let dx0 = (kx.floor() as isize - pad as isize).max(0) as usize;
                    let dy0 = (ky.floor() as isize - pad as isize).max(0) as usize;
                    let dx1 = ((kx + kw).ceil() as usize + pad).min(self.width);
                    let dy1 = ((ky + kh).ceil() as usize + pad + 4).min(self.height);
                    self.keys.push(PixelKeyRect {
                        x: kx,
                        y: ky,
                        w: kw,
                        h: kh,
                        dirty_x0: dx0,
                        dirty_y0: dy0,
                        dirty_x1: dx1,
                        dirty_y1: dy1,
                        spec: *spec,
                    });
                    self.snaps.push(RenderedKeySnap {
                        travel_q: 255, // force initial draw
                        tested: false,
                        chatter: false,
                    });
                }
                cur_x += slot_w;
            }
            cur_y += unit;
        }

        // Initialize framebuffer from static base.
        self.rgb.copy_from_slice(&self.base_rgb);
        self.draw_leds(t, false, false);
    }

    /// Update only keys & LEDs whose visual state changed since the last frame.
    /// Returns a list of dirty pixel rectangles `(x, y, w, h)` to transmit.
    pub fn sync(&mut self, app: &App, force_all: bool) -> Vec<(usize, usize, usize, usize)> {
        let t = app.theme;
        let mut dirty: Vec<(usize, usize, usize, usize)> = Vec::new();

        if force_all {
            self.rgb.copy_from_slice(&self.base_rgb);
        }

        // 1. Update hardware LEDs if changed (or full redraw).
        let caps_on = app.caps_lock;
        let nkro_on = app.current_nkro() > 0;
        if force_all || caps_on != self.last_caps || nkro_on != self.last_nkro {
            if !force_all {
                self.restore_base_rect(
                    self.led_dirty_rect.0,
                    self.led_dirty_rect.1,
                    self.led_dirty_rect.2,
                    self.led_dirty_rect.3,
                );
            }
            self.draw_leds(t, caps_on, nkro_on);
            self.last_caps = caps_on;
            self.last_nkro = nkro_on;
            if !force_all && self.led_dirty_rect.2 > 0 && self.led_dirty_rect.3 > 0 {
                dirty.push(self.led_dirty_rect);
            }
        }

        // 2. Collect all keycaps whose quantized travel / tested / chatter changed.
        let mut changed_rects: Vec<(usize, usize, usize, usize)> = Vec::new();
        for i in 0..self.keys.len() {
            let k = self.keys[i];
            let state = app.key_state(k.spec.id);
            let travel = state.map(|s| s.travel).unwrap_or(0.0).clamp(0.0, 1.0);
            let snap = RenderedKeySnap {
                travel_q: (travel * 12.0).round() as u8,
                tested: state.is_some_and(|s| s.tested),
                chatter: state.is_some_and(|s| s.chatter_count > 0),
            };
            if !force_all && self.snaps[i] == snap {
                continue;
            }
            self.snaps[i] = snap;
            if !force_all {
                changed_rects.push((k.dirty_x0, k.dirty_y0, k.dirty_x1, k.dirty_y1));
            }
        }

        if force_all {
            let full_clip = (0, 0, self.width, self.height);
            for i in 0..self.keys.len() {
                let k = self.keys[i];
                render_keycap(
                    &mut self.rgb,
                    self.width,
                    self.height,
                    k,
                    app.key_state(k.spec.id),
                    t,
                    full_clip,
                );
            }
            dirty.clear();
            dirty.push((0, 0, self.width, self.height));
        } else if !changed_rects.is_empty() {
            // Restore static base only inside each changed rect, then composite
            // every overlapping keycap strictly clipped to that rect in painter's
            // order — pixel-identical to a full render with zero neighbor clipping!
            for &(x0, y0, x1, y1) in &changed_rects {
                let rw = x1.saturating_sub(x0);
                let rh = y1.saturating_sub(y0);
                if rw == 0 || rh == 0 {
                    continue;
                }
                self.restore_base_rect(x0, y0, rw, rh);
                for &k in &self.keys {
                    if k.dirty_x1 > x0 && k.dirty_x0 < x1 && k.dirty_y1 > y0 && k.dirty_y0 < y1 {
                        render_keycap(
                            &mut self.rgb,
                            self.width,
                            self.height,
                            k,
                            app.key_state(k.spec.id),
                            t,
                            (x0, y0, x1, y1),
                        );
                    }
                }
                dirty.push((x0, y0, rw, rh));
            }
        }

        dirty
    }

    fn restore_base_rect(&mut self, x: usize, y: usize, w: usize, h: usize) {
        let x1 = (x + w).min(self.width);
        let y1 = (y + h).min(self.height);
        for py in y..y1 {
            let row_start = (py * self.width + x) * 3;
            let row_end = (py * self.width + x1) * 3;
            self.rgb[row_start..row_end].copy_from_slice(&self.base_rgb[row_start..row_end]);
        }
    }

    fn draw_leds(&mut self, t: &Theme, caps_on: bool, nkro_on: bool) {
        draw_hardware_led(
            &mut self.rgb,
            self.width,
            self.height,
            self.caps_led,
            caps_on,
            to_rgb(t.led_caps),
            to_rgb(t.led_off),
            to_rgb(t.case_bevel),
        );
        draw_hardware_led(
            &mut self.rgb,
            self.width,
            self.height,
            self.nkro_led,
            nkro_on,
            to_rgb(t.led_active),
            to_rgb(t.led_off),
            to_rgb(t.case_bevel),
        );
    }
}

// ---------------------------------------------------------------- PBR keycap shader

fn effective_palette(role: KeyRole, state: Option<&KeyState>, t: &Theme) -> CapPalette {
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
        pal.side_light = theme::blend(pal.side_light, t.chatter, 0.32);
        pal.skirt_hi = theme::blend(pal.skirt_hi, t.chatter, 0.25);
    } else if tested {
        pal.top_hi = theme::blend(pal.top_hi, t.tested_tint, 0.18);
        pal.face = theme::blend(pal.face, t.tested_tint, 0.14);
        pal.side_light = theme::blend(pal.side_light, t.tested_tint, 0.14);
    }

    pal
}

fn render_keycap(
    rgb: &mut [u8],
    buf_w: usize,
    buf_h: usize,
    k: PixelKeyRect,
    state: Option<&KeyState>,
    t: &Theme,
    clip_bounds: (usize, usize, usize, usize),
) {
    let pal = effective_palette(k.spec.role, state, t);
    let travel = state.map(|s| s.travel).unwrap_or(0.0).clamp(0.0, 1.0);
    let tested = state.is_some_and(|s| s.tested);
    let chatter = state.is_some_and(|s| s.chatter_count > 0);

    let well_c = to_rgb(t.well);
    let glow_c = to_rgb(if chatter { t.chatter } else { t.actuation_glow });
    let top_hi = to_rgb(pal.top_hi);
    let face_c = to_rgb(pal.face);
    let side_l = to_rgb(pal.side_light);
    let side_r = to_rgb(pal.side_dark);
    let skirt_hi = to_rgb(pal.skirt_hi);
    let skirt_lo = to_rgb(pal.skirt_lo);
    let legend_c = lerp_rgb(to_rgb(pal.legend), to_rgb(pal.pressed_legend), travel);

    // Physical travel in pixels (smooth downward plunge into the switch socket).
    let max_travel = (k.h * 0.21).clamp(6.0, 12.0);
    let dy = travel * max_travel;

    // 1. Fixed dark switch socket cavity (slightly inset inside the keycap slot).
    let well_cx = k.x + k.w * 0.5;
    let well_cy = k.y + k.h * 0.5;
    let well_hx = k.w * 0.5;
    let well_hy = k.h * 0.5;
    let outer_r = (k.h * 0.13).clamp(3.0, 7.5);

    // 2. Outer sculpted PBT skirt moves down and compresses slightly at bottom-out.
    let cap_top = k.y + dy * 0.92;
    let cap_bot = (k.y + k.h + dy * 0.16).min(k.y + k.h + 1.5);
    let cap_h = (cap_bot - cap_top).max(6.0);
    let cap_cx = k.x + k.w * 0.5;
    let cap_cy = cap_top + cap_h * 0.5;
    let cap_hx = k.w * 0.5 - 0.5;
    let cap_hy = cap_h * 0.5;

    // 3. Inner concave finger dish (Cherry/GMK asymmetric taper: taller front skirt!).
    let side_inset = (k.h * 0.135).clamp(3.5, 9.0);
    let top_inset = (k.h * 0.085).clamp(2.2, 5.5);
    let bot_inset = (k.h * (0.24 - 0.12 * travel)).clamp(2.8, 14.0);
    let dish_x0 = k.x + side_inset;
    let dish_x1 = (k.x + k.w - side_inset).max(dish_x0 + 4.0);
    let dish_y0 = cap_top + top_inset;
    let dish_y1 = (cap_bot - bot_inset).max(dish_y0 + 4.0);
    let dish_w = dish_x1 - dish_x0;
    let dish_h = dish_y1 - dish_y0;
    let dish_cx = (dish_x0 + dish_x1) * 0.5;
    let dish_cy = (dish_y0 + dish_y1) * 0.5;
    let dish_hx = dish_w * 0.5;
    let dish_hy = dish_h * 0.5;
    let dish_r = (k.h * 0.095).clamp(2.2, 5.5);

    // Dynamic cast shadow shrinks as the cap bottoms out onto the plate.
    let sh_ox = 1.6 * (1.0 - travel * 0.75);
    let sh_oy = (k.h * 0.12).clamp(3.5, 7.0) * (1.0 - travel * 0.85);
    let sh_blur = (k.h * 0.09).clamp(2.5, 5.0) * (1.0 - travel * 0.55);

    // Ambient occlusion darkening when plunged down between neighboring keys.
    let press_ao = 1.0 - travel * 0.24;
    let is_space = k.spec.id == "space";

    let px_start = k.dirty_x0.max(clip_bounds.0);
    let py_start = k.dirty_y0.max(clip_bounds.1);
    let px_end = k.dirty_x1.min(clip_bounds.2);
    let py_end = k.dirty_y1.min(clip_bounds.3);

    for py in py_start..py_end {
        let fy = py as f32 + 0.5;
        for px in px_start..px_end {
            let fx = px as f32 + 0.5;
            let idx = (py * buf_w + px) * 3;
            let mut col = [rgb[idx], rgb[idx + 1], rgb[idx + 2]];

            // A. Fixed recessed switch well + subtle top-cavity depth when depressed.
            let d_well = sd_rounded_box(fx - well_cx, fy - well_cy, well_hx, well_hy, outer_r);
            if d_well < 1.0 {
                let w_cov = (0.5 - d_well).clamp(0.0, 1.0);
                // Deep dark socket cavity, slightly lighter near bottom inner edge.
                let cavity_v = ((fy - k.y) / k.h).clamp(0.0, 1.0);
                let cav = lerp_rgb(well_c, scale_rgb(well_c, 1.35), cavity_v * 0.35);
                col = lerp_rgb(col, cav, w_cov * 0.92);
            }

            // B. Cast drop shadow on the switch plate beneath the resting cap.
            if sh_blur > 0.4 {
                let d_sh = sd_rounded_box(
                    fx - (cap_cx + sh_ox),
                    fy - (cap_cy + sh_oy),
                    cap_hx,
                    cap_hy,
                    outer_r,
                );
                if d_sh < sh_blur * 2.0 {
                    let s_alpha = if d_sh <= 0.0 {
                        0.72 * (1.0 - travel * 0.4)
                    } else {
                        0.72 * (1.0 - travel * 0.4) * (-d_sh / (sh_blur * 0.6)).exp()
                    };
                    col = lerp_rgb(col, [4, 4, 6], s_alpha);
                }
            }

            // C. Subtle south-facing actuation LED halo inside the recessed well when pressed!
            if travel > 0.08 {
                let d_glow = sd_rounded_box(
                    fx - cap_cx,
                    fy - (cap_cy + 1.5),
                    cap_hx + 0.5,
                    cap_hy + 0.5,
                    outer_r,
                );
                if d_glow > -1.0 && d_glow < 6.5 {
                    let bottom_bias = ((fy - cap_top) / cap_h).clamp(0.15, 1.0);
                    let g = travel * bottom_bias * 0.68 * (-d_glow.max(0.0) / 2.2).exp();
                    col = lerp_rgb(col, glow_c, g.clamp(0.0, 0.75));
                }
            }

            // D. Sculpted 3D Keycap Body (Sloped 4-Plane Skirt + Concave Finger Dish).
            let d_outer = sd_rounded_box(fx - cap_cx, fy - cap_cy, cap_hx, cap_hy, outer_r);
            if d_outer < 1.0 {
                let cov = (0.5 - d_outer).clamp(0.0, 1.0);
                let grain = (hash_noise(px as u32, py as u32) - 0.5) * 3.0;

                // Determine 4-plane 3D slope color from direction relative to inner dish.
                let dx_dish = if fx < dish_x0 {
                    (fx - dish_x0) / side_inset.max(1.0) // -1..0 (left slope)
                } else if fx > dish_x1 {
                    (fx - dish_x1) / side_inset.max(1.0) // 0..1 (right slope)
                } else {
                    0.0
                };
                let dy_dish = if fy < dish_y0 {
                    (fy - dish_y0) / top_inset.max(1.0) // -1..0 (top slope)
                } else if fy > dish_y1 {
                    (fy - dish_y1) / bot_inset.max(1.0) // 0..1 (front skirt!)
                } else {
                    0.0
                };

                // Blend smoothly across the 4 sloped planes so corners form mitered 3D bevels!
                let mut cap_col = if dy_dish > 0.0 && dy_dish >= dx_dish.abs() * 0.85 {
                    // Front 3D skirt (tallest shaded wall, darker toward base & right corner).
                    let t_down = dy_dish.clamp(0.0, 1.0);
                    let right_shade = ((fx - k.x) / k.w).clamp(0.0, 1.0);
                    let front = lerp_rgb(skirt_hi, skirt_lo, t_down * 0.85 + right_shade * 0.22);
                    if dx_dish < 0.0 {
                        lerp_rgb(front, side_l, (-dx_dish * 0.35).clamp(0.0, 0.35))
                    } else if dx_dish > 0.0 {
                        lerp_rgb(front, skirt_lo, (dx_dish * 0.45).clamp(0.0, 0.45))
                    } else {
                        front
                    }
                } else if dy_dish < 0.0 && (-dy_dish) >= dx_dish.abs() * 0.85 {
                    // Top sloped catchlight bevel.
                    let t_up = (-dy_dish).clamp(0.0, 1.0);
                    let top = lerp_rgb(face_c, top_hi, 0.35 + t_up * 0.65);
                    if dx_dish > 0.0 {
                        lerp_rgb(top, side_r, (dx_dish * 0.35).clamp(0.0, 0.35))
                    } else {
                        top
                    }
                } else if dx_dish < 0.0 {
                    // Left sunlit 3D sloped wall.
                    let t_l = (-dx_dish).clamp(0.0, 1.0);
                    let vert_shade = ((fy - cap_top) / cap_h).clamp(0.0, 1.0);
                    lerp_rgb(
                        lerp_rgb(face_c, side_l, 0.45 + t_l * 0.55),
                        skirt_hi,
                        vert_shade * 0.32,
                    )
                } else if dx_dish > 0.0 {
                    // Right shaded 3D sloped wall.
                    let t_r = dx_dish.clamp(0.0, 1.0);
                    let vert_shade = ((fy - cap_top) / cap_h).clamp(0.0, 1.0);
                    lerp_rgb(
                        lerp_rgb(face_c, side_r, 0.45 + t_r * 0.55),
                        skirt_lo,
                        vert_shade * 0.38,
                    )
                } else {
                    face_c
                };

                // E. Inner Sculpted Finger Dish (Concave for normal keys, Convex for Spacebar!).
                let d_dish = sd_rounded_box(fx - dish_cx, fy - dish_cy, dish_hx, dish_hy, dish_r);
                if d_dish < 1.5 {
                    let u = ((fx - dish_cx) / dish_hx.max(1.0)).clamp(-1.0, 1.0);
                    let v = ((fy - dish_cy) / dish_hy.max(1.0)).clamp(-1.0, 1.0);

                    let dish_col = if is_space {
                        // Convex PBT spacebar: bright horizontal highlight crest near upper middle.
                        let crest = (1.0 - (v + 0.18).abs() * 1.15).clamp(0.0, 1.0);
                        let shade = (v * 0.5 + 0.5).clamp(0.0, 1.0);
                        let base = lerp_rgb(face_c, top_hi, crest * 0.42);
                        lerp_rgb(base, skirt_hi, shade * 0.18)
                    } else {
                        // Concave cylindrical/spherical scoop: subtle top-left inner shadow,
                        // soft lower-right light catch on the opposite inner curve!
                        let scoop = (u * 0.30 + v * 0.58).clamp(-1.0, 1.0);
                        let center_dip = (1.0 - (u * u * 0.35 + v * v * 0.45)).clamp(0.0, 1.0);
                        let mut dcol = if scoop > 0.0 {
                            lerp_rgb(face_c, top_hi, scoop * 0.28)
                        } else {
                            lerp_rgb(face_c, side_r, (-scoop) * 0.18)
                        };
                        dcol = lerp_rgb(dcol, side_r, center_dip * 0.04);
                        dcol
                    };

                    // Crisp 1.2px specular ridge where the concave dish meets the sloped walls.
                    let rim = (1.0 - (d_dish.abs() / 1.35)).clamp(0.0, 1.0);
                    let rim_light = (-(u * 0.35 + v * 0.85) * 0.5 + 0.5).clamp(0.0, 1.0);
                    let dish_cov = (0.75 - d_dish).clamp(0.0, 1.0);
                    cap_col = lerp_rgb(cap_col, dish_col, dish_cov);
                    cap_col = lerp_rgb(cap_col, top_hi, rim * rim_light * 0.42);
                }

                // Subtle outer edge contact darkening so keycaps separate crisply.
                if d_outer > -1.3 {
                    let edge_t = ((d_outer + 1.3) / 1.3).clamp(0.0, 1.0);
                    cap_col = lerp_rgb(cap_col, well_c, edge_t * 0.28);
                }

                // Apply matte PBT grain + ambient occlusion depression darkening.
                cap_col = scale_rgb(add_grain(cap_col, grain * 0.65), press_ao);

                // Subtle bottom-edge backlight reflection on the skirt when pressed.
                if travel > 0.25 && dy_dish > 0.55 {
                    cap_col = lerp_rgb(cap_col, glow_c, travel * (dy_dish - 0.55) * 0.35);
                }

                col = lerp_rgb(col, cap_col, cov);
            }

            rgb[idx] = col[0];
            rgb[idx + 1] = col[1];
            rgb[idx + 2] = col[2];
        }
    }

    // F. Tactile 3D molded homing bars on F and J.
    if k.spec.homing && dish_w >= 14.0 && dish_h >= 14.0 {
        let bar_w = (dish_w * 0.40).clamp(7.0, 16.0);
        let bx0 = ((dish_cx - bar_w * 0.5).round() as usize).max(clip_bounds.0);
        let bx1 = ((dish_cx + bar_w * 0.5).round() as usize).min(clip_bounds.2);
        let by = (dish_y1 - (dish_h * 0.15).clamp(2.5, 5.0)).round() as usize;
        let hi = scale_rgb(top_hi, press_ao);
        let lo = scale_rgb(skirt_hi, press_ao);
        for px in bx0..bx1.min(buf_w) {
            if by >= clip_bounds.1 && by < clip_bounds.3 && by < buf_h {
                blend_pixel(rgb, buf_w, px, by, hi, 0.85);
            }
            if by + 1 >= clip_bounds.1 && by + 1 < clip_bounds.3 && by + 1 < buf_h {
                blend_pixel(rgb, buf_w, px, by + 1, lo, 0.82);
            }
        }
    }

    // G. Anti-aliased doubleshot legends (clipped to both dish & dirty rect!).
    let cx0 = (dish_x0.floor().max(0.0) as usize).max(clip_bounds.0);
    let cy0 = (dish_y0.floor().max(0.0) as usize).max(clip_bounds.1);
    let cx1 = (dish_x1.ceil().max(0.0) as usize).min(clip_bounds.2);
    let cy1 = (dish_y1.ceil().max(0.0) as usize).min(clip_bounds.3);
    if cx1 > cx0 && cy1 > cy0 {
        let clip = (cx0, cy0, cx1 - cx0, cy1 - cy0);
        draw_key_legends(
            rgb, buf_w, buf_h, clip, k.spec, dish_x0, dish_y0, dish_w, dish_h, legend_c,
        );
    }

    // H. Subtle verified/chatter micro-indicator pip in bottom-right of the dish.
    if (tested || chatter) && dish_w >= 14.0 && dish_h >= 12.0 {
        let pip_r = (k.h * 0.055).clamp(1.8, 3.0);
        let pip_x = dish_x1 - pip_r - 2.5;
        let pip_y = dish_y1 - pip_r - 2.2;
        let pip_c = to_rgb(if chatter { t.chatter } else { t.tested_led });
        draw_soft_dot_clipped(
            rgb,
            buf_w,
            buf_h,
            clip_bounds,
            pip_x,
            pip_y,
            pip_r,
            pip_c,
            0.92,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_key_legends(
    rgb: &mut [u8],
    buf_w: usize,
    buf_h: usize,
    clip: (usize, usize, usize, usize),
    spec: KeySpec,
    dx: f32,
    dy: f32,
    dw: f32,
    dh: f32,
    color: [u8; 3],
) {
    if spec.label.is_empty() {
        return;
    }

    let pad_x = (dw * 0.14).clamp(2.5, 7.0);
    let pad_y = (dh * 0.12).clamp(2.0, 5.5);

    if let Some(sub) = spec.sub {
        // Dual-legend key (e.g. "!" above "1", "{" above "[") — classic Cherry/GMK layout!
        let sub_h = (dh * 0.30).clamp(6.5, 11.5);
        let pri_h = (dh * 0.36).clamp(7.5, 13.5);
        let lx = dx + pad_x;
        font::draw_text(
            rgb,
            buf_w,
            buf_h,
            clip,
            lx,
            dy + pad_y,
            sub_h,
            (sub_h * 0.14).clamp(1.0, 1.8),
            sub,
            color,
            0.64,
        );
        font::draw_text(
            rgb,
            buf_w,
            buf_h,
            clip,
            lx,
            dy + dh - pad_y - pri_h,
            pri_h,
            (pri_h * 0.15).clamp(1.1, 2.0),
            spec.label,
            color,
            0.94,
        );
        return;
    }

    let is_single_alpha = spec.role == KeyRole::Alpha
        && spec.label.chars().count() == 1
        && !matches!(spec.id, "up" | "down" | "left" | "right");

    if is_single_alpha {
        // Authentic GMK / Cherry upper-left sculpted alpha legend!
        let lh = (dh * 0.46).clamp(8.5, 17.0);
        let stroke = (lh * 0.155).clamp(1.2, 2.3);
        font::draw_text(
            rgb,
            buf_w,
            buf_h,
            clip,
            dx + pad_x,
            dy + pad_y + 0.5,
            lh,
            stroke,
            spec.label,
            color,
            0.95,
        );
    } else {
        // Modifiers, F-keys, arrows: auto-fit cleanly centered inside the dish.
        let mut lh = (dh * 0.38).clamp(7.0, 14.0);
        let max_w = (dw - pad_x * 1.4).max(6.0);
        let mut text = spec.label;
        let mut tw = font::measure_text(text, lh);
        if tw > max_w {
            let scaled = lh * (max_w / tw);
            if scaled >= 6.8 {
                lh = scaled;
                tw = max_w;
            } else if let Some(short) = spec.short {
                text = short;
                tw = font::measure_text(text, lh);
                if tw > max_w {
                    lh = (lh * (max_w / tw)).max(6.0);
                    tw = font::measure_text(text, lh);
                }
            } else {
                lh = scaled.max(6.0);
                tw = font::measure_text(text, lh);
            }
        }
        let lx = dx + (dw - tw) * 0.5;
        let ly = dy + (dh - lh) * 0.5;
        let stroke = (lh * 0.145).clamp(1.0, 2.0);
        font::draw_text(
            rgb, buf_w, buf_h, clip, lx, ly, lh, stroke, text, color, 0.94,
        );
    }
}

// ---------------------------------------------------------------- chassis detail helpers

#[allow(clippy::too_many_arguments)]
fn draw_recessed_bar(
    rgb: &mut [u8],
    buf_w: usize,
    buf_h: usize,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fill: [u8; 3],
    hi: [u8; 3],
    shade: [u8; 3],
) {
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let hx = w * 0.5;
    let hy = h * 0.5;
    let r = hy;
    let x0 = (x - 2.0).max(0.0) as usize;
    let y0 = (y - 2.0).max(0.0) as usize;
    let x1 = ((x + w + 2.0).ceil() as usize).min(buf_w);
    let y1 = ((y + h + 2.0).ceil() as usize).min(buf_h);

    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            let d = sd_rounded_box(fx - cx, fy - cy, hx, hy, r);
            if d < 1.2 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                let v = ((fy - y) / h.max(1.0)).clamp(0.0, 1.0);
                let c = lerp_rgb(lerp_rgb(fill, shade, 0.22), lerp_rgb(fill, hi, 0.25), v);
                blend_pixel(rgb, buf_w, px, py, c, cov * 0.88);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_hardware_led(
    rgb: &mut [u8],
    buf_w: usize,
    buf_h: usize,
    led: (f32, f32, f32),
    on: bool,
    on_color: [u8; 3],
    off_color: [u8; 3],
    bevel: [u8; 3],
) {
    let (cx, cy, r) = led;
    let halo_r = r * 3.4;
    let x0 = ((cx - halo_r).floor() as isize).max(0) as usize;
    let y0 = ((cy - halo_r).floor() as isize).max(0) as usize;
    let x1 = ((cx + halo_r).ceil() as usize).min(buf_w);
    let y1 = ((cy + halo_r).ceil() as usize).min(buf_h);

    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            let dist = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();

            // Soft radial bloom when LED is illuminated.
            if on && dist < halo_r {
                let bloom = 0.52 * (-(dist / (r * 1.45)).powi(2)).exp();
                blend_pixel(rgb, buf_w, px, py, on_color, bloom);
            }
            // Recessed bezel ring around LED lens.
            if dist < r + 1.4 && dist >= r - 0.4 {
                let ring = (1.0 - ((dist - r - 0.4).abs() / 1.0)).clamp(0.0, 1.0);
                blend_pixel(rgb, buf_w, px, py, bevel, ring * 0.72);
            }
            // Glass lens core with specular highlight dot.
            if dist < r + 0.5 {
                let cov = (r + 0.5 - dist).clamp(0.0, 1.0);
                let core = if on {
                    let hot = (1.0 - dist / r).clamp(0.0, 1.0);
                    lerp_rgb(on_color, [255, 252, 240], hot * 0.55)
                } else {
                    let lens = ((fy - (cy - r)) / (2.0 * r)).clamp(0.0, 1.0);
                    lerp_rgb(scale_rgb(off_color, 0.72), off_color, lens)
                };
                blend_pixel(rgb, buf_w, px, py, core, cov);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_soft_dot_clipped(
    rgb: &mut [u8],
    buf_w: usize,
    buf_h: usize,
    clip: (usize, usize, usize, usize),
    cx: f32,
    cy: f32,
    r: f32,
    color: [u8; 3],
    alpha: f32,
) {
    let x0 = ((cx - r - 1.5).floor() as isize).max(clip.0 as isize) as usize;
    let y0 = ((cy - r - 1.5).floor() as isize).max(clip.1 as isize) as usize;
    let x1 = ((cx + r + 1.5).ceil() as usize).min(clip.2).min(buf_w);
    let y1 = ((cy + r + 1.5).ceil() as usize).min(clip.3).min(buf_h);

    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            let dist = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            let cov = (r + 0.6 - dist).clamp(0.0, 1.0) * alpha;
            if cov > 0.01 {
                blend_pixel(rgb, buf_w, px, py, color, cov);
            }
        }
    }
}

// ---------------------------------------------------------------- math & color helpers

#[inline]
fn sd_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let r = r.min(bx).min(by);
    let qx = px.abs() - (bx - r);
    let qy = py.abs() - (by - r);
    let out = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let inside = qx.max(qy).min(0.0);
    out + inside - r
}

#[inline]
fn hash_noise(x: u32, y: u32) -> f32 {
    let mut n = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263);
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0xFF) as f32 / 255.0
}

#[inline]
fn to_rgb(c: Color) -> [u8; 3] {
    match c {
        Color::Rgb(r, g, b) => [r, g, b],
        _ => [180, 180, 180],
    }
}

#[inline]
fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (f32::from(a[0]) + (f32::from(b[0]) - f32::from(a[0])) * t).round() as u8,
        (f32::from(a[1]) + (f32::from(b[1]) - f32::from(a[1])) * t).round() as u8,
        (f32::from(a[2]) + (f32::from(b[2]) - f32::from(a[2])) * t).round() as u8,
    ]
}

#[inline]
fn scale_rgb(c: [u8; 3], s: f32) -> [u8; 3] {
    [
        (f32::from(c[0]) * s).clamp(0.0, 255.0).round() as u8,
        (f32::from(c[1]) * s).clamp(0.0, 255.0).round() as u8,
        (f32::from(c[2]) * s).clamp(0.0, 255.0).round() as u8,
    ]
}

#[inline]
fn add_grain(c: [u8; 3], delta: f32) -> [u8; 3] {
    [
        (f32::from(c[0]) + delta).clamp(0.0, 255.0).round() as u8,
        (f32::from(c[1]) + delta).clamp(0.0, 255.0).round() as u8,
        (f32::from(c[2]) + delta).clamp(0.0, 255.0).round() as u8,
    ]
}

#[inline]
fn blend_pixel(rgb: &mut [u8], buf_w: usize, px: usize, py: usize, src: [u8; 3], alpha: f32) {
    let idx = (py * buf_w + px) * 3;
    rgb[idx] =
        (f32::from(rgb[idx]) + (f32::from(src[0]) - f32::from(rgb[idx])) * alpha).round() as u8;
    rgb[idx + 1] = (f32::from(rgb[idx + 1]) + (f32::from(src[1]) - f32::from(rgb[idx + 1])) * alpha)
        .round() as u8;
    rgb[idx + 2] = (f32::from(rgb[idx + 2]) + (f32::from(src[2]) - f32::from(rgb[idx + 2])) * alpha)
        .round() as u8;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::SoundProfile;
    use crate::input::{InputEvent, KeyAction, Mods, SignalSource};
    use crate::layout;
    use std::time::Instant;

    #[test]
    fn pixel_canvas_renders_and_updates_dirty_region_on_press() {
        let mut app = App::new(
            layout::seventy_five(),
            &theme::RETRO_9009,
            SoundProfile::Off,
            45,
        );
        let mut canvas = KeyboardCanvas::new(110, 24, 10, 20, &app.layout, app.theme);
        let initial = canvas.sync(&app, true);
        assert_eq!(initial.len(), 1);
        let before = canvas.rgb.clone();

        // Idle sync produces zero dirty regions.
        assert!(canvas.sync(&app, false).is_empty());

        app.handle(InputEvent::Key {
            id: "k",
            action: KeyAction::Press,
            mods: Mods::default(),
            bytes: b"\x1b[107;1:1u".to_vec(),
            source: SignalSource::Kitty,
            at: Instant::now(),
        });
        let dirty = canvas.sync(&app, false);
        assert!(!dirty.is_empty(), "pressing K should emit dirty rect(s)");
        assert_ne!(
            canvas.rgb, before,
            "framebuffer pixels must change on press"
        );
    }
}
