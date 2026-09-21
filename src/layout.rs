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
    pub label: &'static str,
    /// Shifted legend, drawn top-left inside the keycap.
    pub sub: Option<&'static str>,
    /// Width in quarter-units.
    pub width: u16,
    pub class: Class,
}

const fn key(id: KeyId, label: &'static str, width: u16) -> KeySpec {
    KeySpec {
        id,
        label,
        sub: None,
        width,
        class: Class::Normal,
    }
}

const fn modkey(id: KeyId, label: &'static str, width: u16) -> KeySpec {
    KeySpec {
        id,
        label,
        sub: None,
        width,
        class: Class::Modifier,
    }
}

const fn acckey(id: KeyId, label: &'static str, width: u16) -> KeySpec {
    KeySpec {
        id,
        label,
        sub: None,
        width,
        class: Class::Accent,
    }
}

const fn spacer(width: u16) -> KeySpec {
    KeySpec {
        id: "",
        label: "",
        sub: None,
        width,
        class: Class::Spacer,
    }
}

const fn shifted(id: KeyId, label: &'static str, sub: &'static str) -> KeySpec {
    KeySpec {
        id,
        label,
        sub: Some(sub),
        width: 4,
        class: Class::Normal,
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

/// (id, legend, shifted legend)
const NUM_ROW: [(&str, &str, &str); 10] = [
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
        let mut v = vec![shifted("grave", "`", "~")];
        v.extend(NUM_ROW.iter().map(|(id, l, s)| shifted(id, l, s)));
        v.push(shifted("minus", "-", "_"));
        v.push(shifted("equal", "=", "+"));
        v.push(acckey("backspace", "Bksp", 8));
        v
    };

    let qwerty = {
        let mut v = vec![modkey("tab", "Tab", 6)];
        v.extend(letters("QWERTYUIOP"));
        v.push(shifted("lbracket", "[", "{"));
        v.push(shifted("rbracket", "]", "}"));
        // Backslash is 1.5u on ANSI, bringing the row to exactly 15u.
        let mut bs = shifted("backslash", "\\", "|");
        bs.width = 6;
        v.push(bs);
        v
    };

    let home = {
        let mut v = vec![modkey("capslock", "Caps", 7)];
        v.extend(letters("ASDFGHJKL"));
        v.push(shifted("semicolon", ";", ":"));
        v.push(shifted("quote", "'", "\""));
        v.push(acckey("enter", "Enter", 9));
        v
    };

    let lower = {
        let mut v = vec![modkey("lshift", "Shift", 9)];
        v.extend(letters("ZXCVBNM"));
        v.push(shifted("comma", ",", "<"));
        v.push(shifted("period", ".", ">"));
        v.push(shifted("slash", "/", "?"));
        v.push(modkey("rshift", "Shift", 11));
        v
    };

    // 1.25*3 + 6.25 space + 1.25*4 = 15u exactly.
    let bottom = vec![
        modkey("lctrl", "Ctrl", 5),
        modkey("lsuper", "Super", 5),
        modkey("lalt", "Alt", 5),
        acckey("space", "", 25),
        modkey("ralt", "Alt", 5),
        modkey("fn", "Fn", 5),
        modkey("rsuper", "Super", 5),
        modkey("menu", "Menu", 5),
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
        let mut v = vec![acckey("esc", "Esc", 4)];
        for (id, label) in FKEYS {
            v.push(acckey(id, label, 4));
        }
        // A touch wider than the F-keys so the three long legends still fit.
        v.push(acckey("prtsc", "PrtSc", 5));
        v.push(acckey("scrllock", "ScrLk", 5));
        v.push(acckey("pause", "Pause", 5));
        v.push(spacer(7));
        v
    };

    Layout {
        name: "TKL 87",
        rows: vec![
            frow,
            with_nav(
                base[0].clone(),
                vec![
                    key("ins", "Ins", 4),
                    key("home", "Home", 4),
                    key("pgup", "PgUp", 4),
                ],
            ),
            with_nav(
                base[1].clone(),
                vec![
                    key("del", "Del", 4),
                    key("end", "End", 4),
                    key("pgdn", "PgDn", 4),
                ],
            ),
            with_nav(
                base[2].clone(),
                vec![spacer(4), key("up", "↑", 4), spacer(4)],
            ),
            with_nav(
                base[3].clone(),
                vec![
                    key("left", "←", 4),
                    key("down", "↓", 4),
                    key("right", "→", 4),
                ],
            ),
            with_nav(base[4].clone(), vec![spacer(12)]),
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
                let total_q: u16 = row.iter().map(|k| k.width).sum();
                // Cells left for keycaps once the gutters are paid for. They are
                // handed out in proportion to each key's quarter width with
                // cumulative rounding, so the row lands exactly on `row_w`.
                let body = row_w.saturating_sub(n.saturating_sub(1) * GUTTER);
                let mut x = self.ox;
                let mut acc: u32 = 0;
                let mut prev = 0u16;
                row.iter()
                    .map(|spec| {
                        acc += spec.width as u32 * body as u32;
                        let edge =
                            ((acc + u32::from(total_q / 2)) / u32::from(total_q.max(1))) as u16;
                        let w = edge.saturating_sub(prev);
                        prev = edge;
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
/// keycaps over wider ones (a 4-cell-tall cap is closest to a real one).
pub fn fit(layout: &Layout, avail_w: u16, avail_h: u16) -> Option<(u16, u16)> {
    for uh in [4u16, 3, 2] {
        for uw in [5u16, 4, 3, 2] {
            let (w, h) = extent(layout, uw, uh);
            if w <= avail_w && h <= avail_h {
                return Some((uw, uh));
            }
        }
    }
    None
}
