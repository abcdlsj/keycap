//! Physical mechanical keyboard layouts, sub-legends, and exact geometry solver.
//!
//! All key widths are specified in quarter-units (1u = 4) so standard ANSI
//! sizes (1u, 1.25u, 1.5u, 1.75u, 2u, 2.25u, 2.75u, 6.25u) align without
//! floating-point drift.

pub type KeyId = &'static str;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeyRole {
    Alpha,
    Modifier,
    AccentEsc,
    AccentEnter,
    Spacer,
}

#[derive(Clone, Copy, Debug)]
pub struct KeySpec {
    pub id: KeyId,
    /// Primary legend (e.g. "Q", "1", "Tab", "Shift").
    pub label: &'static str,
    /// Optional shifted sub-legend shown above primary on sculpted keycaps (e.g. "!" on "1").
    pub sub: Option<&'static str>,
    /// Compact fallback legend for narrow Unicode cells.
    pub short: Option<&'static str>,
    /// Width in quarter-units (1u = 4).
    pub width: u16,
    pub role: KeyRole,
    /// True for F and J homing bars.
    pub homing: bool,
}

impl KeySpec {
    const fn sub(mut self, s: &'static str) -> Self {
        self.sub = Some(s);
        self
    }

    const fn short(mut self, s: &'static str) -> Self {
        self.short = Some(s);
        self
    }

    const fn homing(mut self) -> Self {
        self.homing = true;
        self
    }

    pub fn is_stabilized(&self) -> bool {
        self.width >= 8
    }
}

const fn alpha(id: KeyId, label: &'static str, width: u16) -> KeySpec {
    KeySpec {
        id,
        label,
        sub: None,
        short: None,
        width,
        role: KeyRole::Alpha,
        homing: false,
    }
}

const fn modkey(id: KeyId, label: &'static str, width: u16) -> KeySpec {
    KeySpec {
        id,
        label,
        sub: None,
        short: None,
        width,
        role: KeyRole::Modifier,
        homing: false,
    }
}

const fn esc_key(id: KeyId, label: &'static str, width: u16) -> KeySpec {
    KeySpec {
        id,
        label,
        sub: None,
        short: None,
        width,
        role: KeyRole::AccentEsc,
        homing: false,
    }
}

const fn enter_key(id: KeyId, label: &'static str, width: u16) -> KeySpec {
    KeySpec {
        id,
        label,
        sub: None,
        short: None,
        width,
        role: KeyRole::AccentEnter,
        homing: false,
    }
}

const fn spacer(width: u16) -> KeySpec {
    KeySpec {
        id: "",
        label: "",
        sub: None,
        short: None,
        width,
        role: KeyRole::Spacer,
        homing: false,
    }
}

fn letter_row(chars: &str) -> Vec<KeySpec> {
    const TABLE: [(char, &str, &str); 26] = [
        ('Q', "q", "Q"),
        ('W', "w", "W"),
        ('E', "e", "E"),
        ('R', "r", "R"),
        ('T', "t", "T"),
        ('Y', "y", "Y"),
        ('U', "u", "U"),
        ('I', "i", "I"),
        ('O', "o", "O"),
        ('P', "p", "P"),
        ('A', "a", "A"),
        ('S', "s", "S"),
        ('D', "d", "D"),
        ('F', "f", "F"),
        ('G', "g", "G"),
        ('H', "h", "H"),
        ('J', "j", "J"),
        ('K', "k", "K"),
        ('L', "l", "L"),
        ('Z', "z", "Z"),
        ('X', "x", "X"),
        ('C', "c", "C"),
        ('V', "v", "V"),
        ('B', "b", "B"),
        ('N', "n", "N"),
        ('M', "m", "M"),
    ];
    chars
        .chars()
        .filter_map(|c| TABLE.iter().find(|(k, _, _)| *k == c).copied())
        .map(|(ch, id, label)| {
            let k = alpha(id, label, 4);
            if matches!(ch, 'F' | 'J') {
                k.homing()
            } else {
                k
            }
        })
        .collect()
}

fn number_keys() -> Vec<KeySpec> {
    [
        ("1", "1", "!"),
        ("2", "2", "@"),
        ("3", "3", "#"),
        ("4", "4", "$"),
        ("5", "5", "%"),
        ("6", "6", "^"),
        ("7", "7", "&"),
        ("8", "8", "*"),
        ("9", "9", "("),
        ("0", "0", ")"),
    ]
    .into_iter()
    .map(|(id, label, sub)| alpha(id, label, 4).sub(sub))
    .collect()
}

