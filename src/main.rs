mod app;
mod canvas;
mod config;
mod font;
mod icons;
mod render;
mod surface;

use std::{collections::HashMap, process};

use calloop::{
    signals::{Signal, Signals},
    EventLoop,
};
use calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::{
    compositor::CompositorState, output::OutputState, registry::RegistryState,
    shell::wlr_layer::LayerShell, shm::Shm,
};
use wayland_client::{globals::registry_queue_init, Connection};

use crate::{app::App, config::Settings, font::Fonts};

fn main() {
    if let Err(err) = run() {
        eprintln!("lintel: {err}");
        process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let set = Settings::load();
    let fonts = Fonts::load(&set.font_path, &set.font_fallbacks);

    let conn = Connection::connect_to_env()?;
    let (globals, event_queue) = registry_queue_init::<App>(&conn)?;
    let qh = event_queue.handle();

    let compositor_state = CompositorState::bind(&globals, &qh)?;
    let shm = Shm::bind(&globals, &qh)?;
    let layer_shell = LayerShell::bind(&globals, &qh)?;
    let registry_state = RegistryState::new(&globals);
    let output_state = OutputState::new(&globals, &qh);

    let mut app = App {
        conn: conn.clone(),
        qh,
        registry_state,
        compositor_state,
        output_state,
        shm,
        layer_shell,
        set,
        fonts,
        bars: HashMap::new(),
        exit: false,
    };

    let mut event_loop: EventLoop<App> = EventLoop::try_new()?;
    let loop_handle = event_loop.handle();

    let signals = Signals::new(&[Signal::SIGTERM, Signal::SIGINT])?;
    loop_handle.insert_source(signals, |_, _, app| {
        app.exit = true;
    })?;

    WaylandSource::new(conn.clone(), event_queue).insert(loop_handle)?;

    conn.flush()?;

    while !app.exit {
        event_loop.dispatch(None, &mut app)?;
        app.draw_dirty();
    }

    Ok(())
}
