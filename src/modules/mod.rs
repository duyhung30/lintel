pub mod bat;
pub mod clock;
pub mod cpu;
pub mod title;
#[cfg(feature = "tray")]
pub mod tray;
pub mod vol;
pub mod ws;

use std::{
    collections::HashSet,
    fmt,
    sync::{Mutex, OnceLock},
};

use crate::{
    canvas::Canvas,
    font::Fonts,
    msg::{Rect, State},
    zones::Zones,
};

pub struct StackStr<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackStr<N> {
    pub fn new() -> Self {
        Self { buf: [0u8; N], len: 0 }
    }

    pub fn as_str(&self) -> &str {
        // SAFETY: `fmt::Write::write_str` only copies valid UTF-8 `str` bytes into `buf[..len]`.
        std::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl<const N: usize> fmt::Write for StackStr<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let bytes = s.as_bytes();
        let avail = N.saturating_sub(self.len);
        if bytes.len() > avail {
            return Err(fmt::Error);
        }
        self.buf[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
        Ok(())
    }
}

pub struct Ui<'a, 'b> {
    pub cv: &'a mut Canvas<'b>,
    pub fonts: &'a mut Fonts,
    pub zones: &'a mut Zones,
    pub slot: usize,
    pub scale: i32,
}

pub trait Module {
    const ID: &'static str;
    fn measure(st: &State, out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32;
    fn draw(ui: &mut Ui<'_, '_>, st: &State, out_name: &str, r: Rect, vertical: bool);
}

pub fn measure_module(
    id: &str,
    st: &State,
    out_name: &str,
    f: &Fonts,
    scale: i32,
    vertical: bool,
) -> i32 {
    match id {
        clock::ClockMod::ID => clock::ClockMod::measure(st, out_name, f, scale, vertical),
        bat::BatMod::ID => bat::BatMod::measure(st, out_name, f, scale, vertical),
        cpu::CpuMod::ID => cpu::CpuMod::measure(st, out_name, f, scale, vertical),
        ws::WsMod::ID => ws::WsMod::measure(st, out_name, f, scale, vertical),
        title::TitleMod::ID => title::TitleMod::measure(st, out_name, f, scale, vertical),
        vol::VolMod::ID => vol::VolMod::measure(st, out_name, f, scale, vertical),
        #[cfg(feature = "tray")]
        tray::TrayMod::ID => tray::TrayMod::measure(st, out_name, f, scale, vertical),
        #[cfg(not(feature = "tray"))]
        "tray" => 0,
        other => {
            log_unknown_once(other);
            0
        }
    }
}

pub fn draw_module(
    id: &str,
    ui: &mut Ui<'_, '_>,
    st: &State,
    out_name: &str,
    r: Rect,
    vertical: bool,
) {
    match id {
        clock::ClockMod::ID => clock::ClockMod::draw(ui, st, out_name, r, vertical),
        bat::BatMod::ID => bat::BatMod::draw(ui, st, out_name, r, vertical),
        cpu::CpuMod::ID => cpu::CpuMod::draw(ui, st, out_name, r, vertical),
        ws::WsMod::ID => ws::WsMod::draw(ui, st, out_name, r, vertical),
        title::TitleMod::ID => title::TitleMod::draw(ui, st, out_name, r, vertical),
        vol::VolMod::ID => vol::VolMod::draw(ui, st, out_name, r, vertical),
        #[cfg(feature = "tray")]
        tray::TrayMod::ID => tray::TrayMod::draw(ui, st, out_name, r, vertical),
        #[cfg(not(feature = "tray"))]
        "tray" => {}
        other => {
            log_unknown_once(other);
        }
    }
}

fn log_unknown_once(id: &str) {
    static SEEN: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let set = SEEN.get_or_init(|| Mutex::new(HashSet::new()));
    if let Ok(mut guard) = set.lock() {
        if guard.insert(id.to_string()) {
            eprintln!("lintel: unknown module '{id}', skipping");
        }
    }
}
