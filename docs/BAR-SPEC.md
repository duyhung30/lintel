# BAR-SPEC.md — `lintel` Implementable Design Contract

- **Target compositors**: `niri` & `Hyprland` (auto-detected at runtime via IPC env vars; layer-shell compatible with `sway`).
- **Target OS**: Linux / CachyOS (Wayland, PipeWire/WirePlumber, sysfs/procfs).
- **Language**: Rust 2021. No UI toolkit. No GPU.

---

## 0. Scope

**MUST**
- One `zwlr_layer_surface_v1` per `wl_output` for the bar (horizontal `top`/`bottom` and vertical `left`/`right`), with dynamic monitor hotplug (`new_output` / `output_destroyed`).
- Popups (`cal`, `sys`, `sound`, `wx`, `cc`) via `xdg_popup` attached to the bar layer surface (`get_popup` + `xdg_positioner`) on demand; `settings` (`640x436`) opens as a centered `Layer::Overlay` surface (`Anchor::empty()`, `exclusive_zone = -1`, `KeyboardInteractivity::Exclusive`, namespace `lintel-settings`); solid-theme popups use `Xrgb8888` + `opaque_region`.
- Control centre (`cc`, `296x425` / `373` w/o MPRIS) behind the battery cell: session buttons (incl. two-step `PWR`), Wi-Fi/BT/CAF/SUN/DND tiles, volume + backlight 20-rung ladders, power profile switcher, battery card (watts / ETA / health), optional MPRIS card, footer buttons (`MNT` etc.).
- `weather` pill (`54x22` framed box, `9x9` icon at `2x` + `NN°`) fed by Open-Meteo, with a `280x266` `wx` panel (header / hero / HUM-WIND-RAIN / 5 hourly / 3 daily min-max rows). Every popup (including `wx` and `cc`) is centred on its trigger and clears the bar by `POPUP_GAP = 8 px`.
- Clickable toggle chips (`caffeine` via `zwp_idle_inhibit_manager_v1` with multi-output rebind; `sunset` owning a `wlsunset` child cleanly terminated on bar exit via bounded `SIGTERM`). Both send synchronous desktop notifications (`notify-send -a lintel -t 2000 -h string:x-canonical-private-synchronous:<tag>` via `spawn::detached`) on toggle and active `sunset` forced-night mode change (silent on `App::shutdown()`).
- Focus/Pomodoro timer (`timer`): `22x22` chip when idle, framed `MM:SS` pill while running/paused/finished (left = start/pause, right = reset, wheel = preset), zero idle wakeups (1s timer armed only while `Running`), optional `makoctl` DND + `notify-send` on finish.
- MPRIS media pill (`media`, `feature = "mpris"`): signal-only `zbus` worker (no `playerctl`, no polling) showing `Artist - Title`, cut to `media.max_chars`; left = play/pause, right = `media` panel (prev / play-pause / next, header cycles players; `popup.media` can remap it), wheel = prev/next (250ms debounce). Collapses to `0px` when nothing is playing or paused.
- Control socket IPC (`$XDG_RUNTIME_DIR/lintel-$WAYLAND_DISPLAY.sock` or `LINTEL_SOCKET`) and `lintel <command>` CLI (`ping`, `version`, `status`, `reload`, `clock-date`, `popup`, `vol`, `bl`, `bar`, `tray`, `weather`, `caffeine`, `sunset`, `sunset-night`, `timer`, `media`, `quit`; boolean commands also accept `toggle`).
- Edge-rail OSD (`SKind::Osd`, `50x216`) via `zwlr_layer_surface_v1` (`Overlay`, anchored right, margin 16, click-through) showing volume **and** backlight changes (volume suppressed while `sound` is open; backlight suppressed while `cc` is open), auto-dismissed via timer.
- Auto-detect compositor (`NIRI_SOCKET` → niri, `HYPRLAND_INSTANCE_SIGNATURE` → Hyprland) behind a unified `CompositorBackend`.
- Core modules declared by config (`launcher`, `sep`, `ws`, `title`, `weather`, `clock`, `caffeine`, `sunset`, `timer`, `cpu`, `ram`, `temp`, `eq`, `vol`, `backlight`, `bat`/`power`) + optional `tray` (`feature = "tray"`) and `media` (`feature = "mpris"`); two-pass runtime layout (no hardcoded pixel positions).
- Built-in `3x5` pixel ASCII font (`pixel3x5`) plus optional direct `.ttf`/`.otf` font loading (`feature = "ttf"`, `font_fallbacks`) and built-in 1-bit pixel icons compiled in `.rodata` (`src/icons.rs`).
- Integer HiDPI scaling (`wl_output.scale`).
- 100% event-driven main loop (`calloop`); UI thread never blocks on subprocesses or slow I/O. Kernel `NETLINK_KOBJECT_UEVENT` drives immediate battery and backlight updates (with timer fallbacks if netlink is unavailable).
- Redraw only when relevant state actually changes (pre-render dirty gating, never post-render pixel hashing).

**MUST NOT**
- Depend on `gtk*`, `qt*`, `iced`, `egui`, `slint`, `relm4`, `cairo`, `tiny-skia`, `fontconfig`, `fontdb`, or any GL/EGL/Vulkan.
- Allocate a full-output buffer for transparent overlays/catchers.
- Spawn subprocesses on a polling loop (zero `niri msg` / `pactl` polling).
- Wake up faster than 1 Hz while idle (60 s interval when clock hides seconds and CPU module is disabled).

---

## 1. Dependencies (pin compatible versions)

```toml
[dependencies]
smithay-client-toolkit = { version = "0.20", default-features = false, features = ["calloop"] }
wayland-client = "0.31"
wayland-protocols = { version = "0.32", features = ["client", "staging", "unstable"] }
calloop = { version = "0.14", features = ["signals"] }
calloop-wayland-source = "0.4"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
libc = "0.2"

# Optional features (kept minimal to stay within binary & PSS budgets)
libpulse-binding = { version = "2.29", optional = true }
ab_glyph = { version = "0.2", optional = true }
zbus = { version = "5", default-features = false, features = ["async-io", "blocking-api"], optional = true }
image = { version = "0.25", default-features = false, features = ["png"], optional = true }

[features]
default = ["pulse", "ttf", "tray", "mpris"]
pulse = ["dep:libpulse-binding"]
ttf = ["dep:ab_glyph"]
tray = ["dep:zbus"]
mpris = ["dep:zbus"]
icons = ["dep:image"]

[profile.release]
opt-level = 3
lto = "fat"
codegen-units = 1
panic = "abort"
strip = true
```

