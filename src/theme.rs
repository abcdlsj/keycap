//! Industrial-design CNC mechanical keyboard color palettes.
//!
//! Each palette models a real anodized aluminum chassis, a dark recessed switch
//! mounting plate, and sculpted PBT keycaps lit from a subtle top-left studio
//! angle (bright top catchlight, rich dish surface, two-step shaded 3D front
//! skirt, and ambient-occluded depressed states).

use ratatui::style::Color;

#[derive(Clone, Copy, Debug)]
pub struct CapPalette {
    /// Specular catchlight along the sculpted upper edge.
    pub top_hi: Color,
    /// Main PBT top dish surface.
    pub face: Color,
    /// Subtle brighter left wall catchlight.
    pub side_light: Color,
    /// Subtle shaded right wall edge.
    pub side_dark: Color,
    /// Upper half of the 3D front wall / skirt.
    pub skirt_hi: Color,
    /// Lower, deeper shaded half of the 3D front wall.
    pub skirt_lo: Color,
    /// Dye-sub / doubleshot legend ink (untested).
    pub legend: Color,
    /// Recessed top bevel when the keycap plunges into the switch well.
    pub pressed_top: Color,
    /// Ambient-occluded recessed face when bottomed out.
    pub pressed_face: Color,
    /// Compressed bottom lip when bottomed out.
    pub pressed_skirt: Color,
    /// Crisp legend color while actuated.
    pub pressed_legend: Color,
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    /// Desk mat surrounding the floating keyboard chassis.
    pub desk: Color,
    /// Cast shadow beneath the CNC aluminum case.
    pub desk_shadow: Color,
    /// Top chamfered highlight edge of the CNC chassis.
    pub case_hi: Color,
    /// Main anodized aluminum case surface.
    pub case_body: Color,
    /// Inner recessed bevel around the switch plate cutout.
    pub case_bevel: Color,
    /// Shaded lower lip of the CNC case.
    pub case_shade: Color,
    /// Laser-engraved primary markings on the aluminum bezel.
    pub case_ink: Color,
    /// Secondary engraved markings on the aluminum bezel.
    pub case_ink_dim: Color,
    /// Interactive button fill on the bezel.
    pub pill_bg: Color,
    pub pill_fg: Color,
    /// Dark anodized switch mounting plate between keycaps.
    pub plate: Color,
    /// Deep shadow inside each keycap switch cavity.
    pub well: Color,
    /// Keycap material roles.
    pub alpha: CapPalette,
    pub modifier: CapPalette,
    pub accent_esc: CapPalette,
    pub accent_enter: CapPalette,
    /// Subtle south-facing actuation rim / underglow on pressed keys.
    pub actuation_glow: Color,
    /// Tasteful verification tint blended onto tested keycaps.
    pub tested_tint: Color,
    /// Bright indicator dot / progress bar accent for tested coverage.
    pub tested_led: Color,
    /// Warning accent for switch chatter / double-click faults.
    pub chatter: Color,
    /// Status LEDs embedded in the top bezel.
    pub led_caps: Color,
    pub led_active: Color,
    pub led_off: Color,
    /// Telemetry / signal inspector panel tones below the chassis.
    pub panel_ink: Color,
    pub panel_dim: Color,
    pub panel_muted: Color,
    pub panel_accent: Color,
}

