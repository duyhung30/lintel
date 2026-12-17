# AGENTS.md — Contributor & Agent Guide for `lintel`

`lintel` is a lightweight, 100% event-driven Wayland status bar written in Rust 2021 for **niri** and **Hyprland** (`zwlr_layer_surface_v1` + `xdg_popup`, `calloop`), with no UI toolkit and no GPU rendering.

See [docs/BAR-SPEC.md](docs/BAR-SPEC.md) for the original architecture contract and performance budgets.

---

## 1. Non-Negotiable Invariants

Any change violating these rules is a bug:

1. **No UI toolkits, no GPU, no Cairo/Skia**: Never add `gtk*`, `qt*`, `iced`, `egui`, `slint`, `relm4`, `cairo`, `tiny-skia`, or OpenGL/EGL/Vulkan dependencies.
2. **Main `calloop` thread never blocks**: Never run `Command::output()`, blocking file/socket reads, or DBus calls on the main thread. Slow/FFI work (`vol`, `tray`) runs on dedicated background threads communicating via `calloop::channel::Channel<WorkerMsg>`.
3. **Signal mask ordering**: In `src/main.rs`, `Signals::new(&[Signal::SIGTERM, Signal::SIGINT])` MUST be created **before** spawning worker threads so workers inherit the blocked signal mask and `signalfd` handles clean shutdown (`EXIT=0`).
4. **Zero heap allocations in `draw()` after warmup**: Reuse `Surf.zones`, stack-formatted `modules::StackStr<N>`, flat glyph cache arena, and the surface's `SlotPool`.
5. **Pre-render dirty gating only**: Never hash pixels after rendering. Skip rendering unless `surf.dirty && surf.configured && !surf.frame_pending` (`src/render.rs`). Mutating `State` must only mark dirty when `next != old`.
6. **Per-surface hit zones**: `zones` belongs to `Surf` (never global `State`) so multi-output clicks stay isolated.
7. **`measure` == `draw` width**: `Module::measure` and `Module::draw` MUST compute identical spans for the same `(State, out_name, scale, vertical)` so partial redraw (`try_partial_redraw`) and reflow detection work reliably.
8. **Configure & `exclusive_zone`**: Set `exclusive_zone` before the first `commit()`. Never draw inside `configure`.
9. **No shell strings**: Never spawn `sh -c`; always `Command::new(bin).args(...)`. Any subprocess fallback must set `LC_ALL=C` and avoid idle polling.
10. **Strict resource & feature discipline**:
    - Glyph cache capped at `<= 1 MB` and `<= 512` glyphs (`src/font.rs`).
    - Popups drop `Surf` and `SlotPool` (`memfd` unmap) immediately on close.
    - Idle targets (1080p, no tray session): `Pss <= 8 MB` (`<= 12 MB` with popup), CPU idle `<= 0.05%`, `Threads: 2` (`lintel` + `vol` worker).
    - Keep **both** default features (`default = ["pulse", "ttf", "tray"]`) and `--no-default-features` compiling with **zero warnings** under `-D warnings`.

---

## 2. Codebase Map