Notes:
- Keep `wayland-client`, `wayland-protocols`, and `calloop` minor versions aligned with `smithay-client-toolkit` re-exports to avoid duplicate crate graphs.
- `inotify` uses `libc::inotify_init1` / `inotify_add_watch` directly wrapped in `calloop::generic::Generic` (no extra crate).
- `--shot out.png` uses a tiny zero-dependency uncompressed PNG encoder (`src/shot.rs`, raw DEFLATE stored blocks + CRC32/Adler32) so offline rendering works in default builds without `image`.

---

## 2. File Layout

```text
src/
├── main.rs            bootstrap: CLI (ipc / --shot), readers, UeventWatch, Signals, globals, EventLoop, run
├── app/               App state & calloop handlers (split from former app.rs)
│   ├── mod.rs         App struct, Drop/shutdown(), dirty gating, draw_dirty(), worker_msg, reload, compositor
│   ├── toggles.rs     caffeine idle inhibitor (+ repair on output loss), sunset daemon & 1s reaper, synchronous notify-send notifications
│   ├── timers.rs      clock, sys (2s), backlight (500ms fallback + 80ms refresh), weather (refresh_mins), focus timer (1s only while Running)
│   ├── popups.rs      xdg_popup lifecycle, cal month step, sound/sys refresh, OSD show/close
│   ├── control_center.rs cc timers (1s local, 5s probe, 250ms debounce, 3s PWR), actions, TUI launcher
│   ├── ipc.rs         Control socket listener/accept, focused-output ipc_popup, ipc::Host impl
│   └── wayland.rs     idle-inhibit, compositor, output, layer, xdg_popup, shm & registry handlers, set_bar_visible() / bar_hidden
├── surface.rs         SurfaceRole (Layer/Popup), SKind, create_bar/popup/osd, opaque_region
├── render.rs          draw_surf(), dirty gating, per-slot partial damage, opaque popups, HiDPI scale
├── canvas.rs          Canvas { px: &mut [u8] }: fill, rect, rounded_rect, outline, blend, blit
├── icons.rs           1-bit monochrome pixel bitmaps in .rodata (7x7/8x8/9x9/11x11/13x7/16x13; dead icons pruned)
├── font/              Built-in 3x5 pixel ASCII font + optional ab_glyph TTF flat-arena LRU (<= 1 MB)
│   ├── mod.rs         Fonts facade & dispatch
│   ├── pixel3x5.rs    Built-in 3x5 font, SplitAxis/SplitText, draw_split, measure, height
│   └── ttf.rs         #[cfg(feature = "ttf")] TtfFonts LRU arena
├── layout.rs          horizontal & vertical two-pass measure & draw, separator pruning, DIRTY_* bits
├── zones.rs           Zones: per-surface slot-indexed Vec<(usize, Rect, Act)>, hit(x, y), find_rect
├── popup/             xdg_popup sizing, uniform xdg_positioner, aligned_anchor;
│                      mod.rs (dispatch/placement), cal.rs, sys.rs, sound.rs, wx.rs, settings.rs, media.rs,
│                      tray_menu.rs
├── control_center/    `cc` panel (296x425 / 373 w/o MPRIS), split from former control_center.rs
│   ├── mod.rs         re-exports, PowerProfile/CcAct/ChargeStatus/CcBatt/CcMedia/CcProbe/CcData/demo()
│   ├── telemetry.rs   CcReader (/proc/uptime + sysfs battery, read_into in-place diffing)
│   ├── probe.rs       concurrent std::thread::scope probe worker (5 threads), parsers & PATH resolvers
│   └── draw.rs        geometry constants, compile-time assertions, zero-alloc sink_label, draw_*
├── osd.rs             Overlay OSD lifecycle (open/update/timeout/close), edge-rail render (volume/backlight)
├── input.rs           pointer_frame (press_serial, slider drag), keyboard (Esc), wheel, cursor shape
├── ipc/               Control socket (split from former ipc.rs)
│   ├── mod.rs         Public re-exports
│   ├── proto.rs       Control socket protocol (parse, Cmd, USAGE, dispatch, Host)
│   └── transport.rs   Path rule, bind, SocketFile, Slots, non-blocking Client & request
├── cli.rs             `lintel <command>` argv -> canonical request line -> reply -> exit code
├── msg.rs             State, WorkerMsg, VolCmd, Act, PopupKind, Clock, FocusTimer/TimerPhase, MediaState/PlaybackStatus, Bat/Cpu/Ram/Temp/Backlight/Vol/Toggles
├── config/            Settings & Theme (split from former config.rs)
│   ├── mod.rs         BarPos, OsdStyle, Settings (JSON), try_load/from_json_str, font finder
│   ├── theme.rs       Theme, ThemeScheme, ColorMode (dark/light/auto), ThemeConfig, PRESETS (yami/vesper/seoulbones-light), contrast helpers, hex parsing, mix()
│   ├── slots.rs       ModuleId, SlotZone, BarProfile, BarSlots (Left/Center/Right layout & presets)
│   ├── sync.rs        Idempotent theme sync for mako & anyrun (`apply_ecosystem_sync`)
│   └── watch.rs       Raw libc directory inotify hot-reload (InotifyWatch)
├── weather.rs         Open-Meteo fixed-size snapshot, `curl` worker thread, WMO code mapping
├── shot.rs            --shot offline fixture renderer + minimal zero-dep PNG writer
├── spawn.rs           command() & detached() clearing inherited SIGTERM/SIGINT mask before exec
├── data/
│   ├── mod.rs         CompositorBackend trait + auto-detect + clean_app_name()
│   ├── niri.rs        non-blocking EventStream + windows/workspaces state + command socket
│   ├── hyprland.rs    .socket.sock init/commands + non-blocking .socket2.sock stream
│   ├── sysfs.rs       pre-opened FDs + pread() (Bat, Cpu, Mem, Temp, Backlight) + netlink UeventWatch
│   ├── vol.rs         libpulse-binding subscribe + sink/volume control (fallback: pactl + wpctl)
│   ├── tray/          (cfg feature = "tray") SNI tray: mod.rs (controller, Properties.GetAll,
│   │                  ARGB downscale), watcher.rs (eager watcher + tray_lazy), dbusmenu.rs
│   └── mpris.rs       (cfg feature = "mpris") signal-only MPRIS2 session: player registry,
│                      selection/cycle, PlayPause/Next/Previous
└── modules/
    ├── mod.rs         Module trait, StackStr<N>, pill/toggle helpers, popup_action_for, dispatch table
    ├── launcher.rs    settings button (7x7/8x8/9x9/11x11 marks); left opens `settings`, right spawns `launcher_cmd`
    ├── sep.rs         1px separator rule (auto-pruned without visible neighbours)
    ├── ws.rs          filters workspaces by surface out_name (active vs focused)
    ├── title.rs       per-output focused app name via clean_app_name() (hidden in vertical mode)
    ├── clock.rs       HH:MM · dd.mm.yy (vertical HH/MM or right-click dd/mm/yy)
    ├── tray.rs        (cfg feature = "tray") collapsible drawer + zero-alloc applet icon matching
    ├── cpu.rs         5-block CPU meter
    ├── eq.rs          46x22 EQ 3-bar CPU/RAM/TEMP meter
    ├── ram.rs         5-block RAM meter
    ├── temp.rs        4x11 vertical temp gauge + °C
    ├── weather.rs     54x22 framed pill: 9x9@2x WMO icon + "NN°"
    ├── caffeine.rs    22x22 idle-inhibitor toggle chip
    ├── sunset.rs      22x22 wlsunset toggle chip (right-click forced night)
    ├── timer.rs       22x22 Pomodoro chip when idle, framed MM:SS pill while running/paused/finished (left start/pause, right reset, wheel preset)
    ├── media.rs       (cfg feature = "mpris") framed playback pill / vertical toggle chip; 0px without a player
    ├── vol.rs         9x9@2x speaker pill + XX%
    ├── backlight.rs   3-tier 9x9@2x sun pill + XX%
    └── bat.rs         48x22 inline-fill battery ("bat" / "power"), split-colour label
```

