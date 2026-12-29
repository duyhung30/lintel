//! Logical Left/Center/Right bar slot layout for the `SLOTS` editor and bar profiles.

use serde::{Deserialize, Serialize};

/// Logical module groups manipulated in the `SLOTS` editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModuleId {
    Launcher,
    Workspaces,
    Weather,
    Title,
    Clock,
    Tray,
    Toggles,
    SysEq,
    Audio,
    Backlight,
    Battery,
}

impl ModuleId {
    pub const ALL: [Self; 11] = [
        Self::Launcher,
        Self::Workspaces,
        Self::Weather,
        Self::Title,
        Self::Clock,
        Self::Tray,
        Self::Toggles,
        Self::SysEq,
        Self::Audio,
        Self::Backlight,
        Self::Battery,
    ];

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Launcher => "KAI",
            Self::Workspaces => "WS",
            Self::Weather => "WX",
            Self::Title => "TITLE",
            Self::Clock => "CLOCK",
            Self::Tray => "TRAY",
            Self::Toggles => "TGL",
            Self::SysEq => "SYSEQ",
            Self::Audio => "VOL",
            Self::Backlight => "BL",
            Self::Battery => "BAT",
        }
    }

    pub const fn mini_label(self) -> &'static str {
        match self {
            Self::Launcher => "KAI",
            Self::Workspaces => "WS",
            Self::Weather => "WX",
            Self::Title => "TIT",
            Self::Clock => "CLK",
            Self::Tray => "TR",
            Self::Toggles => "TGL",
            Self::SysEq => "EQ",
            Self::Audio => "VOL",
            Self::Backlight => "BL",
            Self::Battery => "BAT",
        }
    }

    fn from_bar_id(id: &str) -> Option<Self> {
        match id {
            "launcher" => Some(Self::Launcher),
            "ws" => Some(Self::Workspaces),
            "weather" => Some(Self::Weather),
            "title" => Some(Self::Title),
            "clock" => Some(Self::Clock),
            "tray" => Some(Self::Tray),
            "caffeine" | "sunset" | "timer" => Some(Self::Toggles),
            "eq" | "cpu" | "ram" | "temp" => Some(Self::SysEq),
            "vol" => Some(Self::Audio),
            "backlight" => Some(Self::Backlight),
            "bat" | "power" => Some(Self::Battery),
            _ => None,
        }
    }

    fn expand_into(self, out: &mut Vec<String>) {
        match self {
            Self::Launcher => out.push("launcher".to_string()),
            Self::Workspaces => out.push("ws".to_string()),
            Self::Weather => out.push("weather".to_string()),
            Self::Title => out.push("title".to_string()),
            Self::Clock => out.push("clock".to_string()),
            Self::Tray => out.push("tray".to_string()),
            Self::Toggles => {
                out.push("caffeine".to_string());
                out.push("sunset".to_string());
                out.push("timer".to_string());
            }
            Self::SysEq => out.push("eq".to_string()),
            Self::Audio => out.push("vol".to_string()),
            Self::Backlight => out.push("backlight".to_string()),
            Self::Battery => out.push("power".to_string()),
        }
    }
}

/// One of the three bar regions (mapped to Top/Mid/Bot when vertical).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SlotZone {
    #[default]
    Left,
    Center,
    Right,
}

impl SlotZone {
    pub const ALL: [Self; 3] = [Self::Left, Self::Center, Self::Right];

    pub const fn label(self, vertical: bool) -> &'static str {
        match (self, vertical) {
            (Self::Left, false) => "LEFT",
            (Self::Center, false) => "CENTER",
            (Self::Right, false) => "RIGHT",
            (Self::Left, true) => "TOP",
            (Self::Center, true) => "MID",
            (Self::Right, true) => "BOT",
        }
    }

    pub const fn prev(self) -> Option<Self> {
        match self {
            Self::Left => None,
            Self::Center => Some(Self::Left),
            Self::Right => Some(Self::Center),
        }
    }

    pub const fn next(self) -> Option<Self> {
        match self {
            Self::Left => Some(Self::Center),
            Self::Center => Some(Self::Right),
            Self::Right => None,
        }
    }
}