/// Classic GMK 9009 / Cherry retro beige PBT + brushed champagne-silver CNC aluminum.
pub const RETRO_9009: Theme = Theme {
    id: "9009",
    name: "9009 Retro",
    desk: Color::Rgb(20, 21, 24),
    desk_shadow: Color::Rgb(10, 11, 13),
    case_hi: Color::Rgb(218, 214, 204),
    case_body: Color::Rgb(174, 169, 158),
    case_bevel: Color::Rgb(118, 114, 106),
    case_shade: Color::Rgb(102, 98, 90),
    case_ink: Color::Rgb(38, 36, 33),
    case_ink_dim: Color::Rgb(84, 80, 73),
    pill_bg: Color::Rgb(148, 143, 133),
    pill_fg: Color::Rgb(34, 32, 29),
    plate: Color::Rgb(26, 26, 28),
    well: Color::Rgb(12, 12, 14),
    alpha: CapPalette {
        top_hi: Color::Rgb(246, 241, 228),
        face: Color::Rgb(228, 221, 204),
        side_light: Color::Rgb(238, 232, 217),
        side_dark: Color::Rgb(192, 184, 167),
        skirt_hi: Color::Rgb(170, 162, 145),
        skirt_lo: Color::Rgb(126, 119, 105),
        legend: Color::Rgb(62, 58, 52),
        pressed_top: Color::Rgb(192, 184, 168),
        pressed_face: Color::Rgb(182, 174, 158),
        pressed_skirt: Color::Rgb(106, 100, 88),
        pressed_legend: Color::Rgb(28, 26, 23),
    },
    modifier: CapPalette {
        top_hi: Color::Rgb(196, 191, 180),
        face: Color::Rgb(172, 167, 156),
        side_light: Color::Rgb(184, 179, 168),
        side_dark: Color::Rgb(142, 137, 127),
        skirt_hi: Color::Rgb(124, 119, 110),
        skirt_lo: Color::Rgb(90, 86, 79),
        legend: Color::Rgb(46, 44, 40),
        pressed_top: Color::Rgb(138, 133, 124),
        pressed_face: Color::Rgb(128, 123, 114),
        pressed_skirt: Color::Rgb(76, 73, 66),
        pressed_legend: Color::Rgb(22, 21, 19),
    },
    accent_esc: CapPalette {
        top_hi: Color::Rgb(224, 136, 122),
        face: Color::Rgb(196, 104, 92),
        side_light: Color::Rgb(210, 118, 106),
        side_dark: Color::Rgb(160, 80, 70),
        skirt_hi: Color::Rgb(140, 68, 60),
        skirt_lo: Color::Rgb(102, 46, 40),
        legend: Color::Rgb(252, 246, 240),
        pressed_top: Color::Rgb(158, 78, 68),
        pressed_face: Color::Rgb(146, 70, 60),
        pressed_skirt: Color::Rgb(86, 38, 34),
        pressed_legend: Color::Rgb(255, 250, 246),
    },
    accent_enter: CapPalette {
        top_hi: Color::Rgb(148, 178, 150),
        face: Color::Rgb(118, 148, 120),
        side_light: Color::Rgb(132, 162, 134),
        side_dark: Color::Rgb(92, 118, 94),
        skirt_hi: Color::Rgb(78, 102, 80),
        skirt_lo: Color::Rgb(54, 74, 56),
        legend: Color::Rgb(246, 250, 244),
        pressed_top: Color::Rgb(92, 118, 94),
        pressed_face: Color::Rgb(82, 108, 84),
        pressed_skirt: Color::Rgb(46, 64, 48),
        pressed_legend: Color::Rgb(252, 255, 250),
    },
    actuation_glow: Color::Rgb(240, 172, 74),
    tested_tint: Color::Rgb(126, 186, 144),
    tested_led: Color::Rgb(72, 174, 104),
    chatter: Color::Rgb(228, 76, 68),
    led_caps: Color::Rgb(236, 162, 58),
    led_active: Color::Rgb(74, 186, 108),
    led_off: Color::Rgb(118, 114, 106),
    panel_ink: Color::Rgb(218, 212, 198),
    panel_dim: Color::Rgb(150, 145, 136),
    panel_muted: Color::Rgb(96, 94, 88),
    panel_accent: Color::Rgb(232, 178, 98),
};

