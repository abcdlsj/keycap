//! Physical layout definitions and geometry.
//!
//! A layout is a list of rows; each row is a list of key specs. Widths are stored
//! in quarter-units (1u = 4) so 1.25u / 1.5u / 1.75u / 2.25u / 6.25u stay exact
//! without floating point drift.

/// Canonical key identity. Used for press counting and highlight lookup.
pub type KeyId = &'static str;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    /// Ordinary alphanumeric / symbol key.
    Normal,
    /// Shift, Ctrl, Alt, Super, Caps — modifier keys get their own shade.
    Modifier,
    /// Space, Enter, Esc, Backspace, Tab — the "big" keys.
    Accent,
    /// Invisible filler used to align nav clusters.
    Spacer,
}

#[derive(Clone, Copy, Debug)]
pub struct KeySpec {
    pub id: KeyId,
    /// The one legend drawn centred inside the keycap.
    pub label: &'static str,
    /// Legend shown when the cap is too narrow for the full one.
    pub short: Option<&'static str>,
    /// Width in quarter-units.
    pub width: u16,
    pub class: Class,
}

impl KeySpec {
    /// Legend to fall back to when the cap cannot hold the full one.
    const fn short(mut self, s: &'static str) -> Self {
        self.short = Some(s);
        self
    }
}

const fn key(id: KeyId, label: &'static str, width: u16) -> KeySpec {
    KeySpec {
        id,
        label,
        short: None,
        width,
        class: Class::Normal,
    }
}

const fn modkey(id: KeyId, label: &'static str, width: u16) -> KeySpec {
    KeySpec {
        id,
        label,
        short: None,
        width,
        class: Class::Modifier,
    }
}

const fn acckey(id: KeyId, label: &'static str, width: u16) -> KeySpec {
    KeySpec {
        id,
        label,
        short: None,
        width,
        class: Class::Accent,
    }
}

const fn spacer(width: u16) -> KeySpec {
    KeySpec {
        id: "",
        label: "",
        short: None,
        width,
        class: Class::Spacer,
    }
}

/// (id, primary legend)
const LETTERS: [(&str, &str); 26] = [
    ("q", "Q"),
    ("w", "W"),
    ("e", "E"),
    ("r", "R"),
    ("t", "T"),
    ("y", "Y"),
    ("u", "U"),
    ("i", "I"),
    ("o", "O"),
    ("p", "P"),
    ("a", "A"),
    ("s", "S"),
    ("d", "D"),
    ("f", "F"),
    ("g", "G"),
    ("h", "H"),
    ("j", "J"),
    ("k", "K"),
    ("l", "L"),
    ("z", "Z"),
    ("x", "X"),
    ("c", "C"),
    ("v", "V"),
    ("b", "B"),
    ("n", "N"),
    ("m", "M"),
];

const NUM_ROW: [(&str, &str); 10] = [
    ("1", "1"),
    ("2", "2"),
    ("3", "3"),
    ("4", "4"),
    ("5", "5"),
    ("6", "6"),
    ("7", "7"),
    ("8", "8"),
    ("9", "9"),
    ("0", "0"),
];

