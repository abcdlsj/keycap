//! Zero-latency procedural mechanical switch audio synthesizer.
//!
//! On macOS, drives CoreAudio (`AudioToolbox` AudioQueue) directly with a tiny
//! real-time polyphonic synth modeling PBT keycap "thock", click-bar "clicky"
//! switches, stabilized big-key resonance, and crisp top-out upstrokes.
//! On other platforms, provides a clean silent no-op implementation.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SoundProfile {
    Thock,
    Clicky,
    Off,
}

impl SoundProfile {
    pub fn label(self) -> &'static str {
        match self {
            SoundProfile::Thock => "Thock",
            SoundProfile::Clicky => "Clicky",
            SoundProfile::Off => "Mute",
        }
    }

    pub fn next(self) -> Self {
        match self {
            SoundProfile::Thock => SoundProfile::Clicky,
            SoundProfile::Clicky => SoundProfile::Off,
            SoundProfile::Off => SoundProfile::Thock,
        }
    }

    pub fn by_name(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "thock" | "tactile" | "linear" | "on" => Some(SoundProfile::Thock),
            "clicky" | "blue" | "click" => Some(SoundProfile::Clicky),
            "off" | "mute" | "none" | "silent" => Some(SoundProfile::Off),
            _ => None,
        }
    }
}

pub struct AudioEngine {
    profile: SoundProfile,
    #[cfg(target_os = "macos")]
    backend: Option<macos::CoreAudioSynth>,
}

impl AudioEngine {
    pub fn new(profile: SoundProfile) -> Self {
        #[cfg(target_os = "macos")]
        let backend = if profile != SoundProfile::Off {
            macos::CoreAudioSynth::start().ok()
        } else {
            None
        };
        Self {
            profile,
            #[cfg(target_os = "macos")]
            backend,
        }
    }

    pub fn profile(&self) -> SoundProfile {
        self.profile
    }

    pub fn set_profile(&mut self, profile: SoundProfile) {
        self.profile = profile;
        #[cfg(target_os = "macos")]
        if profile != SoundProfile::Off && self.backend.is_none() {
            self.backend = macos::CoreAudioSynth::start().ok();
        }
    }