/// Quick layout presets in the `SYSTEM` tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarProfile {
    Full,
    Minimal,
    Focus,
}

/// Editable Left/Center/Right layout of logical bar modules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BarSlots {
    #[serde(default)]
    pub left: Vec<ModuleId>,
    #[serde(default)]
    pub center: Vec<ModuleId>,
    #[serde(default)]
    pub right: Vec<ModuleId>,
}

impl BarSlots {
    /// Derive logical slots from the raw `bar_left` / `bar_center` / `bar_right` string lists.
    pub fn from_bar_lists(left: &[String], center: &[String], right: &[String]) -> Self {
        let mut out = Self { left: Vec::new(), center: Vec::new(), right: Vec::new() };
        for (src, zone) in
            [(left, SlotZone::Left), (center, SlotZone::Center), (right, SlotZone::Right)]
        {
            for id in src {
                let Some(m) = ModuleId::from_bar_id(id) else {
                    continue;
                };
                if !out.contains(m) {
                    out.zone_mut(zone).push(m);
                }
            }
        }
        out
    }

    /// Expand logical slots back into `bar_left` / `bar_center` / `bar_right`, placing `sep`
    /// rules between distinct logical modules except directly inside the `VOL/BL/BAT` tail.
    pub fn to_bar_lists(&self) -> (Vec<String>, Vec<String>, Vec<String>) {
        let expand = |list: &[ModuleId]| -> Vec<String> {
            let mut out = Vec::new();
            for (i, &m) in list.iter().enumerate() {
                if i > 0 {
                    let prev = list[i - 1];
                    let tight_pair = matches!(
                        (prev, m),
                        (ModuleId::Audio, ModuleId::Backlight)
                            | (ModuleId::Backlight, ModuleId::Battery)
                            | (ModuleId::Audio, ModuleId::Battery)
                    );
                    if !tight_pair {
                        out.push("sep".to_string());
                    }
                }
                m.expand_into(&mut out);
            }
            out
        };
        (expand(&self.left), expand(&self.center), expand(&self.right))
    }

    pub fn zone(&self, zone: SlotZone) -> &[ModuleId] {
        match zone {
            SlotZone::Left => &self.left,
            SlotZone::Center => &self.center,
            SlotZone::Right => &self.right,
        }
    }

    fn zone_mut(&mut self, zone: SlotZone) -> &mut Vec<ModuleId> {
        match zone {
            SlotZone::Left => &mut self.left,
            SlotZone::Center => &mut self.center,
            SlotZone::Right => &mut self.right,
        }
    }

    pub fn contains(&self, module: ModuleId) -> bool {
        self.left.contains(&module) || self.center.contains(&module) || self.right.contains(&module)
    }

    /// Swap a module within its column by `delta` (`-1` up, `+1` down).
    pub fn move_order(&mut self, zone: SlotZone, idx: usize, delta: isize) -> bool {
        let list = self.zone_mut(zone);
        if idx >= list.len() {
            return false;
        }
        let target = idx as isize + delta;
        if target < 0 || target as usize >= list.len() {
            return false;
        }
        list.swap(idx, target as usize);
        true
    }

    /// Move a module from `from[idx]` to the end of `to`.
    pub fn move_zone(&mut self, from: SlotZone, idx: usize, to: SlotZone) -> bool {
        if from == to {
            return false;
        }
        let Some(module) = self.hide(from, idx) else {
            return false;
        };
        self.zone_mut(to).push(module);
        true
    }

    /// Remove a module from `zone[idx]`, sending it to the hidden tray.
    pub fn hide(&mut self, zone: SlotZone, idx: usize) -> Option<ModuleId> {
        let list = self.zone_mut(zone);
        if idx < list.len() {
            Some(list.remove(idx))
        } else {
            None
        }
    }

    /// Append a hidden module to `target`. Returns `false` if already visible anywhere.
    pub fn add(&mut self, target: SlotZone, module: ModuleId) -> bool {
        if self.contains(module) {
            return false;
        }
        self.zone_mut(target).push(module);
        true
    }

