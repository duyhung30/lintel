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

pub fn launcher_logo(name: &str) -> &'static [u8; 7] {
    if name.eq_ignore_ascii_case("niri") {
        &LOGO_NIRI
    } else if name.eq_ignore_ascii_case("cachy") || name.eq_ignore_ascii_case("cachyos") {
        &LOGO_CACHY
    } else if name.eq_ignore_ascii_case("ghost") {
        &LOGO_GHOST
    } else if name.eq_ignore_ascii_case("prompt") {
        &LOGO_PROMPT
    } else if name.eq_ignore_ascii_case("reticle") {
        &LOGO_RETICLE
    } else {
        &LOGO_LINTEL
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

#[cfg_attr(not(feature = "tray"), allow(dead_code))]
pub fn draw_icon_9x9_canvas(
    cv: &mut crate::canvas::Canvas<'_>,
    lx: i32,
    ly: i32,
    icon: &[u16; 9],
    s: i32,
    argb: u32,
) {
    if s <= 0 {
        return;
    }
    for (r, &bits) in icon.iter().enumerate() {
        for c in 0..9 {
            if (bits & (0b1_0000_0000 >> c)) != 0 {
                cv.rect(lx + c * s, ly + (r as i32) * s, s, s, argb);
            }
        }
    }
}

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

        assert_eq!(launcher_logo("niri"), &LOGO_NIRI);
        assert_eq!(launcher_logo("CachyOS"), &LOGO_CACHY);
        assert_eq!(launcher_logo("ghost"), &LOGO_GHOST);
        assert_eq!(launcher_logo("prompt"), &LOGO_PROMPT);
        assert_eq!(launcher_logo("reticle"), &LOGO_RETICLE);
        assert_eq!(launcher_logo("lintel"), &LOGO_LINTEL);
        assert_eq!(launcher_logo("unknown"), &LOGO_LINTEL);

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
        ];
        for icon in icons_9x9 {
            assert!(icon.iter().any(|&row| row != 0));
            assert!(icon.iter().all(|&row| row <= 0b1_1111_1111));
        }
    }
}
