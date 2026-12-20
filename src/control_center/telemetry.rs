//! Cheap local telemetry (`/proc/uptime` + `/sys/class/power_supply`) via pre-opened descriptors.

use std::{
    fs::File,
    os::fd::AsRawFd,
    path::{Path, PathBuf},
};

use super::{CcBatt, ChargeStatus};

struct BatFiles {
    name: String,
    cap: File,
    status: File,
    /// Prefer the energy pair (`uWh`) and fall back to the charge pair (`uAh`).
    energy_now: Option<File>,
    energy_full: Option<File>,
    energy_design: Option<File>,
    charge_now: Option<File>,
    charge_full: Option<File>,
    charge_design: Option<File>,
    power_now: Option<File>,
    current_now: Option<File>,
    voltage_now: Option<File>,
}

/// Reader for the two cheap halves of the panel: `/proc/uptime` and the battery card.
pub struct CcReader {
    uptime: File,
    bat: Option<BatFiles>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct BattSample {
    pct: u8,
    status: ChargeStatus,
    watts_tenths: u32,
    has_watts: bool,
    remain_min: u16,
    has_remain: bool,
    health_pct: u8,
    has_health: bool,
}

fn apply_batt(dst: &mut CcBatt, name: &str, sample: BattSample) -> bool {
    let mut changed = false;
    if dst.name != name {
        dst.name.clear();
        dst.name.push_str(name);
        changed = true;
    }
    if dst.pct != sample.pct {
        dst.pct = sample.pct;
        changed = true;
    }
    if dst.status != sample.status {
        dst.status = sample.status;
        changed = true;
    }
    if dst.watts_tenths != sample.watts_tenths {
        dst.watts_tenths = sample.watts_tenths;
        changed = true;
    }
    if dst.has_watts != sample.has_watts {
        dst.has_watts = sample.has_watts;
        changed = true;
    }
    if dst.remain_min != sample.remain_min {
        dst.remain_min = sample.remain_min;
        changed = true;
    }
    if dst.has_remain != sample.has_remain {
        dst.has_remain = sample.has_remain;
        changed = true;
    }
    if dst.health_pct != sample.health_pct {
        dst.health_pct = sample.health_pct;
        changed = true;
    }
    if dst.has_health != sample.has_health {
        dst.has_health = sample.has_health;
        changed = true;
    }
    changed
}

impl CcReader {
    pub fn open() -> Option<Self> {
        let uptime = File::open("/proc/uptime").ok()?;
        let bat = open_battery();
        Some(Self { uptime, bat })
    }

    /// Seconds since boot, `0` when `/proc/uptime` cannot be re-read.
    pub fn uptime(&self) -> u32 {
        let mut buf = [0u8; 64];
        let n = pread(&self.uptime, &mut buf);
        parse_first_i64(&buf[..n]).unwrap_or(0).clamp(0, i64::from(u32::MAX)) as u32
    }

    /// Updates `dst` in place without cloning the battery name when unchanged.
    /// Returns `true` iff any field of `dst` changed.
    pub fn read_into(&self, dst: &mut CcBatt) -> bool {
        let Some(files) = self.bat.as_ref() else {
            return apply_batt(dst, "", BattSample::default());
        };
        let Some(pct) = read_i64(&files.cap).map(|v| v.clamp(0, 100) as u8) else {
            return apply_batt(dst, "", BattSample::default());
        };
        let mut status = ChargeStatus::Unknown;
        let mut raw = [0u8; 32];
        let n = pread(&files.status, &mut raw);
        if n > 0 {
            status = ChargeStatus::parse(&raw[..n]);
        }

        let mut sample = BattSample { pct, status, ..BattSample::default() };

        // Energy/charge pairs, whichever this firmware publishes.
        let (now, full, design) = match (
            files.energy_now.as_ref().and_then(read_i64),
            files.energy_full.as_ref().and_then(read_i64),
            files.energy_design.as_ref().and_then(read_i64),
        ) {
            (Some(now), Some(full), design) => (now, full, design),
            _ => (
                files.charge_now.as_ref().and_then(read_i64).unwrap_or(0),
                files.charge_full.as_ref().and_then(read_i64).unwrap_or(0),
                files.charge_design.as_ref().and_then(read_i64),
            ),
        };
        let energy_pairs = files.energy_now.is_some() && files.energy_full.is_some();

        // Flow: `power_now` when the firmware has it, otherwise voltage x current. Both paths are
        // optional, so a pack that publishes neither keeps `--` instead of a fake `0.0W`.
        let current_ua = files.current_now.as_ref().and_then(read_i64).unwrap_or(0);
        let flow_uw = match files.power_now.as_ref().and_then(read_i64) {
            Some(uw) => Some(uw.abs()),
            None => {
                let volt = files.voltage_now.as_ref().and_then(read_i64).unwrap_or(0);
                if current_ua != 0 || volt != 0 {
                    Some((current_ua.saturating_mul(volt).unsigned_abs() / 1_000_000) as i64)
                } else {
                    None
                }
            }
        };
        if let Some(flow_uw) = flow_uw {
            sample.watts_tenths =
                (flow_uw.unsigned_abs() / 100_000).min(u64::from(u32::MAX)) as u32;
            sample.has_watts = true;
            // Minutes left: `energy * 60 / power` for the `uWh`/`uW` pair and `charge * 60 /
            // current` for the `uAh`/`uA` pair — the units cancel inside each pair.
            let moved = if status.is_charging() { (full - now).max(0) } else { now.max(0) };
            let per_hour = if energy_pairs { flow_uw.abs() } else { current_ua.abs() };
            if per_hour > 0 {
                sample.remain_min =
                    (moved.saturating_mul(60) / per_hour).clamp(0, i64::from(u16::MAX)) as u16;
                sample.has_remain = true;
            }
        }

        if let Some(design) = design {
            if design > 0 && full > 0 {
                sample.health_pct = (full * 100 / design).clamp(0, 100) as u8;
                sample.has_health = true;
            }
        }
        apply_batt(dst, &files.name, sample)
    }

