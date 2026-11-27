//! Terminal raw byte capture, Kitty Keyboard Protocol (press/repeat/release),
//! SGR mouse parsing, and legacy escape sequence decoding.
//!
//! Reads directly from `/dev/tty` so the signal inspector always displays the
//! exact wire bytes produced by the terminal.

use std::fs::File;
use std::io::Read;
use std::os::unix::io::AsRawFd;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use crate::graphics::GraphicsProto;

const ESC_TIMEOUT: Duration = Duration::from_millis(35);
const SEQ_TIMEOUT: Duration = Duration::from_millis(220);

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Mods {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
    pub super_: bool,
    pub caps_lock: Option<bool>,
}

impl Mods {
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeyAction {
    Press,
    Repeat,
    Release,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SignalSource {
    Kitty,
    Legacy,
    Hid,
    Mouse,
}

#[derive(Clone, Debug)]
pub enum InputEvent {
    Key {
        id: &'static str,
        action: KeyAction,
        mods: Mods,
        bytes: Vec<u8>,
        source: SignalSource,
        at: Instant,
    },
    Unknown {
        bytes: Vec<u8>,
        at: Instant,
    },
    KittySupported(u32),
    GraphicsSupported(GraphicsProto),
    HidStatus(Result<&'static str, String>),
    MouseDown {
        col: u16,
        row: u16,
    },
    MouseUp,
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
    Done(usize),
    More,
    Junk(usize),
}

pub struct Decoder {
    buf: Vec<u8>,
    pending_since: Option<Instant>,
}

impl Decoder {
    pub fn new() -> Self {
        Self {
            buf: Vec::with_capacity(128),
            pending_since: None,
        }
    }

    pub fn feed(&mut self, data: &[u8], tx: &Sender<InputEvent>) {
        self.buf.extend_from_slice(data);
        self.drain(tx, Instant::now());
    }

    pub fn tick(&mut self, tx: &Sender<InputEvent>) {
        let now = Instant::now();
        self.drain(tx, now);
        if self.buf.is_empty() {
            self.pending_since = None;
            return;
        }
        let since = match self.pending_since {
            Some(t) => t,
            None => {
                self.pending_since = Some(now);
                return;
            }
        };
        if self.buf.len() == 1 && self.buf[0] == 0x1b && since.elapsed() >= ESC_TIMEOUT {
            let _ = tx.send(InputEvent::Key {
                id: "esc",
                action: KeyAction::Press,
                mods: Mods::default(),
                bytes: vec![0x1b],
                source: SignalSource::Legacy,
                at: now,
            });
            self.buf.clear();
            self.pending_since = None;
        } else if since.elapsed() >= SEQ_TIMEOUT {
            let junk = std::mem::take(&mut self.buf);
            self.pending_since = None;
            if !junk.is_empty() {
                let _ = tx.send(InputEvent::Unknown {
                    bytes: junk,
                    at: now,
                });
            }
        }
    }

    fn drain(&mut self, tx: &Sender<InputEvent>, now: Instant) {
        loop {
            if self.buf.is_empty() {
                self.pending_since = None;
                return;
            }
            match self.step() {
                Step::Done(n) => {
                    let bytes: Vec<u8> = self.buf.drain(..n).collect();
                    self.pending_since = None;
                    if let Some(ev) = decode_sequence(&bytes, now) {
                        let _ = tx.send(ev);
                    }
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
                    let _ = tx.send(InputEvent::Unknown {
                        bytes: junk,
                        at: now,
                    });
                }
            }
        }
    }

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
            b'O' => {
                if b.len() < 3 {
                    Step::More
                } else {
                    Step::Done(3)
                }
            }
            b'[' => match (2..b.len()).find(|&i| (0x40..=0x7e).contains(&b[i])) {
                Some(i) => Step::Done(i + 1),
                None if b.len() > 48 => Step::Junk(b.len()),
                None => Step::More,
            },
            b']' | b'P' | b'X' | b'^' | b'_' => match find_string_end(b) {
                Some(i) => Step::Done(i),
                None if b.len() > 128 => Step::Junk(b.len()),
                None => Step::More,
            },
            0x1b => Step::Done(1),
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

pub fn decode_sequence(raw: &[u8], at: Instant) -> Option<InputEvent> {
    if raw.is_empty() {
        return None;
    }
    if raw[0] != 0x1b {
        let (id, mods) = plain(raw);
        return Some(match id {
            Some(id) => InputEvent::Key {
                id,
                action: KeyAction::Press,
                mods,
                bytes: raw.to_vec(),
                source: SignalSource::Legacy,
                at,
            },
            None => InputEvent::Unknown {
                bytes: raw.to_vec(),
                at,
            },
        });
    }
    if raw.len() == 1 {
        return Some(InputEvent::Key {
            id: "esc",
            action: KeyAction::Press,
            mods: Mods::default(),
            bytes: raw.to_vec(),
            source: SignalSource::Legacy,
            at,
        });
    }
    match raw[1] {
        b'O' => {
            let (id, mods) = ss3(raw[2]);
            Some(match id {
                Some(id) => InputEvent::Key {
                    id,
                    action: KeyAction::Press,
                    mods,
                    bytes: raw.to_vec(),
                    source: SignalSource::Legacy,
                    at,
                },
                None => InputEvent::Unknown {
                    bytes: raw.to_vec(),
                    at,
                },
            })
        }
        b'[' => decode_csi(raw, at),
        b'_' => decode_apc(raw),
        b']' | b'P' | b'X' | b'^' => None,
        _ => {
            let mut mods = Mods {
                alt: true,
                ..Default::default()
            };
            let (id, extra) = plain(&raw[1..]);
            merge(&mut mods, extra);
            Some(match id {
                Some(id) => InputEvent::Key {
                    id,
                    action: KeyAction::Press,
                    mods,
                    bytes: raw.to_vec(),
                    source: SignalSource::Legacy,
                    at,
                },
                None => InputEvent::Unknown {
                    bytes: raw.to_vec(),
                    at,
                },
            })
        }
    }
}

fn decode_apc(raw: &[u8]) -> Option<InputEvent> {
    // Kitty graphics capability reply: ESC _ G i=31;OK ESC \
    if raw.starts_with(b"\x1b_G") && raw.windows(2).any(|w| w == b"OK") {
        return Some(InputEvent::GraphicsSupported(GraphicsProto::Kitty));
    }
    None
}

fn decode_csi(raw: &[u8], at: Instant) -> Option<InputEvent> {
    let params = &raw[2..raw.len() - 1];
    let final_byte = raw[raw.len() - 1];

    // SGR mouse: ESC [ < btn ; col ; row M/m
    if params.starts_with(b"<") && matches!(final_byte, b'M' | b'm') {
        return decode_sgr_mouse(&params[1..], final_byte);
    }

    // Kitty protocol capability query reply: ESC [ ? flags u
    if params.starts_with(b"?") && final_byte == b'u' {
        let flags = std::str::from_utf8(&params[1..])
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        return Some(InputEvent::KittySupported(flags));
    }

    // Ignore focus-in / focus-out / device attributes reports.
    if matches!(final_byte, b'I' | b'O' | b'c') && params.is_empty()
        || params.starts_with(b"?") && final_byte == b'c'
    {
        return None;
    }

    let parts: Vec<&[u8]> = params.split(|&b| b == b';').collect();
    let p0 = parse_subparams(parts.first().copied().unwrap_or(&[]));
    let p1 = parse_subparams(parts.get(1).copied().unwrap_or(&[]));

    let (mods, action, has_event_type) = decode_mods_and_action(&p1);
    let source = if final_byte == b'u' || has_event_type {
        SignalSource::Kitty
    } else {
        SignalSource::Legacy
    };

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
        b'Z' => {
            let mut m = mods;
            m.shift = true;
            return Some(InputEvent::Key {
                id: "tab",
                action,
                mods: m,
                bytes: raw.to_vec(),
                source,
                at,
            });
        }
        b'~' => tilde_key(p0.first().copied().flatten()),
        b'u' => kitty_key(&p0),
        _ => None,
    };

    Some(match id {
        Some(id) => InputEvent::Key {
            id,
            action,
            mods,
            bytes: raw.to_vec(),
            source,
            at,
        },
        None => InputEvent::Unknown {
            bytes: raw.to_vec(),
            at,
        },
    })
}

fn decode_sgr_mouse(params: &[u8], final_byte: u8) -> Option<InputEvent> {
    let mut iter = params.split(|&b| b == b';').map(|s| {
        std::str::from_utf8(s)
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
    });
    let btn = iter.next().flatten()?;
    let col = iter.next().flatten()?.saturating_sub(1);
    let row = iter.next().flatten()?.saturating_sub(1);

    // Only react to left-button press/release (ignore motion bit 32 & wheel bit 64).
    if btn & 96 != 0 {
        return None;
    }
    if btn & 3 != 0 {
        return None;
    }
    if final_byte == b'M' {
        Some(InputEvent::MouseDown { col, row })
    } else {
        Some(InputEvent::MouseUp)
    }
}

fn parse_subparams(field: &[u8]) -> Vec<Option<u32>> {
    if field.is_empty() {
        return Vec::new();
    }
    field
        .split(|&b| b == b':')
        .map(|sub| std::str::from_utf8(sub).ok()?.parse::<u32>().ok())
        .collect()
}

fn decode_mods_and_action(p1: &[Option<u32>]) -> (Mods, KeyAction, bool) {
    let mut mods = Mods::default();
    if let Some(v) = p1.first().copied().flatten() {
        let bits = v.saturating_sub(1);
        mods.shift = bits & 1 != 0;
        mods.alt = bits & 2 != 0;
        mods.ctrl = bits & 4 != 0;
        mods.super_ = bits & 8 != 0;
        // Kitty protocol reports Caps Lock state on bit 6 (value 64).
        if v > 0 {
            mods.caps_lock = Some(bits & 64 != 0);
        }
    }
    let (action, has_ev) = match p1.get(1).copied().flatten() {
        Some(2) => (KeyAction::Repeat, true),
        Some(3) => (KeyAction::Release, true),
        Some(1) => (KeyAction::Press, true),
        _ => (KeyAction::Press, false),
    };
    (mods, action, has_ev)
}

fn kitty_key(p0: &[Option<u32>]) -> Option<&'static str> {
    let primary = p0.first().copied().flatten()?;
    if let Some(id) = kitty_code_to_id(primary) {
        return Some(id);
    }
    // Fall back to base-layout key (sub-param 2) when Option/IME changed the primary codepoint.
    if let Some(base) = p0.get(2).copied().flatten()
        && let Some(id) = kitty_code_to_id(base)
    {
        return Some(id);
    }
    None
}

fn kitty_code_to_id(code: u32) -> Option<&'static str> {
    match code {
        9 => Some("tab"),
        13 => Some("enter"),
        27 => Some("esc"),
        32 => Some("space"),
        127 => Some("backspace"),
        c if (33..=126).contains(&c) => ascii_key(c as u8 as char),
        // Kitty PUA functional & modifier key codes.
        57344 => Some("esc"),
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
        57358 => Some("capslock"),
        57359 => Some("scrllock"),
        57360 => Some("numlock"),
        57361 => Some("prtsc"),
        57362 => Some("pause"),
        57363 => Some("menu"),
        // Standalone modifiers (Kitty Keyboard Protocol spec)
        57441 => Some("lshift"),
        57442 => Some("lctrl"),
        57443 => Some("lalt"),
        57444 => Some("lsuper"),
        57447 => Some("rshift"),
        57448 => Some("rctrl"),
        57449 => Some("ralt"),
        57450 => Some("rsuper"),
        _ => None,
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
            LETTER_IDS.get((b - 1) as usize).copied()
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
            Ok("↑") => Some("up"),
            Ok("↓") => Some("down"),
            Ok("←") => Some("left"),
            Ok("→") => Some("right"),
            _ => None,
        },
    };
    (id, m)
}

