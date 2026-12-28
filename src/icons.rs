#![allow(dead_code)]

#[derive(Debug, Clone, Copy)]
pub struct Icon1Bit {
    pub w: u8,
    pub h: u8,
    pub rows: &'static [u16],
}

impl Icon1Bit {
    pub fn bit(&self, x: u8, y: u8) -> bool {
        if x >= self.w || y >= self.h {
            return false;
        }
        let row = self.rows[y as usize];
        ((row >> (self.w - 1 - x)) & 1) != 0
    }
}

pub const VOL_MUTE: Icon1Bit = Icon1Bit {
    w: 12,
    h: 12,
    rows: &[
        0b0000_0000_0000,
        0b0000_1000_0000,
        0b0001_1000_0000,
        0b0011_1000_0000,
        0b1111_1001_0010,
        0b1111_1000_1100,
        0b1111_1000_1100,
        0b1111_1001_0010,
        0b0011_1000_0000,
        0b0001_1000_0000,
        0b0000_1000_0000,
        0b0000_0000_0000,
    ],
};

pub const VOL_LOW: Icon1Bit = Icon1Bit {
    w: 12,
    h: 12,
    rows: &[
        0b0000_0000_0000,
        0b0000_1000_0000,
        0b0001_1000_0000,
        0b0011_1000_0000,
        0b1111_1010_0000,
        0b1111_1001_0000,
        0b1111_1001_0000,
        0b1111_1010_0000,
        0b0011_1000_0000,
        0b0001_1000_0000,
        0b0000_1000_0000,
        0b0000_0000_0000,
    ],
};

pub const VOL_MED: Icon1Bit = Icon1Bit {
    w: 12,
    h: 12,
    rows: &[
        0b0000_0000_0000,
        0b0000_1000_0000,
        0b0001_1000_0000,
        0b0011_1001_0000,
        0b1111_1000_1000,
        0b1111_1000_1000,
        0b1111_1000_1000,
        0b1111_1000_1000,
        0b0011_1001_0000,
        0b0001_1000_0000,
        0b0000_1000_0000,
        0b0000_0000_0000,
    ],
};

pub const VOL_HIGH: Icon1Bit = Icon1Bit {
    w: 12,
    h: 12,
    rows: &[
        0b0000_0000_0000,
        0b0000_1000_0000,
        0b0001_1000_0100,
        0b0011_1000_0010,
        0b1111_1010_0010,
        0b1111_1001_0001,
        0b1111_1001_0001,
        0b1111_1010_0010,
        0b0011_1000_0010,
        0b0001_1000_0100,
        0b0000_1000_0000,
        0b0000_0000_0000,
    ],
};

pub const BAT_EMPTY: Icon1Bit = Icon1Bit {
    w: 12,
    h: 12,
    rows: &[
        0b0000_0000_0000,
        0b0000_0000_0000,
        0b0000_0000_0000,
        0b0111_1111_1100,
        0b0100_0000_0110,
        0b0100_0000_0110,
        0b0100_0000_0110,
        0b0100_0000_0110,
        0b0111_1111_1100,
        0b0000_0000_0000,
        0b0000_0000_0000,
        0b0000_0000_0000,
    ],
};

pub const BAT_LOW: Icon1Bit = Icon1Bit {
    w: 12,
    h: 12,
    rows: &[
        0b0000_0000_0000,
        0b0000_0000_0000,
        0b0000_0000_0000,
        0b0111_1111_1100,
        0b0111_0000_0110,
        0b0111_0000_0110,
        0b0111_0000_0110,
        0b0111_0000_0110,
        0b0111_1111_1100,
        0b0000_0000_0000,
        0b0000_0000_0000,
        0b0000_0000_0000,
    ],
};

pub const BAT_MED: Icon1Bit = Icon1Bit {
    w: 12,
    h: 12,
    rows: &[
        0b0000_0000_0000,
        0b0000_0000_0000,
        0b0000_0000_0000,
        0b0111_1111_1100,
        0b0111_1100_0110,
        0b0111_1100_0110,
        0b0111_1100_0110,
        0b0111_1100_0110,
        0b0111_1111_1100,
        0b0000_0000_0000,
        0b0000_0000_0000,
        0b0000_0000_0000,
    ],
};

pub const BAT_FULL: Icon1Bit = Icon1Bit {
    w: 12,
    h: 12,
    rows: &[
        0b0000_0000_0000,
        0b0000_0000_0000,
        0b0000_0000_0000,
        0b0111_1111_1100,
        0b0111_1111_1110,
        0b0111_1111_1110,
        0b0111_1111_1110,
        0b0111_1111_1110,
        0b0111_1111_1100,
        0b0000_0000_0000,
        0b0000_0000_0000,
        0b0000_0000_0000,
    ],
};

pub const BAT_CHARGING: Icon1Bit = Icon1Bit {
    w: 12,
    h: 12,
    rows: &[
        0b0000_0000_0000,
        0b0000_0010_0000,
        0b0000_0110_0000,
        0b0111_1111_1100,
        0b0100_1110_0110,
        0b0101_1111_0110,
        0b0100_0111_0110,
        0b0100_0110_0110,
        0b0111_1111_1100,
        0b0000_0100_0000,
        0b0000_0000_0000,
        0b0000_0000_0000,
    ],
};

