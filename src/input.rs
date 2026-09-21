//! Terminal input: raw byte capture and escape-sequence decoding.
//!
//! We own the reader instead of going through crossterm's event parser, because a
//! keyboard tester has to show the *actual bytes* the keyboard sent — a
//! pre-parsed `KeyEvent` throws that away.

use std::fs::File;
use std::io::Read;
use std::os::unix::io::AsRawFd;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

/// A lone ESC that has not been followed by anything yet is treated as the Escape
/// key after this long.
const ESC_TIMEOUT: Duration = Duration::from_millis(40);
/// Give up on a half-finished sequence after this long and show it as raw bytes.
const SEQ_TIMEOUT: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Mods {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
    pub super_: bool,
}

impl Mods {
    /// Short human-readable form, e.g. `ctrl+shift+`.
    pub fn prefix(&self) -> String {
        let mut s = String::new();
        if self.ctrl {
            s.push_str("ctrl+");
        }
        if self.alt {
            s.push_str("alt+");
        }
        if self.super_ {
            s.push_str("super+");
        }
        if self.shift {
            s.push_str("shift+");
        }
        s
    }
}

pub enum Event {
    Key {
        id: &'static str,
        mods: Mods,
        bytes: Vec<u8>,
    },
    /// Bytes we could not attribute to any key — still worth showing.
    Unknown(Vec<u8>),
}

pub fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

// ---------------------------------------------------------------- decoder

enum Step {
    /// A complete event was produced.
    Done(usize),
    /// Need more bytes before we can decide.
    More,
    /// Not a sequence we understand; drop this many bytes as unknown.
    Junk(usize),
}

pub struct Decoder {
    buf: Vec<u8>,
    pending_since: Option<Instant>,
}

impl Decoder {
    pub fn new() -> Self {
        Self {
            buf: Vec::with_capacity(64),
            pending_since: None,
        }
    }

    pub fn feed(&mut self, data: &[u8], tx: &Sender<Event>) {
        self.buf.extend_from_slice(data);
        self.drain(tx, Instant::now());
    }

    /// Called on every loop tick so a lone ESC is not stuck forever.
    pub fn tick(&mut self, tx: &Sender<Event>) {
        self.drain(tx, Instant::now());
        if self.buf.is_empty() {
            self.pending_since = None;
            return;
        }
        let since = match self.pending_since {
            Some(t) => t,
            None => {
                self.pending_since = Some(Instant::now());
                return;
            }
        };
        // Only a bare ESC is worth flushing on a timer; anything else is a
        // truncated sequence that eventually becomes "unknown".
        if self.buf.len() == 1 && self.buf[0] == 0x1b && since.elapsed() >= ESC_TIMEOUT {
            self.emit(
                Event::Key {
                    id: "esc",
                    mods: Mods::default(),
                    bytes: vec![0x1b],
                },
                tx,
            );
            self.buf.clear();
            self.pending_since = None;
        } else if since.elapsed() >= SEQ_TIMEOUT {
            let junk = std::mem::take(&mut self.buf);
            self.pending_since = None;
            if !junk.is_empty() {
                self.emit(Event::Unknown(junk), tx);
            }
        }
    }

    fn drain(&mut self, tx: &Sender<Event>, now: Instant) {
        loop {
            if self.buf.is_empty() {
                self.pending_since = None;
                return;
            }
            match self.step() {
                Step::Done(n) => {
                    let bytes: Vec<u8> = self.buf.drain(..n).collect();
                    self.pending_since = None;
                    self.emit(classify(&bytes), tx);
                }
                Step::More => {
                    if self.pending_since.is_none() {
                        self.pending_since = Some(now);
                    }
                    return;
                }
                Step::Junk(n) => {
                    let junk: Vec<u8> = self.buf.drain(..n).collect();
                    self.pending_since = None;
                    self.emit(Event::Unknown(junk), tx);
                }
            }
        }
    }