---

## 3. Core Types

```rust
enum SKind { Bar, Popup, Osd }

enum SurfaceRole {
    Layer(LayerSurface),
    Popup(Popup),
}

#[derive(PartialEq, Eq, Clone)]
struct Workspace {
    id: i64,                 // i64 to handle/filter Hyprland negative special workspace IDs
    idx: u32,
    output: String,          // MUST match Surf.out_name for per-monitor filtering
    name: String,
    active: bool,            // visible/active on its own output
    focused: bool,           // globally focused workspace across all outputs
    urgent: bool,
}

#[derive(PartialEq, Eq, Clone)]
struct AudioSink {
    name: String,            // PulseAudio/PipeWire sink name
    desc: String,            // Human-readable description
    is_default: bool,
}

#[derive(PartialEq, Eq, Clone)]
struct Vol {
    value: u8,               // 0..=150
    muted: bool,
    sink: String,
    sinks: Vec<AudioSink>,
}

#[derive(PartialEq, Eq, Clone, Copy)]
struct Cpu { pct: u8 }
struct Ram { pct: u8, used_mb: u32, total_mb: u32 }
struct Temp { celsius: u8 }
struct Backlight { pct: u8 }
struct SysHistory { cpu: [u8; 20], ram: [u8; 20], temp: [u8; 20] }
struct Toggles { caffeine: bool, sunset: bool, sunset_night: bool }

enum PopupKind { Cal, Sys, Sound, Wx, Cc, Settings, Media /* cfg mpris */ }
enum TimerPhase { Idle, Running, Paused, Finished }
struct FocusTimer { phase: TimerPhase, remaining_s: u32, preset_mins: u8 }

#[derive(Default)]
struct State {
    set: Settings,           // includes theme_cfg (ThemeConfig { mode, dark, light }) & cached active theme: Theme (10 tokens incl. charge)
    clock: Clock,            // year, month, day, weekday, h, m, s
    clock_date: bool,        // vertical-bar right-click toggle (HH/MM vs dd/mm/yy)
    bat: Option<Bat>,        // pct, charging
    cpu: Option<Cpu>,
    ram: Option<Ram>,
    temp: Option<Temp>,
    backlight: Option<Backlight>,
    sys_hist: SysHistory,
    vol: Vol,
    vol_known: bool,
    toggles: Toggles,
    timer: FocusTimer,
    idle_inhibit: bool,      // compositor exposed zwp_idle_inhibit_manager_v1
    ws: Vec<Workspace>,
    titles: HashMap<String, String>, // out_name -> cleaned app name on that output
    popup: Option<PopupState>,
    osd: Option<OsdState>,
    wx: Option<WeatherSnapshot>,
    cc: CcData,
    #[cfg(feature = "tray")]
    tray_open: bool,
    #[cfg(feature = "tray")]
    tray: Vec<TrayItem>,
    #[cfg(feature = "tray")]
    tray_menu: Option<TrayMenuState>, // open com.canonical.dbusmenu panel + nav_stack
    #[cfg(feature = "mpris")]
    media: Option<MediaState>,        // bus_name, identity, status, title, artist, player_count
}

struct PopupState {
    kind: PopupKind,
    out_id: ObjectId,
    out_name: String,
    anchor_rect: Rect,
    cal_year: i32,
    cal_month: u8,           // 1..=12
    slider_rect: Option<Rect>,
}

enum OsdKind { Volume, Backlight }

struct OsdState {
    out_id: ObjectId,
    kind: OsdKind,
    pct: u8,
    muted: bool,
}

enum WorkerMsg {
    Vol(Vol),
    Weather(Option<WeatherSnapshot>),
    Cc(CcProbe),
    #[cfg(feature = "tray")]
    Tray(Vec<TrayItem>),
    #[cfg(feature = "tray")]
    TrayItem(TrayItem),
    #[cfg(feature = "tray")]
    TrayMenu { req_id: u64, service: String, menu_path: String, title: String, entries: Vec<TrayMenuEntry> },
    #[cfg(feature = "mpris")]
    Media(Option<MediaState>),
}

enum Act {
    PopupToggle(PopupKind),
    VolMute, VolChip, VolSet(u8), SinkSelect(String),
    CalPrevMonth, CalNextMonth,
    WsGo(i64), WsStep(i8),
    Launch,
    BacklightStep(i8),
    CaffeineToggle,
    SunsetToggle,
    TimerToggle,
    Cc(CcAct),
    #[cfg(feature = "tray")]
    TrayToggle,
    #[cfg(feature = "tray")]
    TrayActivate(usize),
    #[cfg(feature = "tray")]
    TrayMenuClick(i32), TrayMenuSubmenu(i32), TrayMenuBack,
    #[cfg(feature = "mpris")]
    MediaPlayPause, MediaNext, MediaPrev, MediaCyclePlayer,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Rect { x: i32, y: i32, w: i32, h: i32 }
impl Rect { fn has(&self, p: (f64, f64)) -> bool }

struct Surf {
    kind: SKind,
    role: SurfaceRole,
    out_id: u32,             // wl_output global name
    out_name: String,        // e.g. "DP-1", "eDP-1"
    w: i32, h: i32,
    scale: i32,              // integer wl_output scale (>= 1)
    pool: Option<SlotPool>,
    last_slot_ptr: usize,    // detects slot switch in double-buffering to force full redraw
    zones: Zones,            // per-surface, indexed by module slot; NEVER shared across outputs
    mod_rects: Vec<Rect>,
    damaged_rects: Vec<Rect>,
    dirty: bool,
    full_redraw: bool,
    dirty_mask: u32,         // DIRTY_* bitmask (DIRTY_ALL = u32::MAX)
    configured: bool,
    frame_pending: bool,     // cleared on wl_surface.frame callback
}

pub trait Module {
    const ID: &'static str;
    /// Returns main-axis size (width when horizontal, height when vertical). MUST NOT draw.
    fn measure(st: &State, out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32;
    /// Renders module within `r` and registers interactive zones on `ui.zones`.
    fn draw(ui: &mut Ui<'_, '_>, st: &State, out_name: &str, r: Rect, vertical: bool);
}
```

