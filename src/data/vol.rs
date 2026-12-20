use std::{
    io::{BufRead, BufReader},
    process::{Child, Stdio},
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use calloop::channel::Sender as CalloopSender;

use crate::msg::{Vol, VolCmd, WorkerMsg};

#[cfg(feature = "pulse")]
use std::{
    cell::{Cell, RefCell},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    rc::Rc,
};

pub struct VolController {
    tx: Sender<VolCmd>,
    #[cfg(feature = "pulse")]
    wake_fd: Option<OwnedFd>,
    thread: Option<JoinHandle<()>>,
}

impl VolController {
    pub fn send(&self, cmd: VolCmd) {
        let _ = self.tx.send(cmd);
        #[cfg(feature = "pulse")]
        if let Some(fd) = &self.wake_fd {
            let byte = [1u8; 1];
            // SAFETY: writing 1 byte to a valid non-blocking pipe write fd.
            unsafe {
                libc::write(fd.as_raw_fd(), byte.as_ptr().cast(), 1);
            }
        }
    }
}

impl Drop for VolController {
    fn drop(&mut self) {
        self.send(VolCmd::Shutdown);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

pub fn start_volume_worker(msg_tx: CalloopSender<WorkerMsg>) -> VolController {
    let (cmd_tx, cmd_rx) = mpsc::channel::<VolCmd>();

    #[cfg(feature = "pulse")]
    {
        let (wake_r, wake_w) = create_nonblocking_pipe();
        let rx = Arc::new(Mutex::new(cmd_rx));
        let thread = thread::Builder::new()
            .name("lintel-vol".to_string())
            .spawn(move || {
                if let Some(read_fd) = wake_r {
                    if run_pulse_worker(&msg_tx, Arc::clone(&rx), read_fd).is_ok() {
                        return;
                    }
                }
                if let Ok(guard) = rx.lock() {
                    run_wpctl_worker(&msg_tx, &guard);
                }
            })
            .ok();

        VolController { tx: cmd_tx, wake_fd: wake_w, thread }
    }

    #[cfg(not(feature = "pulse"))]
    {
        let thread = thread::Builder::new()
            .name("lintel-vol".to_string())
            .spawn(move || {
                run_wpctl_worker(&msg_tx, &cmd_rx);
            })
            .ok();

        VolController { tx: cmd_tx, thread }
    }
}

#[cfg(feature = "pulse")]
fn create_nonblocking_pipe() -> (Option<OwnedFd>, Option<OwnedFd>) {
    let mut fds = [-1i32; 2];
    // SAFETY: `fds` is a valid 2-int array passed to `pipe2`.
    let rc = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) };
    if rc != 0 {
        return (None, None);
    }
    // SAFETY: `pipe2` succeeded and returned two newly opened owned file descriptors.
    unsafe { (Some(OwnedFd::from_raw_fd(fds[0])), Some(OwnedFd::from_raw_fd(fds[1]))) }
}

#[cfg(feature = "pulse")]
fn run_pulse_worker(
    msg_tx: &CalloopSender<WorkerMsg>,
    cmd_rx: Arc<Mutex<Receiver<VolCmd>>>,
    wake_read_fd: OwnedFd,
) -> Result<(), ()> {
    use libpulse_binding::{
        callbacks::ListResult,
        context::{
            subscribe::{Facility, InterestMaskSet},
            Context, FlagSet as ContextFlagSet, State as ContextState,
        },
        mainloop::{
            api::Mainloop as MainloopApiTrait,
            events::io::FlagSet as IoEventFlagSet,
            standard::{IterateResult, Mainloop},
        },
        proplist::Proplist,
        volume::ChannelVolumes,
    };

    let mut proplist = Proplist::new().ok_or(())?;
    let _ = proplist.set_str(libpulse_binding::proplist::properties::APPLICATION_NAME, "lintel");

    let mainloop = Rc::new(RefCell::new(Mainloop::new().ok_or(())?));
    let ctx = Rc::new(RefCell::new(
        Context::new_with_proplist(&*mainloop.borrow(), "lintel-vol", &proplist).ok_or(())?,
    ));

    ctx.borrow_mut().connect(None, ContextFlagSet::NOFLAGS, None).map_err(|_| ())?;

    loop {
        match mainloop.borrow_mut().iterate(true) {
            IterateResult::Success(_) => {}
            IterateResult::Quit(_) | IterateResult::Err(_) => return Err(()),
        }
        match ctx.borrow().get_state() {
            ContextState::Ready => break,
            ContextState::Failed | ContextState::Terminated => return Err(()),
            _ => {}
        }
    }

    let last_sent = Rc::new(RefCell::new(None::<Vol>));
    let cached_sinks = Rc::new(RefCell::new(Vec::<crate::msg::AudioSink>::new()));
    let cached_default = Rc::new(RefCell::new(String::new()));
    let cached_vol = Rc::new(RefCell::new(Vol::default()));

    let trigger_refresh = {
        let ctx = Rc::clone(&ctx);
        let msg_tx = msg_tx.clone();
        let last_sent = Rc::clone(&last_sent);
        let cached_sinks = Rc::clone(&cached_sinks);
        let cached_default = Rc::clone(&cached_default);
        let cached_vol = Rc::clone(&cached_vol);

        Rc::new(move || {
            let ctx_for_list = Rc::clone(&ctx);
            let msg_tx = msg_tx.clone();
            let last_sent = Rc::clone(&last_sent);
            let cached_sinks = Rc::clone(&cached_sinks);
            let cached_default = Rc::clone(&cached_default);
            let cached_vol = Rc::clone(&cached_vol);

            let intro = ctx.borrow().introspect();
            intro.get_server_info(move |server_info| {
                let default_name = server_info
                    .default_sink_name
                    .as_ref()
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                *cached_default.borrow_mut() = default_name.clone();

                let collected = Rc::new(RefCell::new(Vec::<(String, String, u8, bool)>::new()));
                let collected_cb = Rc::clone(&collected);
                let msg_tx2 = msg_tx.clone();
                let last_sent2 = Rc::clone(&last_sent);
                let cached_sinks2 = Rc::clone(&cached_sinks);
                let cached_vol2 = Rc::clone(&cached_vol);
                let default_name2 = default_name.clone();

                ctx_for_list.borrow().introspect().get_sink_info_list(move |res| match res {
                    ListResult::Item(sink) => {
                        let name = sink.name.as_ref().map(|s| s.to_string()).unwrap_or_default();
                        let desc = sink
                            .description
                            .as_ref()
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| name.clone());
                        let pct = volume_to_pct(sink.volume.avg());
                        collected_cb.borrow_mut().push((name, desc, pct, sink.mute));
                    }
                    ListResult::End => {
                        let items = collected_cb.borrow();
                        let mut sinks = Vec::with_capacity(items.len());
                        let mut cur_val = 0u8;
                        let mut cur_muted = false;
                        let mut cur_sink = default_name2.clone();

                        for (name, desc, pct, muted) in items.iter() {
                            let is_def = *name == default_name2;
                            if is_def {
                                cur_val = *pct;
                                cur_muted = *muted;
                            }
                            sinks.push(crate::msg::AudioSink {
                                name: name.clone(),
                                desc: desc.clone(),
                                is_default: is_def,
                            });
                        }

                        if cur_sink.is_empty() {
                            if let Some((name, _, pct, muted)) = items.first() {
                                cur_sink = name.clone();
                                cur_val = *pct;
                                cur_muted = *muted;
                                if let Some(first_sink) = sinks.first_mut() {
                                    first_sink.is_default = true;
                                }
                            }
                        }

                        *cached_sinks2.borrow_mut() = sinks.clone();
                        let next = Vol { value: cur_val, muted: cur_muted, sink: cur_sink, sinks };
                        *cached_vol2.borrow_mut() = next.clone();
                        if last_sent2.borrow().as_ref() != Some(&next) {
                            *last_sent2.borrow_mut() = Some(next.clone());
                            let _ = msg_tx2.send(WorkerMsg::Vol(next));
                        }
                    }
                    ListResult::Error => {}
                });
            });
        })
    };

    {
        let refresh = Rc::clone(&trigger_refresh);
        ctx.borrow_mut().set_subscribe_callback(Some(Box::new(move |facility, _op, _idx| {
            if matches!(facility, Some(Facility::Sink | Facility::Server)) {
                refresh();
            }
        })));
    }
    ctx.borrow_mut().subscribe(InterestMaskSet::SINK | InterestMaskSet::SERVER, |_| {});

    trigger_refresh();

    let raw_wake_fd = wake_read_fd.as_raw_fd();
    let quit_flag = Rc::new(Cell::new(false));
    let quit_for_io = Rc::clone(&quit_flag);
    let ctx_for_io = Rc::clone(&ctx);
    let cached_vol_io = Rc::clone(&cached_vol);

    let mut pending_cmds: Vec<VolCmd> = Vec::with_capacity(8);
    let mut drain_buf = [0u8; 64];
    let io_ev = mainloop
        .borrow_mut()
        .new_io_event(
            raw_wake_fd,
            IoEventFlagSet::INPUT,
            Box::new(move |_, _, _| {
                // SAFETY: reading from valid non-blocking pipe read fd into stack buffer.
                while unsafe {
                    libc::read(raw_wake_fd, drain_buf.as_mut_ptr().cast(), drain_buf.len())
                } > 0
                {}

                pending_cmds.clear();
                if let Ok(guard) = cmd_rx.lock() {
                    while let Ok(cmd) = guard.try_recv() {
                        pending_cmds.push(cmd);
                    }
                }

                for cmd in pending_cmds.drain(..) {
                    match cmd {
                        VolCmd::Shutdown => {
                            quit_for_io.set(true);
                            return;
                        }
                        VolCmd::Up | VolCmd::Down | VolCmd::MuteToggle | VolCmd::SetPct(_) => {
                            let cur = cached_vol_io.borrow().clone();
                            if cur.sink.is_empty() {
                                continue;
                            }
                            let mut intro = ctx_for_io.borrow().introspect();
                            match cmd {
                                VolCmd::MuteToggle => {
                                    intro.set_sink_mute_by_name(&cur.sink, !cur.muted, None);
                                }
                                VolCmd::Up => {
                                    let target = cur.value.saturating_add(5).min(150);
                                    let mut cv = ChannelVolumes::default();
                                    cv.set(2, pct_to_volume(target));
                                    intro.set_sink_volume_by_name(&cur.sink, &cv, None);
                                }
                                VolCmd::Down => {
                                    let target = cur.value.saturating_sub(5);
                                    let mut cv = ChannelVolumes::default();
                                    cv.set(2, pct_to_volume(target));
                                    intro.set_sink_volume_by_name(&cur.sink, &cv, None);
                                }
                                VolCmd::SetPct(pct) => {
                                    let target = pct.min(150);
                                    let mut cv = ChannelVolumes::default();
                                    cv.set(2, pct_to_volume(target));
                                    intro.set_sink_volume_by_name(&cur.sink, &cv, None);
                                }
                                VolCmd::SelectSink(_) | VolCmd::Shutdown => {}
                            }
                        }
                        VolCmd::SelectSink(name) => {
                            ctx_for_io.borrow_mut().set_default_sink(&name, |_| {});
                        }
                    }
                }
            }),
        )
        .ok_or(())?;

    while !quit_flag.get() {
        match mainloop.borrow_mut().iterate(true) {
            IterateResult::Success(_) => {}
            IterateResult::Quit(_) | IterateResult::Err(_) => break,
        }
    }
    drop(io_ev);
    drop(wake_read_fd);
    Ok(())
}