/// GMK Dolch + Dark Space-Gray CNC Aluminum chassis with cyan accents.
pub const DOLCH: Theme = Theme {
    id: "dolch",
    name: "Dolch CNC",
    desk: Color::Rgb(13, 15, 18),
    desk_shadow: Color::Rgb(6, 7, 9),
    case_hi: Color::Rgb(92, 98, 108),
    case_body: Color::Rgb(60, 64, 72),
    case_bevel: Color::Rgb(36, 39, 45),
    case_shade: Color::Rgb(28, 30, 35),
    case_ink: Color::Rgb(212, 218, 226),
    case_ink_dim: Color::Rgb(136, 142, 154),
    pill_bg: Color::Rgb(46, 50, 58),
    pill_fg: Color::Rgb(204, 212, 222),
    plate: Color::Rgb(16, 18, 22),
    well: Color::Rgb(8, 9, 11),
    alpha: CapPalette {
        top_hi: Color::Rgb(116, 120, 128),
        face: Color::Rgb(88, 92, 99),
        side_light: Color::Rgb(102, 106, 114),
        side_dark: Color::Rgb(66, 70, 76),
        skirt_hi: Color::Rgb(56, 59, 65),
        skirt_lo: Color::Rgb(36, 38, 43),
        legend: Color::Rgb(224, 228, 232),
        pressed_top: Color::Rgb(70, 74, 82),
        pressed_face: Color::Rgb(60, 64, 72),
        pressed_skirt: Color::Rgb(30, 32, 37),
        pressed_legend: Color::Rgb(130, 232, 228),
    },
    modifier: CapPalette {
        top_hi: Color::Rgb(80, 84, 92),
        face: Color::Rgb(58, 61, 68),
        side_light: Color::Rgb(70, 74, 82),
        side_dark: Color::Rgb(44, 46, 52),
        skirt_hi: Color::Rgb(38, 40, 46),
        skirt_lo: Color::Rgb(24, 26, 30),
        legend: Color::Rgb(192, 198, 206),
        pressed_top: Color::Rgb(46, 50, 56),
        pressed_face: Color::Rgb(40, 43, 49),
        pressed_skirt: Color::Rgb(20, 22, 26),
        pressed_legend: Color::Rgb(130, 232, 228),
    },
    accent_esc: CapPalette {
        top_hi: Color::Rgb(86, 196, 194),
        face: Color::Rgb(56, 162, 160),
        side_light: Color::Rgb(72, 178, 176),
        side_dark: Color::Rgb(40, 128, 126),
        skirt_hi: Color::Rgb(34, 110, 108),
        skirt_lo: Color::Rgb(22, 76, 76),
        legend: Color::Rgb(242, 252, 252),
        pressed_top: Color::Rgb(42, 128, 126),
        pressed_face: Color::Rgb(36, 114, 112),
        pressed_skirt: Color::Rgb(18, 62, 62),
        pressed_legend: Color::Rgb(255, 255, 255),
    },
    accent_enter: CapPalette {
        top_hi: Color::Rgb(86, 196, 194),
        face: Color::Rgb(56, 162, 160),
        side_light: Color::Rgb(72, 178, 176),
        side_dark: Color::Rgb(40, 128, 126),
        skirt_hi: Color::Rgb(34, 110, 108),
        skirt_lo: Color::Rgb(22, 76, 76),
        legend: Color::Rgb(242, 252, 252),
        pressed_top: Color::Rgb(42, 128, 126),
        pressed_face: Color::Rgb(36, 114, 112),
        pressed_skirt: Color::Rgb(18, 62, 62),
        pressed_legend: Color::Rgb(255, 255, 255),
    },
    actuation_glow: Color::Rgb(72, 224, 218),
    tested_tint: Color::Rgb(72, 178, 172),
    tested_led: Color::Rgb(78, 212, 204),
    chatter: Color::Rgb(242, 92, 84),
    led_caps: Color::Rgb(242, 182, 74),
    led_active: Color::Rgb(78, 212, 204),
    led_off: Color::Rgb(84, 88, 96),
    panel_ink: Color::Rgb(218, 224, 232),
    panel_dim: Color::Rgb(142, 150, 162),
    panel_muted: Color::Rgb(88, 94, 106),
    panel_accent: Color::Rgb(84, 212, 206),
};