    /// Decide what the buffer currently holds.
    fn step(&self) -> Step {
        let b = &self.buf;
        if b[0] != 0x1b {
            let n = utf8_len(b[0]);
            if b.len() < n {
                return Step::More;
            }
            return Step::Done(n);
        }
        if b.len() == 1 {
            return Step::More;
        }
        match b[1] {
            // SS3: ESC O <final>
            b'O' => {
                if b.len() < 3 {
                    Step::More
                } else {
                    Step::Done(3)
                }
            }
            // CSI: ESC [ <params> <final 0x40..=0x7e>
            b'[' => match (2..b.len()).find(|&i| (0x40..=0x7e).contains(&b[i])) {
                Some(i) => Step::Done(i + 1),
                None if b.len() > 24 => Step::Junk(b.len()),
                None => Step::More,
            },
            // String terminator sequences (OSC/DCS/APC/PM/SOS) end at BEL or ST.
            b']' | b'P' | b'X' | b'^' | b'_' => match find_string_end(b) {
                Some(i) => Step::Done(i),
                None if b.len() > 64 => Step::Junk(b.len()),
                None => Step::More,
            },
            0x1b => Step::Done(1),
            // ESC + one more key: that is Alt.
            c if c >= 0x80 => {
                let n = 1 + utf8_len(c);
                if b.len() < n {
                    Step::More
                } else {
                    Step::Done(n)
                }
            }
            _ => Step::Done(2),
        }
    }

    fn emit(&self, ev: Event, tx: &Sender<Event>) {
        let _ = tx.send(ev);
    }
}

fn utf8_len(first: u8) -> usize {
    match first {
        0x00..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf7 => 4,
        _ => 1,
    }
}

fn find_string_end(b: &[u8]) -> Option<usize> {
    (2..b.len())
        .find(|&i| b[i] == 0x07 || (b[i] == 0x5c && b[i - 1] == 0x1b))
        .map(|i| i + 1)
}

// ---------------------------------------------------------------- classification

fn classify(raw: &[u8]) -> Event {
    let (id, mods) = interpret(raw);
    match id {
        Some(id) => Event::Key {
            id,
            mods,
            bytes: raw.to_vec(),
        },
        None => Event::Unknown(raw.to_vec()),
    }
}

fn interpret(raw: &[u8]) -> (Option<&'static str>, Mods) {
    if raw.is_empty() {
        return (None, Mods::default());
    }
    if raw[0] != 0x1b {
        return plain(raw);
    }
    if raw.len() == 1 {
        return (Some("esc"), Mods::default());
    }
    match raw[1] {
        b'O' => ss3(raw[2], Mods::default()),
        b'[' => csi(raw),
        b']' | b'P' | b'X' | b'^' | b'_' => (None, Mods::default()),
        _ => {
            // Alt+key
            let mut m = Mods {
                alt: true,
                ..Default::default()
            };
            let (id, extra) = plain(&raw[1..]);
            merge(&mut m, extra);
            (id, m)
        }
    }
}

fn plain(raw: &[u8]) -> (Option<&'static str>, Mods) {
    let b = raw[0];
    let mut m = Mods::default();
    let id = match b {
        0x09 => Some("tab"),
        0x0d | 0x0a => Some("enter"),
        0x7f | 0x08 => Some("backspace"),
        0x20 => Some("space"),
        0x00 => {
            m.ctrl = true;
            Some("space")
        }
        0x01..=0x1a => {
            m.ctrl = true;
            ctrl_letter(b)
        }
        0x1c => {
            m.ctrl = true;
            Some("backslash")
        }
        0x1d => {
            m.ctrl = true;
            Some("rbracket")
        }
        0x1e => {
            m.ctrl = true;
            Some("grave")
        }
        0x1f => {
            m.ctrl = true;
            Some("minus")
        }
        0x21..=0x7e => {
            let c = b as char;
            if needs_shift(c) {
                m.shift = true;
            }
            ascii_key(c)
        }
        _ => match std::str::from_utf8(raw) {
            Ok(s) => unicode_key(s, &mut m),
            Err(_) => None,
        },
    };
    (id, m)
}

/// True when this character is only reachable through Shift on a US layout.
fn needs_shift(c: char) -> bool {
    c.is_ascii_uppercase() || "!@#$%^&*()_+{}|:\"<>?~".contains(c)
}

/// Ctrl+A arrives as byte 0x01, so the byte value is the letter index plus one.
fn ctrl_letter(b: u8) -> Option<&'static str> {
    LETTER_IDS.get((b - 1) as usize).copied()
}