---

## 4. Event Loop Contract (`calloop`)

Single-threaded main loop for all non-blocking FD sources. Idle baseline is **2 threads** (`lintel` + `lintel-vol` worker); with the tray module and the default eager watcher, `lintel-tray-ctl` + `lintel-tray-watch` keep the registration list alive (`tray_lazy: true` restores the open-only sessions and the 2-thread idle). With `media` on the bar, `lintel-mpris` + two `lintel-mpris-watch` threads (one per match rule) hold the MPRIS session; without the module none of them exist. Short-lived one-shot workers serve `weather` (`lintel-weather`) and `cc` probes (`lintel-cc`, running 5 scoped threads via `std::thread::scope`). All communicate via `calloop::channel::Channel<WorkerMsg>`.

| Source | Mechanism | Wake frequency |
| --- | --- | --- |
| `WaylandSource` | Wayland socket | On compositor/input/hotplug events |
| `Generic<UnixStream>` | Non-blocking niri/Hyprland event socket | On workspace/window change |
| `Generic<UeventWatch>` | Non-blocking `NETLINK_KOBJECT_UEVENT` socket, stack `[u8; 4096]` drain (`Mode::Level`) | On kernel `power_supply` / `backlight` uevents (0% idle) |
| `Timer` (Clock) | Aligned to next minute (`60s - sec`) or next second (`1s - ms`) | 1/min (default) or 1/sec |
| `Timer` (Bat) | `pread()` on pre-opened sysfs FDs into stack `[u8; 32]` | 30 s safety-net with netlink active; 2 s fallback without netlink |
| `Timer` (Sys) | `pread()` on `/proc/stat`, `/proc/meminfo`, `hwmon*/temp*_input` | 2 s (only if `"cpu"`, `"ram"`, `"temp"`, or `"eq"` is enabled) |
| `Timer` (Backlight) | `pread()` on pre-opened brightness FD; 80 ms one-shot after UI scroll/drag | 500 ms fallback **only** when netlink is unavailable |
| `Timer` (Weather) | One-shot `curl` worker every `weather.refresh_mins` (`0` disables timer) | 15 min default (no-cache retry: 30 s → 120 s → 300 s) |
| `Timer` (CC local + probe) | `CcReader::read_into` (uptime marks dirty only when `uptime / 60` flips) + `probe()` | 1 s local / 5 s concurrent probe / 250 ms action debounce / 3 s `PWR` confirm (only while `cc` is open) |
| `Timer` (Sunset reaper) | `try_wait()` on managed `wlsunset` child | 1 s (only while `sunset_child` exists) |
| `Timer` (Focus timer) | Decrements `remaining_s`; optional `makoctl` DND + `notify-send` on finish via `spawn::detached` | 1 s (only while `FocusTimer.phase == Running`; 0% idle) |
| `Timer` (OSD) | One-shot `osd_timeout_ms` (default 1500 ms) | Rearmed on volume/backlight change; only while OSD is open |
| `Generic<InotifyFd>` | Watches `~/.config/lintel/` (`IN_CLOSE_WRITE \| IN_MOVED_TO \| IN_CREATE`), filters `config.json` | On file save / atomic rename |
| `Generic<UnixListener>` / `Generic<Client>` | Non-blocking IPC control socket (max `16` live clients, answered in-place) | On `lintel <command>` |
| `calloop::channel::Channel<WorkerMsg>` | Eventfd wakeup from worker threads | On Vol / Weather / CC / Tray update |
| `Signals` | `SIGTERM` / `SIGINT` (`signalfd`, created before spawning workers) | On shutdown (calls `App::shutdown()` bounded child cleanup) |

Iteration order per wake (MUST):
1. Dispatch event sources (mutate `State` only; if new value == old value, do NOT set `dirty`).
2. For each surface where `dirty && configured && !frame_pending`: `draw(id)` → request `wl_surface.frame()` if needed → `commit()`.
3. `conn.flush()`.

**No 100 ms polling timer**: Never poll for state changes or animations.

---

## 5. Surface Contract

| kind | protocol | layer | anchor | size | exclusive | keyboard | namespace |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Bar (`top`) | `zwlr_layer_surface_v1` | Top | `TOP\|LEFT\|RIGHT` | `(0, bar_h)` | `bar_h + margin_excl` | None | `lintel` |
| Bar (`bottom`) | `zwlr_layer_surface_v1` | Top | `BOTTOM\|LEFT\|RIGHT` | `(0, bar_h)` | `bar_h + margin_excl` | None | `lintel` |
| Bar (`left`) | `zwlr_layer_surface_v1` | Top | `LEFT\|TOP\|BOTTOM` | `(bar_h, 0)` | `bar_h + margin_excl` | None | `lintel` |
| Bar (`right`) | `zwlr_layer_surface_v1` | Top | `RIGHT\|TOP\|BOTTOM` | `(bar_h, 0)` | `bar_h + margin_excl` | None | `lintel` |
| Popup | `xdg_popup` via `layer.get_popup` | — | `xdg_positioner` | `(w, h)` | — | Grab (`press_serial`) | — |
| `settings` | `zwlr_layer_surface_v1` | Overlay | `Anchor::empty()` (centered X & Y) | `(640, 436)` | `-1` | `Exclusive` (`Esc`) | `lintel-settings` |
| OSD | `zwlr_layer_surface_v1` | Overlay | `RIGHT` only (margin `right = 16`, vertically centred) | `(50, 216)` | `-1` | None | `lintel-osd` |

Rules:
- `margin_excl`: `0` when `bar_margin == 0`; `bar_margin` when anchored flush with outer margin; `bar_margin * 2` when `bar_float == true` (symmetric margin on top/bottom or left/right). Apply margins via `layer.set_margin(...)`.
- Bar MUST set `exclusive_zone` before first `commit()`.
- MUST NOT draw before first `configure`; `configure.new_size` is authoritative.
- **Surface opacity (`src/render.rs`)**:
  - `SKind::Bar`: `Xrgb8888` + `opaque_region` when `set.is_opaque()` (`set.opaque && (theme.bg >> 24) == 0xFF && !set.bar_float`); otherwise premultiplied `Argb8888`.
  - `SKind::Popup`: `Xrgb8888` + `opaque_region` when `(theme.panel >> 24) == 0xFF && (theme.bg >> 24) == 0xFF`; otherwise premultiplied `Argb8888`.
  - `SKind::Osd`: always opaque (`Xrgb8888` + `opaque_region`), empty input region (click-through).