fn fkeys_range(start: usize, end: usize) -> Vec<KeySpec> {
    const ALL_F: [(&str, &str); 12] = [
        ("f1", "F1"),
        ("f2", "F2"),
        ("f3", "F3"),
        ("f4", "F4"),
        ("f5", "F5"),
        ("f6", "F6"),
        ("f7", "F7"),
        ("f8", "F8"),
        ("f9", "F9"),
        ("f10", "F10"),
        ("f11", "F11"),
        ("f12", "F12"),
    ];
    ALL_F[start..end]
        .iter()
        .map(|&(id, label)| {
            let role = if matches!(id, "f5" | "f6" | "f7" | "f8") {
                KeyRole::Modifier
            } else {
                KeyRole::Alpha
            };
            KeySpec {
                id,
                label,
                sub: None,
                short: None,
                width: 4,
                role,
                homing: false,
            }
        })
        .collect()
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub id: &'static str,
    pub name: &'static str,
    pub rows: Vec<Vec<KeySpec>>,
    /// True when row 0 is a function row that gets a subtle exploded gap below it
    /// in the pixel-rendered CNC view (just like real 75%/TKL custom boards).
    pub has_f_row_gap: bool,
}

impl Layout {
    pub fn width_q(&self) -> u16 {
        self.rows
            .iter()
            .map(|r| r.iter().map(|k| k.width).sum())
            .max()
            .unwrap_or(0)
    }

    pub fn total_keys(&self) -> usize {
        self.rows
            .iter()
            .flatten()
            .filter(|k| k.role != KeyRole::Spacer)
            .count()
    }

    pub fn contains_id(&self, id: &str) -> bool {
        self.rows
            .iter()
            .flatten()
            .any(|k| k.role != KeyRole::Spacer && k.id == id)
    }

    pub fn spec_by_id(&self, id: &str) -> Option<KeySpec> {
        self.rows
            .iter()
            .flatten()
            .find(|k| k.role != KeyRole::Spacer && k.id == id)
            .copied()
    }
}

fn ansi_base_rows(mac_legends: bool) -> [Vec<KeySpec>; 5] {
    let number = {
        let mut v = vec![alpha("grave", "`", 4).sub("~").short("`")];
        v.extend(number_keys());
        v.push(alpha("minus", "-", 4).sub("_").short("-"));
        v.push(alpha("equal", "=", 4).sub("+").short("="));
        v.push(
            modkey(
                "backspace",
                if mac_legends {
                    "⌫ Delete"
                } else {
                    "⌫ Bksp"
                },
                8,
            )
            .short("⌫"),
        );
        v
    };

    let qwerty = {
        let mut v = vec![modkey("tab", "⇥ Tab", 6).short("Tab")];
        v.extend(letter_row("QWERTYUIOP"));
        v.push(alpha("lbracket", "[", 4).sub("{").short("["));
        v.push(alpha("rbracket", "]", 4).sub("}").short("]"));
        v.push(alpha("backslash", "\\", 6).sub("|").short("\\"));
        v
    };

    let home = {
        let mut v = vec![modkey("capslock", "⇪ Caps", 7).short("Caps")];
        v.extend(letter_row("ASDFGHJKL"));
        v.push(alpha("semicolon", ";", 4).sub(":").short(";"));
        v.push(alpha("quote", "'", 4).sub("\"").short("'"));
        v.push(
            enter_key(
                "enter",
                if mac_legends {
                    "↵ Return"
                } else {
                    "↵ Enter"
                },
                9,
            )
            .short("↵"),
        );
        v
    };

    let lower = {
        let mut v = vec![modkey("lshift", "⇧ Shift", 9).short("⇧")];
        v.extend(letter_row("ZXCVBNM"));
        v.push(alpha("comma", ",", 4).sub("<").short(","));
        v.push(alpha("period", ".", 4).sub(">").short("."));
        v.push(alpha("slash", "/", 4).sub("?").short("/"));
        v.push(modkey("rshift", "⇧ Shift", 11).short("⇧"));
        v
    };

    let bottom = if mac_legends {
        vec![
            modkey("fn", "fn", 5),
            modkey("lctrl", "⌃ Ctrl", 5).short("⌃"),
            modkey("lalt", "⌥ Opt", 5).short("⌥"),
            modkey("lsuper", "⌘ Cmd", 5).short("⌘"),
            alpha("space", "", 20),
            modkey("rsuper", "⌘ Cmd", 5).short("⌘"),
            modkey("ralt", "⌥ Opt", 5).short("⌥"),
            modkey("rctrl", "⌃ Ctrl", 5).short("⌃"),
            modkey("menu", "Menu", 5).short("Mnu"),
        ]
    } else {
        vec![
            modkey("lctrl", "Ctrl", 5).short("Ctl"),
            modkey("lsuper", "Super", 5).short("Sup"),
            modkey("lalt", "Alt", 5),
            alpha("space", "", 25),
            modkey("ralt", "Alt", 5),
            modkey("rsuper", "Super", 5).short("Sup"),
            modkey("menu", "Menu", 5).short("Mnu"),
            modkey("rctrl", "Ctrl", 5).short("Ctl"),
        ]
    };

    [number, qwerty, home, lower, bottom]
}