    /// Battery card contents; an absent or unreadable pack yields the all-`None` default.
    #[cfg(test)]
    pub fn read(&self) -> CcBatt {
        let mut out = CcBatt::default();
        self.read_into(&mut out);
        out
    }
}

fn open_battery() -> Option<BatFiles> {
    let dir = Path::new("/sys/class/power_supply");
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("BAT")))
        .collect();
    paths.sort();

    for base in paths {
        let Some(cap) = File::open(base.join("capacity")).ok() else {
            continue;
        };
        let Some(status) = File::open(base.join("status")).ok() else {
            continue;
        };
        let name = base.file_name().and_then(|n| n.to_str()).unwrap_or("BAT0").to_string();
        return Some(BatFiles {
            name,
            cap,
            status,
            energy_now: File::open(base.join("energy_now")).ok(),
            energy_full: File::open(base.join("energy_full")).ok(),
            energy_design: File::open(base.join("energy_full_design")).ok(),
            charge_now: File::open(base.join("charge_now")).ok(),
            charge_full: File::open(base.join("charge_full")).ok(),
            charge_design: File::open(base.join("charge_full_design")).ok(),
            power_now: File::open(base.join("power_now")).ok(),
            current_now: File::open(base.join("current_now")).ok(),
            voltage_now: File::open(base.join("voltage_now")).ok(),
        });
    }
    None
}

fn pread(file: &File, buf: &mut [u8]) -> usize {
    // SAFETY: `file` is open and `buf` is valid writable memory of `buf.len()` bytes.
    let n = unsafe { libc::pread(file.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), 0) };
    if n <= 0 {
        0
    } else {
        (n as usize).min(buf.len())
    }
}

fn read_i64(file: &File) -> Option<i64> {
    let mut buf = [0u8; 32];
    let n = pread(file, &mut buf);
    parse_first_i64(&buf[..n])
}

pub(super) fn trim_ascii(mut s: &[u8]) -> &[u8] {
    while let Some(&b) = s.first() {
        if b.is_ascii_whitespace() {
            s = &s[1..];
        } else {
            break;
        }
    }
    while let Some(&b) = s.last() {
        if b.is_ascii_whitespace() {
            s = &s[..s.len() - 1];
        } else {
            break;
        }
    }
    s
}