- **Popup positioning**: `xdg_positioner` flips anchor/gravity edges based on `bar_pos` (`top` opens downward, `bottom` opens upward, `left` opens right, `right` opens left), centres every panel on its trigger along the bar, and clears the bar by `POPUP_GAP = 8 px` with `SlideX|SlideY|FlipX|FlipY` constraints. Pass the saved pointer `press_serial` into `xdg_popup::grab(seat, press_serial)` so click-outside (`popup_done`) and `Escape` work natively in niri and Hyprland.
- **Monitor hotplug**: `new_output` creates a bar `Surf` for that output; `output_destroyed` destroys the bar `Surf` and any Popup/OSD bound to that `out_id`, dropping their `SlotPool`s immediately, and calls `repair_idle_inhibitor()` to re-bind an active `caffeine` inhibitor onto a surviving bar surface (or turn caffeine off if none remain).

---

## 6. Render, HiDPI, Pixel Icons & Font Cache Contract

1. **Pre-render skip**: Never draw and hash pixels. Skip immediately if `!surf.dirty || !surf.configured || surf.frame_pending`.
2. **Pool sizing & double-buffer partial damage safety**: Allocate `SlotPool::new(need)` (1× buffer = `pw * ph * 4`). Grow to `need * 2` only if the compositor has not released the previous buffer yet. Track `last_slot_ptr`: if the active slot differs from the last drawn slot, force `full_redraw = true` so stale pixels from 2 frames ago never leak into partial damage.
3. **Pixel format**: `Xrgb8888` when opaque (`opaque_region` set — solid bars, solid `0px`-corner popups where both `theme.panel` and `theme.bg` are opaque, and OSD); premultiplied `Argb8888` when translucent or `bar_float` rounded corners are enabled.
4. **Integer HiDPI**:
   - Vector fonts (`pixel_font = false`): rasterize glyphs directly at `font_px * scale` into the physical buffer `(w * scale, h * scale)`.
   - Pixel fonts (`pixel_font = true`, e.g., `Tiny5`): rasterize at logical `1x` and integer-blit `scale × scale` blocks directly to physical buffer (zero temp allocation).
5. **1-bit Pixel Icons (`src/icons.rs`)**:
   - Stored as `const` 1-bit bitmaps (`&'static [u16; 16]` or `&'static [u8; 12]`) in `.rodata` (< 1 KB total, 0 heap RAM).
   - Blitted directly onto `Canvas` at `scale × scale` pixel blocks with foreground color from `Theme`.
6. **Font loading & Glyph cache**:
   - Load primary font directly from `set.font_path` and optional fallback fonts from `set.font_fallbacks` (for Vietnamese diacritics or symbols missing from the primary font). Lookup searches primary → fallbacks in order.
   - Flat-arena `Vec<u8>` storing 1-byte-per-pixel alpha masks (`u8`), capped strictly by **memory budget (`<= 1 MB`)** and entry count (`<= 512` glyphs) with LRU eviction. Zero per-glyph `Vec<u8>` heap allocations.
7. **Partial damage**: Track previous module `Rect`s. When a single module changes width/height-invariantly (e.g., clock tick, CPU %), repaint only its `Rect` (overwriting background cleanly) and call `damage_buffer(rx*s, ry*s, rw*s, rh*s)`. Fall back to full bar damage on layout reflow or buffer-slot switch.
8. **Popup & OSD teardown**: On close, destroy surface and drop `Surf` immediately so `SlotPool` unmaps its `memfd`.
9. **Headless `--shot` mode**: `lintel --shot out.png [--width 1920] [--scale 1] [--pos top] [--popup <kind>] [--no-media] [--clock-date]` builds a deterministic fixture `State`, renders into an in-memory buffer via the exact same `layout` + `render` path, and writes `out.png` using `src/shot.rs`.

---

## 7. Layout Contract

- Constants: `PAD_MAIN = 12`, `GAP_MOD = 8`.
- Three groups: `bar_left`, `bar_center`, `bar_right` (mapped to top / middle / bottom in vertical mode).
- Pass 1 (`measure`): compute main-axis sizes per group using `(st, out_name, fonts, vertical)`.
- Pass 2 (`draw`):
  - **Horizontal (`top` / `bottom`)**:
    ```text
    left:   x = PAD_MAIN
    center: x = (w - center_w) / 2  (clamped so it never overlaps left/right)
    right:  x = w - PAD_MAIN - right_w
    ```
  - **Vertical (`left` / `right`)**: separate vertical stack layout path (never pixel rotation):
    ```text
    top (bar_left):      y = PAD_MAIN
    middle (bar_center): y = (h - center_h) / 2  (clamped between top/bottom)
    bottom (bar_right):  y = h - PAD_MAIN - bottom_h
    ```
    Vertical module conventions: `clock` stacks `HH` over `MM`; `ws` stacks workspace badges vertically; `vol`/`bat`/`cpu` stack pixel icon over compact percentage; `title` returns `0` (hidden in vertical mode).
- `measure` and `draw` MUST produce identical main-axis sizes for identical `(State, out_name, vertical)`.
- Unknown module id: skip silently, log once.

---

## 8. Interaction Contract

- `surf.zones` stores zones partitioned by module slot (reused `Vec` capacity, zero heap allocation). A full redraw clears all slots; a partial module redraw clears and repopulates only that module's slot.
- Hit test on `Motion`/`Press`/`Release` uses **only the `Surf` receiving the pointer event**; last pushed rect wins.
- Pointer `Press` records `pressed_act` and `press_serial`.
  - Standard click actions fire on `Release` only if cursor is still over the same `Act` (for `Popup`/`PopupToggle`, pass `press_serial` to `xdg_popup::grab`).
  - Volume slider in `sound` popup responds immediately on `Press` and continuous `Motion` drag while button is held, dispatching throttled `VolSet(pct)`.
- Wheel over volume zone → `VolUp`/`VolDown`; wheel over workspace zone → `WsStep(-1)`/`WsStep(1)` on that output; otherwise ignore.
- The bar's volume chip opens `sound` on left click when `popup.vol = "sound"` (default) and mutes on right click; when `popup.vol` is unmapped it carries `Act::VolChip`, where left click is inert and right click sends `VolCmd::MuteToggle`. Inside the `sound` popup the mute button stays a left click.
- Cursor shape: `Pointer` when over an interactive zone, `Default` otherwise.
- Keyboard on popup: `Escape` closes popup.

---

## 9. Popup & OSD FSM

### Popup FSM (`cal`, `sys`, `sound`, `wx`, `cc`)