pub const CPU: Icon1Bit = Icon1Bit {
    w: 12,
    h: 12,
    rows: &[
        0b0010_1010_1000,
        0b0010_1010_1000,
        0b0011_1111_1100,
        0b1110_0000_0111,
        0b0010_0110_0100,
        0b1110_0110_0111,
        0b0010_0110_0100,
        0b1110_0110_0111,
        0b0010_0000_0100,
        0b0011_1111_1100,
        0b0010_1010_1000,
        0b0010_1010_1000,
    ],
};

pub const CLOCK: Icon1Bit = Icon1Bit {
    w: 12,
    h: 12,
    rows: &[
        0b0001_1111_1000,
        0b0011_0000_1100,
        0b0110_0100_0110,
        0b1100_0100_0011,
        0b1100_0100_0011,
        0b1100_0111_1011,
        0b1100_0000_0011,
        0b1100_0000_0011,
        0b1100_0000_0011,
        0b0110_0000_0110,
        0b0011_0000_1100,
        0b0001_1111_1000,
    ],
};

pub const CALENDAR: Icon1Bit = Icon1Bit {
    w: 12,
    h: 12,
    rows: &[
        0b0010_0000_0100,
        0b0111_1111_1110,
        0b1111_1111_1111,
        0b1111_1111_1111,
        0b1100_0000_0011,
        0b1101_1011_0111,
        0b1100_0000_0011,
        0b1101_1011_0111,
        0b1100_0000_0011,
        0b1101_1011_0111,
        0b1100_0000_0011,
        0b1111_1111_1111,
    ],
};

pub const CHEVRON_LEFT: Icon1Bit = Icon1Bit {
    w: 12,
    h: 12,
    rows: &[
        0b0000_0000_0000,
        0b0000_0010_0000,
        0b0000_0110_0000,
        0b0000_1100_0000,
        0b0001_1000_0000,
        0b0011_0000_0000,
        0b0011_0000_0000,
        0b0001_1000_0000,
        0b0000_1100_0000,
        0b0000_0110_0000,
        0b0000_0010_0000,
        0b0000_0000_0000,
    ],
};

pub const CHEVRON_RIGHT: Icon1Bit = Icon1Bit {
    w: 12,
    h: 12,
    rows: &[
        0b0000_0000_0000,
        0b0000_0100_0000,
        0b0000_0110_0000,
        0b0000_0011_0000,
        0b0000_0001_1000,
        0b0000_0000_1100,
        0b0000_0000_1100,
        0b0000_0001_1000,
        0b0000_0011_0000,
        0b0000_0110_0000,
        0b0000_0100_0000,
        0b0000_0000_0000,
    ],
};

pub const SINK_CHECK: Icon1Bit = Icon1Bit {
    w: 12,
    h: 12,
    rows: &[
        0b0000_0000_0000,
        0b0000_0000_0000,
        0b0000_0000_0010,
        0b0000_0000_0110,
        0b0000_0000_1100,
        0b0100_0001_1000,
        0b0110_0011_0000,
        0b0011_0110_0000,
        0b0001_1100_0000,
        0b0000_1000_0000,
        0b0000_0000_0000,
        0b0000_0000_0000,
    ],
};

pub const LAUNCHER_GRID: Icon1Bit = Icon1Bit {
    w: 12,
    h: 12,
    rows: &[
        0b0000_0000_0000,
        0b0000_0000_0000,
        0b0011_1001_1100,
        0b0011_1001_1100,
        0b0011_1001_1100,
        0b0000_0000_0000,
        0b0000_0000_0000,
        0b0011_1001_1100,
        0b0011_1001_1100,
        0b0011_1001_1100,
        0b0000_0000_0000,
        0b0000_0000_0000,
    ],
};

pub const BRIGHTNESS: Icon1Bit = Icon1Bit {
    w: 11,
    h: 11,
    rows: &[
        0b000_0010_0000,
        0b000_0010_0000,
        0b001_0000_0100,
        0b000_0111_0000,
        0b000_1000_1000,
        0b110_1000_1011,
        0b000_1000_1000,
        0b000_0111_0000,
        0b001_0000_0100,
        0b000_0010_0000,
        0b000_0010_0000,
    ],
};

pub const POWER: Icon1Bit = Icon1Bit {
    w: 12,
    h: 12,
    rows: &[
        0b0000_0110_0000,
        0b0000_0110_0000,
        0b0000_0110_0000,
        0b0010_0110_0100,
        0b0110_0110_0110,
        0b1100_0110_0011,
        0b1100_0000_0011,
        0b1100_0000_0011,
        0b0110_0000_0110,
        0b0011_1111_1100,
        0b0000_1111_0000,
        0b0000_0000_0000,
    ],
};

pub const LOGO_NIRI: [u8; 7] =
    [0b0011100, 0b1011101, 0b1011101, 0b1011101, 0b1011101, 0b1011101, 0b0011100];
pub const LOGO_CACHY: [u8; 7] =
    [0b0111110, 0b1100011, 0b1100000, 0b1100110, 0b1100000, 0b1100011, 0b0111110];
pub const LOGO_LINTEL: [u8; 7] =
    [0b1111111, 0b0000000, 0b0111110, 0b0100010, 0b0100010, 0b0100010, 0b0100010];
pub const LOGO_GHOST: [u8; 7] =
    [0b0111110, 0b1111111, 0b1011101, 0b1111111, 0b1111111, 0b1111111, 0b1010101];
pub const LOGO_PROMPT: [u8; 7] =
    [0b0000000, 0b1000000, 0b0100000, 0b0010000, 0b0100000, 0b1001111, 0b0000000];
