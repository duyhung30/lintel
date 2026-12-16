# BAR-SPEC.md — `lintel` Implementable Design Contract

- **Target compositors**: `niri` & `Hyprland` (auto-detected at runtime via IPC env vars; layer-shell compatible with `sway`).
- **Target OS**: Linux / CachyOS (Wayland, PipeWire/WirePlumber, sysfs/procfs).
- **Language**: Rust 2021. No UI toolkit. No GPU.

---

## 0. Scope

**MUST**
- One `zwlr_layer_surface_v1` per `wl_output` for the bar (horizontal `top`/`bottom` and vertical `left`/`right`), with dynamic monitor hotplug (`new_output` / `output_destroyed`).
- Popups (`cal`, `sound`) via `xdg_popup` attached to the bar layer surface (`get_popup` + `xdg_positioner`) on demand.
- Floating OSD (`SKind::Osd`) via `zwlr_layer_surface_v1` (`Overlay`) triggered on volume changes (suppressed when `sound` popup is open), auto-dismissed via timer.
- Auto-detect compositor (`NIRI_SOCKET` → niri, `HYPRLAND_INSTANCE_SIGNATURE` → Hyprland) behind a unified `CompositorBackend`.
- Core modules declared by config (`ws`, `title`, `clock`, `vol`, `bat`, `cpu`) + optional `tray` (`feature = "tray"`); two-pass runtime layout (no hardcoded pixel positions).
- Direct `.ttf`/`.otf` font paths in config (plus optional `font_fallbacks`) and built-in 1-bit pixel icons compiled in `.rodata` (`src/icons.rs`).
- Integer HiDPI scaling (`wl_output.scale`).
- 100% event-driven main loop (`calloop`); UI thread never blocks on subprocesses or slow I/O.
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
wayland-protocols = { version = "0.32", features = ["client", "staging"] }
calloop = { version = "0.14", features = ["signals"] }
calloop-wayland-source = "0.4"
ab_glyph = "0.2"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
libc = "0.2"

# Optional features (kept minimal to stay within binary & PSS budgets)
libpulse-binding = { version = "2.29", optional = true }
zbus = { version = "5", default-features = false, optional = true }
image = { version = "0.25", default-features = false, features = ["png"], optional = true }

[features]
default = ["pulse"]
pulse = ["dep:libpulse-binding"]
tray = ["dep:zbus"]
icons = ["dep:image"] # only if tray needs PNG icon-theme lookup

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
├── main.rs            bootstrap: CLI (--shot, --width, --scale, --pos), connect, globals, EventLoop, run
├── app.rs             App: owns State, per-output surfaces map, hotplug, calloop wiring, dispatch
├── surface.rs         SurfaceRole (Layer/Popup), mk(), destroy(), set_geom(), opaque_region(), commit_frame()
├── render.rs          draw(id), dirty gating, per-slot partial damage, integer HiDPI / pixel_font scale
├── canvas.rs          Canvas { px: &mut [u32], w, h }: fill, rect, rounded_rect, outline, blend, blit_icon_1bit
├── icons.rs           1-bit monochrome pixel icon bitmaps in .rodata (12x12 / 16x16, < 1 KB total)
├── font.rs            Fonts: load .ttf/.otf + fallbacks, advance, glyph rasterize, flat-arena LRU (<= 1 MB)
├── layout.rs          horizontal & vertical two-pass measure & draw, group placement, module rect tracking
├── zones.rs           Zones: per-module-slot Vec<(Rect, Act)> storage, hit(x, y)
├── popup.rs           xdg_popup lifecycle (open/position/resize/close), cal & sound popup UI
├── osd.rs             Overlay OSD lifecycle (open/update/timeout/close), volume OSD render
├── input.rs           pointer_frame (press_serial tracking, drag for slider), keyboard, wheel, cursor shape
├── msg.rs             enum Msg, enum Act
├── config.rs          Settings & Theme (JSON), defaults, directory inotify hot-reload
├── shot.rs            --shot offline fixture renderer + minimal zero-dep PNG writer
├── data/
│   ├── mod.rs         CompositorBackend trait + auto-detect + non-blocking command dispatch
│   ├── niri.rs        non-blocking EventStream + windows/workspaces state + separate command socket
│   ├── hyprland.rs    .socket.sock init/commands + non-blocking .socket2.sock stream
│   ├── sysfs.rs       pre-opened FDs + pread into stack buffers (Bat /sys/class/power_supply, CPU /proc/stat)
│   ├── vol.rs         libpulse-binding subscribe + sink/volume control (fallback: pactl + wpctl)
│   └── tray.rs        (cfg feature = "tray") StatusNotifierWatcher + dbusmenu
└── modules/
    ├── mod.rs         Module trait + registry
    ├── clock.rs
    ├── bat.rs
    ├── cpu.rs
    ├── vol.rs
    ├── ws.rs          filters workspaces by surface out_name (active vs focused)
    ├── title.rs       per-output active window title (hidden in vertical mode)
    └── tray.rs        (cfg feature = "tray")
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
struct Cpu {
    pct: u8,                 // 0..=100
}