```text
Closed --click zone / IPC--> Open (get_popup + xdg_positioner + grab(press_serial), commit)
Open   --click same kind / IPC--> Closed
Open   --click other kind--> Closed -> Open(other)
Open   --xdg_popup.popup_done / Esc--> Closed
Open   --data change--> Recompute size; if changed: update geometry + commit
```

- `size(kind, &State)` MUST be a pure function of `State`.
- Every popup hangs `POPUP_GAP = 8 px` off the bar's inner edge (top/bottom/left/right aware, see `popup::popup_gap_offset`) and is centred on its trigger along the bar (`build_positioner` applies one rule to `cal`, `sys`, `sound`, `wx`, and `cc`).
- **`cal` popup** (`248x216`): Current or browsed month (`cal_year`, `cal_month`), `<`/`>` buttons, 7-column Mon–Sun grid, today highlighted with `theme.accent`. Resets to current month each time it opens.
- **`sys` popup** (`272x228`): Three cards (`CPU`, `MEMORY`, `TEMP`) with 20-sample sparklines from `SysHistory`, updated live by the 2 s sys timer.
- **`sound` popup** (`264` wide, height scales with sink count): Interactive volume slider (`VolSet`), mute toggle button (`VolMute`), and selectable output sink list (`SinkSelect`) highlighting `is_default`.
- **`wx` popup** (`280x266`): Header `CITY` + `UPD HH:MM` (or `OFFLINE`), hero icon `9x9 @ 3x` with `NN°C`, HUM/WIND/RAIN tiles, 5 columns `+3h` (first boxed), 3 day rows with a shared min/max bar (`span.max(1)`, lit span >= 8px). Closed automatically when workspace count changes (pill moves) and holds no SHM buffer while shut.
- **`settings` panel** (`640x436`): Centered 2-column `Layer::Overlay` with 5 tabs (`STYLE`, `LAYOUT`, `SLOTS`, `MODULES`, `SYSTEM`), opened by left-clicking the `launcher` chip (right click spawns `launcher_cmd`) or `lintel popup settings` (preview offline with `--shot out.png --popup settings --tab <name>`). Supports `ColorMode` (`dark`/`light`/`auto`), theme presets with swatches, paginated launcher icon picker, bar opacity (`80..=100%`), interactive screen-edge layout mockup, geometry steppers (`24..=44`, gap `0..=16`), OSD preview & timeout (`0.5..=5.0s`), Left/Center/Right `BarSlots` editor with live mini-bar preview and hidden-module tray, 6 module toggles (incl. `hide_empty_ws`), bar profiles (`FULL`/`MINIMAL`/`FOCUS`), and `mako`/`anyrun` ecosystem theme sync with footer toast. Every edit applies live via `apply_config_reload` and atomically patches `config.json` (`ConfigPatch` + `config.json.tmp` rename) preserving unrelated keys and custom nested objects.
- **`cc` popup** (`296x425` with MPRIS / `296x373` without): Header + 3 session buttons (two-step 3 s `PWR`), 2×2 toggle tiles (`WIFI`, `BT`, `CAF`, `SUN` + `DND`), volume + backlight 20-rung ladders (zero-alloc `sink_label`), power profile switch, battery card (watts / ETA / health), optional MPRIS card, footer (`MNT`, etc.). Opening arms the 1 s local `CcReader::read_into` tick (uptime redraws only on minute boundaries), 5 s concurrent probe, and 250 ms post-action debounce; closing tears down all timers and drops the SHM buffer.

### OSD FSM (`SKind::Osd`)

```text
Closed --volume change (sound popup not open) OR backlight change (cc popup not open)--> Open(focused output) + arm Timer(osd_timeout_ms)
Open   --volume/backlight change--> Update kind+pct content (same rail) + reset Timer(osd_timeout_ms)
Open   --sound popup opens (if Volume) OR cc popup opens (if Backlight) OR Msg::OsdTimeout--> Closed (destroy surface + drop SlotPool)
```

- `show_osd` falls back to `output_state.outputs()` when `bars` is empty (`bar hide`), so volume/backlight OSD still renders while the bar is hidden.

---

## 10. Data Providers

| Msg | Source | Mechanism | Rate | Failure mode |
| --- | --- | --- | --- | --- |
| `Clock` | In-process `Timer` | `libc::localtime_r` | Align to minute (or second if `show_seconds`) | n/a |
| `Ws` / `Titles` (niri) | `$NIRI_SOCKET` | Non-blocking `UnixStream`, send `"EventStream"\n`, parse NDJSON; track `workspaces` + `windows` map to derive per-output `titles` and `active`/`focused`. Send actions on separate non-blocking socket connection. | Pure push (0% idle) | Reconnect with backoff (1s → 5s) |
| `Ws` / `Titles` (Hyprland) | `$XDG_RUNTIME_DIR/hypr/$SIG/` | Init via `.socket.sock` (`j/monitors`, `j/workspaces`, `j/clients`), push via `.socket2.sock`; filter negative special workspace IDs; derive per-monitor active titles. Send actions via `.socket.sock`. | Pure push (0% idle) | Reconnect with backoff |
| `Bat` | `/sys/class/power_supply/BAT*` | `UeventWatch` (`NETLINK_KOBJECT_UEVENT`) + pre-opened FDs + `pread` into `[u8; 32]` | Event-driven + 30 s safety-net (2 s fallback without netlink) | `None` → hide module |
| `Cpu` / `Ram` / `Temp` | `/proc/stat`, `/proc/meminfo`, `hwmon*/temp*_input` | Pre-opened FDs + `pread` into stack buffers (0 alloc) | 2 s timer (only if `"cpu"`, `"ram"`, `"temp"`, or `"eq"` enabled) | `None` → hide / drop bar |
| `Backlight` | `/sys/class/backlight/*/brightness` | `UeventWatch` + pre-opened FD + `pread`; writes via `spawn::detached(&["brightnessctl", ...])` | Event-driven + 80 ms UI refresh (500 ms fallback without netlink) | `None` → hide module |
| `Vol` | PipeWire / PulseAudio | `libpulse-binding` subscribe + introspector on worker thread (fallback: `pactl subscribe` + `wpctl` via `spawn::command`) | Pure push | Keep last value |
| `Tray` *(optional)* | DBus (`zbus`) | `StatusNotifierWatcher` on a worker thread: registrations are tracked while the drawer is closed, one `GetAll` per applet (parallel) when it opens; `com.canonical.dbusmenu` panel for applet menus. `"tray_lazy": true` restores open-only sessions | On signal | Hide module |
| `Weather` | Open-Meteo (`api.open-meteo.com`) | `Timer` every `weather.refresh_mins` (`0` disables timer) + right/middle click; one-shot worker runs `curl -fsS --max-time 8` via `spawn::command` (`LC_ALL=C`) | 15 min default | No cache + `refresh_mins > 0`: `--°`, retry 30s → 2m → 5m; stale cache kept as `OFFLINE` |
| `CC` | `/proc/uptime`, `sysfs` battery, `nmcli` / `bluetoothctl` / `powerprofilesctl` / `playerctl` / `makoctl` | `CcReader::read_into` (in-place, minute-granularity uptime) + concurrent 5-thread `std::thread::scope` probe inside `lintel-cc` | 1 s local / 5 s probe / 250 ms debounce (only while open) | Graceful defaults / inert button with `eprintln` |
| `Caffeine` | `zwp_idle_inhibit_manager_v1` | Holds `zwp_idle_inhibitor_v1` on a bar surface (auto-rebound on output loss); synchronous `notify-send` on toggle | On click / IPC | Global absent → hide chip |
| `Sunset` | `wlsunset` | Managed child via `spawn::command`; 1 s reaper while running; bounded `SIGTERM` in `App::shutdown()`; synchronous `notify-send` on toggle/mode switch | On click / IPC | Log error, leave chip off |
| `Timer` | In-process `Timer` (`FocusTimer`) | 1 s timer armed only while `Running`; optional `makoctl` DND + `notify-send` via `spawn::detached` | 1 s only while `Running` (0% idle) | DND/notify failure logged, timer still finishes |

