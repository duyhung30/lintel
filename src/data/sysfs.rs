use std::{
    fs::{self, File},
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
    path::Path,
};

use crate::msg::{Backlight, Bat, Cpu, Ram, Temp};

fn pread_stack(file: &File, buf: &mut [u8]) -> usize {
    // SAFETY: `file` is open and `buf` is valid writable memory of `buf.len()` bytes.
    let n = unsafe { libc::pread(file.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), 0) };
    if n <= 0 {
        0
    } else {
        (n as usize).min(buf.len())
    }
}

fn parse_u8_ascii(bytes: &[u8]) -> Option<u8> {
    let trimmed = trim_ascii(bytes);
    if trimmed.is_empty() {
        return None;
    }
    let mut val: u16 = 0;
    for &b in trimmed {
        if !b.is_ascii_digit() {
            return None;
        }
        val = val * 10 + u16::from(b - b'0');
        if val > 255 {
            return Some(100);
        }
    }
    Some(val as u8)
}

fn trim_ascii(mut s: &[u8]) -> &[u8] {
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

pub struct BatReader {
    cap_fd: File,
    status_fd: File,
}

impl BatReader {
    pub fn open() -> Option<Self> {
        let dir = Path::new("/sys/class/power_supply");
        let entries = fs::read_dir(dir).ok()?;
        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.starts_with("BAT"))
            .collect();
        names.sort();

        for name in names {
            let base = dir.join(&name);
            let Ok(cap_fd) = File::open(base.join("capacity")) else {
                continue;
            };
            let Ok(status_fd) = File::open(base.join("status")) else {
                continue;
            };
            return Some(Self { cap_fd, status_fd });
        }
        None
    }

    pub fn read(&self) -> Option<Bat> {
        let mut cap_buf = [0u8; 32];
        let cap_n = pread_stack(&self.cap_fd, &mut cap_buf);
        let pct = parse_u8_ascii(&cap_buf[..cap_n])?.min(100);

        let mut st_buf = [0u8; 32];
        let st_n = pread_stack(&self.status_fd, &mut st_buf);
        let status = trim_ascii(&st_buf[..st_n]);

        Some(Bat { pct, charging: status_is_plugged(status) })
    }
}

/// `true` while the pack sits on external power.
///
/// Firmware reports `Charging` only until the pack fills up: a plugged-in laptop at 100% says
/// `Full`, and one held at a charge limit says `Not charging`. Both are still "on AC", so the bar
/// keeps its charging green instead of falling back to the discharge palette.
#[inline]
pub fn status_is_plugged(status: &[u8]) -> bool {
    status.starts_with(b"Charging")
        || status.starts_with(b"Full")
        || status.starts_with(b"Not charging")
}

pub struct CpuReader {
    stat_fd: File,
    prev_total: u64,
    prev_busy: u64,
}

impl CpuReader {
    pub fn open() -> Option<Self> {
        let stat_fd = File::open("/proc/stat").ok()?;
        let mut buf = [0u8; 128];
        let n = pread_stack(&stat_fd, &mut buf);
        let (prev_total, prev_busy) = parse_proc_stat(&buf[..n])?;
        Some(Self { stat_fd, prev_total, prev_busy })
    }

    pub fn read(&mut self) -> Option<Cpu> {
        let mut buf = [0u8; 128];
        let n = pread_stack(&self.stat_fd, &mut buf);
        let (total, busy) = parse_proc_stat(&buf[..n])?;

        let dt = total.saturating_sub(self.prev_total);
        let db = busy.saturating_sub(self.prev_busy);
        self.prev_total = total;
        self.prev_busy = busy;

        let pct = db.saturating_mul(100).checked_div(dt).unwrap_or(0).min(100) as u8;
        Some(Cpu { pct })
    }
}

