mod app;
mod canvas;
mod cli;
mod config;
mod control_center;
mod data;
mod font;
mod icons;
mod input;
mod ipc;
mod layout;
mod modules;
mod msg;
mod osd;
mod popup;
mod render;
mod shot;
mod spawn;
mod surface;
mod weather;
mod zones;

use std::{collections::HashMap, process, time::Duration};

use calloop::{
    channel::{self, Event as ChannelEvent},
    generic::Generic,
    signals::{Signal, Signals},
    timer::{TimeoutAction, Timer},
    EventLoop, Interest, Mode, PostAction,
};
use calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::{
    compositor::CompositorState,
    output::OutputState,
    registry::RegistryState,
    seat::SeatState,
    shell::{wlr_layer::LayerShell, xdg::XdgShell},
    shm::Shm,
};
use wayland_client::{globals::registry_queue_init, Connection};
use wayland_protocols::wp::idle_inhibit::zv1::client::zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1;

use crate::{
    app::App,
    config::{InotifyWatch, Settings},
    data::{
        sysfs::{BacklightReader, BatReader, CpuReader, MemReader, TempReader, UeventWatch},
        vol::start_volume_worker,
        CompositorKind,
    },
    font::Fonts,
    input::InputState,
    layout::DIRTY_BAT,
    msg::{Clock, PopupKind, State, SysHistory, WorkerMsg},
};