```text
Cargo.toml               Features: default = ["pulse", "ttf", "tray"]; optional "icons"
config.example.json      Default monochrome Yami configuration
rustfmt.toml             edition = "2021", max_width = 100, use_small_heuristics = "Max"
docs/BAR-SPEC.md         Architecture & protocol contract

src/
├── main.rs              CLI (--shot), initial readers, Wayland globals, Signals, EventLoop
├── app.rs               App state, Wayland/layer/xdg/output handlers, timers, IPC dispatch
├── render.rs            draw_surf(): SlotPool buffer management, partial vs full damage, frame cb
├── canvas.rs            Canvas { px: &mut [u8] } software renderer (fill, rect, outline, blit)
├── font.rs              Built-in 3x5 pixel ASCII font + optional ab_glyph TTF LRU arena
├── icons.rs             1-bit pixel bitmaps (12x12 Icon1Bit, 7x7 logos, 9x9/12x6/13x7 u16 rows)
├── layout.rs            Two-pass bar layout, group clamping, DIRTY_* bits, try_partial_redraw()
├── zones.rs             Per-surface slot-indexed click/hover hit rects (Vec<(usize, Rect, Act)>)
├── popup.rs             xdg_popup sizing, xdg_positioner, cal / sys (20-sample sparklines) / sound
├── osd.rs               Floating volume OSD layer surface (auto-hide via osd_timeout_ms)
├── surface.rs           Surf wrapper (Bar / Popup / Osd), opaque_region, geometry helpers
├── input.rs             Pointer motion/press/release/wheel, cursor shape, popup slider drag, Esc
├── msg.rs               State, Msg/WorkerMsg, Act, Clock, Bat/Cpu/Ram/Temp/Backlight/Vol/TrayItem
├── config.rs            Settings JSON loader, hex colors, font finder, raw libc InotifyWatch
├── shot.rs              Offline PNG renderer (--shot) + fixture_state() + unit test helper
├── data/
│   ├── mod.rs           CompositorKind::detect() ($NIRI_SOCKET / $HYPRLAND_INSTANCE_SIGNATURE)
│   ├── niri.rs          Non-blocking UnixStream EventStream + Workspace/Window state
│   ├── hyprland.rs      .socket.sock init + non-blocking .socket2.sock stream
│   ├── sysfs.rs         Pre-opened FDs + pread() into stack buffers (Bat, Cpu, Mem, Temp, Backlight)
│   ├── vol.rs           libpulse-binding event client (or pactl subscribe + wpctl fallback)
│   └── tray.rs          #[cfg(feature = "tray")] Lazy zbus SNI host/watcher + 16x16 ARGB downscale
└── modules/
    ├── mod.rs           Module trait, StackStr<N>, segmented meter helpers, module dispatch table
    ├── launcher.rs      "launcher" — 7x7 logo button, spawns launcher_cmd on click
    ├── sep.rs           "sep" — vertical 1px separator rule (or horizontal rule on vertical bar)
    ├── ws.rs            "ws" — per-output workspace squares + scroll/click navigation
    ├── title.rs         "title" — focused window app name (cleaned app_id / class)
    ├── clock.rs         "clock" — HH:MM · DD.MM.YY (optional seconds), opens "cal" popup
    ├── tray.rs          "tray" — #[cfg(feature = "tray")] collapsible `<` / `>` SNI drawer
    ├── cpu.rs           "cpu" — 5-block CPU meter, opens "sys" popup
    ├── ram.rs           "ram" — 5-block RAM meter, opens "sys" popup
    ├── temp.rs          "temp" — 4x11 vertical temp gauge + °C, opens "sys" popup
    ├── vol.rs           "vol" — 9x9@2x speaker icon + XX%, opens "sound" popup / wheel / mute
    ├── backlight.rs     "backlight" — 3-tier 9x9@2x sun icon + XX%, scroll/click brightness step
    └── bat.rs           "bat" & "power" — 6-state 12x6@2x battery icon + XX%
```

### Runtime Flow

1. `main.rs` parses `--shot` first; otherwise loads `Settings`, opens sysfs/proc readers only for enabled modules (`set.has_module(...)`), initializes `Signals`, connects Wayland, creates `TrayController` (inactive — **no thread and no D-Bus connection yet**) and `VolController`, starts `EventLoop`.
2. Each `event_loop.dispatch(...)` drains Wayland, compositor IPC, timers (`clock` minute/second-aligned, `sys` 2s, `bat` 30s), `inotify`, and `worker_rx`.
3. `app.draw_dirty()` calls `render::draw_surf()` for each bar/popup/OSD surface that is dirty, configured, and not waiting on a `wl_surface.frame` callback.

---

## 3. Visual & Pixel-Grid Conventions (Yami Monochrome)