All subprocesses MUST go through `spawn::command` or `spawn::detached` (clearing the inherited `SIGTERM`/`SIGINT` mask before `exec`), pass `LC_ALL=C`, pass args as a slice (never `sh -c`), and be reaped cleanly on exit.

---

## 11. Config Schema (`~/.config/lintel/config.json`)

```json
{
  "bar_pos": "top",
  "bar_h": 34,
  "bar_margin": 0,
  "bar_float": false,
  "opaque": true,
  "show_seconds": false,
  "pixel_font": true,
  "font": "pixel3x5",
  "font_px": 14,
  "font_fallbacks": [],
  "osd_timeout_ms": 1500,
  "osd_style": "micro_blade",
  "launcher_logo": "kai",
  "launcher_cmd": ["anyrun"],
  "tray_apps_only": false,
  "tray_ignore": [],
  "cc_wifi_tui": ["ghostty", "-e", "nmtui"],
  "cc_bt_tui": ["ghostty", "-e", "bluetoothctl"],
  "bar_left": ["launcher", "sep", "ws", "sep", "weather", "sep", "title"],
  "bar_center": ["clock"],
  "bar_right": ["tray", "sep", "caffeine", "sunset", "timer", "sep", "eq", "sep", "vol", "backlight", "power"],
  "weather": { "lat": 21.0285, "lon": 105.8542, "city": "HA NOI", "refresh_mins": 15 },
  "sunset": { "cmd": "wlsunset", "day_temp": 6500, "night_temp": 3500 },
  "timer": { "default_mins": 25, "dnd": false, "notify": true },
  "theme": {
    "mode": "dark",
    "dark": "yami",
    "light": "seoulbones-light"
  },
  "popup": {
    "clock": "cal",
    "cpu": "sys",
    "ram": "sys",
    "temp": "sys",
    "vol": "sound",
    "bat": "cc",
    "power": "cc"
  }
}
```

### Theme Contract (`src/config/theme.rs`)