const LETTER_IDS: [&str; 26] = [
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s",
    "t", "u", "v", "w", "x", "y", "z",
];

fn ascii_key(c: char) -> Option<&'static str> {
    match c {
        'a'..='z' => LETTER_IDS.get((c as u8 - b'a') as usize).copied(),
        'A'..='Z' => LETTER_IDS.get((c as u8 - b'A') as usize).copied(),
        '0'..='9' => NUM_IDS.get((c as u8 - b'0') as usize).copied(),
        _ => SYMBOL_IDS
            .iter()
            .find(|(ch, _)| *ch == c)
            .map(|(_, id)| *id),
    }
}

const NUM_IDS: [&str; 10] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"];

/// Shifted symbols map back onto the unshifted key they live on.
const SYMBOL_IDS: [(char, &str); 21] = [
    ('`', "grave"),
    ('-', "minus"),
    ('=', "equal"),
    ('[', "lbracket"),
    (']', "rbracket"),
    ('\\', "backslash"),
    (';', "semicolon"),
    ('\'', "quote"),
    (',', "comma"),
    ('.', "period"),
    ('/', "slash"),
    ('!', "1"),
    ('@', "2"),
    ('#', "3"),
    ('$', "4"),
    ('%', "5"),
    ('^', "6"),
    ('&', "7"),
    ('*', "8"),
    ('(', "9"),
    (')', "0"),
];

/// Non-ASCII characters that still belong to a key on this layout.
fn unicode_key(s: &str, m: &mut Mods) -> Option<&'static str> {
    let _ = m;
    match s {
        "↑" => Some("up"),
        "↓" => Some("down"),
        "←" => Some("left"),
        "→" => Some("right"),
        _ => None,
    }
}

fn ss3(final_byte: u8, mut m: Mods) -> (Option<&'static str>, Mods) {
    let id = match final_byte {
        b'A' => Some("up"),
        b'B' => Some("down"),
        b'C' => Some("right"),
        b'D' => Some("left"),
        b'H' => Some("home"),
        b'F' => Some("end"),
        b'P' => Some("f1"),
        b'Q' => Some("f2"),
        b'R' => Some("f3"),
        b'S' => Some("f4"),
        b'M' => Some("enter"),
        _ => None,
    };
    m.shift = false;
    (id, m)
}

/// Decode a modifier bitmap as sent in CSI parameter 2 (value = 1 + bitmask).
fn csi_mods(n: Option<u32>) -> Mods {
    let mut m = Mods::default();
    if let Some(v) = n {
        let bits = v.saturating_sub(1);
        m.shift = bits & 1 != 0;
        m.alt = bits & 2 != 0;
        m.ctrl = bits & 4 != 0;
        m.super_ = bits & 8 != 0;
    }
    m
}

fn merge(dst: &mut Mods, src: Mods) {
    dst.shift |= src.shift;
    dst.alt |= src.alt;
    dst.ctrl |= src.ctrl;
    dst.super_ |= src.super_;
}

fn csi(raw: &[u8]) -> (Option<&'static str>, Mods) {
    // raw = ESC '[' params... final
    let params = &raw[2..raw.len() - 1];
    let final_byte = raw[raw.len() - 1];
    let parts: Vec<&[u8]> = params.split(|&b| b == b';').collect();
    let nums: Vec<Option<u32>> = parts.iter().map(|p| parse_num(p)).collect();
    let n0 = nums.first().copied().flatten();
    let n1 = nums.get(1).copied().flatten();

    match final_byte {
        b'A' | b'B' | b'C' | b'D' => {
            let m = csi_mods(n1);
            let id = match final_byte {
                b'A' => "up",
                b'B' => "down",
                b'C' => "right",
                _ => "left",
            };
            (Some(id), m)
        }
        b'H' => (Some("home"), csi_mods(n1)),
        b'F' => (Some("end"), csi_mods(n1)),
        b'Z' => {
            let m = Mods {
                shift: true,
                ..Default::default()
            };
            (Some("tab"), m)
        }
        b'~' => (tilde_key(n0), csi_mods(n1)),
        b'u' => kitty_csi_u(&parts, &nums),
        _ => (None, csi_mods(n1)),
    }
}