- **Bar geometry**: `bar_h: 34`, `0px` corners (unless `bar_float: true`), 1px `#2A2A2A` divider along the inner bar edge, `#0E0E0E` bg, `#111111` panels, `#F0F0F0` text/accent.
- **Unified `2×2` pixel block grid**:
  - Built-in font (`"font": "pixel3x5"`, `"font_px": 14`): `scale = 2` → `10px` tall glyphs (`src/font.rs`). Note `"pixel3x5"` glyphs are case-insensitive ASCII (rendered uppercase).
  - Launcher logos (`src/icons.rs`): `7×7` (`[u8; 7]`) at `scale = 2` → `14×14px` via `draw_icon_7x7_canvas`.
  - Status & applet icons (`vol`, `backlight`, `nm-applet`, `blueman`): `9×9` (`[u16; 9]`) at `scale = 2` → `18×18px` via `draw_icon_9x9_canvas`.
  - `fcitx5` IME icons (`ICON_IME_ENG_PLAIN`, `ICON_IME_VIE_PILL`, `ICON_IME_VIE_PLAIN`): `13×7` (`[u16; 7]`) at `scale = 2` → `26×14px` via `draw_bits_canvas`.
  - Battery icons (`ICON_BAT_CRIT`, `ICON_BAT_1`..`4`, `ICON_BAT_CHG`): `12×6` (`[u16; 6]`) at `scale = 2` → `24×12px` via `draw_bits_canvas`.
- **Bitmap bit order**: Rows in `u16` icons (`w` columns wide, `1..=16`) are packed MSB-first: column `c` (`0..w`) tests `(row & (1u16 << (w - 1 - c))) != 0`.

---

## 4. Implementation Playbooks

### Adding or Modifying a Bar Module

1. Create `src/modules/<name>.rs` implementing `Module`:
   - Support both horizontal (`vertical = false`) and vertical (`vertical = true`) layouts.
   - Use `StackStr<N>` instead of `format!()`/`String` inside `measure()` and `draw()`.
   - Register clickable/scrollable regions via `ui.zones.push(ui.slot, r, Act::...)`.
   - Ensure `measure()` returns the exact pixel width (horizontal) or height (vertical) that `draw()` occupies. Return `0` when backing data (`Option<T>`) is unavailable so the module collapses cleanly without stray `GAP_MOD` spacing.
2. Register the module in:
   - `src/modules/mod.rs` (`pub mod <name>;` + arms in `measure_module` and `draw_module`).
   - `src/layout.rs` (add `pub const DIRTY_<NAME>: u16 = 1 << N;` and map it in `module_dirty_bit`).
3. If the module needs new state/data:
   - Add types to `src/msg.rs` (`#[derive(PartialEq, Eq)]` so unchanged reads skip dirty marking).
   - Wire reader/IPC updates in `src/main.rs` and `src/app.rs` (`handle_worker_msg` / timer callbacks).
   - Add synthetic demo data in `src/shot.rs::fixture_state` so `--shot` previews the module.
   - Update `State` initializers in unit tests (`src/layout.rs`, `src/popup.rs`, `src/osd.rs`, `src/modules/tray.rs`).
4. If enabled by default, add to `Settings::default()` (`src/config.rs`), `config.example.json`, and `config::tests::deserializes_example_config`.

### Adding or Editing Pixel Icons (`src/icons.rs`)

- Prefer `[u16; H]` with `draw_bits_canvas(cv, x, y, w, rows, scale, argb)` rather than writing a new blitter loop.
- Avoid uneven underscore groupings in binary literals (e.g., write `0b011111111100`, not `0b0111_11111_100`) to satisfy `clippy::unusual_byte_groupings`.
- In unit tests, validate upper bounds with `row < (1u16 << w)` (NOT `row <= (1u16 << w) - 1`, which triggers `clippy::int_plus_one`).

### Working on the Lazy System Tray (`#[cfg(feature = "tray")]`)

- `TrayController::new` must NOT spawn threads or connect to D-Bus. Connection and watcher/listener threads only start on `TrayToggle` → open (`ctrl.open(...)`), and stop + join cleanly on `TrayToggle` → close (`ctrl.close()`).
- Custom crisp applets (`pick_applet_icon` in `src/modules/tray.rs`) take precedence over raster `IconPixmap` so `nm-applet`, `blueman-tray`, and `fcitx5` match the pixel bar aesthetic; general background apps (e.g., Antigravity) render their downscaled `16×16` `IconPixmap` or a single-letter box fallback.
- Because IME badges are `13×7` (`26×14px` at `2×`) while other items are `18×18px`, always use `tray_item_size(item, st)` in both `TrayMod::measure` and `TrayMod::draw`.