fn needs_shift(c: char) -> bool {
    c.is_ascii_uppercase() || "!@#$%^&*()_+{}|:\"<>?~".contains(c)
}

const LETTER_IDS: [&str; 26] = [
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s",
    "t", "u", "v", "w", "x", "y", "z",
];

const NUM_IDS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];

pub fn ascii_key(c: char) -> Option<&'static str> {
    match c {
        'a'..='z' => LETTER_IDS.get((c as u8 - b'a') as usize).copied(),
        'A'..='Z' => LETTER_IDS.get((c as u8 - b'A') as usize).copied(),
        '0'..='9' => NUM_IDS.get((c as u8 - b'0') as usize).copied(),
        '`' | '~' => Some("grave"),
        '-' | '_' => Some("minus"),
        '=' | '+' => Some("equal"),
        '[' | '{' => Some("lbracket"),
        ']' | '}' => Some("rbracket"),
        '\\' | '|' => Some("backslash"),
        ';' | ':' => Some("semicolon"),
        '\'' | '"' => Some("quote"),
        ',' | '<' => Some("comma"),
        '.' | '>' => Some("period"),
        '/' | '?' => Some("slash"),
        '!' => Some("1"),
        '@' => Some("2"),
        '#' => Some("3"),
        '$' => Some("4"),
        '%' => Some("5"),
        '^' => Some("6"),
        '&' => Some("7"),
        '*' => Some("8"),
        '(' => Some("9"),
        ')' => Some("0"),
        _ => None,
    }
}