fn parse_first_i64(bytes: &[u8]) -> Option<i64> {
    let trimmed = trim_ascii(bytes);
    let (negative, digits_src) = match trimmed.first() {
        Some(b'-') => (true, &trimmed[1..]),
        _ => (false, trimmed),
    };
    let mut val: i64 = 0;
    let mut count = 0;
    for &b in digits_src {
        if !b.is_ascii_digit() {
            break;
        }
        val = val.saturating_mul(10).saturating_add(i64::from(b - b'0'));
        count += 1;
    }
    if count == 0 {
        None
    } else {
        Some(if negative { -val } else { val })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telemetry_labels_degrade_to_placeholders() {
        let empty = CcBatt::default();
        assert_eq!(empty.watts_label().as_str(), "--");
        assert_eq!(empty.remain_label().as_str(), "--");
        assert_eq!(empty.health_label().as_str(), "--");
        assert_eq!(empty.status.label(), "--");

        let charging = CcBatt {
            pct: 84,
            status: ChargeStatus::Charging,
            watts_tenths: 425,
            has_watts: true,
            remain_min: 62,
            has_remain: true,
            health_pct: 91,
            has_health: true,
            ..CcBatt::default()
        };
        assert_eq!(charging.watts_label().as_str(), "+42W");
        assert_eq!(charging.remain_label().as_str(), "1H02M");
        assert_eq!(charging.health_label().as_str(), "91%");
        assert!(charging.plugged());

        let discharging = CcBatt {
            status: ChargeStatus::Discharging,
            watts_tenths: 87,
            has_watts: true,
            remain_min: 9,
            has_remain: true,
            ..CcBatt::default()
        };
        assert_eq!(discharging.watts_label().as_str(), "8.7W");
        assert_eq!(discharging.remain_label().as_str(), "9M");
        assert!(!discharging.plugged());
    }

    #[test]
    fn apply_batt_reports_changes_in_place() {
        let mut dst = CcBatt::default();
        let full = BattSample {
            pct: 84,
            status: ChargeStatus::Charging,
            watts_tenths: 420,
            has_watts: true,
            remain_min: 35,
            has_remain: true,
            health_pct: 91,
            has_health: true,
        };

        assert!(apply_batt(&mut dst, "BAT0", full));
        assert_eq!(dst.name, "BAT0");
        assert_eq!(dst.pct, 84);
        assert_eq!(dst.status, ChargeStatus::Charging);
        assert_eq!(dst.watts_tenths, 420);
        assert!(dst.has_watts);
        assert_eq!(dst.remain_min, 35);
        assert!(dst.has_remain);
        assert_eq!(dst.health_pct, 91);
        assert!(dst.has_health);

        // Identical sample: no change reported and existing name buffer kept.
        let name_ptr = dst.name.as_ptr();
        assert!(!apply_batt(&mut dst, "BAT0", full));
        assert_eq!(dst.name.as_ptr(), name_ptr);

        // Individual field changes each trigger `true`.
        assert!(apply_batt(&mut dst, "BAT1", full));
        assert!(apply_batt(&mut dst, "BAT1", BattSample { pct: 85, ..full }));
        assert!(apply_batt(
            &mut dst,
            "BAT1",
            BattSample { pct: 85, status: ChargeStatus::Discharging, ..full }
        ));
        assert!(apply_batt(
            &mut dst,
            "BAT1",
            BattSample { pct: 85, status: ChargeStatus::Discharging, watts_tenths: 410, ..full }
        ));
        assert!(apply_batt(
            &mut dst,
            "BAT1",
            BattSample {
                pct: 85,
                status: ChargeStatus::Discharging,
                watts_tenths: 410,
                has_watts: false,
                ..full
            }
        ));
        assert!(apply_batt(
            &mut dst,
            "BAT1",
            BattSample {
                pct: 85,
                status: ChargeStatus::Discharging,
                watts_tenths: 410,
                has_watts: false,
                remain_min: 30,
                ..full
            }
        ));
        assert!(apply_batt(
            &mut dst,
            "BAT1",
            BattSample {
                pct: 85,
                status: ChargeStatus::Discharging,
                watts_tenths: 410,
                has_watts: false,
                remain_min: 30,
                has_remain: false,
                ..full
            }
        ));
        assert!(apply_batt(
            &mut dst,
            "BAT1",
            BattSample {
                pct: 85,
                status: ChargeStatus::Discharging,
                watts_tenths: 410,
                has_watts: false,
                remain_min: 30,
                has_remain: false,
                health_pct: 90,
                ..full
            }
        ));
        assert!(apply_batt(
            &mut dst,
            "BAT1",
            BattSample {
                pct: 85,
                status: ChargeStatus::Discharging,
                watts_tenths: 410,
                has_watts: false,
                remain_min: 30,
                has_remain: false,
                health_pct: 90,
                has_health: false,
            }
        ));

        // Resetting to default reports change once, then stays quiet.
        assert!(apply_batt(&mut dst, "", BattSample::default()));
        assert_eq!(dst, CcBatt::default());
        assert!(!apply_batt(&mut dst, "", BattSample::default()));
    }

    #[test]
    fn reader_handles_this_machines_files() {
        // `/proc/uptime` and `/sys/class/power_supply` exist on the build host, so this exercises
        // the real preads instead of a mocked path.
        let reader = CcReader::open().expect("reader should open");
        assert!(reader.uptime() > 0);
        let bat = reader.read();
        let mut reused = CcBatt::default();
        let _ = reader.read_into(&mut reused);
        if !bat.name.is_empty() {
            assert!(bat.pct <= 100);
            assert!(reused.pct <= 100);
            assert_eq!(reused.name, bat.name);
        }
    }

    #[test]
    fn parses_battery_thresholds() {
        assert_eq!(ChargeStatus::parse(b"Charging\n"), ChargeStatus::Charging);
        assert_eq!(ChargeStatus::parse(b"Full\n"), ChargeStatus::Full);
        assert_eq!(ChargeStatus::parse(b"Not charging\n"), ChargeStatus::NotCharging);
        assert_eq!(ChargeStatus::parse(b"Discharging\n"), ChargeStatus::Discharging);
        assert_eq!(ChargeStatus::parse(b""), ChargeStatus::Unknown);
        assert_eq!(parse_first_i64(b"55439.44 303811.69\n"), Some(55439));
        assert_eq!(parse_first_i64(b"  \n"), None);
        assert_eq!(parse_first_i64(b"900000\n"), Some(900000));
    }
}