/// HHKB / Dieter Rams Braun industrial design: snow-white PBT, technical gray, Braun orange.
pub const HHKB_BRAUN: Theme = Theme {
    id: "hhkb",
    name: "HHKB Braun",
    desk: Color::Rgb(22, 23, 26),
    desk_shadow: Color::Rgb(10, 11, 13),
    case_hi: Color::Rgb(234, 234, 232),
    case_body: Color::Rgb(196, 196, 194),
    case_bevel: Color::Rgb(136, 138, 140),
    case_shade: Color::Rgb(118, 120, 124),
    case_ink: Color::Rgb(32, 34, 38),
    case_ink_dim: Color::Rgb(92, 94, 98),
    pill_bg: Color::Rgb(168, 170, 172),
    pill_fg: Color::Rgb(30, 32, 36),
    plate: Color::Rgb(30, 32, 36),
    well: Color::Rgb(13, 14, 17),
    alpha: CapPalette {
        top_hi: Color::Rgb(250, 250, 248),
        face: Color::Rgb(234, 235, 233),
        side_light: Color::Rgb(242, 243, 241),
        side_dark: Color::Rgb(198, 200, 200),
        skirt_hi: Color::Rgb(176, 178, 180),
        skirt_lo: Color::Rgb(130, 133, 137),
        legend: Color::Rgb(42, 44, 48),
        pressed_top: Color::Rgb(196, 198, 198),
        pressed_face: Color::Rgb(186, 188, 190),
        pressed_skirt: Color::Rgb(110, 112, 116),
        pressed_legend: Color::Rgb(18, 20, 24),
    },
    modifier: CapPalette {
        top_hi: Color::Rgb(186, 190, 196),
        face: Color::Rgb(160, 165, 172),
        side_light: Color::Rgb(172, 177, 184),
        side_dark: Color::Rgb(130, 135, 142),
        skirt_hi: Color::Rgb(112, 117, 124),
        skirt_lo: Color::Rgb(80, 84, 90),
        legend: Color::Rgb(34, 36, 40),
        pressed_top: Color::Rgb(128, 133, 140),
        pressed_face: Color::Rgb(118, 123, 130),
        pressed_skirt: Color::Rgb(68, 72, 78),
        pressed_legend: Color::Rgb(16, 18, 22),
    },
    accent_esc: CapPalette {
        top_hi: Color::Rgb(244, 132, 68),
        face: Color::Rgb(222, 98, 36),
        side_light: Color::Rgb(234, 114, 50),
        side_dark: Color::Rgb(182, 74, 24),
        skirt_hi: Color::Rgb(158, 62, 18),
        skirt_lo: Color::Rgb(114, 44, 12),
        legend: Color::Rgb(255, 250, 246),
        pressed_top: Color::Rgb(180, 74, 24),
        pressed_face: Color::Rgb(166, 66, 20),
        pressed_skirt: Color::Rgb(96, 36, 10),
        pressed_legend: Color::Rgb(255, 255, 255),
    },
    accent_enter: CapPalette {
        top_hi: Color::Rgb(104, 128, 160),
        face: Color::Rgb(78, 100, 132),
        side_light: Color::Rgb(90, 114, 146),
        side_dark: Color::Rgb(60, 78, 106),
        skirt_hi: Color::Rgb(50, 66, 90),
        skirt_lo: Color::Rgb(34, 46, 64),
        legend: Color::Rgb(244, 248, 252),
        pressed_top: Color::Rgb(60, 80, 108),
        pressed_face: Color::Rgb(52, 70, 96),
        pressed_skirt: Color::Rgb(28, 38, 54),
        pressed_legend: Color::Rgb(255, 255, 255),
    },
    actuation_glow: Color::Rgb(242, 118, 48),
    tested_tint: Color::Rgb(112, 178, 152),
    tested_led: Color::Rgb(56, 168, 122),
    chatter: Color::Rgb(228, 66, 58),
    led_caps: Color::Rgb(232, 110, 42),
    led_active: Color::Rgb(60, 178, 122),
    led_off: Color::Rgb(128, 130, 134),
    panel_ink: Color::Rgb(226, 228, 232),
    panel_dim: Color::Rgb(152, 156, 164),
    panel_muted: Color::Rgb(98, 102, 110),
    panel_accent: Color::Rgb(238, 124, 58),
};