fn main() {
    let args: Vec<String> = std::env::args().collect();

    // `lintel <command>` drives the running bar over its control socket, then exits. It has to be
    // decided before the `--shot` parser: that parser rejects any bare word, so a subcommand would
    // otherwise be reported as an unknown argument. Bare flags fall through untouched.
    if let Some(code) = cli::run(&args) {
        process::exit(code);
    }

    match shot::parse_shot_args(&args) {
        Ok(Some(shot_args)) => {
            if let Err(err) = shot::render_shot(&shot_args) {
                eprintln!("lintel --shot: {err}");
                process::exit(1);
            }
            return;
        }
        Ok(None) => {}
        Err(err) => {
            eprintln!("lintel: {err}");
            process::exit(2);
        }
    }

    if let Err(err) = run() {
        eprintln!("lintel: {err}");
        process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let set = Settings::load().unwrap_or_default();
    let fonts = Fonts::load_from_settings(&set);

    let bat_reader = BatReader::open();
    let bat = bat_reader.as_ref().and_then(BatReader::read);
    let need_eq = set.has_module("eq");
    let cpu_reader = if set.has_module("cpu") || need_eq { CpuReader::open() } else { None };
    let mem_reader = if set.has_module("ram") || need_eq { MemReader::open() } else { None };
    let temp_reader = if set.has_module("temp") || need_eq { TempReader::open() } else { None };
    let backlight_reader = if set.has_module("backlight") { BacklightReader::open() } else { None };

    let ram = mem_reader.as_ref().and_then(MemReader::read);
    let temp = temp_reader.as_ref().and_then(TempReader::read);
    let backlight = backlight_reader.as_ref().and_then(BacklightReader::read);
    let mut sys_hist = SysHistory::default();
    if let Some(r) = ram {
        sys_hist.push_ram(r.pct);
    }
    if let Some(t) = temp {
        sys_hist.push_temp(t.celsius);
    }

    let default_timer_mins = set.timer.default_mins;
    let mut st = State {
        set,
        clock: Clock::now(),
        timer: crate::msg::FocusTimer::new(default_timer_mins),
        bat,
        ram,
        temp,
        backlight,
        sys_hist,
        ..State::default()
    };
    let compositor_kind = CompositorKind::detect();

    let conn = Connection::connect_to_env()?;
    let (globals, event_queue) = registry_queue_init::<App>(&conn)?;
    let qh = event_queue.handle();

    let compositor_state = CompositorState::bind(&globals, &qh)?;
    let shm = Shm::bind(&globals, &qh)?;
    let layer_shell = LayerShell::bind(&globals, &qh)?;
    let xdg_shell = XdgShell::bind(&globals, &qh)?;
    let registry_state = RegistryState::new(&globals);
    let output_state = OutputState::new(&globals, &qh);
    let seat_state = SeatState::new(&globals, &qh);
    // Optional: without it the caffeine chip collapses instead of offering a dead button.
    let idle_inhibit_mgr = globals.bind::<ZwpIdleInhibitManagerV1, _, _>(&qh, 1..=1, ()).ok();
    st.idle_inhibit = idle_inhibit_mgr.is_some();

    let mut event_loop: EventLoop<App> = EventLoop::try_new()?;
    let loop_handle = event_loop.handle();

    // Block SIGTERM/SIGINT on the main thread BEFORE spawning any worker threads
    // so worker threads inherit the blocked signal mask and signalfd handles shutdown.
    let signals = Signals::new(&[Signal::SIGTERM, Signal::SIGINT])?;
    loop_handle.insert_source(signals, |_, _, app| {
        app.exit = true;
    })?;

    let (worker_tx, worker_rx) = channel::channel::<WorkerMsg>();
    let app_tx = worker_tx.clone();
    #[cfg(feature = "tray")]
    let tray_ctrl = crate::data::tray::TrayController::new(worker_tx.clone());
    #[cfg(feature = "mpris")]
    let mpris_ctrl = crate::data::mpris::MprisController::new(worker_tx.clone());
    let vol_ctrl = start_volume_worker(worker_tx);

    let uevent_watch = UeventWatch::new();
    let uevent_active = uevent_watch.is_some();

    let mut app = App {
        conn: conn.clone(),
        qh,
        loop_handle: loop_handle.clone(),
        registry_state,
        compositor_state,
        output_state,
        seat_state,
        shm,
        layer_shell,
        xdg_shell,
        st,
        fonts,
        input: InputState::new(),
        bars: HashMap::new(),
        popup_surf: None,
        osd_surf: None,
        bat_reader,
        cpu_reader,
        mem_reader,
        temp_reader,
        backlight_reader,
        uevent_active,
        vol_ctrl,
        #[cfg(feature = "tray")]
        tray_ctrl,
        #[cfg(feature = "tray")]
        tray_menu_req_id: 0,
        #[cfg(feature = "tray")]
        tray_menu_pending: None,
        #[cfg(feature = "mpris")]
        mpris_ctrl,
        idle_inhibit_mgr,
        idle_inhibitor: None,
        idle_inhibitor_surf: None,
        sunset_child: None,
        sunset_token: None,
        clock_token: None,
        timer_token: None,
        sys_token: None,
        bl_token: None,
        bl_refresh_token: None,
        osd_token: None,
        worker_tx: app_tx,
        wx_token: None,
        wx_inflight: false,
        wx_fails: 0,
        cc_reader: None,
        cc_token: None,
        cc_confirm_token: None,
        cc_probe_debounce_token: None,
        cc_inflight: false,
        cc_tick: 0,
        compositor_kind,
        compositor_backend: None,
        compositor_token: None,
        reconnect_backoff_secs: 1,
        ipc_socket: None,
        ipc_slots: ipc::Slots::default(),
        bar_hidden: false,
        exit: false,
    };

    loop_handle.insert_source(worker_rx, |evt, _, app| {
        if let ChannelEvent::Msg(msg) = evt {
            app.handle_worker_msg(msg);
        }
    })?;

    WaylandSource::new(conn.clone(), event_queue).insert(loop_handle.clone())?;

    app.install_clock_timer();
    app.sync_sys_timer();
    app.sync_backlight_timer();
    app.connect_compositor();
    app.request_weather();
    app.install_ipc();
    // After `Signals::new`, so the watcher thread inherits the blocked signal mask.
    #[cfg(feature = "tray")]
    app.start_tray_watcher();
    #[cfg(feature = "mpris")]
    app.start_mpris();

    if let Some(watch) = uevent_watch {
        let source = Generic::new(watch, Interest::READ, Mode::Level);
        loop_handle.insert_source(source, |_, watch, app| {
            // SAFETY: `watch` is only mutated (not dropped or closed) via its inner fd.
            let flags = unsafe { watch.get_mut() }.poll();
            if flags.power_supply {
                if let Some(reader) = app.bat_reader.as_ref() {
                    let next = reader.read();
                    if next != app.st.bat {
                        app.st.bat = next;
                        app.mark_module_dirty(DIRTY_BAT);
                    }
                }
                if app.st.popup.as_ref().is_some_and(|p| p.kind == PopupKind::Cc) {
                    app.poll_cc_local();
                }
            }
            if flags.backlight {
                app.poll_backlight_once();
            }
            Ok(PostAction::Continue)
        })?;
    }

    if app.bat_reader.is_some() {
        // Two preads on already-open sysfs descriptors cost ~2 us. With netlink uevents active,
        // plug/unplug and percentage changes arrive immediately, so a 30s safety-net poll is
        // plenty; otherwise fall back to 2s polling.
        let bat_poll =
            if app.uevent_active { Duration::from_secs(30) } else { Duration::from_secs(2) };
        let bat_timer = Timer::from_duration(bat_poll);
        loop_handle.insert_source(bat_timer, move |_, _, app| {
            if let Some(reader) = app.bat_reader.as_ref() {
                let next = reader.read();
                if next != app.st.bat {
                    app.st.bat = next;
                    app.mark_module_dirty(DIRTY_BAT);
                }
            }
            TimeoutAction::ToDuration(bat_poll)
        })?;
    }

    if let Some(dir) = Settings::config_dir() {
        if let Some(watch) = InotifyWatch::new(dir) {
            let source = Generic::new(watch, Interest::READ, Mode::Level);
            loop_handle.insert_source(source, |_, watch, app| {
                // SAFETY: `watch` is only mutated (not dropped or closed) via its inner fields.
                let changed = unsafe { watch.get_mut() }.poll_config_changed("config.json");
                if changed {
                    match Settings::load() {
                        Some(new_set) => app.apply_config_reload(new_set),
                        None => {
                            eprintln!("lintel: config.json is invalid; keeping the running config")
                        }
                    }
                }
                Ok(PostAction::Continue)
            })?;
        }
    }

    conn.flush()?;

    while !app.exit {
        event_loop.dispatch(None, &mut app)?;
        app.draw_dirty();
    }

    app.shutdown();

    Ok(())
}
