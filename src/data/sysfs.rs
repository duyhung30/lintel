use std::{
    fs::{self, File},
    os::fd::AsRawFd,
    path::Path,
};

use crate::msg::{Bat, Cpu};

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
        let charging = status.starts_with(b"Charging");

        Some(Bat { pct, charging })
    }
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