struct State {
    set: Settings,
    theme: Theme,            // bg, panel, text, dim, accent, ok, warn, err (ARGB u32)
    clock: Clock,            // y, month, day, weekday, h, m, s
    bat: Option<Bat>,        // pct, charging
    cpu: Option<Cpu>,
    vol: Vol,
    ws: Vec<Workspace>,
    titles: HashMap<String, String>, // out_name -> active window title on that output
    popup: Option<PopupState>,
    osd: Option<OsdState>,
}

struct PopupState {
    kind: &'static str,      // "cal" | "sound"
    out_id: u32,
    anchor_rect: Rect,
    cal_year: i32,
    cal_month: u8,           // 1..=12
}

struct OsdState {
    out_id: u32,
    vol_pct: u8,
    muted: bool,
}

enum Msg {
    Clock(Clock),
    Bat(Option<Bat>),
    Cpu(Option<Cpu>),
    Vol(Vol),
    Ws(Vec<Workspace>),
    Titles(HashMap<String, String>),
    ConfigReload(Settings),
    OsdTimeout,
    #[cfg(feature = "tray")]
    Tray(Vec<TrayItem>),
}

#[derive(PartialEq, Eq, Clone)]
enum Act {
    Popup(&'static str),
    PopupToggle(&'static str),
    VolUp,
    VolDown,
    VolMute,
    VolSet(u8),
    SinkSelect(String),
    CalPrevMonth,
    CalNextMonth,
    WsGo(i64),
    WsStep(i8),
    ClosePopup,
    Quit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Rect { x: i32, y: i32, w: i32, h: i32 }
impl Rect { fn has(&self, p: (f64, f64)) -> bool }

struct Surf {
    kind: SKind,
    role: SurfaceRole,
    ns: &'static str,
    out_id: u32,             // wl_output global name
    out_name: String,        // e.g. "DP-1", "eDP-1"
    w: i32, h: i32,
    scale: i32,              // integer wl_output scale (>= 1)
    pool: Option<SlotPool>,
    last_slot_ptr: usize,    // detects slot switch in double-buffering to force full redraw
    zones: Zones,            // per-surface, indexed by module slot; NEVER shared across outputs
    dirty: bool,
    full_redraw: bool,
    dirty_modules: Vec<usize>,
    configured: bool,
    frame_pending: bool,     // cleared on wl_surface.frame callback
}

pub trait Module {
    const ID: &'static str;
    const IN_BAR: bool = true;
    /// Returns main-axis size (width when horizontal, height when vertical). MUST NOT draw.
    fn measure(st: &State, out_name: &str, f: &mut Fonts, vertical: bool) -> i32;
    /// Renders module within `r` and registers interactive zones on `ui.zones`.
    fn draw(ui: &mut Ui, st: &State, out_name: &str, r: Rect, vertical: bool);
}
```

---

## 4. Event Loop Contract (`calloop`)

Single-threaded main loop for all non-blocking FD sources; at most **1 shared background worker thread** (connected via `calloop::channel::Channel<Msg>`) for blocking/FFI providers (`vol`, `tray`, and any subprocess fallback).

| Source | Mechanism | Wake frequency |
| --- | --- | --- |
| `WaylandSource` | Wayland socket | On compositor/input/hotplug events |
| `Generic<UnixStream>` | Non-blocking niri/Hyprland event socket | On workspace/window change |
| `Timer` (Clock) | Aligned to next minute (`60s - sec`) or next second (`1s - ms`) | 1/min (default) or 1/sec |
| `Timer` (Bat) | `pread()` on pre-opened sysfs FDs into stack `[u8; 32]` | 30 s |
| `Timer` (CPU) | `pread()` on pre-opened `/proc/stat` FD into stack `[u8; 128]` | 2 s (registered **only** if `"cpu"` is in config modules) |
| `Timer` (OSD) | One-shot `osd_timeout_ms` (default 1500 ms) | Armed only while OSD is open |
| `Generic<InotifyFd>` | Watches directory `~/.config/lintel/` (`IN_CLOSE_WRITE \| IN_MOVED_TO \| IN_CREATE`), filters `config.json` | On file save / atomic rename |
| `calloop::channel::Channel<Msg>` | Eventfd wakeup from worker thread | On Vol / Tray change |
| `Signals` | `SIGTERM` / `SIGINT` | On shutdown |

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
| OSD | `zwlr_layer_surface_v1` | Overlay | per-corner (default `TOP\|RIGHT`, margin `16`) | `(w, h)` | `-1` | None | `lintel-osd` |

Rules:
- `margin_excl`: `0` when `bar_margin == 0`; `bar_margin` when anchored flush with outer margin; `bar_margin * 2` when `bar_float == true` (symmetric margin on top/bottom or left/right). Apply margins via `layer.set_margin(...)`.
- Bar MUST set `exclusive_zone` before first `commit()`.
- MUST NOT draw before first `configure`; `configure.new_size` is authoritative.
- If `set.opaque && (theme.bg >> 24) == 0xFF && !set.bar_float`, attach `wl_region` via `wl_surface.set_opaque_region(0, 0, w, h)` and use `Format::Xrgb8888`; otherwise use premultiplied `Format::Argb8888`.
- **Popup positioning**: `xdg_positioner` flips anchor/gravity edges based on `bar_pos` (`top` opens downward, `bottom` opens upward, `left` opens right, `right` opens left) with slide/flip constraint adjustments. Pass the saved pointer `press_serial` into `xdg_popup::grab(seat, press_serial)` so click-outside (`popup_done`) and `Escape` work natively in niri and Hyprland.
- **Monitor hotplug**: `new_output` creates a bar `Surf` for that output; `output_destroyed` destroys the bar `Surf` and any Popup/OSD bound to that `out_id`, dropping their `SlotPool`s immediately.

---

## 6. Render, HiDPI, Pixel Icons & Font Cache Contract

1. **Pre-render skip**: Never draw and hash pixels. Skip immediately if `!surf.dirty || !surf.configured || surf.frame_pending`.
2. **Pool sizing & double-buffer partial damage safety**: Allocate `SlotPool::new(need)` (1× buffer = `pw * ph * 4`). Grow to `need * 2` only if the compositor has not released the previous buffer yet. Track `last_slot_ptr`: if the active slot differs from the last drawn slot, force `full_redraw = true` so stale pixels from 2 frames ago never leak into partial damage.
3. **Pixel format**: `Xrgb8888` when opaque (`opaque_region` set); premultiplied `Argb8888` when translucent or `bar_float` rounded corners are enabled.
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
9. **Headless `--shot` mode**: `lintel --shot out.png [--width 1920] [--scale 1] [--pos top]` builds a deterministic fixture `State`, renders into an in-memory buffer via the exact same `layout` + `render` path, and writes `out.png` using `src/shot.rs`.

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
- Cursor shape: `Pointer` when over an interactive zone, `Default` otherwise.
- Keyboard on popup: `Escape` closes popup.

---

## 9. Popup & OSD FSM

### Popup FSM (`cal`, `sound`)

```text
Closed --click zone--> Open (get_popup + xdg_positioner + grab(press_serial), commit)
Open   --click same kind--> Closed
Open   --click other kind--> Closed -> Open(other)
Open   --xdg_popup.popup_done / Esc--> Closed
Open   --data change--> Recompute size; if changed: update geometry + commit
```

- `size(kind, &State)` MUST be a pure function of `State`.
- **`cal` popup**: Displays current or browsed month (`cal_year`, `cal_month`), header with `<` (`CalPrevMonth`) / `Month YYYY` / `>` (`CalNextMonth`), 7-column day grid (Mon–Sun), highlighting today with `theme.accent`. Resets to current month each time it opens.
- **`sound` popup**: Displays interactive volume slider (`VolSet`), mute toggle button (`VolMute`), and selectable list of available output sinks (`SinkSelect`) highlighting `is_default`.

### OSD FSM (`SKind::Osd`)

```text
Closed --Msg::Vol change (and sound popup not open)--> Open(focused output) + arm Timer(osd_timeout_ms)
Open   --Msg::Vol change--> Update content + reset Timer(osd_timeout_ms)
Open   --sound popup opens OR Msg::OsdTimeout--> Closed (destroy surface + drop SlotPool)
```

---

## 10. Data Providers

| Msg | Source | Mechanism | Rate | Failure mode |
| --- | --- | --- | --- | --- |
| `Clock` | In-process `Timer` | `libc::localtime_r` | Align to minute (or second if `show_seconds`) | n/a |
| `Ws` / `Titles` (niri) | `$NIRI_SOCKET` | Non-blocking `UnixStream`, send `"EventStream"\n`, parse NDJSON; track `workspaces` + `windows` map to derive per-output `titles` and `active`/`focused`. Send actions on separate non-blocking socket connection. | Pure push (0% idle) | Reconnect with backoff (1s → 5s) |
| `Ws` / `Titles` (Hyprland) | `$XDG_RUNTIME_DIR/hypr/$SIG/` | Init via `.socket.sock` (`j/monitors`, `j/workspaces`, `j/clients`), push via `.socket2.sock`; filter negative special workspace IDs; derive per-monitor active titles. Send actions via `.socket.sock`. | Pure push (0% idle) | Reconnect with backoff |
| `Bat` | `/sys/class/power_supply/BAT*` | Pre-opened FDs + `pread` into `[u8; 32]` (0 alloc) | 30 s timer | `None` → hide module |
| `Cpu` | `/proc/stat` | Pre-opened FD + `pread` first line into `[u8; 128]` (0 alloc); delta busy/total | 2 s timer (only if `"cpu"` enabled) | `None` → hide module |
| `Vol` | PipeWire / PulseAudio | `libpulse-binding` subscribe + introspector (read/set volume, mute, list/set default sink) on worker thread (fallback: `pactl subscribe` debounced 50 ms + `wpctl`) | Pure push | Keep last value |
| `Tray` *(optional)* | DBus (`zbus`) | `StatusNotifierWatcher` + `dbusmenu` on worker thread | On signal | Hide module |

All subprocess fallbacks (if used) MUST pass `LC_ALL=C`, pass args as `Vec<&str>` (never `sh -c`), and be reaped on exit.

---

## 11. Config Schema (`~/.config/lintel/config.json`)

```json
{
  "bar_pos": "top",
  "bar_h": 32,
  "bar_margin": 0,
  "bar_float": false,
  "opaque": true,
  "show_seconds": false,
  "pixel_font": false,
  "osd_timeout_ms": 1500,
  "bar_left": ["ws", "title"],
  "bar_center": ["clock"],
  "bar_right": ["cpu", "vol", "bat"],
  "font_px": 14,
  "font_path": "/usr/share/fonts/TTF/JetBrainsMono-Regular.ttf",
  "font_fallbacks": [],
  "theme": {
    "bg": "#181825",
    "panel": "#1e1e2e",
    "text": "#cdd6f4",
    "dim": "#6c7086",
    "accent": "#89b4fa",
    "ok": "#a6e3a1",
    "warn": "#f9e2af",
    "err": "#f38ba8"
  },
  "popup": { "clock": "cal", "vol": "sound" }
}
```

Missing keys fall back to defaults. Invalid values fall back to defaults and log once. Saving or atomically replacing `config.json` triggers directory `inotify` hot-reload without restarting the process (re-evaluating surface anchors/margins, timers like CPU/Clock, and layout).

---

## 12. Invariants (Violation = Bug)

1. Zero heap allocations inside `draw()` after warmup (reused per-module `Surf.zones` capacity, flat glyph arena, existing `SlotPool`).
2. Zero `Command::output()`, blocking file reads, blocking socket IPC writes, or DBus calls on the main `calloop` thread.
3. Every `LayerSurface` and `Popup` has one `configure` path; never draw inside `configure`.
4. `zones` belongs to `Surf`, never global `State`.
5. Bounds-check all slice writes (`px.len() >= pw * ph`).
6. Closing a popup or OSD immediately destroys its Wayland surface and drops its `SlotPool`.
7. Never pass shell strings (`sh -c`); always `Command::new(bin).args(&[...])`.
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
| T10 | Volume OSD | Changing volume via media key/wheel shows OSD on focused output and auto-closes after `osd_timeout_ms`, dropping `SlotPool`; suppressed if `sound` popup is open |
| T11 | `kill -TERM` | Exits 0 within 100 ms; zero zombie processes |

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
