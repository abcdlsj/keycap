//! Application state: physical spring-travel keycaps, NKRO tracking, switch
//! chatter detection, coverage progress, pixel/unicode render modes, and
//! interactive bezel controls.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use ratatui::layout::Rect;

use crate::audio::{AudioEngine, SoundProfile};
use crate::graphics::GraphicsProto;
use crate::input::{self, InputEvent, KeyAction, Mods, SignalSource};
use crate::layout::{self, Layout};
use crate::raster::KeyboardCanvas;
use crate::theme::{self, Theme};

/// Default threshold below which consecutive non-repeat presses of the same key
/// are flagged as switch chatter / contact bounce.
pub const DEFAULT_CHATTER_MS: u64 = 45;

/// In legacy terminal mode (no release events), hold the keycap physically
/// depressed for this duration before rebounding.
const LEGACY_HOLD: Duration = Duration::from_millis(95);

/// Duration of the downstroke ease from initial actuation (0.55) to bottom-out (1.0).
const DOWNSTROKE_MS: f32 = 18.0;

/// Duration of the spring rebound animation from bottomed-out (1.0) back to rest (0.0).
const REBOUND_MS: f32 = 105.0;

/// Keep the latest N raw events in the signal inspector log.
pub const HISTORY_LEN: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InputMode {
    Legacy,
    Kitty,
    Hid,
}

