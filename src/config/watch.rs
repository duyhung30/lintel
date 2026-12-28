//! Raw `libc` inotify watcher for atomic `config.json` reloads.

use std::{
    ffi::CString,
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
        unix::ffi::OsStrExt,
    },
    path::{Path, PathBuf},
};

pub struct InotifyWatch {
    fd: OwnedFd,
    wd: i32,
    watching_parent: bool,
    dir: PathBuf,
}

impl AsFd for InotifyWatch {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

impl InotifyWatch {
    pub fn new(dir: PathBuf) -> Option<Self> {
        // SAFETY: `inotify_init1` takes integer flags and returns a new fd or -1.
        let raw_fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if raw_fd < 0 {
            return None;
        }
        // SAFETY: `raw_fd` was just returned as a valid owned fd by `inotify_init1`.
        let fd = unsafe { OwnedFd::from_raw_fd(raw_fd) };

        if dir.is_dir() {
            let wd = add_watch(
                fd.as_raw_fd(),
                &dir,
                libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_CREATE,
            );
            if wd < 0 {
                return None;
            }
            return Some(Self { fd, wd, watching_parent: false, dir });
        }

        if let Some(parent) = dir.parent() {
            if parent.is_dir() {
                let wd = add_watch(fd.as_raw_fd(), parent, libc::IN_CREATE | libc::IN_MOVED_TO);
                if wd >= 0 {
                    return Some(Self { fd, wd, watching_parent: true, dir });
                }
            }
        }
        None
    }

    pub fn poll_config_changed(&mut self, target_file: &str) -> bool {
        let mut buf = [0u8; 4096];
        let mut changed = false;

        loop {
            // SAFETY: reading into valid stack buffer from valid owned inotify fd.
            let n = unsafe { libc::read(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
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

            let total = n as usize;
            let mut offset = 0usize;
            let header_size = std::mem::size_of::<libc::inotify_event>();

            while offset + header_size <= total {
                // SAFETY: `offset + header_size <= total` guarantees bounds for unaligned read.
                let ev = unsafe {
                    std::ptr::read_unaligned(buf.as_ptr().add(offset).cast::<libc::inotify_event>())
                };
                let name_start = offset + header_size;
                let name_len = ev.len as usize;
                let next_offset = name_start.saturating_add(name_len).min(total);
                let name_slice = &buf[name_start..next_offset];
                let end = name_slice.iter().position(|&b| b == 0).unwrap_or(name_slice.len());
                let name = &name_slice[..end];

                if self.watching_parent {
                    if self.dir.is_dir() {
                        let new_wd = add_watch(
                            self.fd.as_raw_fd(),
                            &self.dir,
                            libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_CREATE,
                        );
                        if new_wd >= 0 {
                            // SAFETY: removing old watch descriptor on valid inotify fd.
                            unsafe { libc::inotify_rm_watch(self.fd.as_raw_fd(), self.wd) };
                            self.wd = new_wd;
                            self.watching_parent = false;
                            if self.dir.join(target_file).exists() {
                                changed = true;
                            }
                        }
                    }
                } else if name == target_file.as_bytes() {
                    changed = true;
                }

                offset = next_offset;
                if name_len == 0 && offset == name_start {
                    offset = name_start;
                }
            }
        }

        changed
    }
}

fn add_watch(inotify_fd: i32, path: &Path, mask: u32) -> i32 {
    let Ok(c_path) = CString::new(path.as_os_str().as_bytes()) else {
        return -1;
    };
    // SAFETY: `c_path` is NUL-terminated and `inotify_fd` is valid.
    unsafe { libc::inotify_add_watch(inotify_fd, c_path.as_ptr(), mask) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn inotify_detects_atomic_rename_saves() {
        let dir = std::env::temp_dir().join(format!("lintel-inotify-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let mut watch = InotifyWatch::new(dir.clone()).unwrap();
        let tmp = dir.join("config.json.tmp");
        let target = dir.join("config.json");

        fs::write(&tmp, br#"{"bar_h":36}"#).unwrap();
        fs::rename(&tmp, &target).unwrap();
        assert!(watch.poll_config_changed("config.json"));
        assert!(!watch.poll_config_changed("config.json"));

        fs::write(&tmp, br#"{"bar_h":40}"#).unwrap();
        fs::rename(&tmp, &target).unwrap();
        assert!(watch.poll_config_changed("config.json"));

        let _ = fs::remove_dir_all(&dir);
    }
}