#[cfg(feature = "pulse")]
pub fn volume_to_pct(vol: libpulse_binding::volume::Volume) -> u8 {
    let normal = f64::from(libpulse_binding::volume::Volume::NORMAL.0);
    let pct = (f64::from(vol.0) * 100.0 / normal).round();
    pct.clamp(0.0, 150.0) as u8
}

#[cfg(feature = "pulse")]
pub fn pct_to_volume(pct: u8) -> libpulse_binding::volume::Volume {
    let normal = f64::from(libpulse_binding::volume::Volume::NORMAL.0);
    let raw = (f64::from(pct.min(150)) * normal / 100.0).round();
    libpulse_binding::volume::Volume(raw.max(0.0) as u32)
}

fn run_wpctl_worker(msg_tx: &CalloopSender<WorkerMsg>, cmd_rx: &Receiver<VolCmd>) {
    let mut last_vol = read_wpctl_volume();
    if let Some(ref v) = last_vol {
        let _ = msg_tx.send(WorkerMsg::Vol(v.clone()));
    }

    let pactl_child: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));
    let (evt_tx, evt_rx) = mpsc::channel::<()>();
    let sub_child = crate::spawn::command("pactl")
        .env("LC_ALL", "C")
        .args(["subscribe"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok();

    let sub_thread = if let Some(mut child) = sub_child {
        let stdout = child.stdout.take();
        *pactl_child.lock().unwrap() = Some(child);
        Some(thread::spawn(move || {
            if let Some(out) = stdout {
                let reader = BufReader::new(out);
                for line in reader.lines().map_while(Result::ok) {
                    if line.contains("sink") || line.contains("server") {
                        let _ = evt_tx.send(());
                    }
                }
            }
        }))
    } else {
        None
    };

    let msg_tx_ev = msg_tx.clone();
    let ev_thread = thread::spawn(move || {
        while evt_rx.recv().is_ok() {
            // 50 ms debounce for bursty pactl subscribe events
            let deadline = Instant::now() + Duration::from_millis(50);
            while let Some(rem) = deadline.checked_duration_since(Instant::now()) {
                if evt_rx.recv_timeout(rem).is_err() {
                    break;
                }
            }
            if let Some(next) = read_wpctl_volume() {
                if last_vol.as_ref() != Some(&next) {
                    last_vol = Some(next.clone());
                    let _ = msg_tx_ev.send(WorkerMsg::Vol(next));
                }
            }
        }
    });

    while let Ok(cmd) = cmd_rx.recv() {
        match cmd {
            VolCmd::Shutdown => break,
            VolCmd::Up => {
                let _ = crate::spawn::command("wpctl")
                    .env("LC_ALL", "C")
                    .args(["set-volume", "-l", "1.5", "@DEFAULT_AUDIO_SINK@", "5%+"])
                    .status();
            }
            VolCmd::Down => {
                let _ = crate::spawn::command("wpctl")
                    .env("LC_ALL", "C")
                    .args(["set-volume", "@DEFAULT_AUDIO_SINK@", "5%-"])
                    .status();
            }
            VolCmd::MuteToggle => {
                let _ = crate::spawn::command("wpctl")
                    .env("LC_ALL", "C")
                    .args(["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"])
                    .status();
            }
            VolCmd::SetPct(pct) => {
                let val = format!("{:.2}", f32::from(pct.min(150)) / 100.0);
                let _ = crate::spawn::command("wpctl")
                    .env("LC_ALL", "C")
                    .args(["set-volume", "@DEFAULT_AUDIO_SINK@", &val])
                    .status();
            }
            VolCmd::SelectSink(name) => {
                let _ = crate::spawn::command("pactl")
                    .env("LC_ALL", "C")
                    .args(["set-default-sink", &name])
                    .status();
            }
        }
        if let Some(next) = read_wpctl_volume() {
            let _ = msg_tx.send(WorkerMsg::Vol(next));
        }
    }

    if let Some(mut child) = pactl_child.lock().unwrap().take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    if let Some(t) = sub_thread {
        let _ = t.join();
    }
    let _ = ev_thread.join();
}

fn read_wpctl_volume() -> Option<Vol> {
    let out = crate::spawn::command("wpctl")
        .env("LC_ALL", "C")
        .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = std::str::from_utf8(&out.stdout).ok()?;
    parse_wpctl_volume(text)
}

pub fn parse_wpctl_volume(raw: &str) -> Option<Vol> {
    let trimmed = raw.trim();
    let rest = trimmed.strip_prefix("Volume:")?.trim();
    let mut parts = rest.split_whitespace();
    let num_str = parts.next()?;
    let ratio: f32 = num_str.parse().ok()?;
    let value = (ratio * 100.0).round().clamp(0.0, 150.0) as u8;
    let muted = trimmed.contains("[MUTED]");
    Some(Vol { value, muted, sink: String::from("@DEFAULT_AUDIO_SINK@"), sinks: Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wpctl_outputs() {
        let v1 = parse_wpctl_volume("Volume: 0.30\n").unwrap();
        assert_eq!(v1.value, 30);
        assert!(!v1.muted);

        let v2 = parse_wpctl_volume("Volume: 0.65 [MUTED]").unwrap();
        assert_eq!(v2.value, 65);
        assert!(v2.muted);

        let v3 = parse_wpctl_volume("Volume: 1.25").unwrap();
        assert_eq!(v3.value, 125);
        assert!(!v3.muted);

        assert!(parse_wpctl_volume("invalid").is_none());
    }

    #[cfg(feature = "pulse")]
    #[test]
    fn pulse_volume_roundtrip() {
        assert_eq!(volume_to_pct(pct_to_volume(0)), 0);
        assert_eq!(volume_to_pct(pct_to_volume(50)), 50);
        assert_eq!(volume_to_pct(pct_to_volume(100)), 100);
        assert_eq!(volume_to_pct(pct_to_volume(150)), 150);
    }
}