pub const LOGO_RETICLE: [u8; 7] =
    [0b1100011, 0b1000001, 0b0000000, 0b0001000, 0b0000000, 0b1000001, 0b1100011];

/// Tray drawer toggle: solid retro carets (8x8, drawn at `scale = 2` → 16px).
///
/// `OPEN`/`CLOSE` name the action a click performs, matching the previous
/// `<` / `>` glyphs: collapsed shows ◀ ("open"), expanded shows ▶ ("close").
pub const ICON_TRAY_OPEN_SOLID: [u16; 8] = [
    0b00000100, 0b00001100, 0b00011100, 0b00111100, 0b00111100, 0b00011100, 0b00001100, 0b00000100,
];
pub const ICON_TRAY_CLOSE_SOLID: [u16; 8] = [
    0b00100000, 0b00110000, 0b00111000, 0b00111100, 0b00111100, 0b00111000, 0b00110000, 0b00100000,
];
/// `ICON_TRAY_OPEN_SOLID` rotated 90° clockwise, for vertical bars.
pub const ICON_TRAY_UP_SOLID: [u16; 8] = [
    0b00000000, 0b00000000, 0b00011000, 0b00111100, 0b01111110, 0b11111111, 0b00000000, 0b00000000,
];
pub const ICON_TRAY_DOWN_SOLID: [u16; 8] = [
    0b00000000, 0b00000000, 0b11111111, 0b01111110, 0b00111100, 0b00011000, 0b00000000, 0b00000000,
];

/// Launcher mark: the kanji 回 (a box inside a box, `KAI`) on a `9x9` grid. The frame and the
/// inner square light their outermost column, so a framed box needs `>= 2px` of padding.
pub const ICON_KAI_9: [u16; 9] = [
    0b111111111,
    0b100000001,
    0b101111101,
    0b101000101,
    0b101000101,
    0b101000101,
    0b101111101,
    0b100000001,
    0b111111111,
];

/// Launcher mark: the kanji 開 (`KAI`, "open") on a `9x9` grid.
pub const ICON_KANJI_KAI: [u16; 9] = [
    0b011111110,
    0b001000100,
    0b001000100,
    0b111111111,
    0b001000100,
    0b001000100,
    0b001000100,
    0b010000100,
    0b100000100,
];

/// Launcher mark: an `8x8` AI chip — a square die with pins on all four sides and a filled core.
/// `u8` rows (8 columns exactly), the same packing as the toggle chips.
pub const ICON_AI_CHIP: [u8; 8] = [
    0b00100100, 0b01111110, 0b11000011, 0b01011010, 0b01011010, 0b11000011, 0b01111110, 0b00100100,
];

/// Launcher mark: an `8x8` flying saucer — a dome on a wide rim with a centre cockpit punched out
/// (a dark cell reads as glazing in monochrome) and two landing legs under the hull.
pub const ICON_SHIP: [u8; 8] = [
    0b00011000, 0b00111100, 0b01111110, 0b11111111, 0b11100111, 0b11111111, 0b01111110, 0b00100100,
];

/// Launcher mark: the `11x11` rocket — a taller/detailed take on the `7x7` logos, also reachable as
/// `"launcher_logo": "spaceship"`.
pub const ICON_LAUNCHER_ROCKET_11X11: [u16; 11] = [
    0b00000100000,
    0b00001110000,
    0b00011111000,
    0b00011011000,
    0b00010101000,
    0b00011011000,
    0b00111111100,
    0b01101110110,
    0b01000100010,
    0b00010101000,
    0b01101110110,
];