    /// Remove a module from whichever zone currently holds it.
    pub fn remove_module(&mut self, module: ModuleId) -> bool {
        let mut removed = false;
        for z in SlotZone::ALL {
            let list = self.zone_mut(z);
            if let Some(pos) = list.iter().position(|&m| m == module) {
                list.remove(pos);
                removed = true;
            }
        }
        removed
    }

    /// Every module not currently placed in Left, Center, or Right.
    pub fn hidden(&self) -> Vec<ModuleId> {
        ModuleId::ALL.into_iter().filter(|&m| !self.contains(m)).collect()
    }

    pub fn for_profile(profile: BarProfile) -> Self {
        match profile {
            BarProfile::Full => Self {
                left: vec![
                    ModuleId::Launcher,
                    ModuleId::Workspaces,
                    ModuleId::Weather,
                    ModuleId::Title,
                ],
                center: vec![ModuleId::Clock],
                right: vec![
                    ModuleId::Tray,
                    ModuleId::Toggles,
                    ModuleId::SysEq,
                    ModuleId::Audio,
                    ModuleId::Backlight,
                    ModuleId::Battery,
                ],
            },
            BarProfile::Minimal => Self {
                left: vec![ModuleId::Launcher, ModuleId::Workspaces],
                center: vec![ModuleId::Clock],
                right: vec![
                    ModuleId::Tray,
                    ModuleId::Audio,
                    ModuleId::Backlight,
                    ModuleId::Battery,
                ],
            },
            BarProfile::Focus => Self {
                left: vec![ModuleId::Launcher, ModuleId::Workspaces],
                center: vec![ModuleId::Clock],
                right: vec![ModuleId::Battery],
            },
        }
    }

    pub fn matching_profile(&self) -> Option<BarProfile> {
        [BarProfile::Full, BarProfile::Minimal, BarProfile::Focus]
            .into_iter()
            .find(|&p| *self == Self::for_profile(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_default_bar_lists_and_deduplicates() {
        let set = crate::config::Settings::default();
        let slots = BarSlots::from_bar_lists(&set.bar_left, &set.bar_center, &set.bar_right);
        assert_eq!(slots, BarSlots::for_profile(BarProfile::Full));
        assert_eq!(slots.hidden(), Vec::<ModuleId>::new());

        let (l, c, r) = slots.to_bar_lists();
        assert_eq!(l, set.bar_left);
        assert_eq!(c, set.bar_center);
        assert_eq!(r, set.bar_right);
    }

    #[test]
    fn move_order_move_zone_hide_and_add() {
        let mut slots = BarSlots::for_profile(BarProfile::Focus);
        assert_eq!(slots.zone(SlotZone::Left), &[ModuleId::Launcher, ModuleId::Workspaces]);
        assert!(!slots.move_order(SlotZone::Left, 0, -1));
        assert!(slots.move_order(SlotZone::Left, 0, 1));
        assert_eq!(slots.zone(SlotZone::Left), &[ModuleId::Workspaces, ModuleId::Launcher]);

        assert!(slots.move_zone(SlotZone::Right, 0, SlotZone::Center));
        assert_eq!(slots.zone(SlotZone::Center), &[ModuleId::Clock, ModuleId::Battery]);
        assert!(slots.zone(SlotZone::Right).is_empty());

        assert_eq!(slots.hide(SlotZone::Center, 1), Some(ModuleId::Battery));
        assert!(slots.hidden().contains(&ModuleId::Battery));
        assert!(slots.add(SlotZone::Right, ModuleId::Battery));
        assert!(!slots.add(SlotZone::Left, ModuleId::Battery));
        assert!(!slots.hidden().contains(&ModuleId::Battery));

        assert!(slots.remove_module(ModuleId::Workspaces));
        assert!(!slots.contains(ModuleId::Workspaces));
    }

    #[test]
    fn profiles_match_their_exact_slots() {
        for profile in [BarProfile::Full, BarProfile::Minimal, BarProfile::Focus] {
            let slots = BarSlots::for_profile(profile);
            assert_eq!(slots.matching_profile(), Some(profile));
        }
    }
}