fn ss3(final_byte: u8) -> (Option<&'static str>, Mods) {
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
    (id, Mods::default())
}

fn tilde_key(n: Option<u32>) -> Option<&'static str> {
    let id = match n? {
        1 | 7 => "home",
        2 => "ins",
        3 => "del",
        4 | 8 => "end",
        5 => "pgup",
        6 => "pgdn",
        11 => "f1",
        12 => "f2",
        13 => "f3",
        14 => "f4",
        15 => "f5",
        17 => "f6",
        18 => "f7",
        19 => "f8",
        20 => "f9",
        21 => "f10",
        23 => "f11",
        24 => "f12",
        _ => return None,
    };
    Some(id)
}

fn merge(dst: &mut Mods, src: Mods) {
    dst.shift |= src.shift;
    dst.alt |= src.alt;
    dst.ctrl |= src.ctrl;
    dst.super_ |= src.super_;
    if src.caps_lock.is_some() {
        dst.caps_lock = src.caps_lock;
    }
}

// ---------------------------------------------------------------- reader thread

pub fn spawn(tx: Sender<InputEvent>) {
    std::thread::spawn(move || {
        let mut file = match File::open("/dev/tty") {
            Ok(f) => f,
            Err(_) => return,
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
            let ready = unsafe { libc::poll(&mut pfd, 1, 16) };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_and_shifted_symbols_map_accurately() {
        for d in '0'..='9' {
            let want = d.to_string();
            assert_eq!(ascii_key(d), Some(want.as_str()));
        }
        assert_eq!(ascii_key('~'), Some("grave"));
        assert_eq!(ascii_key('_'), Some("minus"));
        assert_eq!(ascii_key('+'), Some("equal"));
        assert_eq!(ascii_key('{'), Some("lbracket"));
        assert_eq!(ascii_key('}'), Some("rbracket"));
        assert_eq!(ascii_key('|'), Some("backslash"));
        assert_eq!(ascii_key(':'), Some("semicolon"));
        assert_eq!(ascii_key('"'), Some("quote"));
        assert_eq!(ascii_key('<'), Some("comma"));
        assert_eq!(ascii_key('>'), Some("period"));
        assert_eq!(ascii_key('?'), Some("slash"));
    }

    #[test]
    fn kitty_press_repeat_release_and_standalone_modifiers() {
        let now = Instant::now();
        // Press 'a' with Caps Lock bit (64 -> 1 + 64 = 65)
        let ev = decode_sequence(b"\x1b[97;65:1u", now).unwrap();
        match ev {
            InputEvent::Key {
                id,
                action,
                mods,
                source,
                ..
            } => {
                assert_eq!(id, "a");
                assert_eq!(action, KeyAction::Press);
                assert_eq!(mods.caps_lock, Some(true));
                assert_eq!(source, SignalSource::Kitty);
            }
            _ => panic!("expected key event"),
        }

        // Release Left Shift (57441)
        let ev = decode_sequence(b"\x1b[57441;1:3u", now).unwrap();
        match ev {
            InputEvent::Key { id, action, .. } => {
                assert_eq!(id, "lshift");
                assert_eq!(action, KeyAction::Release);
            }
            _ => panic!("expected release"),
        }

        // Repeat Up arrow
        let ev = decode_sequence(b"\x1b[1;1:2A", now).unwrap();
        match ev {
            InputEvent::Key { id, action, .. } => {
                assert_eq!(id, "up");
                assert_eq!(action, KeyAction::Repeat);
            }
            _ => panic!("expected repeat"),
        }

        // Capability query reply
        let ev = decode_sequence(b"\x1b[?15u", now).unwrap();
        assert!(matches!(ev, InputEvent::KittySupported(15)));
    }

    #[test]
    fn sgr_mouse_clicks_parse_cleanly() {
        let now = Instant::now();
        let down = decode_sequence(b"\x1b[<0;12;5M", now).unwrap();
        assert!(matches!(down, InputEvent::MouseDown { col: 11, row: 4 }));
        let up = decode_sequence(b"\x1b[<0;12;5m", now).unwrap();
        assert!(matches!(up, InputEvent::MouseUp));
    }
}