/// 60% ANSI (61 keys, 15u = 60q per row).
pub fn sixty() -> Layout {
    let mut rows = ansi_base_rows(false);
    rows[0][0] = esc_key("esc", "Esc", 4);
    Layout {
        id: "60",
        name: "60% ANSI",
        rows: rows.into_iter().collect(),
        has_f_row_gap: false,
    }
}

/// 75% Compact (84 keys, 16u = 64q per row) — the signature custom mechanical layout.
pub fn seventy_five() -> Layout {
    let base = ansi_base_rows(false);

    let mut frow = vec![esc_key("esc", "Esc", 4)];
    frow.extend(fkeys_range(0, 12));
    frow.push(modkey("prtsc", "Prt", 4));
    frow.push(modkey("ins", "Ins", 4));
    frow.push(modkey("del", "Del", 4));

    let mut r1 = base[0].clone();
    r1.push(modkey("home", "Home", 4).short("Hom"));

    let mut r2 = base[1].clone();
    r2.push(modkey("pgup", "PgUp", 4).short("PgU"));

    let mut r3 = base[2].clone();
    r3.push(modkey("pgdn", "PgDn", 4).short("PgD"));

    let mut r4 = vec![modkey("lshift", "⇧ Shift", 9).short("⇧")];
    r4.extend(letter_row("ZXCVBNM"));
    r4.push(alpha("comma", ",", 4).sub("<").short(","));
    r4.push(alpha("period", ".", 4).sub(">").short("."));
    r4.push(alpha("slash", "/", 4).sub("?").short("/"));
    r4.push(modkey("rshift", "⇧ Shift", 7).short("⇧"));
    r4.push(modkey("up", "↑", 4));
    r4.push(modkey("end", "End", 4));

    let r5 = vec![
        modkey("lctrl", "Ctrl", 5).short("Ctl"),
        modkey("lsuper", "Super", 5).short("Sup"),
        modkey("lalt", "Alt", 5),
        alpha("space", "", 25),
        modkey("ralt", "Alt", 4),
        modkey("fn", "Fn", 4),
        modkey("rctrl", "Ctrl", 4).short("Ctl"),
        modkey("left", "←", 4),
        modkey("down", "↓", 4),
        modkey("right", "→", 4),
    ];

    Layout {
        id: "75",
        name: "75% Custom",
        rows: vec![frow, r1, r2, r3, r4, r5],
        has_f_row_gap: true,
    }
}

/// Mac 75% (84 keys, 16u = 64q per row) with authentic macOS legends.
pub fn mac_75() -> Layout {
    let base = ansi_base_rows(true);

    let mut frow = vec![esc_key("esc", "esc", 4)];
    frow.extend(fkeys_range(0, 12));
    frow.push(modkey("home", "Home", 4).short("Hom"));
    frow.push(modkey("end", "End", 4));
    frow.push(modkey("del", "Del", 4));

    let mut r1 = base[0].clone();
    r1.push(modkey("pgup", "PgUp", 4).short("PgU"));

    let mut r2 = base[1].clone();
    r2.push(modkey("pgdn", "PgDn", 4).short("PgD"));

    let mut r3 = base[2].clone();
    r3.push(modkey("ins", "Ins", 4));

    let mut r4 = vec![modkey("lshift", "⇧ Shift", 9).short("⇧")];
    r4.extend(letter_row("ZXCVBNM"));
    r4.push(alpha("comma", ",", 4).sub("<").short(","));
    r4.push(alpha("period", ".", 4).sub(">").short("."));
    r4.push(alpha("slash", "/", 4).sub("?").short("/"));
    r4.push(modkey("rshift", "⇧", 7));
    r4.push(modkey("up", "↑", 4));
    r4.push(modkey("fn", "fn", 4));

    let r5 = vec![
        modkey("lctrl", "⌃", 5),
        modkey("lalt", "⌥ Opt", 5).short("⌥"),
        modkey("lsuper", "⌘ Cmd", 5).short("⌘"),
        alpha("space", "", 25),
        modkey("rsuper", "⌘", 4),
        modkey("ralt", "⌥", 4),
        modkey("rctrl", "⌃", 4),
        modkey("left", "←", 4),
        modkey("down", "↓", 4),
        modkey("right", "→", 4),
    ];

    Layout {
        id: "mac",
        name: "Mac 75%",
        rows: vec![frow, r1, r2, r3, r4, r5],
        has_f_row_gap: true,
    }
}

