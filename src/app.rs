//! Application state: per-key statistics, modifier tracking and event history.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use crate::input::{self, Event, Mods};
use crate::layout::Layout;

/// How long a key stays visually "lit" after the last press.
pub const FLASH: Duration = Duration::from_millis(110);

#[derive(Clone, Debug)]
pub struct KeyStat {
    pub count: u32,
    pub last: Instant,
    /// Gap to the previous press of the same key, in milliseconds.
    pub gap_ms: Option<u128>,
}

impl Default for KeyStat {
    fn default() -> Self {
        Self {
            count: 0,
            last: Instant::now(),
            gap_ms: None,
        }
    }
}

impl KeyStat {
    pub fn is_lit(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.last) < FLASH
    }

    /// 0.0 = just pressed, 1.0 = flash fully decayed.
    pub fn decay(&self, now: Instant) -> f32 {
        let d = now.saturating_duration_since(self.last).as_secs_f32();
        (d / FLASH.as_secs_f32()).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Debug)]
pub struct HistEntry {
    pub at_ms: u128,
    pub id: &'static str,
    pub mods: Mods,
    pub bytes: Vec<u8>,
}

pub struct App {
    pub layout: Layout,
    pub stats: HashMap<&'static str, KeyStat>,
    pub history: VecDeque<HistEntry>,
    pub mods: Mods,
    pub total: u64,
    pub unknown: u64,
    pub quit: bool,
    pub started: Instant,
}

/// Events kept in the footer history, newest first.
pub const HISTORY_LEN: usize = 6;

impl App {
    pub fn new(layout: Layout) -> Self {
        Self {
            layout,
            stats: HashMap::new(),
            history: VecDeque::with_capacity(HISTORY_LEN),
            mods: Mods::default(),
            total: 0,
            unknown: 0,
            quit: false,
            started: Instant::now(),
        }
    }

    pub fn handle(&mut self, ev: Event) {
        let now = Instant::now();
        match ev {
            Event::Key { id, mods, bytes } => {
                if mods.ctrl && matches!(id, "c" | "q") {
                    self.quit = true;
                    return;
                }
                self.mods = mods;
                self.total += 1;
                let entry = self.stats.entry(id).or_default();
                if entry.count > 0 {
                    entry.gap_ms = Some(now.saturating_duration_since(entry.last).as_millis());
                }
                entry.count += 1;
                entry.last = now;
                self.push(HistEntry {
                    at_ms: now.saturating_duration_since(self.started).as_millis(),
                    id,
                    mods,
                    bytes,
                });
            }
            Event::Unknown(bytes) => {
                self.unknown += 1;
                self.push(HistEntry {
                    at_ms: now.saturating_duration_since(self.started).as_millis(),
                    id: "",
                    mods: Mods::default(),
                    bytes,
                });
            }
        }
    }

    fn push(&mut self, e: HistEntry) {
        if self.history.len() == HISTORY_LEN {
            self.history.pop_back();
        }
        self.history.push_front(e);
    }

    pub fn stat(&self, id: &str) -> Option<&KeyStat> {
        self.stats.get(id)
    }

    /// Modifier pill labels plus whether they are active. Caps Lock is absent on
    /// purpose: a legacy terminal never reports it on its own, so a pill would be
    /// a guess. That needs the kitty keyboard protocol (see README).
    pub fn mod_pills(&self) -> [(&'static str, bool); 4] {
        [
            ("shift", self.mods.shift),
            ("ctrl", self.mods.ctrl),
            ("alt", self.mods.alt),
            ("super", self.mods.super_),
        ]
    }
}

/// Short label for a history entry, e.g. `ctrl+shift+a` or `unmapped`.
pub fn label(e: &HistEntry) -> String {
    if e.id.is_empty() {
        return "unmapped".to_string();
    }
    format!("{}{}", e.mods.prefix(), e.id)
}

pub fn fmt_ms(ms: u128) -> String {
    if ms < 1000 {
        format!("{ms}ms")
    } else {
        format!("{:.1}s", ms as f64 / 1000.0)
    }
}

/// Hex byte string of a history entry.
pub fn entry_hex(e: &HistEntry) -> String {
    input::hex(&e.bytes)
}