pub fn parse_proc_stat(bytes: &[u8]) -> Option<(u64, u64)> {
    let line = bytes.split(|&b| b == b'\n').next()?;
    let rest = line.strip_prefix(b"cpu")?;

    let mut cols = [0u64; 8];
    let mut count = 0usize;
    let mut i = 0usize;

    while i < rest.len() && count < cols.len() {
        while i < rest.len() && rest[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= rest.len() || !rest[i].is_ascii_digit() {
            break;
        }
        let mut val = 0u64;
        while i < rest.len() && rest[i].is_ascii_digit() {
            val = val.saturating_mul(10).saturating_add(u64::from(rest[i] - b'0'));
            i += 1;
        }
        cols[count] = val;
        count += 1;
    }

    if count < 4 {
        return None;
    }

    let idle = cols[3].saturating_add(cols[4]);
    let total: u64 = cols[..count].iter().sum();
    let busy = total.saturating_sub(idle);
    Some((total, busy))
}

pub struct MemReader {
    fd: File,
}

impl MemReader {
    pub fn open() -> Option<Self> {
        let fd = File::open("/proc/meminfo").ok()?;
        Some(Self { fd })
    }

    pub fn read(&self) -> Option<Ram> {
        let mut buf = [0u8; 512];
        let n = pread_stack(&self.fd, &mut buf);
        parse_meminfo(&buf[..n])
    }
}

pub fn parse_meminfo(bytes: &[u8]) -> Option<Ram> {
    let mut total_kb: Option<u64> = None;
    let mut avail_kb: Option<u64> = None;

    for line in bytes.split(|&b| b == b'\n') {
        if let Some(rest) = line.strip_prefix(b"MemTotal:") {
            total_kb = parse_first_u64(rest);
        } else if let Some(rest) = line.strip_prefix(b"MemAvailable:") {
            avail_kb = parse_first_u64(rest);
        }
        if total_kb.is_some() && avail_kb.is_some() {
            break;
        }
    }

    let total = total_kb?;
    if total == 0 {
        return None;
    }
    let avail = avail_kb.unwrap_or(0).min(total);
    let used = total.saturating_sub(avail);
    let pct = (used.saturating_mul(100) / total).min(100) as u8;
    let used_mb = (used / 1024) as u32;
    let total_mb = (total / 1024) as u32;
    Some(Ram { pct, used_mb, total_mb })
}

fn parse_first_u64(bytes: &[u8]) -> Option<u64> {
    let mut i = 0usize;
    while i < bytes.len() && !bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i >= bytes.len() {
        return None;
    }
    let mut val = 0u64;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        val = val.saturating_mul(10).saturating_add(u64::from(bytes[i] - b'0'));
        i += 1;
    }
    Some(val)
}

pub struct TempReader {
    fd: File,
}

impl TempReader {
    pub fn open() -> Option<Self> {
        let hwmon = Path::new("/sys/class/hwmon");
        if let Ok(entries) = fs::read_dir(hwmon) {
            let mut dirs: Vec<_> = entries.flatten().map(|e| e.path()).collect();
            dirs.sort();
            let priorities = ["k10temp", "coretemp", "zenpower", "cpu_thermal", "acpitz"];
            for target_name in priorities {
                for dir in &dirs {
                    let Ok(name_raw) = fs::read_to_string(dir.join("name")) else {
                        continue;
                    };
                    if name_raw.trim() == target_name {
                        if let Ok(fd) = File::open(dir.join("temp1_input")) {
                            return Some(Self { fd });
                        }
                    }
                }
            }
            for dir in &dirs {
                if let Ok(fd) = File::open(dir.join("temp1_input")) {
                    return Some(Self { fd });
                }
            }
        }
        let fd = File::open("/sys/class/thermal/thermal_zone0/temp").ok()?;
        Some(Self { fd })
    }

    pub fn read(&self) -> Option<Temp> {
        let mut buf = [0u8; 32];
        let n = pread_stack(&self.fd, &mut buf);
        parse_millideg_c(&buf[..n]).map(|celsius| Temp { celsius })
    }
}

pub fn parse_millideg_c(bytes: &[u8]) -> Option<u8> {
    let val = parse_first_u64(trim_ascii(bytes))?;
    let deg = if val >= 1000 { val / 1000 } else { val };
    Some(deg.min(255) as u8)
}