/// Tenkeyless ANSI (87 keys, 18.5u = 74q per row) with true F-clusters and nav island.
pub fn tkl() -> Layout {
    let base = ansi_base_rows(false);

    let mut frow = vec![esc_key("esc", "Esc", 4), spacer(4)];
    frow.extend(fkeys_range(0, 4));
    frow.push(spacer(2));
    frow.extend(fkeys_range(4, 8));
    frow.push(spacer(2));
    frow.extend(fkeys_range(8, 12));
    frow.push(spacer(2));
    frow.push(modkey("prtsc", "Prt", 4));
    frow.push(modkey("scrllock", "Scr", 4));
    frow.push(modkey("pause", "Pau", 4));

    let with_nav = |mut left: Vec<KeySpec>, right: Vec<KeySpec>| {
        left.push(spacer(2));
        left.extend(right);
        left
    };

    Layout {
        id: "tkl",
        name: "TKL 87",
        rows: vec![
            frow,
            with_nav(
                base[0].clone(),
                vec![
                    modkey("ins", "Ins", 4),
                    modkey("home", "Home", 4).short("Hom"),
                    modkey("pgup", "PgUp", 4).short("PgU"),
                ],
            ),
            with_nav(
                base[1].clone(),
                vec![
                    modkey("del", "Del", 4),
                    modkey("end", "End", 4),
                    modkey("pgdn", "PgDn", 4).short("PgD"),
                ],
            ),
            with_nav(base[2].clone(), vec![spacer(12)]),
            with_nav(
                base[3].clone(),
                vec![spacer(4), modkey("up", "↑", 4), spacer(4)],
            ),
            with_nav(
                base[4].clone(),
                vec![
                    modkey("left", "←", 4),
                    modkey("down", "↓", 4),
                    modkey("right", "→", 4),
                ],
            ),
        ],
        has_f_row_gap: true,
    }
}

pub const LAYOUT_IDS: [&str; 4] = ["75", "60", "mac", "tkl"];

pub fn by_name(name: &str) -> Option<Layout> {
    match name.to_ascii_lowercase().as_str() {
        "60" | "60%" | "60pct" => Some(sixty()),
        "75" | "75%" | "75pct" => Some(seventy_five()),
        "mac" | "macos" | "apple" => Some(mac_75()),
        "tkl" | "87" | "tenkeyless" => Some(tkl()),
        _ => None,
    }
}

pub fn next_layout(current_id: &str) -> Layout {
    let idx = LAYOUT_IDS
        .iter()
        .position(|&id| id == current_id)
        .unwrap_or(0);
    by_name(LAYOUT_IDS[(idx + 1) % LAYOUT_IDS.len()]).unwrap()
}

// ---------------------------------------------------------------- Unicode cell geometry

pub const GUTTER_X: u16 = 1;
pub const GUTTER_Y: u16 = 0;