fn parse_num(p: &[u8]) -> Option<u32> {
    if p.is_empty() {
        return None;
    }
    // Kitty may prefix alternates as "code:alt:alt"; take the primary.
    let head = p.split(|&b| b == b':').next().unwrap_or(p);
    std::str::from_utf8(head).ok()?.parse().ok()
}

fn tilde_key(n: Option<u32>) -> Option<&'static str> {
    let n = n?;
    let id = match n {
        1 | 7 => "home",
        2 => "ins",
        3 => "del",
        4 | 8 => "end",
        5 => "pgup",
        6 => "pgdn",
        11..=14 => FKEY_IDS.get((n - 11) as usize).copied()?,
        15 => "f5",
        17 => "f6",
        18 => "f7",
        19 => "f8",
        20 => "f9",
        21 => "f10",
        23 => "f11",
        24 => "f12",
        25 => "f13",
        26 => "f14",
        28 => "f15",
        29 => "f16",
        31 => "f17",
        32 => "f18",
        33 => "f19",
        34 => "f20",
        200 => "paste_start",
        201 => "paste_end",
        _ => return None,
    };
    Some(id)
}

const FKEY_IDS: [&str; 4] = ["f1", "f2", "f3", "f4"];

/// Kitty keyboard protocol `CSI unicode-key-code ; modifiers ; event-type u`.
fn kitty_csi_u(parts: &[&[u8]], nums: &[Option<u32>]) -> (Option<&'static str>, Mods) {
    let code = match nums.first().copied().flatten() {
        Some(c) => c,
        None => return (None, Mods::default()),
    };
    let m = csi_mods(nums.get(1).copied().flatten());
    // The text field, when present, identifies the key layout-independently.
    if let Some(Ok(s)) = parts.get(3).map(|t| std::str::from_utf8(t))
        && !s.is_empty()
    {
        let mut mm = m;
        return (unicode_key(s, &mut mm), mm);
    }
    let id = match code {
        9 => Some("tab"),
        13 => Some("enter"),
        27 => Some("esc"),
        127 => Some("backspace"),
        32 => Some("space"),
        c if (33..=126).contains(&c) => ascii_key(c as u8 as char),
        // Functional key codes (kitty spec, 57345+).
        57345 => Some("esc"),
        57346 => Some("enter"),
        57347 => Some("tab"),
        57348 => Some("backspace"),
        57349 => Some("ins"),
        57350 => Some("del"),
        57351 => Some("left"),
        57352 => Some("right"),
        57353 => Some("up"),
        57354 => Some("down"),
        57355 => Some("pgup"),
        57356 => Some("pgdn"),
        57357 => Some("home"),
        57358 => Some("end"),
        57359 => Some("capslock"),
        57360 => Some("scrllock"),
        57361 => Some("numlock"),
        57362 => Some("prtsc"),
        57363 => Some("pause"),
        57364 => Some("menu"),
        57365..=57376 => FKEY_IDS.get((code - 57365) as usize).copied(),
        57441 => Some("lshift"),
        57442 => Some("lctrl"),
        57443 => Some("lalt"),
        57444 => Some("lsuper"),
        57447 => Some("rshift"),
        57448 => Some("rctrl"),
        57449 => Some("ralt"),
        57450 => Some("rsuper"),
        _ => None,
    };
    (id, m)
}

// ---------------------------------------------------------------- reader thread

fn open_tty() -> Option<File> {
    // /dev/tty works even when stdin is redirected, as long as we have a
    // controlling terminal.
    File::open("/dev/tty").ok()
}

pub fn spawn(tx: Sender<Event>) {
    std::thread::spawn(move || {
        let mut file = match open_tty() {
            Some(f) => f,
            None => return,
        };
        let fd = file.as_raw_fd();
        let mut dec = Decoder::new();
        let mut buf = [0u8; 4096];
        loop {
            let mut pfd = libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: `pfd` lives for the duration of the call and nfds is 1.
            let ready = unsafe { libc::poll(&mut pfd, 1, 20) };
            if ready <= 0 {
                dec.tick(&tx);
                continue;
            }
            match file.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => dec.feed(&buf[..n], &tx),
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => dec.tick(&tx),
                Err(_) => break,
            }
        }
    });
}