    pub fn play_press(&self, key_id: &str, stabilized: bool) {
        if self.profile == SoundProfile::Off {
            return;
        }
        #[cfg(target_os = "macos")]
        if let Some(ref b) = self.backend {
            b.trigger(self.profile, true, key_id, stabilized);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (key_id, stabilized);
    }

    pub fn play_release(&self, key_id: &str, stabilized: bool) {
        if self.profile == SoundProfile::Off {
            return;
        }
        #[cfg(target_os = "macos")]
        if let Some(ref b) = self.backend {
            b.trigger(self.profile, false, key_id, stabilized);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (key_id, stabilized);
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::f32::consts::TAU;
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::{Arc, Mutex};

    use super::SoundProfile;

    const SAMPLE_RATE: f32 = 44_100.0;
    const BUFFER_FRAMES: usize = 256;
    const NUM_BUFFERS: usize = 3;
    const MAX_VOICES: usize = 16;

    type AudioQueueRef = *mut c_void;
    type OSStatus = i32;

    #[repr(C)]
    struct AudioStreamBasicDescription {
        sample_rate: f64,
        format_id: u32,
        format_flags: u32,
        bytes_per_packet: u32,
        frames_per_packet: u32,
        bytes_per_frame: u32,
        channels_per_frame: u32,
        bits_per_channel: u32,
        reserved: u32,
    }

    #[repr(C)]
    struct AudioQueueBuffer {
        audio_data_bytes_capacity: u32,
        audio_data: *mut c_void,
        audio_data_byte_size: u32,
        user_data: *mut c_void,
        packet_description_capacity: u32,
        packet_descriptions: *mut c_void,
        packet_description_count: u32,
    }

    const K_AUDIO_FORMAT_LINEAR_PCM: u32 = 0x6c70_636d; // 'lpcm'
    const K_AUDIO_FORMAT_FLAG_IS_FLOAT: u32 = 1 << 0;
    const K_AUDIO_FORMAT_FLAG_IS_PACKED: u32 = 1 << 3;

    #[link(name = "AudioToolbox", kind = "framework")]
    unsafe extern "C" {
        fn AudioQueueNewOutput(
            format: *const AudioStreamBasicDescription,
            callback: extern "C" fn(*mut c_void, AudioQueueRef, *mut AudioQueueBuffer),
            user_data: *mut c_void,
            callback_run_loop: *mut c_void,
            callback_run_loop_mode: *const c_void,
            flags: u32,
            out_aq: *mut AudioQueueRef,
        ) -> OSStatus;
        fn AudioQueueAllocateBuffer(
            aq: AudioQueueRef,
            byte_size: u32,
            out_buffer: *mut *mut AudioQueueBuffer,
        ) -> OSStatus;
        fn AudioQueueEnqueueBuffer(
            aq: AudioQueueRef,
            buffer: *mut AudioQueueBuffer,
            num_packet_descs: u32,
            packet_descs: *const c_void,
        ) -> OSStatus;
        fn AudioQueueStart(aq: AudioQueueRef, start_time: *const c_void) -> OSStatus;
        fn AudioQueueDispose(aq: AudioQueueRef, immediate: u8) -> OSStatus;
    }

    struct Voice {
        age: usize,
        duration: usize,
        profile: SoundProfile,
        down: bool,
        pitch: f32,
        gain: f32,
        rng: u32,
        lp: f32,
        hp_prev_in: f32,
        hp_prev_out: f32,
    }

    impl Voice {
        fn new(profile: SoundProfile, down: bool, seed: u32, pitch: f32) -> Self {
            Self {
                age: 0,
                duration: if down { 2200 } else { 1200 },
                profile,
                down,
                pitch,
                gain: if down { 0.48 } else { 0.22 },
                rng: seed.max(1),
                lp: 0.0,
                hp_prev_in: 0.0,
                hp_prev_out: 0.0,
            }
        }

        fn next_noise(&mut self) -> f32 {
            let mut x = self.rng;
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            self.rng = x;
            (x as f32 / u32::MAX as f32) * 2.0 - 1.0
        }

        fn next_sample(&mut self) -> f32 {
            let t = self.age as f32 / SAMPLE_RATE;
            self.age += 1;

            let noise = self.next_noise();
            // Low-pass smoothed noise for organic PBT plastic impact.
            self.lp += 0.24 * (noise - self.lp);
            // High-pass transient for sharp switch stem click.
            let hp = 0.72 * (self.hp_prev_out + noise - self.hp_prev_in);
            self.hp_prev_in = noise;
            self.hp_prev_out = hp;

            let sample = if self.down {
                let impact = self.lp * (-t * 1150.0).exp() * 0.9;
                let cavity_f = 340.0 * self.pitch * (0.68 + 0.32 * (-t * 180.0).exp());
                let cavity = (TAU * cavity_f * t).sin() * (-t * 110.0).exp() * 0.62;
                let thump_f = 128.0 * self.pitch;
                let thump = (TAU * thump_f * t).sin() * (-t * 72.0).exp() * 0.42;

                match self.profile {
                    SoundProfile::Thock => impact + cavity + thump,
                    SoundProfile::Clicky => {
                        let click_f = 3050.0 * self.pitch;
                        let click = (TAU * click_f * t).sin() * (-t * 620.0).exp() * 0.52
                            + hp * (-t * 1700.0).exp() * 0.65;
                        impact * 0.6 + cavity * 0.55 + thump * 0.3 + click
                    }
                    SoundProfile::Off => 0.0,
                }
            } else {
                // Upstroke: lighter, crisper top-out housing clack.
                let clack_f = 740.0 * self.pitch;
                let clack = (TAU * clack_f * t).sin() * (-t * 195.0).exp() * 0.55;
                let tick = hp * (-t * 1500.0).exp() * 0.45;
                match self.profile {
                    SoundProfile::Thock => clack + tick * 0.55,
                    SoundProfile::Clicky => {
                        let snap = (TAU * 2600.0 * self.pitch * t).sin() * (-t * 680.0).exp() * 0.4;
                        clack * 0.7 + tick * 0.8 + snap
                    }
                    SoundProfile::Off => 0.0,
                }
            };

            sample * self.gain
        }

        fn is_done(&self) -> bool {
            self.age >= self.duration
        }
    }

    struct SynthState {
        voices: Vec<Voice>,
        counter: u32,
    }

    extern "C" fn audio_callback(
        user_data: *mut c_void,
        aq: AudioQueueRef,
        buffer: *mut AudioQueueBuffer,
    ) {
        if user_data.is_null() || buffer.is_null() {
            return;
        }
        let state = unsafe { &*(user_data as *const Mutex<SynthState>) };
        let buf = unsafe { &mut *buffer };
        let out =
            unsafe { std::slice::from_raw_parts_mut(buf.audio_data as *mut f32, BUFFER_FRAMES) };
        out.fill(0.0);

        if let Ok(mut guard) = state.try_lock() {
            for sample in out.iter_mut() {
                let mut mix = 0.0f32;
                for v in guard.voices.iter_mut() {
                    mix += v.next_sample();
                }
                *sample = mix.tanh();
            }
            guard.voices.retain(|v| !v.is_done());
        }

        buf.audio_data_byte_size = (BUFFER_FRAMES * std::mem::size_of::<f32>()) as u32;
        unsafe {
            AudioQueueEnqueueBuffer(aq, buffer, 0, ptr::null());
        }
    }

    pub struct CoreAudioSynth {
        queue: AudioQueueRef,
        state: Arc<Mutex<SynthState>>,
        raw_ctx: *mut c_void,
    }

    unsafe impl Send for CoreAudioSynth {}

    impl CoreAudioSynth {
        pub fn start() -> Result<Self, OSStatus> {
            let state = Arc::new(Mutex::new(SynthState {
                voices: Vec::with_capacity(MAX_VOICES),
                counter: 0x9E37_79B9,
            }));
            let raw_ctx = Arc::into_raw(Arc::clone(&state)) as *mut c_void;

            let fmt = AudioStreamBasicDescription {
                sample_rate: SAMPLE_RATE as f64,
                format_id: K_AUDIO_FORMAT_LINEAR_PCM,
                format_flags: K_AUDIO_FORMAT_FLAG_IS_FLOAT | K_AUDIO_FORMAT_FLAG_IS_PACKED,
                bytes_per_packet: 4,
                frames_per_packet: 1,
                bytes_per_frame: 4,
                channels_per_frame: 1,
                bits_per_channel: 32,
                reserved: 0,
            };

            let mut queue: AudioQueueRef = ptr::null_mut();
            let status = unsafe {
                AudioQueueNewOutput(
                    &fmt,
                    audio_callback,
                    raw_ctx,
                    ptr::null_mut(),
                    ptr::null(),
                    0,
                    &mut queue,
                )
            };
            if status != 0 || queue.is_null() {
                unsafe {
                    let _ = Arc::from_raw(raw_ctx as *const Mutex<SynthState>);
                }
                return Err(status);
            }

            let byte_size = (BUFFER_FRAMES * std::mem::size_of::<f32>()) as u32;
            for _ in 0..NUM_BUFFERS {
                let mut buf: *mut AudioQueueBuffer = ptr::null_mut();
                let s = unsafe { AudioQueueAllocateBuffer(queue, byte_size, &mut buf) };
                if s != 0 || buf.is_null() {
                    unsafe {
                        AudioQueueDispose(queue, 1);
                        let _ = Arc::from_raw(raw_ctx as *const Mutex<SynthState>);
                    }
                    return Err(s);
                }
                unsafe {
                    let slice = std::slice::from_raw_parts_mut(
                        (*buf).audio_data as *mut f32,
                        BUFFER_FRAMES,
                    );
                    slice.fill(0.0);
                    (*buf).audio_data_byte_size = byte_size;
                    AudioQueueEnqueueBuffer(queue, buf, 0, ptr::null());
                }
            }

            let start_status = unsafe { AudioQueueStart(queue, ptr::null()) };
            if start_status != 0 {
                unsafe {
                    AudioQueueDispose(queue, 1);
                    let _ = Arc::from_raw(raw_ctx as *const Mutex<SynthState>);
                }
                return Err(start_status);
            }

            Ok(Self {
                queue,
                state,
                raw_ctx,
            })
        }

        pub fn trigger(&self, profile: SoundProfile, down: bool, key_id: &str, stabilized: bool) {
            if let Ok(mut guard) = self.state.lock() {
                guard.counter = guard.counter.wrapping_mul(1664525).wrapping_add(1013904223);
                let key_hash = key_id.bytes().fold(2166136261u32, |h, b| {
                    (h ^ u32::from(b)).wrapping_mul(16777619)
                });
                let jitter = ((guard.counter >> 24) as f32 / 255.0 - 0.5) * 0.08;
                let base_pitch = if key_id == "space" {
                    0.70
                } else if stabilized {
                    0.82
                } else {
                    0.96 + ((key_hash & 0xFF) as f32 / 255.0) * 0.12
                };
                if guard.voices.len() >= MAX_VOICES {
                    guard.voices.remove(0);
                }
                let seed = guard.counter ^ key_hash;
                guard.voices.push(Voice::new(
                    profile,
                    down,
                    seed,
                    (base_pitch + jitter).clamp(0.55, 1.35),
                ));
            }
        }
    }

    impl Drop for CoreAudioSynth {
        fn drop(&mut self) {
            unsafe {
                AudioQueueDispose(self.queue, 1);
                let _ = Arc::from_raw(self.raw_ctx as *const Mutex<SynthState>);
            }
        }
    }
}