#[derive(Clone, Copy, Debug)]
pub struct PlacedKey {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub spec: KeySpec,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geom {
    pub uw: u16,
    pub uh: u16,
    pub ox: u16,
    pub oy: u16,
}

impl Geom {
    /// Place every key in exact terminal cell coordinates.
    ///
    /// Every 1u key across the ENTIRE keyboard receives exactly `self.uw` cells
    /// (so arrows and columns line up strictly vertically), while wider keys
    /// absorb the gutter slack cleanly to keep left and right edges flush.
    pub fn place(&self, layout: &Layout) -> Vec<Vec<PlacedKey>> {
        let row_w = row_width(layout, self.uw);
        let unit_pitch = f32::from(self.uw + GUTTER_X);

        layout
            .rows
            .iter()
            .enumerate()
            .map(|(ri, row)| {
                let y = self.oy + ri as u16 * (self.uh + GUTTER_Y);
                let n = row.len() as u16;
                let body = row_w.saturating_sub(n.saturating_sub(1) * GUTTER_X);

                // Ideal physical width of a key of width `q` quarter-units:
                // occupies `q/4` pitches minus 1 gutter. For `q == 4` (1u), this
                // is always exact `self.uw` on every row!
                let mut widths: Vec<u16> = row
                    .iter()
                    .map(|k| {
                        if k.width == 4 {
                            self.uw
                        } else {
                            let ideal =
                                (f32::from(k.width) / 4.0) * unit_pitch - f32::from(GUTTER_X);
                            (ideal.round().max(1.0)) as u16
                        }
                    })
                    .collect();

                let sum: i32 = widths.iter().map(|&w| i32::from(w)).sum();
                let mut diff = i32::from(body) - sum;

                // Absorb any remaining +/- cell slack into non-1u keys (widest first)
                // so 1u keys never diverge across rows.
                let mut wide: Vec<usize> = (0..row.len()).filter(|&i| row[i].width != 4).collect();
                wide.sort_by_key(|&i| {
                    (
                        row[i].role == KeyRole::Spacer,
                        std::cmp::Reverse(row[i].width),
                    )
                });
                if wide.is_empty() {
                    wide = (0..row.len()).collect();
                }

                let mut step = 0usize;
                while diff != 0 && !wide.is_empty() {
                    let idx = wide[step % wide.len()];
                    let min_w = if row[idx].role == KeyRole::Spacer {
                        1
                    } else {
                        3
                    };
                    if diff > 0 {
                        widths[idx] += 1;
                        diff -= 1;
                    } else if widths[idx] > min_w {
                        widths[idx] -= 1;
                        diff += 1;
                    }
                    step += 1;
                    if step > 256 {
                        break;
                    }
                }

                let mut x = self.ox;
                row.iter()
                    .zip(&widths)
                    .map(|(spec, &w)| {
                        let placed = PlacedKey {
                            x,
                            y,
                            w,
                            h: self.uh,
                            spec: *spec,
                        };
                        x += w + GUTTER_X;
                        placed
                    })
                    .collect()
            })
            .collect()
    }
}

pub fn row_width(layout: &Layout, uw: u16) -> u16 {
    // Physical width of `width_q / 4` units including 1 gutter per unit pitch.
    let pitch = u32::from(uw + GUTTER_X);
    ((u32::from(layout.width_q()) * pitch) / 4).saturating_sub(u32::from(GUTTER_X)) as u16
}

pub fn extent(layout: &Layout, uw: u16, uh: u16) -> (u16, u16) {
    let rows = layout.rows.len() as u16;
    (
        row_width(layout, uw),
        rows * uh + rows.saturating_sub(1) * GUTTER_Y,
    )
}

pub fn fit(layout: &Layout, avail_w: u16, avail_h: u16) -> Option<(u16, u16)> {
    const CANDIDATES: [(u16, u16); 9] = [
        (7, 4),
        (6, 4),
        (5, 4),
        (6, 3),
        (5, 3),
        (4, 3),
        (4, 2),
        (3, 3),
        (3, 2),
    ];
    for (uw, uh) in CANDIDATES {
        let (w, h) = extent(layout, uw, uh);
        if w <= avail_w && h <= avail_h {
            return Some((uw, uh));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_layouts_have_consistent_row_widths() {
        for id in LAYOUT_IDS {
            let layout = by_name(id).unwrap();
            let sums: Vec<u16> = layout
                .rows
                .iter()
                .map(|r| r.iter().map(|k| k.width).sum())
                .collect();
            assert!(
                sums.windows(2).all(|w| w[0] == w[1]),
                "layout {id} has mismatched quarter-unit row widths: {sums:?}"
            );
        }
    }

    #[test]
    fn placed_rows_align_and_never_overlap() {
        for id in LAYOUT_IDS {
            let layout = by_name(id).unwrap();
            for (uw, uh) in [(7, 4), (6, 4), (5, 3), (4, 3)] {
                let g = Geom {
                    uw,
                    uh,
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
                    widths.windows(2).all(|w| w[0] == w[1]),
                    "{id} ({uw}x{uh}): ragged widths {widths:?}"
                );
                for row in &placed {
                    for pair in row.windows(2) {
                        assert!(
                            pair[0].x + pair[0].w < pair[1].x,
                            "{id}: {:?} overlaps {:?}",
                            pair[0].spec.id,
                            pair[1].spec.id
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn unit_keys_across_entire_keyboard_match_exact_uw() {
        for id in LAYOUT_IDS {
            let layout = by_name(id).unwrap();
            for uw in [4u16, 5, 6, 7] {
                let g = Geom {
                    uw,
                    uh: 4,
                    ox: 0,
                    oy: 0,
                };
                for row in g.place(&layout) {
                    for k in row {
                        if k.spec.width == 4 && k.spec.role != KeyRole::Spacer {
                            assert_eq!(
                                k.w, uw,
                                "{id} uw={uw}: key {} got width {}",
                                k.spec.id, k.w
                            );
                        }
                    }
                }
            }
        }
    }
}