/// GMK Olive / Field Instrument: matte olive-charcoal CNC case, warm cream alphas, brass accents.
pub const OLIVE: Theme = Theme {
    id: "olive",
    name: "Field Olive",
    desk: Color::Rgb(15, 17, 15),
    desk_shadow: Color::Rgb(7, 8, 7),
    case_hi: Color::Rgb(96, 104, 88),
    case_body: Color::Rgb(66, 72, 60),
    case_bevel: Color::Rgb(42, 46, 38),
    case_shade: Color::Rgb(32, 35, 29),
    case_ink: Color::Rgb(224, 222, 206),
    case_ink_dim: Color::Rgb(148, 150, 134),
    pill_bg: Color::Rgb(52, 57, 47),
    pill_fg: Color::Rgb(218, 216, 198),
    plate: Color::Rgb(20, 22, 18),
    well: Color::Rgb(10, 11, 9),
    alpha: CapPalette {
        top_hi: Color::Rgb(238, 234, 218),
        face: Color::Rgb(218, 213, 194),
        side_light: Color::Rgb(228, 223, 206),
        side_dark: Color::Rgb(182, 176, 158),
        skirt_hi: Color::Rgb(158, 152, 135),
        skirt_lo: Color::Rgb(116, 111, 96),
        legend: Color::Rgb(54, 56, 46),
        pressed_top: Color::Rgb(182, 177, 160),
        pressed_face: Color::Rgb(170, 165, 148),
        pressed_skirt: Color::Rgb(98, 94, 82),
        pressed_legend: Color::Rgb(26, 28, 22),
    },
    modifier: CapPalette {
        top_hi: Color::Rgb(136, 144, 116),
        face: Color::Rgb(110, 118, 92),
        side_light: Color::Rgb(122, 130, 104),
        side_dark: Color::Rgb(86, 93, 72),
        skirt_hi: Color::Rgb(74, 80, 62),
        skirt_lo: Color::Rgb(52, 56, 43),
        legend: Color::Rgb(232, 230, 216),
        pressed_top: Color::Rgb(86, 93, 72),
        pressed_face: Color::Rgb(78, 84, 65),
        pressed_skirt: Color::Rgb(42, 46, 35),
        pressed_legend: Color::Rgb(246, 226, 154),
    },
    accent_esc: CapPalette {
        top_hi: Color::Rgb(218, 176, 96),
        face: Color::Rgb(190, 146, 68),
        side_light: Color::Rgb(204, 160, 82),
        side_dark: Color::Rgb(152, 114, 48),
        skirt_hi: Color::Rgb(132, 98, 40),
        skirt_lo: Color::Rgb(94, 68, 28),
        legend: Color::Rgb(34, 30, 20),
        pressed_top: Color::Rgb(152, 114, 50),
        pressed_face: Color::Rgb(140, 104, 44),
        pressed_skirt: Color::Rgb(78, 56, 22),
        pressed_legend: Color::Rgb(20, 18, 12),
    },
    accent_enter: CapPalette {
        top_hi: Color::Rgb(218, 176, 96),
        face: Color::Rgb(190, 146, 68),
        side_light: Color::Rgb(204, 160, 82),
        side_dark: Color::Rgb(152, 114, 48),
        skirt_hi: Color::Rgb(132, 98, 40),
        skirt_lo: Color::Rgb(94, 68, 28),
        legend: Color::Rgb(34, 30, 20),
        pressed_top: Color::Rgb(152, 114, 50),
        pressed_face: Color::Rgb(140, 104, 44),
        pressed_skirt: Color::Rgb(78, 56, 22),
        pressed_legend: Color::Rgb(20, 18, 12),
    },
    actuation_glow: Color::Rgb(234, 192, 94),
    tested_tint: Color::Rgb(142, 188, 124),
    tested_led: Color::Rgb(146, 204, 118),
    chatter: Color::Rgb(232, 86, 74),
    led_caps: Color::Rgb(234, 188, 86),
    led_active: Color::Rgb(146, 204, 118),
    led_off: Color::Rgb(86, 92, 78),
    panel_ink: Color::Rgb(222, 220, 206),
    panel_dim: Color::Rgb(150, 152, 138),
    panel_muted: Color::Rgb(96, 100, 88),
    panel_accent: Color::Rgb(218, 178, 96),
};

pub const ALL: [&Theme; 4] = [&RETRO_9009, &DOLCH, &HHKB_BRAUN, &OLIVE];

pub fn by_name(name: &str) -> Option<&'static Theme> {
    match name.to_ascii_lowercase().as_str() {
        "9009" | "retro" | "beige" => Some(&RETRO_9009),
        "dolch" | "dark" | "cnc" => Some(&DOLCH),
        "hhkb" | "braun" | "light" => Some(&HHKB_BRAUN),
        "olive" | "field" => Some(&OLIVE),
        _ => None,
    }
}

pub fn next_theme(current: &'static Theme) -> &'static Theme {
    let idx = ALL.iter().position(|t| t.id == current.id).unwrap_or(0);
    ALL[(idx + 1) % ALL.len()]
}

pub fn blend(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    match (a, b) {
        (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) => Color::Rgb(
            (r1 as f32 + (r2 as f32 - r1 as f32) * t).round() as u8,
            (g1 as f32 + (g2 as f32 - g1 as f32) * t).round() as u8,
            (b1 as f32 + (b2 as f32 - b1 as f32) * t).round() as u8,
        ),
        _ => b,
    }
}