- **10 semantic tokens** grouped into **Surfaces** (`bg`, `panel`, `border`), **Inks** (`text`, `dim`, `accent`), and **Status** (`ok`, `warn`, `err`, `charge`; `DEFAULT_CHARGE = #7FA563`).
- **Polarity & contrast helpers**: `ThemeScheme` (`Dark` / `Light`), `luma(argb)`, `is_light_color(argb)` (Rec. 601 `>= 128_000`), `Theme::scheme()` / `is_light()`, `Theme::contrast_ink(surface)` (darker/lighter of `bg`/`text` for filled badges, tiles, today's date, inline OSD, and charging battery digits), `Theme::status_ink(col)` (pulls light status hues toward `text` on light themes), and `Theme::charge_border()`.
- **Preset registry (`PRESETS`)**: declarative slice of `ThemePreset { id, scheme, aliases, theme }` currently shipping `yami` (dark, alias `default`), `vesper` (dark), and `seoulbones-light` (light, alias `seoulbones`). Lookups ignore ASCII case and `' '`/`'-'`/`'_'` separators.
- **`ThemeConfig`** stores `{ mode, dark, light }`; `Settings.theme` holds the resolved active `Theme` (`#[serde(skip)]`, synced on load/parse), and `lintel status` exposes `"theme_mode": "dark"|"light"`.
- **Accepted `"theme"` JSON forms**:
  1. **Preset string**: `"vesper"`, `"seoulbones-light"`, `"seoulbones light"`, etc. (unknown logs once and falls back to `ThemeConfig::default()`).
  2. **Dark/light pair object** (object containing `"mode"`, `"dark"`, or `"light"`): `"dark"` and `"light"` each accept a preset string or a custom/override object; `"mode"` selects `"dark"` or `"light"` (omitted + only `"light"` present selects `"light"`, invalid falls back to `"dark"`).
  3. **Single custom palette / override object**: resolves base in order `"base"` preset → `"scheme"` (`"dark"`/`"light"`) → luminance of valid `"bg"` hex → default, then applies any token overrides (invalid hex logs once and keeps the base token).
- Hot-reloading `config.json` repaints bars plus any open popup or OSD surface immediately.

`weather.city` is uppercased ASCII for the `3x5` pixel font; `weather.lat`/`lon` left at `0.0` disable the pill (module width collapses to `0`), and `weather.refresh_mins = 0` disables automatic periodic polling while keeping startup and manual refreshes working. `cc_wifi_tui` / `cc_bt_tui` are used only while every required binary in the argv resolves on `PATH` (checking `<terminal> -e <program>` as a pair). Missing keys fall back to defaults. Invalid values fall back to defaults and log once. Saving or atomically replacing `config.json` triggers directory `inotify` hot-reload without restarting the process (re-evaluating surface anchors/margins, timers including `eq`/`cpu`/`ram`/`temp`/`backlight`/`weather`/`clock`, and layout); invalid JSON on reload logs once and keeps the last running config instead of resetting to defaults.

---

## 12. Invariants (Violation = Bug)

1. Zero heap allocations inside `draw()` after warmup (reused per-module `Surf.zones` capacity, flat glyph arena, existing `SlotPool`).
2. Zero `Command::output()`, blocking file reads, blocking socket IPC writes, or DBus calls on the main `calloop` thread.
3. Every `LayerSurface` and `Popup` has one `configure` path; never draw inside `configure`.
4. `zones` belongs to `Surf`, never global `State`.
5. Bounds-check all slice writes (`px.len() >= pw * ph`).
6. Closing a popup or OSD immediately destroys its Wayland surface and drops its `SlotPool`.
7. Never pass shell strings (`sh -c`); always use `spawn::command(bin).args(...)` or `spawn::detached(&[...])` (clearing the inherited `SIGTERM`/`SIGINT` mask before `exec`).
8. Glyph cache strictly capped at `<= 1 MB` / `<= 512` glyphs.
9. Never allocate a full-output transparent SHM buffer.
10. `exclusive_zone` set before first `commit()`.
11. Never partial-damage across different `SlotPool` buffer slots without a full redraw.

---

## 13. Acceptance Tests

| # | Test | Pass condition |
| --- | --- | --- |
| T1 | Run on `niri` & `Hyprland` | Bar visible on all outputs; `exclusive_zone` reserves `bar_h + margin_excl` px; hotplug add/remove works cleanly |
| T2 | Multi-monitor click & title test | Clicking a module on Output A hits Output A's zone; Output B redraw does not corrupt Output A's zones; each output shows its own workspaces (`active` vs `focused`) and active window `title` |
| T3 | Idle 60 s (`pidstat -u 60 1`) | Clock updates; CPU idle `<= 0.05%` (with `cpu` disabled); 0 subprocess spawns while idle |
| T4 | Edit `config.json` live (incl. atomic save via nvim) | Bar reflows (including `bar_pos`, `theme`, modules) via directory `inotify` with no restart and no overlap |
| T5 | Click `clock` / `vol` | `xdg_popup` opens aligned to module (`cal` month switching, `sound` slider drag + mute + sink switch); `Esc` or click-outside closes and drops `SlotPool` |
| T6 | Freeze worker thread (`pkill -STOP` child if fallback) | Bar UI and workspace switching remain 100% responsive |
| T7 | `scale=2` output & vertical bar (`left`/`right`) | Vector font crisp at `2x` physical res; pixel icons & `pixel_font` exact `2×2` blocks; vertical bar stacks cleanly without rotation or clipping |
| T8 | Memory (`/proc/<pid>/smaps_rollup`) | `Pss <= 8 MB` at 1080p idle (no tray; audit `libpulse` PSS early at Step 5); `<= 12 MB` with popup open |
| T9 | Headless render | `lintel --shot out.png --width 1920 --scale 2` renders exact bar layout offline without a compositor |
| T10 | Volume + backlight OSD | Changing volume (media key/wheel) or brightness shows the `osd_style` view on the focused output — `micro_blade` (39x252 right edge) by default, or `inline_fill` (276x42 bottom pill), both authored at 1x and drawn at 1.5x — switching kind in place, auto-closing after `osd_timeout_ms` and dropping `SlotPool`; the OSD flips to the opposite screen edge when the bar owns its edge, and volume is suppressed if the `sound` popup is open |
| T11 | `kill -TERM` | Exits 0 within 100 ms; zero zombie processes |
| T12 | Weather pill & `wx` panel | Pill shows the live temperature (`--°` with no network, no main-loop stall) and follows the workspace count; left click opens the centred panel `8px` off the bar, outside click / `Esc` closes it and drops the SHM buffer; `refresh_mins: 0` stops periodic polling |
| T13 | Control centre (`cc`) | Clicking `bat`/`power` (or `lintel popup cc`) opens `296x425` (or `373` w/o MPRIS) opaque `Xrgb8888` panel; `1s` local tick uses `read_into` + minute uptime; `5s` concurrent probe & `250ms` action debounce reconcile toggles/profile/media; closing drops all timers and SHM buffer |
| T14 | Control socket IPC | `lintel ping` → `pong`, `status` (JSON), `popup cc` → `cc opened` on focused output, `popup close` → `popup closed`, `reload` / `clock-date` / `vol` / `bl` / `bar show\|hide\|toggle` / `tray` / `weather refresh` / `caffeine` / `sunset` / `sunset-night` / `timer` / `media` / `quit` (and `toggle` for boolean commands) work single-threaded with `Threads: 2` |
| T15 | `caffeine` / `sunset` & cleanup | `caffeine` holds `zwp_idle_inhibitor_v1` and re-binds on surviving output after hotplug loss; `sunset` launches `wlsunset` with cleared signal mask and `App::shutdown()` sends `SIGTERM` with bounded 100 ms wait; both emit synchronous `notify-send` notifications on toggle / active `sunset` mode switch (silent on shutdown) |
| T16 | Focus/Pomodoro `timer` | `22x22` chip when idle (0 wakeups); start switches to framed `MM:SS` pill and arms 1 s timer only while `Running`; wheel steps preset `[5, 10, 15, 25, 45, 50]`; finishes at `DONE` with optional `makoctl` DND + `notify-send` |

---

## 14. Performance & Memory Budgets

| Metric | Budget |
| --- | --- |
| PSS idle (1080p, core modules, no tray) | `<= 8 MB` |
| PSS with popup open | `<= 12 MB` |
| CPU idle (no CPU module polling) | `<= 0.05%` |
| Latency (IPC event → committed frame) | `<= 1 frame (< 5 ms)` |
| Stripped binary size (default / with tray) | `<= 2.5 MB` / `<= 4.5 MB` |

---

## 15. Deliverable Order

1. **Skeleton (T1)**: `calloop` + `sctk` multi-output bar + hotplug, `Xrgb8888` + `opaque_region`, horizontal/vertical anchors, solid fill — commit.
2. **Canvas, Pixel Icons & Font Atlas (T7)**: `Canvas` primitives, 1-bit pixel icons (`src/icons.rs`), direct `.ttf`/`.otf` + fallback loader, flat-arena byte-capped `ab_glyph` cache — commit.
3. **Layout, Config & System Modules (T4)**: Horizontal + vertical two-pass layout, `clock` (minute-aligned timer), `bat` (sysfs FD), `cpu` (`/proc/stat` FD), directory `inotify` config & theme hot-reload — commit.
4. **Compositor Backends (T1, T2, T3)**: `niri` `EventStream` + windows map + command socket; `Hyprland` `.socket.sock`/`.socket2.sock`; per-output `ws` (`active`/`focused`) & `title` modules — commit.
5. **Input, Per-Module Zones & Volume (T2, T8 early audit)**: Pointer/wheel handling (`press_serial`), per-module `Zones`, `vol` (`libpulse-binding` + fallback) + early PSS check — commit.
6. **Popups & OSD (T5, T6, T10)**: `xdg_popup` FSM (`cal` month switcher, `sound` slider/mute/sink switcher) + `Overlay` volume OSD + clean `SlotPool` drop — commit.
7. **Optimization & Harness (T8, T9, T11)**: Per-slot safe partial damage, PSS audit, `--shot` headless PNG mode (`src/shot.rs`), clean `SIGTERM` shutdown — commit.
8. **System Tray (optional `feature = "tray"`)**: `StatusNotifierWatcher` + `dbusmenu` on worker thread + `modules/tray.rs` — commit.