pub struct BacklightReader {
    fd: File,
    max_brightness: u64,
}

impl BacklightReader {
    pub fn open() -> Option<Self> {
        let dir = Path::new("/sys/class/backlight");
        let entries = fs::read_dir(dir).ok()?;
        let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();

        for base in paths {
            let Ok(max_raw) = fs::read_to_string(base.join("max_brightness")) else {
                continue;
            };
            let Ok(max_brightness) = max_raw.trim().parse::<u64>() else {
                continue;
            };
            if max_brightness == 0 {
                continue;
            }
            let Ok(fd) = File::open(base.join("brightness")) else {
                continue;
            };
            return Some(Self { fd, max_brightness });
        }
        None
    }

    pub fn read(&self) -> Option<Backlight> {
        let mut buf = [0u8; 32];
        let n = pread_stack(&self.fd, &mut buf);
        let cur = parse_first_u64(trim_ascii(&buf[..n]))?;
        let pct = (cur.saturating_mul(100) / self.max_brightness).min(100) as u8;
        Some(Backlight { pct })
    }
}

pub fn adjust_backlight(delta: i8) {
    let arg = if delta >= 0 { "5%+" } else { "5%-" };
    crate::spawn::detached(&["brightnessctl", "set", arg]);
}

/// Absolute backlight percentage, for the control centre's drag slider: 5% steps make the
/// relative `adjust_backlight` unsuitable for absolute jumps.
pub fn set_backlight_pct(pct: u8) {
    let pct = pct.clamp(1, 100);
    let arg = format!("{pct}%");
    crate::spawn::detached(&["brightnessctl", "set", &arg]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UeventFlags {
    pub power_supply: bool,
    pub backlight: bool,
}

pub fn parse_uevent_buf(buf: &[u8]) -> UeventFlags {
    let mut flags = UeventFlags::default();
    for part in buf.split(|&b| b == 0) {
        if part == b"SUBSYSTEM=power_supply" {
            flags.power_supply = true;
        } else if part == b"SUBSYSTEM=backlight" {
            flags.backlight = true;
        }
        if flags.power_supply && flags.backlight {
            break;
        }
    }
    flags
}

#[allow(dead_code)]
pub struct UeventWatch {
    fd: OwnedFd,
}

impl AsFd for UeventWatch {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

#[allow(dead_code)]
impl UeventWatch {
    pub fn new() -> Option<Self> {
        // SAFETY: `socket` takes integer constants and returns a new fd or -1.
        let raw_fd = unsafe {
            libc::socket(
                libc::AF_NETLINK,
                libc::SOCK_DGRAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
                libc::NETLINK_KOBJECT_UEVENT,
            )
        };
        if raw_fd < 0 {
            return None;
        }
        // SAFETY: `raw_fd` was just returned as a valid owned fd by `socket`.
        let fd = unsafe { OwnedFd::from_raw_fd(raw_fd) };
        // SAFETY: `sockaddr_nl` is a plain C struct; zero-initializing sets `nl_pad` and `nl_pid`.
        let mut addr: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
        addr.nl_family = libc::AF_NETLINK as _;
        addr.nl_groups = 1;
        // SAFETY: `fd` is a valid AF_NETLINK socket and `addr` is an initialized `sockaddr_nl`.
        let rc = unsafe {
            libc::bind(
                fd.as_raw_fd(),
                (&addr as *const libc::sockaddr_nl).cast::<libc::sockaddr>(),
                std::mem::size_of::<libc::sockaddr_nl>() as libc::socklen_t,
            )
        };
        if rc < 0 {
            return None;
        }
        Some(Self { fd })
    }

    pub fn poll(&mut self) -> UeventFlags {
        let mut buf = [0u8; 4096];
        let mut flags = UeventFlags::default();
        loop {
            // SAFETY: `self.fd` is a valid non-blocking socket and `buf` is valid writable memory.
            let n =
                unsafe { libc::recv(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), 0) };
            if n < 0 {
                let err = std::io::Error::last_os_error();
                if err.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                break;
            }
            if n == 0 {
                break;
            }
            let len = (n as usize).min(buf.len());
            let next = parse_uevent_buf(&buf[..len]);
            flags.power_supply |= next.power_supply;
            flags.backlight |= next.backlight;
        }
        flags
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn treats_full_and_limited_packs_as_plugged_in() {
        assert!(status_is_plugged(b"Charging"));
        assert!(status_is_plugged(b"Full"));
        assert!(status_is_plugged(b"Not charging"));
        assert!(!status_is_plugged(b"Discharging"));
        assert!(!status_is_plugged(b"Unknown"));
        assert!(!status_is_plugged(b""));
    }

    #[test]
    fn parses_ascii_percentage() {
        assert_eq!(parse_u8_ascii(b"87\n"), Some(87));
        assert_eq!(parse_u8_ascii(b" 100 \n"), Some(100));
        assert_eq!(parse_u8_ascii(b"0"), Some(0));
        assert_eq!(parse_u8_ascii(b"abc"), None);
        assert_eq!(parse_u8_ascii(b""), None);
    }

    #[test]
    fn parses_proc_stat_and_computes_delta() {
        let s1 = b"cpu  100 0 50 850 0 0 0 0 0 0\ncpu0 50 0 25 425\n";
        let s2 = b"cpu  150 0 100 950 0 0 0 0 0 0\n";
        let (t1, b1) = parse_proc_stat(s1).unwrap();
        let (t2, b2) = parse_proc_stat(s2).unwrap();
        assert_eq!((t1, b1), (1000, 150));
        assert_eq!((t2, b2), (1200, 250));
        let pct = ((b2 - b1) * 100) / (t2 - t1);
        assert_eq!(pct, 50);
    }

    #[test]
    fn cpu_reader_opens_live_proc_stat() {
        let mut reader = CpuReader::open().expect("/proc/stat should be readable");
        let sample = reader.read().expect("reading /proc/stat should succeed");
        assert!(sample.pct <= 100);
    }

    #[test]
    fn parses_meminfo_and_millideg() {
        let sample = b"MemTotal:       32768000 kB\nMemFree:         1000000 kB\nMemAvailable:   28672000 kB\n";
        let ram = parse_meminfo(sample).unwrap();
        assert_eq!(ram.total_mb, 32000);
        assert_eq!(ram.used_mb, 4000);
        assert_eq!(ram.pct, 12);

        assert_eq!(parse_millideg_c(b"35250\n"), Some(35));
        assert_eq!(parse_millideg_c(b"42\n"), Some(42));
    }

    #[test]
    fn mem_and_temp_readers_open_live() {
        let mem = MemReader::open().expect("/proc/meminfo should open");
        let r = mem.read().expect("ram read should succeed");
        assert!(r.total_mb > 0 && r.pct <= 100);

        if let Some(tr) = TempReader::open() {
            let t = tr.read().expect("temp read should succeed");
            assert!(t.celsius > 0);
        }
    }

    #[test]
    fn parses_uevent_subsystems() {
        assert_eq!(parse_uevent_buf(b""), UeventFlags::default());

        let power = b"change@/devices/LNXSYSTM:00/power_supply/BAT0\0ACTION=change\0SUBSYSTEM=power_supply\0POWER_SUPPLY_CAPACITY=80\0";
        assert_eq!(parse_uevent_buf(power), UeventFlags { power_supply: true, backlight: false });

        let bl = b"change@/devices/pci0000:00/backlight/intel_backlight\0ACTION=change\0SUBSYSTEM=backlight\0";
        assert_eq!(parse_uevent_buf(bl), UeventFlags { power_supply: false, backlight: true });

        let other = b"add@/devices/virtual/net/lo\0ACTION=add\0SUBSYSTEM=net\0";
        assert_eq!(parse_uevent_buf(other), UeventFlags::default());

        let both = b"ACTION=change\0SUBSYSTEM=power_supply\0\0ACTION=change\0SUBSYSTEM=backlight\0";
        assert_eq!(parse_uevent_buf(both), UeventFlags { power_supply: true, backlight: true });
    }
}