/// Which shape a launcher mark uses: the classic `7x7` `u8` logo, an `8x8` `u8`-row mark (the AI
/// chip), or wider `u16`-row art.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherLogo {
    Mark(&'static [u8; 7]),
    Bytes(&'static [u8; 8]),
    Bits { w: u8, rows: &'static [u16] },
}

impl LauncherLogo {
    /// Art size in `1x` pixels (multiply by the draw scale for the painted size).
    pub fn size(self) -> (i32, i32) {
        match self {
            LauncherLogo::Mark(_) => (7, 7),
            LauncherLogo::Bytes(_) => (8, 8),
            LauncherLogo::Bits { w, rows } => (i32::from(w), rows.len() as i32),
        }
    }
}

/// `draw_bits_canvas` reads `u16` rows, so `u8` art is widened on the caller's stack first.
pub fn widen_u8_rows(rows: &[u8; 8]) -> [u16; 8] {
    let mut out = [0u16; 8];
    for (dst, src) in out.iter_mut().zip(rows.iter()) {
        *dst = u16::from(*src);
    }
    out
}

pub fn launcher_logo(name: &str) -> LauncherLogo {
    if name.eq_ignore_ascii_case("niri") {
        LauncherLogo::Mark(&LOGO_NIRI)
    } else if name.eq_ignore_ascii_case("cachy") || name.eq_ignore_ascii_case("cachyos") {
        LauncherLogo::Mark(&LOGO_CACHY)
    } else if name.eq_ignore_ascii_case("ghost") {
        LauncherLogo::Mark(&LOGO_GHOST)
    } else if name.eq_ignore_ascii_case("prompt") {
        LauncherLogo::Mark(&LOGO_PROMPT)
    } else if name.eq_ignore_ascii_case("reticle") {
        LauncherLogo::Mark(&LOGO_RETICLE)
    } else if name.eq_ignore_ascii_case("kai") || name.eq_ignore_ascii_case("kai9") {
        LauncherLogo::Bits { w: 9, rows: &ICON_KAI_9 }
    } else if name.eq_ignore_ascii_case("kanji") || name.eq_ignore_ascii_case("open") {
        LauncherLogo::Bits { w: 9, rows: &ICON_KANJI_KAI }
    } else if name.eq_ignore_ascii_case("rocket") || name.eq_ignore_ascii_case("spaceship") {
        LauncherLogo::Bits { w: 11, rows: &ICON_LAUNCHER_ROCKET_11X11 }
    } else if name.eq_ignore_ascii_case("chip") || name.eq_ignore_ascii_case("ai") {
        LauncherLogo::Bytes(&ICON_AI_CHIP)
    } else if name.eq_ignore_ascii_case("ship")
        || name.eq_ignore_ascii_case("saucer")
        || name.eq_ignore_ascii_case("ufo")
    {
        LauncherLogo::Bytes(&ICON_SHIP)
    } else {
        LauncherLogo::Mark(&LOGO_LINTEL)
    }
}

#[allow(dead_code, clippy::too_many_arguments)]
pub fn draw_icon_7x7(
    px: &mut [u32],
    bw: i32,
    bh: i32,
    x: i32,
    y: i32,
    icon: &[u8; 7],
    s: i32,
    color: u32,
) {
    if s <= 0 || bw <= 0 || bh <= 0 || px.len() < (bw as usize) * (bh as usize) {
        return;
    }
    for (r, &bits) in icon.iter().enumerate() {
        for c in 0..7 {
            if (bits & (0b1000000 >> c)) != 0 {
                let x0 = (x + c * s).max(0);
                let x1 = (x + (c + 1) * s).min(bw);
                let y0 = (y + r as i32 * s).max(0);
                let y1 = (y + (r as i32 + 1) * s).min(bh);
                if x0 < x1 && y0 < y1 {
                    for py in y0..y1 {
                        let off = py as usize * bw as usize;
                        px[off + x0 as usize..off + x1 as usize].fill(color);
                    }
                }
            }
        }
    }
}

pub fn draw_icon_7x7_canvas(
    cv: &mut crate::canvas::Canvas<'_>,
    lx: i32,
    ly: i32,
    icon: &[u8; 7],
    s: i32,
    argb: u32,
) {
    if s <= 0 {
        return;
    }
    for (r, &bits) in icon.iter().enumerate() {
        for c in 0..7 {
            if (bits & (0b1000000 >> c)) != 0 {
                cv.rect(lx + c * s, ly + (r as i32) * s, s, s, argb);
            }
        }
    }
}

pub const ICON_WIFI: [u16; 9] = [
    0b000000000,
    0b011111110,
    0b100000001,
    0b001111100,
    0b010000010,
    0b000111000,
    0b000000000,
    0b000010000,
    0b000000000,
];

pub const ICON_ETH: [u16; 9] = [
    0b000111000,
    0b000101000,
    0b000111000,
    0b000010000,
    0b011111110,
    0b010000010,
    0b111000111,
    0b101000101,
    0b111000111,
];

pub const ICON_WIFI_OFF: [u16; 9] = [
    0b000000000,
    0b011111110,
    0b100000001,
    0b001111100,
    0b010000010,
    0b000110101,
    0b000000010,
    0b000010101,
    0b000000000,
];

pub const ICON_IME_KBD: [u16; 9] = [
    0b000000000,
    0b111111111,
    0b101010101,
    0b100000001,
    0b101010101,
    0b100000001,
    0b101111101,
    0b111111111,
    0b000000000,
];

pub const ICON_IME_GLOBE: [u16; 9] = [
    0b001111100,
    0b010101010,
    0b101000101,
    0b101000101,
    0b111111111,
    0b101000101,
    0b101000101,
    0b010101010,
    0b001111100,
];

pub const ICON_BT_ON: [u16; 9] = [
    0b000010000,
    0b000011000,
    0b001010100,
    0b000111000,
    0b000010000,
    0b000111000,
    0b001010100,
    0b000011000,
    0b000010000,
];

pub const ICON_BT_CONN: [u16; 9] = [
    0b000010000,
    0b000011000,
    0b001010100,
    0b000111000,
    0b100010001,
    0b000111000,
    0b001010100,
    0b000011000,
    0b000010000,
];

pub const ICON_BT_OFF: [u16; 9] = [
    0b000010000,
    0b000011000,
    0b001010100,
    0b000111000,
    0b000010000,
    0b000110101,
    0b001010010,
    0b000010101,
    0b000010000,
];

#[allow(dead_code)]
pub fn draw_bits_canvas(
    cv: &mut crate::canvas::Canvas<'_>,
    lx: i32,
    ly: i32,
    w: u8,
    rows: &[u16],
    s: i32,
    argb: u32,
) {
    if s <= 0 || w == 0 || w > 16 {
        return;
    }
    for (r, &bits) in rows.iter().enumerate() {
        for c in 0..w {
            if (bits & (1u16 << (w - 1 - c))) != 0 {
                cv.rect(lx + i32::from(c) * s, ly + (r as i32) * s, s, s, argb);
            }
        }
    }
}

/// Nearest-neighbour blit of a 1-bit bitmap into a `tw x th` box, so art can be drawn at a
/// non-integer scale of the `2x` block grid. Every destination pixel is one logical pixel.
#[allow(clippy::too_many_arguments)]
pub fn draw_bits_scaled(
    cv: &mut crate::canvas::Canvas<'_>,
    lx: i32,
    ly: i32,
    w: u8,
    rows: &[u16],
    tw: i32,
    th: i32,
    argb: u32,
) {
    if w == 0 || w > 16 || rows.is_empty() || tw <= 0 || th <= 0 {
        return;
    }
    let sw = i32::from(w);
    let sh = rows.len() as i32;
    for dy in 0..th {
        let row = rows[((dy * sh) / th).max(0).min(sh - 1) as usize];
        for dx in 0..tw {
            let sx = (dx * sw) / tw;
            if (row & (1u16 << (w - 1 - sx as u8))) != 0 {
                cv.rect(lx + dx, ly + dy, 1, 1, argb);
            }
        }
    }
}

/// English IME badge: `EN` inside an outlined box (`16x13`).
pub const ICON_IME_EN_BOX: [u16; 13] = [
    0b0111111111111110,
    0b1000000000000001,
    0b1000000000000001,
    0b1011111001000101,
    0b1010000001100101,
    0b1010000001010101,
    0b1011110001001101,
    0b1010000001000101,
    0b1010000001000101,
    0b1011111001000101,
    0b1000000000000001,
    0b1000000000000001,
    0b0111111111111110,
];

/// Vietnamese IME badge: `VI` inside an outlined box (`16x13`).
pub const ICON_IME_VI_BOX: [u16; 13] = [
    0b0111111111111110,
    0b1000000000000001,
    0b1000000000000001,
    0b1010001001111101,
    0b1010001000010001,
    0b1010001000010001,
    0b1010001000010001,
    0b1010001000010001,
    0b1001010000010001,
    0b1000100001111101,
    0b1000000000000001,
    0b1000000000000001,
    0b0111111111111110,
];

pub fn draw_icon_9x9_canvas(
    cv: &mut crate::canvas::Canvas<'_>,
    lx: i32,
    ly: i32,
    icon: &[u16; 9],
    s: i32,
    argb: u32,
) {
    draw_bits_canvas(cv, lx, ly, 9, icon, s, argb);
}

pub const ICON_VOL_MUTE: [u16; 9] = [
    0b000010000,
    0b000110000,
    0b111010000,
    0b100010101,
    0b100010010,
    0b100010101,
    0b111010000,
    0b000110000,
    0b000010000,
];

pub const ICON_VOL_LOW: [u16; 9] = [
    0b000010000,
    0b000110000,
    0b111010000,
    0b100010100,
    0b100010010,
    0b100010100,
    0b111010000,
    0b000110000,
    0b000010000,
];

pub const ICON_VOL_HIGH: [u16; 9] = [
    0b000010000,
    0b000110010,
    0b111010001,
    0b100010101,
    0b100010101,
    0b100010101,
    0b111010001,
    0b000110010,
    0b000010000,
];

pub const ICON_BL_LOW: [u16; 9] = [
    0b000000000,
    0b000000000,
    0b000111000,
    0b001000100,
    0b001000100,
    0b001000100,
    0b000111000,
    0b000000000,
    0b000000000,
];

pub const ICON_BL_MID: [u16; 9] = [
    0b000000000,
    0b010000010,
    0b000111000,
    0b001000100,
    0b001000100,
    0b001000100,
    0b000111000,
    0b010000010,
    0b000000000,
];

pub const ICON_BL_HIGH: [u16; 9] = [
    0b000010000,
    0b010000010,
    0b000111000,
    0b001000100,
    0b101000101,
    0b001000100,
    0b000111000,
    0b010000010,
    0b000010000,
];

// --- Weather (9x9, 2x = 18x18 px) -------------------------------------------------------
pub const ICON_WX_CLEAR: [u16; 9] = [
    0b100010001,
    0b010010010,
    0b000000000,
    0b000111000,
    0b110101011,
    0b000111000,
    0b000000000,
    0b010010010,
    0b100010001,
];

pub const ICON_WX_CLOUD: [u16; 9] = [
    0b000000000,
    0b000111000,
    0b001000100,
    0b011000110,
    0b100000001,
    0b100000001,
    0b011111110,
    0b000000000,
    0b000000000,
];

pub const ICON_WX_RAIN: [u16; 9] = [
    0b000111000,
    0b001000100,
    0b011000110,
    0b100000001,
    0b011111110,
    0b000000000,
    0b001010100,
    0b010101000,
    0b000000000,
];

pub const ICON_WX_STORM: [u16; 9] = [
    0b000111000,
    0b001000100,
    0b011000110,
    0b100000001,
    0b011000110,
    0b000011000,
    0b000111000,
    0b000011000,
    0b000100000,
];

pub const ICON_WX_NIGHT: [u16; 9] = [
    0b000000000,
    0b000111000,
    0b001001000,
    0b010010000,
    0b010010000,
    0b010001000,
    0b001000110,
    0b000111100,
    0b000000000,
];

/// Caffeine chip, idle: the mug alone. Turning it on lights the two steam wisps and fills the cup.
pub const ICON_CAF_OFF: [u8; 8] = [
    0b00000000, 0b00000000, 0b00000000, 0b11111100, 0b10000111, 0b10000101, 0b10000111, 0b01111000,
];

pub const ICON_CAF_ON: [u8; 8] = [
    0b00101000, 0b01010000, 0b00000000, 0b11111100, 0b11111111, 0b11111101, 0b11111111, 0b01111000,
];

/// Sunset chip, idle: a bare sun over the horizon. On adds the rays and the lit sun, so the
/// on/off state reads even in a monochrome palette.
pub const ICON_SUNSET_OFF: [u8; 8] = [
    0b00000000, 0b00000000, 0b00011000, 0b00100100, 0b00100100, 0b11111111, 0b00000000, 0b00111100,
];

pub const ICON_SUNSET_ON: [u8; 8] = [
    0b00000000, 0b01000010, 0b00011000, 0b10111101, 0b00111100, 0b11111111, 0b00000000, 0b01111110,
];

/// Pomodoro timer chip, idle/paused: outlined glyph (`8x8`, drawn at `2x` = `16px`).
pub const ICON_POMO_TIMER_OFF: [u8; 8] = [
    0b00111100, 0b00011000, 0b01111110, 0b10010001, 0b10010001, 0b10000001, 0b01000010, 0b00111100,
];

/// Pomodoro timer chip, running/finished: the same glyph filled in.
pub const ICON_POMO_TIMER_ON: [u8; 8] = [
    0b00111100, 0b00011000, 0b01111110, 0b11101111, 0b11100011, 0b11111111, 0b01111110, 0b00111100,
];

/// MPRIS transport buttons for the control-centre panel (`8x8`, painted at `2x` = `16px` inside
/// the `22x22` buttons). Same `u8` row packing as the toggle chips, widened on the stack by the
/// caller, so they share the `draw_bits_canvas` path with every other piece of art.
pub const ICON_MEDIA_PREV: [u8; 8] = [
    0b10000000, 0b10001000, 0b10001100, 0b10001110, 0b10001110, 0b10001100, 0b10001000, 0b10000000,
];

/// Pause: two 2px bars, the lit one while a player is playing.
pub const ICON_MEDIA_PAUSE: [u8; 8] = [
    0b00000000, 0b00110110, 0b00110110, 0b00110110, 0b00110110, 0b00110110, 0b00110110, 0b00000000,
];

/// Play: a 3px-wide triangle, shown while the player is paused or stopped.
pub const ICON_MEDIA_PLAY: [u8; 8] = [
    0b00000000, 0b00010000, 0b00011000, 0b00011100, 0b00011100, 0b00011000, 0b00010000, 0b00000000,
];

pub const ICON_MEDIA_NEXT: [u8; 8] = [
    0b00000001, 0b00010001, 0b00110001, 0b01110001, 0b01110001, 0b00110001, 0b00010001, 0b00000001,
];

pub const ICON_BAT_CRIT: [u16; 7] = [
    0b011111111100,
    0b100000000010,
    0b100001000011,
    0b100001000011,
    0b100000000011,
    0b100001000010,
    0b011111111100,
];

pub const ICON_BAT_1: [u16; 7] = [
    0b011111111100,
    0b100000000010,
    0b101000000011,
    0b101000000011,
    0b101000000011,
    0b100000000010,
    0b011111111100,
];

pub const ICON_BAT_2: [u16; 7] = [
    0b011111111100,
    0b100000000010,
    0b101010000011,
    0b101010000011,
    0b101010000011,
    0b100000000010,
    0b011111111100,
];

pub const ICON_BAT_3: [u16; 7] = [
    0b011111111100,
    0b100000000010,
    0b101010100011,
    0b101010100011,
    0b101010100011,
    0b100000000010,
    0b011111111100,
];

pub const ICON_BAT_4: [u16; 7] = [
    0b011111111100,
    0b100000000010,
    0b101010101011,
    0b101010101011,
    0b101010101011,
    0b100000000010,
    0b011111111100,
];

// Charging: the bolt overlays the cell and breaks both frame edges.
pub const ICON_BAT_CHG: [u16; 7] = [
    0b011100101100,
    0b100001100010,
    0b100011100011,
    0b100011110011,
    0b100001110011,
    0b100001100010,
    0b011101001100,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_icons_valid_and_non_empty() {
        let icons = [
            VOL_MUTE,
            VOL_LOW,
            VOL_MED,
            VOL_HIGH,
            BAT_EMPTY,
            BAT_LOW,
            BAT_MED,
            BAT_FULL,
            BAT_CHARGING,
            CPU,
            CLOCK,
            CALENDAR,
            CHEVRON_LEFT,
            CHEVRON_RIGHT,
            SINK_CHECK,
            LAUNCHER_GRID,
            BRIGHTNESS,
            POWER,
        ];
        for icon in icons {
            assert!(icon.w > 0 && icon.w <= 16);
            assert!(icon.h > 0);
            assert_eq!(icon.rows.len(), icon.h as usize);
            let mut lit = 0usize;
            for y in 0..icon.h {
                for x in 0..icon.w {
                    if icon.bit(x, y) {
                        lit += 1;
                    }
                }
            }
            assert!(lit > 0);
            assert!(!icon.bit(icon.w, 0));
            assert!(!icon.bit(0, icon.h));
        }
    }

    #[test]
    fn launcher_logos_7x7_valid_and_clips_cleanly() {
        let logos = [LOGO_NIRI, LOGO_CACHY, LOGO_LINTEL, LOGO_GHOST, LOGO_PROMPT, LOGO_RETICLE];
        for logo in logos {
            assert!(logo.iter().any(|&row| row != 0));
            assert!(logo.iter().all(|&row| row <= 0b1111111));
        }

        assert_eq!(launcher_logo("niri"), LauncherLogo::Mark(&LOGO_NIRI));
        assert_eq!(launcher_logo("CachyOS"), LauncherLogo::Mark(&LOGO_CACHY));
        assert_eq!(launcher_logo("ghost"), LauncherLogo::Mark(&LOGO_GHOST));
        assert_eq!(launcher_logo("prompt"), LauncherLogo::Mark(&LOGO_PROMPT));
        assert_eq!(launcher_logo("reticle"), LauncherLogo::Mark(&LOGO_RETICLE));
        assert_eq!(launcher_logo("lintel"), LauncherLogo::Mark(&LOGO_LINTEL));
        // Unknown names fall back to the `lintel` mark; `kai` and the rocket are opt-in.
        let rocket = LauncherLogo::Bits { w: 11, rows: &ICON_LAUNCHER_ROCKET_11X11 };
        let kai = LauncherLogo::Bits { w: 9, rows: &ICON_KAI_9 };
        let kanji = LauncherLogo::Bits { w: 9, rows: &ICON_KANJI_KAI };
        assert_eq!(launcher_logo("rocket"), rocket);
        assert_eq!(launcher_logo("kai"), kai);
        assert_eq!(launcher_logo("KAI9"), kai);
        assert_eq!(launcher_logo("Kanji"), kanji);
        assert_eq!(launcher_logo("open"), kanji);
        assert_ne!(kai, kanji, "回 and 開 are different marks");
        let chip = LauncherLogo::Bytes(&ICON_AI_CHIP);
        let ship = LauncherLogo::Bytes(&ICON_SHIP);
        assert_eq!(launcher_logo("chip"), chip);
        assert_eq!(launcher_logo("AI"), chip);
        assert_eq!(launcher_logo("ship"), ship);
        assert_eq!(launcher_logo("Saucer"), ship);
        // The `11x11` art is the one the user calls the spaceship.
        assert_eq!(launcher_logo("Spaceship"), rocket);
        assert_eq!(launcher_logo("unknown"), LauncherLogo::Mark(&LOGO_LINTEL));
        assert_eq!(rocket.size(), (11, 11));
        assert_eq!(kai.size(), (9, 9));
        assert_eq!(kanji.size(), (9, 9));
        assert_eq!(chip.size(), (8, 8));
        assert_eq!(ship.size(), (8, 8));

        // Both `u16`-row marks stay inside their column payload and are not empty.
        let marks: [(u8, &[u16]); 3] =
            [(11, &ICON_LAUNCHER_ROCKET_11X11), (9, &ICON_KANJI_KAI), (9, &ICON_KAI_9)];
        for (w, rows) in marks {
            assert!(!rows.is_empty());
            assert!(rows.iter().any(|&r| r != 0));
            assert!(rows.iter().all(|&r| r < (1u16 << w)));
        }
        // The `8x8` chip: every row fits its 8 columns by construction, so assert the shape reads
        // (pins on row 0, a full die band on row 1) and that widening keeps the bits in place.
        assert_eq!(ICON_AI_CHIP[0], 0b0010_0100);
        assert_eq!(ICON_AI_CHIP[1], 0b0111_1110);
        let widened = widen_u8_rows(&ICON_AI_CHIP);
        assert!(widened.iter().all(|&r| r < (1u16 << 8)));
        assert_eq!(widened[1], u16::from(ICON_AI_CHIP[1]));

        let mut buf = vec![0u32; 20 * 20];
        draw_icon_7x7(&mut buf, 20, 20, 3, 3, &LOGO_LINTEL, 2, 0xFFFF_FFFF);
        assert!(buf.contains(&0xFFFF_FFFF));

        // Top-left lintel row (row 0 = 0b1111111) at (3,3) scale=2 lights (3,3)
        assert_eq!(buf[3 * 20 + 3], 0xFFFF_FFFF);
        // Row 1 is 0b0000000 so (3, 5) stays dark
        assert_eq!(buf[5 * 20 + 3], 0);

        // Edge clipping must not panic
        let mut small = vec![0u32; 8 * 8];
        draw_icon_7x7(&mut small, 8, 8, -4, -4, &LOGO_RETICLE, 2, 0xFF11_2233);
        assert!(small.contains(&0xFF11_2233));
    }

    #[test]
    fn tray_applet_icons_9x9_valid_and_non_empty() {
        let icons_9x9 = [
            ICON_WIFI,
            ICON_ETH,
            ICON_WIFI_OFF,
            ICON_IME_KBD,
            ICON_IME_GLOBE,
            ICON_BT_ON,
            ICON_BT_CONN,
            ICON_BT_OFF,
            ICON_VOL_MUTE,
            ICON_VOL_LOW,
            ICON_VOL_HIGH,
            ICON_BL_LOW,
            ICON_BL_MID,
            ICON_BL_HIGH,
        ];

        // `u8` rows cover the 8 columns by construction, so only the silhouettes are worth
        // asserting: enough lit rows to read, and a state that actually changes.
        let icons_8x8 = [ICON_CAF_OFF, ICON_CAF_ON, ICON_SUNSET_OFF, ICON_SUNSET_ON, ICON_AI_CHIP];
        for icon in icons_8x8 {
            assert_eq!(icon.len(), 8);
            assert!(icon.iter().filter(|&&row| row != 0).count() >= 3);
        }
        assert_ne!(ICON_CAF_OFF, ICON_CAF_ON);
        assert_ne!(ICON_SUNSET_OFF, ICON_SUNSET_ON);
        for icon in icons_9x9 {
            assert!(icon.iter().any(|&row| row != 0));
            assert!(icon.iter().all(|&row| row <= 0b1_1111_1111));
        }
        assert_eq!(ICON_BL_MID[0], 0);
        assert_eq!(ICON_BL_MID[8], 0);
        assert_eq!(ICON_BL_MID[1], 0b010000010);
        assert_eq!(ICON_BL_MID[7], 0b010000010);
        assert_eq!(ICON_BL_MID[4], ICON_BL_LOW[4]);
        assert_ne!(ICON_BL_LOW, ICON_BL_MID);
        assert_ne!(ICON_BL_MID, ICON_BL_HIGH);

        let icons_16x13 = [ICON_IME_EN_BOX, ICON_IME_VI_BOX];
        for icon in icons_16x13 {
            assert_eq!(icon.len(), 13);
            assert!(icon.iter().any(|&row| row != 0));
            assert!(icon.iter().all(|&row| row < u16::MAX));
            // Outlined box: rounded top/bottom edges plus solid 1px sides on every inner row.
            assert_eq!(icon[0], 0b0111111111111110);
            assert_eq!(icon[12], 0b0111111111111110);
            for row in &icon[1..12] {
                assert_eq!(row & 0b1000000000000001, 0b1000000000000001, "box sides must be drawn");
            }
        }

        let icons_12x7 =
            [ICON_BAT_CRIT, ICON_BAT_1, ICON_BAT_2, ICON_BAT_3, ICON_BAT_4, ICON_BAT_CHG];
        for icon in icons_12x7 {
            assert_eq!(icon.len(), 7);
            assert!(icon.iter().any(|&row| row != 0));
            assert!(icon.iter().all(|&row| row < (1u16 << 12)));
        }

        let mut buf = vec![0u8; 40 * 30 * 4];
        let mut cv = crate::canvas::Canvas::new(&mut buf, 40, 30, 1, true).unwrap();
        cv.fill(0xFF00_0000);
        draw_bits_canvas(&mut cv, 2, 2, 16, &ICON_IME_VI_BOX, 1, 0xFFFF_FFFF);
        // Row 0 is the rounded top edge: corner dark, next column lit.
        assert_eq!(cv.pixel_at_phys(2, 2), [0x00, 0x00, 0x00, 0xFF]);
        assert_eq!(cv.pixel_at_phys(3, 2), [0xFF, 0xFF, 0xFF, 0xFF]);
        // Row 1 is the box interior: sides only.
        assert_eq!(cv.pixel_at_phys(3, 3), [0x00, 0x00, 0x00, 0xFF]);

        cv.fill(0xFF00_0000);
        draw_bits_canvas(&mut cv, 2, 2, 12, &ICON_BAT_4, 2, 0xFFAA_BBCC);
        // Row 0 of ICON_BAT_4 starts with bit 11 = 0 (at x=2), bit 10 = 1 (at x=4)
        assert_eq!(cv.pixel_at_phys(2, 2), [0x00, 0x00, 0x00, 0xFF]);
        assert_eq!(cv.pixel_at_phys(4, 2), [0xCC, 0xBB, 0xAA, 0xFF]);
    }

    #[test]
    fn tray_carets_mirror_and_rotate_symmetrically() {
        let carets =
            [ICON_TRAY_OPEN_SOLID, ICON_TRAY_CLOSE_SOLID, ICON_TRAY_UP_SOLID, ICON_TRAY_DOWN_SOLID];
        for caret in carets {
            assert_eq!(caret.len(), 8);
            assert!(caret.iter().any(|&row| row != 0));
            assert!(caret.iter().all(|&row| row <= 0b1111_1111));
        }

        // CLOSE is the horizontal mirror of OPEN across the 8 columns.
        for (open_row, close_row) in ICON_TRAY_OPEN_SOLID.iter().zip(ICON_TRAY_CLOSE_SOLID.iter()) {
            assert_eq!(open_row.reverse_bits() >> 8, *close_row);
        }
        // DOWN is the vertical mirror of UP.
        for (up_row, down_row) in ICON_TRAY_UP_SOLID.iter().zip(ICON_TRAY_DOWN_SOLID.iter().rev()) {
            assert_eq!(up_row, down_row);
        }
    }

    #[test]
    fn weather_icons_are_9x9_and_non_empty() {
        let icons = [ICON_WX_CLEAR, ICON_WX_CLOUD, ICON_WX_RAIN, ICON_WX_STORM, ICON_WX_NIGHT];
        for icon in icons {
            assert_eq!(icon.len(), 9);
            assert!(icon.iter().any(|&row| row != 0));
            assert!(icon.iter().all(|&row| row < (1u16 << 9)), "row wider than 9 columns");
        }
    }

    #[test]
    fn pomodoro_timer_icons_are_8x8_and_filled_when_running() {
        assert_ne!(ICON_POMO_TIMER_OFF, ICON_POMO_TIMER_ON);
        for icon in [ICON_POMO_TIMER_OFF, ICON_POMO_TIMER_ON] {
            assert_eq!(icon.len(), 8);
            assert!(icon.iter().all(|&row| row != 0));
        }
        // Running/finished must read as the filled variant of the idle outline.
        let lit = |icon: &[u8; 8]| icon.iter().map(|row| row.count_ones()).sum::<u32>();
        assert!(lit(&ICON_POMO_TIMER_ON) > lit(&ICON_POMO_TIMER_OFF));
    }
}