const FKEYS: [(&str, &str); 12] = [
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

fn letters(text: &str) -> Vec<KeySpec> {
    text.chars()
        .filter_map(|c| LETTERS.iter().find(|(_, l)| l.starts_with(c)).copied())
        .map(|(id, label)| key(id, label, 4))
        .collect()
}

pub struct Layout {
    pub name: &'static str,
    pub rows: Vec<Vec<KeySpec>>,
}

impl Layout {
    /// Total width in quarter-units (all rows are expected to match).
    pub fn width_q(&self) -> u16 {
        self.rows
            .iter()
            .map(|r| r.iter().map(|k| k.width).sum())
            .max()
            .unwrap_or(0)
    }

    pub fn max_keys_in_row(&self) -> u16 {
        self.rows.iter().map(|r| r.len() as u16).max().unwrap_or(0)
    }
}

// ---------------------------------------------------------------- 60%

fn base_rows() -> [Vec<KeySpec>; 5] {
    let number = {
        let mut v = vec![key("grave", "`", 4)];
        v.extend(NUM_ROW.iter().map(|(id, l)| key(id, l, 4)));
        v.push(key("minus", "-", 4));
        v.push(key("equal", "+", 4));
        v.push(acckey("backspace", "Back", 8));
        v
    };

    let qwerty = {
        let mut v = vec![modkey("tab", "Tab", 6)];
        v.extend(letters("QWERTYUIOP"));
        v.push(key("lbracket", "{[", 4));
        v.push(key("rbracket", "}]", 4));
        // Backslash is 1.5u on ANSI, bringing the row to exactly 15u.
        let mut bs = key("backslash", "|\\", 4);
        bs.width = 6;
        v.push(bs);
        v
    };

    let home = {
        let mut v = vec![modkey("capslock", "Caps", 7)];
        v.extend(letters("ASDFGHJKL"));
        v.push(key("semicolon", ":;", 4));
        v.push(key("quote", "\"", 4));
        v.push(acckey("enter", "Return", 9));
        v
    };

    let lower = {
        let mut v = vec![modkey("lshift", "Shift", 9)];
        v.extend(letters("ZXCVBNM"));
        v.push(key("comma", "<", 4));
        v.push(key("period", ">", 4));
        v.push(key("slash", "?/", 4));
        v.push(modkey("rshift", "Shift", 11));
        v
    };

    // 1.25*3 + 6.25 space + 1.25*4 = 15u exactly.
    let bottom = vec![
        modkey("lctrl", "Ctrl", 5),
        modkey("lsuper", "Sup", 5),
        modkey("lalt", "Alt", 5),
        acckey("space", "Spacebar", 25),
        modkey("ralt", "Alt", 5),
        modkey("fn", "Fn", 5),
        modkey("rsuper", "Sup", 5),
        modkey("menu", "Menu", 5).short("Mnu"),
    ];

    [number, qwerty, home, lower, bottom]
}

// ---------------------------------------------------------------- TKL

fn with_nav(mut base: Vec<KeySpec>, tail: Vec<KeySpec>) -> Vec<KeySpec> {
    base.push(spacer(2));
    base.extend(tail);
    base
}

fn tkl() -> Layout {
    let base = base_rows();

    let frow = {
        let mut v = vec![acckey("esc", "Esc", 5)];
        for (id, label) in FKEYS {
            // F10-F12 carry one more character than the single digits.
            let wide = matches!(label, "F10" | "F11" | "F12");
            v.push(acckey(id, label, if wide { 5 } else { 4 }));
        }
        v.push(acckey("prtsc", "PrtSc", 5).short("Prt"));
        v.push(acckey("scrllock", "ScrLk", 5).short("Scr"));
        v.push(acckey("pause", "Pause", 5).short("Pau"));
        v.push(spacer(6));
        v
    };

    Layout {
        name: "TKL 87",
        rows: vec![
            frow,
            with_nav(
                base[0].clone(),
                vec![
                    key("ins", "Ins", 5),
                    key("home", "Home", 5),
                    key("pgup", "PgUp", 5),
                ],
            ),
            with_nav(
                base[1].clone(),
                vec![
                    key("del", "Del", 5),
                    key("end", "End", 5),
                    key("pgdn", "PgDn", 5),
                ],
            ),
            with_nav(
                base[2].clone(),
                vec![spacer(5), key("up", "↑", 5), spacer(5)],
            ),
            with_nav(
                base[3].clone(),
                vec![
                    key("left", "←", 5),
                    key("down", "↓", 5),
                    key("right", "→", 5),
                ],
            ),
            with_nav(base[4].clone(), vec![spacer(15)]),
        ],
    }
}

fn sixty() -> Layout {
    Layout {
        name: "60%",
        rows: base_rows().into_iter().collect(),
    }
}

pub fn by_name(name: &str) -> Option<Layout> {
    let n = name.to_ascii_lowercase();
    match n.as_str() {
        "60" | "60%" | "60pct" => Some(sixty()),
        "tkl" | "87" | "tenkeyless" => Some(tkl()),
        _ => None,
    }
}

// ---------------------------------------------------------------- geometry

/// Gutter between keycaps, in cells.
pub const GUTTER: u16 = 1;

#[derive(Clone, Copy, Debug)]
pub struct Placed {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub spec: KeySpec,
}

#[derive(Clone, Copy, Debug)]
pub struct Geom {
    /// Cells per 1u horizontally.
    pub uw: u16,
    /// Cells per 1u vertically.
    pub uh: u16,
    pub ox: u16,
    pub oy: u16,
}

impl Geom {
    /// Place every key of `layout` into absolute cell coordinates.
    ///
    /// Every row is stretched to the same cell width, so the left and right
    /// edges of the keyboard line up no matter how many keys a row holds.
    pub fn place(&self, layout: &Layout) -> Vec<Vec<Placed>> {
        let row_w = row_width(layout, self.uw);
        layout
            .rows
            .iter()
            .enumerate()
            .map(|(ri, row)| {
                let y = self.oy + ri as u16 * (self.uh + GUTTER);
                let n = row.len() as u16;
                // Cells left for keycaps once the gutters are paid for. Each key
                // takes its proportional share, and the rounding leftover is
                // handed out a whole width class at a time: a class either
                // rounds up or it does not, because a class that mixes reads as
                // a mistake — a letter key one cell narrower than its neighbour
                // is a visible defect, while the same cell on a Spacebar is
                // invisible.
                let body = row_w.saturating_sub(n.saturating_sub(1) * GUTTER);
                let total_q: u32 = row.iter().map(|k| u32::from(k.width)).sum::<u32>().max(1);
                let mut widths: Vec<u16> = row
                    .iter()
                    .map(|k| (u32::from(k.width) * u32::from(body) / total_q) as u16)
                    .collect();
                let left = u32::from(body) - widths.iter().map(|&w| u32::from(w)).sum::<u32>();

                // Distinct widths, widest first, with the keys that share them.
                let mut classes: Vec<(u16, Vec<usize>)> = Vec::new();
                for (i, k) in row.iter().enumerate() {
                    match classes.iter_mut().find(|(w, _)| *w == k.width) {
                        Some((_, idx)) => idx.push(i),
                        None => classes.push((k.width, vec![i])),
                    }
                }
                classes.sort_by_key(|(w, _)| std::cmp::Reverse(*w));

                // Round up the subset of classes whose sizes add up to the
                // leftover, preferring whichever leans hardest on wide keys. A
                // row holds few enough distinct widths for this to be cheap.
                let mut pick: Option<Vec<bool>> = None;
                let mut best = 0u64;
                for mask in 0u64..(1u64 << classes.len()) {
                    let (sum, score) = classes
                        .iter()
                        .enumerate()
                        .filter(|(ci, _)| mask >> ci & 1 == 1)
                        .fold((0u32, 0u64), |(s, sc), (_, (w, idx))| {
                            (s + idx.len() as u32, sc + u64::from(*w) * idx.len() as u64)
                        });
                    if sum == left && (pick.is_none() || score > best) {
                        best = score;
                        pick = Some((0..classes.len()).map(|ci| mask >> ci & 1 == 1).collect());
                    }
                }
                match pick {
                    Some(pick) => {
                        for (ci, on) in pick.iter().enumerate() {
                            if *on {
                                for &i in &classes[ci].1 {
                                    widths[i] += 1;
                                }
                            }
                        }
                    }
                    // No subset adds up exactly, so single cells go out from the
                    // outside of the row inwards, widest keys first.
                    None => {
                        let centre = (row.len() as i32 - 1) / 2;
                        let mut order: Vec<usize> = (0..row.len()).collect();
                        order.sort_by_key(|&i| {
                            (
                                std::cmp::Reverse(row[i].width),
                                std::cmp::Reverse((i as i32 - centre).abs()),
                            )
                        });
                        for &i in order.iter().take(left as usize) {
                            widths[i] += 1;
                        }
                    }
                }
                let mut x = self.ox;
                row.iter()
                    .zip(&widths)
                    .map(|(spec, &w)| {
                        let placed = Placed {
                            x,
                            y,
                            w,
                            h: self.uh,
                            spec: *spec,
                        };
                        x += w + GUTTER;
                        placed
                    })
                    .collect()
            })
            .collect()
    }
}

/// Cell width every row occupies: the quarter widths plus one gutter per key.
fn row_width(layout: &Layout, uw: u16) -> u16 {
    let gutters = layout.max_keys_in_row().saturating_sub(1) * GUTTER;
    layout.width_q() * uw / 4 + gutters
}

/// Cell size of the whole keyboard for a given unit size.
pub fn extent(layout: &Layout, uw: u16, uh: u16) -> (u16, u16) {
    let rows = layout.rows.len() as u16;
    (
        row_width(layout, uw),
        rows * uh + rows.saturating_sub(1) * GUTTER,
    )
}

/// Pick the largest unit size that fits `avail_w` x `avail_h`, preferring taller
/// keycaps over wider ones. Both axes stop where an outlined cap still holds a
/// legend: 3 cells wide is a border plus one character, 3 tall is a border plus
/// one row.
pub fn fit(layout: &Layout, avail_w: u16, avail_h: u16) -> Option<(u16, u16)> {
    for uh in [5u16, 4, 3] {
        for uw in [5u16, 4, 3] {
            let (w, h) = extent(layout, uw, uh);
            if w <= avail_w && h <= avail_h {
                return Some((uw, uh));
            }
        }
    }
    None
}