### Adding or Modifying Popups (`src/popup.rs`)

- Register popup mapping in `modules::popup_action_for` (`src/modules/mod.rs`).
- Define pure dimensions in `popup::popup_size(kind, &State)`.
- Draw via `draw_popup`, push zones with slot `0` onto `zones`, and handle interactive actions in `src/input.rs` / `src/app.rs`.

---

## 5. Build, Test, Visual Verification & Live Run

> **Note for sandboxed tool runners**: If the workspace command sandbox lacks `/bin/bash` in its default `PATH`, invoke shell commands with sandbox bypass enabled.

### 1) Format, Unit Tests & Clippy (Both Feature Sets)

Run these after every code edit:

```bash
cargo fmt --check
cargo test
cargo test --no-default-features
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --no-default-features -- -D warnings
cargo build --release
```

### 2) Offline Visual Inspection (`--shot`)

Render deterministic PNG screenshots offline without a Wayland compositor:

```bash
# Preview built-in defaults (ignores ~/.config/lintel/config.json):
mkdir -p /tmp/lintel-empty-home
HOME=/tmp/lintel-empty-home ./target/release/lintel --shot /tmp/lintel-shot.png --width 1280 --scale 1

# Optional flags: --height <px> --scale <1|2> --pos <top|bottom|left|right>
```

Inspect `/tmp/lintel-shot.png` visually (e.g., `read_file` on the PNG), verify alignment/spacing/no clipping, then remove `/tmp/lintel-shot.png`.

### 3) Live Smoke Test on `niri` / `Hyprland`

Before committing behavioral or UI changes, run the release binary live on the active Wayland session:

```bash
./target/release/lintel >/tmp/lintel-live.log 2>&1 &
PID=$!
sleep 0.6

# Verify layer-shell registration (on niri) and Hyprland (hyprctl layers)
niri msg layers | grep -A3 -B1 lintel || true

# Verify memory & thread budget
grep -E 'Pss|Threads' /proc/$PID/smaps_rollup /proc/$PID/status || true

# Verify clean SIGTERM shutdown (must exit 0 immediately, no zombies)
kill -TERM $PID
wait $PID
echo "EXIT=$?"

cat /tmp/lintel-live.log
rm -f /tmp/lintel-live.log
```

Expected healthy output (default `tray_open = false`):
- `Namespace: "lintel"`, `Keyboard interactivity: none`
- `Pss` ~ `3.5–5.5 MB` (well within `<= 8 MB` budget)
- `Threads: 2`
- `EXIT=0` with empty error log.

---

## 6. Known Pitfalls & Repo Hygiene

1. **User local config overrides**: `Settings::load()` reads `~/.config/lintel/config.json` (or `$XDG_CONFIG_HOME/lintel/config.json`). Even `--shot` reads it! Always use a clean temporary `HOME` when verifying default behavior, and check the user's real `~/.config/lintel/config.json` when debugging what they actually see on screen.
2. **Never chain `cmd && ./target/release/lintel & PID=$!`**: In Bash, `&` backgrounds the entire `&&` pipeline or makes `$!` unreliable when chained. Always put `./target/release/lintel ... &` on its own line before `PID=$!`.
3. **Avoid substring collisions in tray icon matching**: `title` can contain words like `"Input Method"`, which falsely matched `"eth"` (`mETHod`) before it was fixed. Keep matches specific (`"ethernet"`, `icon_name.starts_with("eth")`, `"wired"`).
4. **Git workflow**:
   - Test live on `niri` before committing.
   - Stage specific files (`git add src/...`) — leave unrelated untracked files (such as `docs/PROGRESS.md`) untracked unless the user explicitly asks to include them.
   - Keep commits scoped with Conventional Commit messages (`feat(...):`, `fix(...):`, `docs: ...`).