impl InputMode {
    pub fn badge(self) -> &'static str {
        match self {
            InputMode::Legacy => "RAW",
            InputMode::Kitty => "KITTY",
            InputMode::Hid => "HID",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RenderPref {
    Auto,
    Pixel,
    Unicode,
}

impl RenderPref {
    pub fn by_name(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "auto" => Some(RenderPref::Auto),
            "pixel" | "px" | "kitty" | "gfx" => Some(RenderPref::Pixel),
            "unicode" | "ansi" | "text" | "tui" => Some(RenderPref::Unicode),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct KeyState {
    pub is_down: bool,
    /// Continuous vertical depression: 0.0 = resting high, 1.0 = bottomed out.
    pub travel: f32,
    pub auto_release_at: Option<Instant>,
    pub tested: bool,
    pub press_count: u32,
    pub last_press: Option<Instant>,
    pub last_release: Option<Instant>,
    pub last_hold_ms: Option<u64>,
    pub last_gap_ms: Option<u64>,
    pub min_gap_ms: Option<u64>,
    pub chatter_count: u32,
    pub last_chatter_at: Option<Instant>,
}

impl Default for KeyState {
    fn default() -> Self {
        Self {
            is_down: false,
            travel: 0.0,
            auto_release_at: None,
            tested: false,
            press_count: 0,
            last_press: None,
            last_release: None,
            last_hold_ms: None,
            last_gap_ms: None,
            min_gap_ms: None,
            chatter_count: 0,
            last_chatter_at: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct EventRecord {
    pub at_ms: u128,
    pub id: &'static str,
    pub action: KeyAction,
    pub mods: Mods,
    pub bytes: Vec<u8>,
    pub source: SignalSource,
    pub hold_ms: Option<u64>,
    pub gap_ms: Option<u64>,
    pub is_chatter: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum UiAction {
    CycleLayout,
    CycleTheme,
    CycleSound,
    ToggleRenderMode,
    ResetTest,
    PressKey(&'static str),
}

#[derive(Clone, Copy, Debug)]
pub struct HitRegion {
    pub rect: Rect,
    pub action: UiAction,
}

pub struct App {
    pub layout: Layout,
    pub theme: &'static Theme,
    pub audio: AudioEngine,
    pub keys: HashMap<&'static str, KeyState>,
    pub active_keys: HashSet<&'static str>,
    pub peak_nkro: usize,
    pub caps_lock: bool,
    pub mods: Mods,
    pub total_presses: u64,
    pub unknown_count: u64,
    pub total_chatter: u32,
    pub last_chatter_key: Option<&'static str>,
    pub last_hold_ms: Option<u64>,
    pub last_gap_ms: Option<u64>,
    pub selected_key: Option<&'static str>,
    pub history: VecDeque<EventRecord>,
    pub input_mode: InputMode,
    pub render_pref: RenderPref,
    pub graphics_proto: GraphicsProto,
    pub use_pixel: bool,
    pub needs_graphics_clear: bool,
    pub force_pixel_redraw: bool,
    pub pixel_viewport: Option<Rect>,
    pub pixel_canvas: Option<KeyboardCanvas>,
    pub hid_notice: Option<String>,
    pub chatter_threshold_ms: u64,
    pub hit_regions: Vec<HitRegion>,
    pub mouse_held_key: Option<&'static str>,
    pub quit: bool,
    pub started: Instant,
    last_tick: Instant,
}

impl App {
    #[cfg(test)]
    pub fn new(
        layout: Layout,
        theme: &'static Theme,
        sound: SoundProfile,
        chatter_threshold_ms: u64,
    ) -> Self {
        Self::with_graphics(
            layout,
            theme,
            sound,
            chatter_threshold_ms,
            RenderPref::Unicode,
            GraphicsProto::None,
        )
    }

    pub fn with_graphics(
        layout: Layout,
        theme: &'static Theme,
        sound: SoundProfile,
        chatter_threshold_ms: u64,
        render_pref: RenderPref,
        detected_proto: GraphicsProto,
    ) -> Self {
        let now = Instant::now();
        let (graphics_proto, use_pixel) = match render_pref {
            RenderPref::Unicode => (detected_proto, false),
            RenderPref::Pixel => {
                let p = if detected_proto == GraphicsProto::None {
                    GraphicsProto::Kitty
                } else {
                    detected_proto
                };
                (p, true)
            }
            RenderPref::Auto => (detected_proto, detected_proto != GraphicsProto::None),
        };
        Self {
            layout,
            theme,
            audio: AudioEngine::new(sound),
            keys: HashMap::new(),
            active_keys: HashSet::new(),
            peak_nkro: 0,
            caps_lock: false,
            mods: Mods::default(),
            total_presses: 0,
            unknown_count: 0,
            total_chatter: 0,
            last_chatter_key: None,
            last_hold_ms: None,
            last_gap_ms: None,
            selected_key: None,
            history: VecDeque::with_capacity(HISTORY_LEN),
            input_mode: InputMode::Legacy,
            render_pref,
            graphics_proto,
            use_pixel,
            needs_graphics_clear: false,
            force_pixel_redraw: true,
            pixel_viewport: None,
            pixel_canvas: None,
            hid_notice: None,
            chatter_threshold_ms,
            hit_regions: Vec::new(),
            mouse_held_key: None,
            quit: false,
            started: now,
            last_tick: now,
        }
    }

    pub fn toggle_render_mode(&mut self) {
        if self.use_pixel {
            self.use_pixel = false;
            self.needs_graphics_clear = true;
        } else {
            if self.graphics_proto == GraphicsProto::None {
                self.graphics_proto = GraphicsProto::Kitty;
            }
            self.use_pixel = true;
            self.force_pixel_redraw = true;
        }
    }

    pub fn is_animating(&self) -> bool {
        self.keys.values().any(|s| {
            s.travel > 0.0 && (s.travel < 1.0 || !s.is_down || s.auto_release_at.is_some())
        })
    }

    pub fn handle(&mut self, ev: InputEvent) {
        match ev {
            InputEvent::KittySupported(flags) => {
                if flags != 0 && self.input_mode != InputMode::Hid {
                    self.input_mode = InputMode::Kitty;
                }
            }
            InputEvent::GraphicsSupported(proto) => {
                self.graphics_proto = proto;
                if self.render_pref == RenderPref::Auto && !self.use_pixel {
                    self.use_pixel = true;
                    self.force_pixel_redraw = true;
                }
            }
            InputEvent::HidStatus(Ok(_)) => {
                self.input_mode = InputMode::Hid;
                self.hid_notice = None;
            }
            InputEvent::HidStatus(Err(msg)) => {
                self.hid_notice = Some(msg);
            }
            InputEvent::MouseDown { col, row } => self.handle_mouse_down(col, row),
            InputEvent::MouseUp => self.handle_mouse_up(),
            InputEvent::Unknown { bytes, at } => {
                self.unknown_count += 1;
                self.push_history(EventRecord {
                    at_ms: at.saturating_duration_since(self.started).as_millis(),
                    id: "",
                    action: KeyAction::Press,
                    mods: Mods::default(),
                    bytes,
                    source: SignalSource::Legacy,
                    hold_ms: None,
                    gap_ms: None,
                    is_chatter: false,
                });
            }
            InputEvent::Key {
                id,
                action,
                mods,
                bytes,
                source,
                at,
            } => {
                if self.input_mode == InputMode::Hid && source != SignalSource::Hid {
                    if action == KeyAction::Press && mods.ctrl && matches!(id, "c" | "q") {
                        self.quit = true;
                    }
                    return;
                }
                if source == SignalSource::Kitty && self.input_mode == InputMode::Legacy {
                    self.input_mode = InputMode::Kitty;
                }
                self.handle_key(id, action, mods, bytes, source, at);
            }
        }
    }

    fn handle_key(
        &mut self,
        raw_id: &'static str,
        action: KeyAction,
        mods: Mods,
        bytes: Vec<u8>,
        source: SignalSource,
        at: Instant,
    ) {
        // Control hotkeys (never hijack normal typing keys).
        if action == KeyAction::Press && (mods.ctrl || self.is_ctrl_held()) {
            match raw_id {
                "c" | "q" => {
                    self.quit = true;
                    return;
                }
                "r" => {
                    self.reset_test();
                    return;
                }
                "t" => {
                    self.theme = theme::next_theme(self.theme);
                    self.force_pixel_redraw = true;
                    return;
                }
                "l" => {
                    self.layout = layout::next_layout(self.layout.id);
                    self.force_pixel_redraw = true;
                    return;
                }
                "s" => {
                    let next = self.audio.profile().next();
                    self.audio.set_profile(next);
                    return;
                }
                "g" => {
                    self.toggle_render_mode();
                    return;
                }
                _ => {}
            }
        }

        let id = if raw_id == "grave" && !self.layout.contains_id("grave") {
            "esc"
        } else {
            raw_id
        };

        if let Some(cl) = mods.caps_lock {
            self.caps_lock = cl;
        } else if id == "capslock" && action == KeyAction::Press {
            self.caps_lock = !self.caps_lock;
        }

        if matches!(source, SignalSource::Kitty | SignalSource::Hid) {
            self.update_live_mods(id, action, mods);
        } else {
            self.mods = mods;
        }

        let stabilized = self
            .layout
            .spec_by_id(id)
            .map(|s| s.is_stabilized())
            .unwrap_or(false);

        match action {
            KeyAction::Press => {
                let already_down = self
                    .keys
                    .get(id)
                    .map(|s| s.is_down && s.auto_release_at.is_none())
                    .unwrap_or(false);
                if already_down && matches!(source, SignalSource::Kitty | SignalSource::Hid) {
                    return;
                }

                self.audio.play_press(id, stabilized);
                self.total_presses += 1;
                self.selected_key = Some(id);
                self.active_keys.insert(id);
                self.peak_nkro = self.peak_nkro.max(self.active_keys.len());

                let threshold = self.chatter_threshold_ms;
                let state = self.keys.entry(id).or_default();

                let gap_ms = state
                    .last_release
                    .or(state.last_press)
                    .map(|prev| at.saturating_duration_since(prev).as_millis() as u64);
                let is_chatter = gap_ms.is_some_and(|g| g > 0 && g < threshold);
                if let Some(g) = gap_ms {
                    state.last_gap_ms = Some(g);
                    state.min_gap_ms = Some(state.min_gap_ms.map_or(g, |m| m.min(g)));
                    self.last_gap_ms = Some(g);
                }
                if is_chatter {
                    state.chatter_count += 1;
                    state.last_chatter_at = Some(at);
                    self.total_chatter += 1;
                    self.last_chatter_key = Some(id);
                }

                state.is_down = true;
                // Jump immediately past half-travel for instant visual feedback,
                // then finish bottoming out smoothly in Pixel mode (or snap in Unicode).
                state.travel = if self.use_pixel {
                    state.travel.max(0.58)
                } else {
                    1.0
                };
                state.tested = true;
                state.press_count += 1;
                state.last_press = Some(at);
                state.auto_release_at = if source == SignalSource::Legacy {
                    Some(at + LEGACY_HOLD)
                } else {
                    None
                };

                self.push_history(EventRecord {
                    at_ms: at.saturating_duration_since(self.started).as_millis(),
                    id,
                    action,
                    mods: self.mods,
                    bytes,
                    source,
                    hold_ms: None,
                    gap_ms,
                    is_chatter,
                });
            }
            KeyAction::Repeat => {
                let state = self.keys.entry(id).or_default();
                state.is_down = true;
                state.travel = 1.0;
                state.tested = true;
                self.active_keys.insert(id);
                self.peak_nkro = self.peak_nkro.max(self.active_keys.len());
            }
            KeyAction::Release => {
                let state = self.keys.entry(id).or_default();
                let hold_ms = state
                    .last_press
                    .map(|p| at.saturating_duration_since(p).as_millis() as u64);
                if state.is_down {
                    self.audio.play_release(id, stabilized);
                }
                state.is_down = false;
                state.auto_release_at = None;
                state.last_release = Some(at);
                state.last_hold_ms = hold_ms;
                if let Some(h) = hold_ms {
                    self.last_hold_ms = Some(h);
                }
                self.active_keys.remove(id);

                self.push_history(EventRecord {
                    at_ms: at.saturating_duration_since(self.started).as_millis(),
                    id,
                    action,
                    mods: self.mods,
                    bytes,
                    source,
                    hold_ms,
                    gap_ms: None,
                    is_chatter: false,
                });
            }
        }
    }

    fn is_ctrl_held(&self) -> bool {
        self.active_keys.contains("lctrl") || self.active_keys.contains("rctrl")
    }

    fn update_live_mods(&mut self, id: &'static str, action: KeyAction, mods: Mods) {
        let down = action != KeyAction::Release;
        match id {
            "lshift" | "rshift" => {
                if down {
                    self.mods.shift = true;
                } else {
                    let other = if id == "lshift" { "rshift" } else { "lshift" };
                    self.mods.shift = self.active_keys.contains(other);
                }
            }
            "lctrl" | "rctrl" => {
                if down {
                    self.mods.ctrl = true;
                } else {
                    let other = if id == "lctrl" { "rctrl" } else { "lctrl" };
                    self.mods.ctrl = self.active_keys.contains(other);
                }
            }
            "lalt" | "ralt" => {
                if down {
                    self.mods.alt = true;
                } else {
                    let other = if id == "lalt" { "ralt" } else { "lalt" };
                    self.mods.alt = self.active_keys.contains(other);
                }
            }
            "lsuper" | "rsuper" => {
                if down {
                    self.mods.super_ = true;
                } else {
                    let other = if id == "lsuper" { "rsuper" } else { "lsuper" };
                    self.mods.super_ = self.active_keys.contains(other);
                }
            }
            _ => {
                if mods.shift || mods.ctrl || mods.alt || mods.super_ {
                    self.mods.shift |= mods.shift;
                    self.mods.ctrl |= mods.ctrl;
                    self.mods.alt |= mods.alt;
                    self.mods.super_ |= mods.super_;
                }
            }
        }
    }

    fn handle_mouse_down(&mut self, col: u16, row: u16) {
        // 1. Check bezel / toolbar hit regions first.
        let hit = self
            .hit_regions
            .iter()
            .rev()
            .find(|r| {
                col >= r.rect.x && col < r.rect.right() && row >= r.rect.y && row < r.rect.bottom()
            })
            .map(|r| r.action);

        if let Some(action) = hit {
            match action {
                UiAction::CycleLayout => {
                    self.layout = layout::next_layout(self.layout.id);
                    self.force_pixel_redraw = true;
                }
                UiAction::CycleTheme => {
                    self.theme = theme::next_theme(self.theme);
                    self.force_pixel_redraw = true;
                }
                UiAction::CycleSound => {
                    let next = self.audio.profile().next();
                    self.audio.set_profile(next);
                }
                UiAction::ToggleRenderMode => self.toggle_render_mode(),
                UiAction::ResetTest => self.reset_test(),
                UiAction::PressKey(id) => self.trigger_mouse_key(id),
            }
            return;
        }

        // 2. In Pixel mode, map terminal cell click directly to the pixel keycap canvas.
        if self.use_pixel
            && let (Some(vp), Some(canvas)) = (self.pixel_viewport, self.pixel_canvas.as_ref())
            && col >= vp.x
            && col < vp.right()
            && row >= vp.y
            && row < vp.bottom()
            && let Some(id) = canvas.hit_test(col - vp.x, row - vp.y)
        {
            self.trigger_mouse_key(id);
        }
    }

    fn trigger_mouse_key(&mut self, id: &'static str) {
        self.mouse_held_key = Some(id);
        self.handle_key(
            id,
            KeyAction::Press,
            Mods::default(),
            Vec::new(),
            SignalSource::Mouse,
            Instant::now(),
        );
    }

    fn handle_mouse_up(&mut self) {
        if let Some(id) = self.mouse_held_key.take() {
            self.handle_key(
                id,
                KeyAction::Release,
                Mods::default(),
                Vec::new(),
                SignalSource::Mouse,
                Instant::now(),
            );
        }
    }

    /// Advance spring downstroke/rebound physics and legacy auto-release timers.
    pub fn tick(&mut self, now: Instant) {
        let dt_ms = now.saturating_duration_since(self.last_tick).as_secs_f32() * 1000.0;
        self.last_tick = now;
        let down_step = (dt_ms / DOWNSTROKE_MS).clamp(0.0, 1.0);
        let rebound_step = (dt_ms / REBOUND_MS).clamp(0.0, 1.0);

        let mut released_legacy: Vec<&'static str> = Vec::new();
        for (&id, state) in &mut self.keys {
            if let Some(due) = state.auto_release_at
                && now >= due
            {
                state.is_down = false;
                state.auto_release_at = None;
                state.last_release = Some(now);
                released_legacy.push(id);
            }
            if state.is_down {
                if state.travel < 1.0 {
                    state.travel = (state.travel + down_step).min(1.0);
                }
            } else if state.travel > 0.0 {
                state.travel = (state.travel - rebound_step).max(0.0);
            }
        }

        for id in released_legacy {
            let stabilized = self
                .layout
                .spec_by_id(id)
                .map(|s| s.is_stabilized())
                .unwrap_or(false);
            self.audio.play_release(id, stabilized);
            self.active_keys.remove(id);
        }
    }

    pub fn reset_test(&mut self) {
        self.keys.clear();
        self.active_keys.clear();
        self.peak_nkro = 0;
        self.total_presses = 0;
        self.unknown_count = 0;
        self.total_chatter = 0;
        self.last_chatter_key = None;
        self.last_hold_ms = None;
        self.last_gap_ms = None;
        self.selected_key = None;
        self.history.clear();
        self.mods = Mods::default();
        self.started = Instant::now();
        self.force_pixel_redraw = true;
    }

    pub fn coverage(&self) -> (usize, usize) {
        let total = self.layout.total_keys();
        let tested = self
            .layout
            .rows
            .iter()
            .flatten()
            .filter(|k| k.role != layout::KeyRole::Spacer)
            .filter(|k| self.keys.get(k.id).is_some_and(|s| s.tested))
            .count();
        (tested, total)
    }

    pub fn current_nkro(&self) -> usize {
        self.active_keys.len()
    }

    pub fn key_state(&self, id: &str) -> Option<&KeyState> {
        self.keys.get(id)
    }

    pub fn mod_indicators(&self) -> [(&'static str, bool); 5] {
        [
            ("SHIFT", self.mods.shift),
            ("CTRL", self.mods.ctrl),
            ("ALT", self.mods.alt),
            ("SUPER", self.mods.super_),
            ("CAPS", self.caps_lock),
        ]
    }

    fn push_history(&mut self, rec: EventRecord) {
        if self.history.len() == HISTORY_LEN {
            self.history.pop_back();
        }
        self.history.push_front(rec);
    }
}

pub fn format_record_label(r: &EventRecord) -> String {
    if r.id.is_empty() {
        return "unmapped".to_string();
    }
    format!("{}{}", r.mods.prefix(), r.id)
}

pub fn format_record_bytes(r: &EventRecord) -> String {
    match r.source {
        SignalSource::Hid if r.bytes.len() >= 2 => {
            format!("HID 0x{:02x}", r.bytes[1])
        }
        SignalSource::Mouse => "click".to_string(),
        _ => input::hex(&r.bytes),
    }
}

pub fn fmt_ms(ms: u128) -> String {
    if ms < 1000 {
        format!("{ms}ms")
    } else if ms < 60_000 {
        format!("{:.1}s", ms as f64 / 1000.0)
    } else {
        let secs = ms / 1000;
        format!("{}m{:02}s", secs / 60, secs % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chatter_detection_flags_fast_double_taps_and_ignores_repeats() {
        let mut app = App::new(
            layout::seventy_five(),
            &theme::RETRO_9009,
            SoundProfile::Off,
            45,
        );
        let t0 = Instant::now();
        app.handle(InputEvent::Key {
            id: "a",
            action: KeyAction::Press,
            mods: Mods::default(),
            bytes: b"\x1b[97;1:1u".to_vec(),
            source: SignalSource::Kitty,
            at: t0,
        });
        app.handle(InputEvent::Key {
            id: "a",
            action: KeyAction::Repeat,
            mods: Mods::default(),
            bytes: b"\x1b[97;1:2u".to_vec(),
            source: SignalSource::Kitty,
            at: t0 + Duration::from_millis(10),
        });
        assert_eq!(app.total_chatter, 0);

        app.handle(InputEvent::Key {
            id: "a",
            action: KeyAction::Release,
            mods: Mods::default(),
            bytes: b"\x1b[97;1:3u".to_vec(),
            source: SignalSource::Kitty,
            at: t0 + Duration::from_millis(30),
        });
        app.handle(InputEvent::Key {
            id: "a",
            action: KeyAction::Press,
            mods: Mods::default(),
            bytes: b"\x1b[97;1:1u".to_vec(),
            source: SignalSource::Kitty,
            at: t0 + Duration::from_millis(42),
        });
        assert_eq!(app.total_chatter, 1);
        assert_eq!(app.key_state("a").unwrap().chatter_count, 1);
        assert_eq!(app.key_state("a").unwrap().last_hold_ms, Some(30));
    }

    #[test]
    fn nkro_tracks_simultaneous_held_keys_and_coverage() {
        let mut app = App::new(
            layout::seventy_five(),
            &theme::RETRO_9009,
            SoundProfile::Off,
            45,
        );
        let t0 = Instant::now();
        for id in ["a", "s", "d", "f", "lshift"] {
            app.handle(InputEvent::Key {
                id,
                action: KeyAction::Press,
                mods: Mods::default(),
                bytes: vec![],
                source: SignalSource::Kitty,
                at: t0,
            });
        }
        assert_eq!(app.current_nkro(), 5);
        assert_eq!(app.peak_nkro, 5);
        assert!(app.mods.shift);
        assert_eq!(app.coverage().0, 5);

        app.handle(InputEvent::Key {
            id: "lshift",
            action: KeyAction::Release,
            mods: Mods::default(),
            bytes: vec![],
            source: SignalSource::Kitty,
            at: t0 + Duration::from_millis(80),
        });
        assert_eq!(app.current_nkro(), 4);
        assert!(!app.mods.shift);
    }
}
