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
9. **No shell strings & spawn hygiene**: Never spawn `sh -c`; always use `spawn::command(bin).args(...)` or `spawn::detached(&[...])` (never raw `Command::new` directly — `src/main.rs` blocks `SIGTERM`/`SIGINT` before workers start, so children must clear the inherited mask before `exec`). Any subprocess fallback must set `LC_ALL=C` and avoid idle polling.
10. **Strict resource & feature discipline**:
    - Glyph cache capped at `<= 1 MB` and `<= 512` glyphs (`src/font/`).
    - Popups drop `Surf` and `SlotPool` (`memfd` unmap) immediately on close.
    - Idle targets (1080p, no tray session): `Pss <= 8 MB` (`<= 12 MB` with popup), CPU idle `<= 0.05%`, `Threads: 2` (`lintel` + `vol` worker).
    - Keep every supported feature set (`default = ["pulse", "ttf", "tray", "mpris"]`, `--no-default-features`, and `--no-default-features --features mpris|tray`) compiling with **zero warnings** under `-D warnings`.

---

## 2. Codebase Map

```text
Cargo.toml               Features: default = ["pulse", "ttf", "tray", "mpris"]; optional "icons"
config.example.json      Default monochrome Yami configuration
rustfmt.toml             edition = "2021", max_width = 100, use_small_heuristics = "Max"
docs/BAR-SPEC.md         Architecture & protocol contract

src/
├── main.rs              CLI (ipc / --shot), initial readers, UeventWatch, Wayland globals, Signals, EventLoop
├── app/                 App state & calloop handlers (split from former app.rs)
│   ├── mod.rs           App struct, Drop/shutdown(), dirty marking, draw_dirty(), worker_msg, reload, compositor
│   ├── toggles.rs       caffeine idle inhibitor (+ multi-output repair), sunset daemon lifecycle & reaper
│   ├── timers.rs        clock, sys (2s), backlight (500ms fallback + 80ms refresh), weather (refresh_mins), focus timer (1s only while running)
│   ├── popups.rs        xdg_popup lifecycle, cal month step, sound/sys refresh, OSD show/close
│   ├── control_center.rs cc timers (1s local, 5s probe, 250ms debounce, 3s PWR), actions, TUI launcher
│   ├── ipc.rs           Control socket listener/client accept, focused-output ipc_popup, ipc::Host impl
│   └── wayland.rs       Idle-inhibit, compositor, output, layer, xdg_popup, shm & registry handlers
├── render.rs            draw_surf(): SlotPool buffer management, partial vs full damage, frame cb, opaque popups
├── canvas.rs            Canvas { px: &mut [u8] } software renderer (fill, rect, outline, blit)
├── font/                Built-in 3x5 pixel ASCII font + optional ab_glyph TTF LRU arena
│   ├── mod.rs           Fonts facade & dispatch (keeps draw_split / draw_text public shims)
│   ├── pixel3x5.rs      Built-in 3x5 font, SplitAxis/SplitText, draw_split, measure, height
│   └── ttf.rs           #[cfg(feature = "ttf")] TtfFonts (<= 1 MB / <= 512 glyphs LRU arena)
├── icons.rs             1-bit pixel bitmaps (12x12 Icon1Bit, 7x7/8x8 logos, 9x9/11x11/13x7/16x13 u16 rows; dead icons pruned, no crate-level dead_code allow)
├── layout.rs            Two-pass bar layout, group clamping, DIRTY_* bits, try_partial_redraw()
├── zones.rs             Per-surface slot-indexed click/hover hit rects (Vec<(usize, Rect, Act)>)
├── popup/               xdg_popup sizing, xdg_positioner, aligned_anchor; one file per panel —
│                        mod.rs (dispatch + placement), cal.rs, sys.rs (20-sample sparklines),
│                        sound.rs, wx.rs, settings.rs (640x436 5-tab centered overlay), media.rs (#[cfg(feature = "mpris")]),
│                        tray_menu.rs (#[cfg(feature = "tray")])
├── control_center/      `cc` panel (296x425 / 373 w/o MPRIS), split from former control_center.rs
│   ├── mod.rs           Public re-exports, PowerProfile/CcAct/ChargeStatus/CcBatt/CcMedia/CcProbe/CcData/demo()
│   ├── telemetry.rs     Pre-opened /proc/uptime + sysfs battery CcReader (read_into in-place diffing)
│   ├── probe.rs         Concurrent std::thread::scope probe worker (5 threads), parsers & PATH resolvers
│   └── draw.rs          Geometry constants, compile-time layout assertions, zero-alloc sink_label, draw_*
├── weather.rs           Open-Meteo fetch (one short-lived `curl` worker thread) + fixed-size snapshot,
│                        WMO weather_code -> WxIcon / condition label
├── osd.rs               Volume/backlight OSD, authored at 1x and drawn at 1.5x, two styles via
│                        `osd_style`: 276x42 bottom `inline_fill` pill (fill splits ink at the
│                        percentage) or 39x252 right-edge `micro_blade` (bottom-up fill +
│                        25/50/75% notches); auto-hide via osd_timeout_ms
├── surface.rs           Surf wrapper (Bar / Popup / Osd), opaque_region, geometry helpers
├── input.rs             Pointer motion/press/release/wheel, cursor shape, popup slider drag, Esc
├── ipc/                 Control socket (split from former ipc.rs)
│   ├── mod.rs           Public re-exports
│   ├── proto.rs         Cmd, actions, USAGE, parse, dispatch, Host & protocol tests
│   └── transport.rs     `$XDG_RUNTIME_DIR` path, bind, SocketFile, Slots, non-blocking Client & request
├── cli.rs               `lintel <command>`: argv -> canonical request line -> reply -> exit code
├── msg.rs               State, WorkerMsg/VolCmd, Act, Clock, FocusTimer/TimerPhase, Bat/Cpu/Ram/Temp/Backlight/Vol/Toggles/TrayItem
├── config/              Configuration & theme presets (split from former config.rs)
│   ├── mod.rs           BarPos, OsdStyle, Settings JSON loader (bad reload keeps running config), font finder
│   ├── theme.rs         Theme (10 tokens incl. charge), ThemeScheme, ColorMode, ThemeConfig, PRESETS, contrast helpers, hex parsing, mix()
│   ├── slots.rs         ModuleId, SlotZone, BarProfile, BarSlots (Left/Center/Right editor & profiles)
│   ├── sync.rs          Idempotent theme sync for mako & anyrun (`apply_ecosystem_sync`)
│   └── watch.rs         Raw libc InotifyWatch (directory watch for atomic rename saves)
├── shot.rs              Offline PNG renderer (--shot) + fixture_state() + unit test helper
├── spawn.rs             Command wrapper & detached() helper clearing inherited SIGTERM/SIGINT mask before exec
├── data/
│   ├── mod.rs           CompositorKind::detect() ($NIRI_SOCKET / $HYPRLAND_INSTANCE_SIGNATURE)
│   ├── niri.rs          Non-blocking UnixStream EventStream + Workspace/Window state
│   ├── hyprland.rs      .socket.sock init + non-blocking .socket2.sock stream
│   ├── sysfs.rs         Pre-opened FDs + pread() (Bat, Cpu, Mem, Temp, Backlight) + netlink UeventWatch
│   ├── vol.rs           libpulse-binding event client (or pactl subscribe + wpctl fallback)
│   ├── mpris.rs         #[cfg(feature = "mpris")] signal-only MPRIS2 worker (NameOwnerChanged +
│   │                    PropertiesChanged), player registry/selection, PlayPause/Next/Prev/Cycle
│   └── tray/            #[cfg(feature = "tray")] SNI tray: mod.rs (TrayController, parallel
│                        `Properties.GetAll`, ARGB downscale), watcher.rs (eager registry, refresh
│                        dispatch, `tray_lazy` opt-out), dbusmenu.rs (`GetLayout` → `TrayMenuEntry`)
└── modules/
    ├── mod.rs           Module trait, StackStr<N>, segmented meter helpers, module dispatch table
    ├── launcher.rs      "launcher" — settings chip (left opens centered `settings`, right spawns `launcher_cmd`)
    ├── sep.rs           "sep" — vertical 1px separator rule (or horizontal rule on vertical bar)
    ├── ws.rs            "ws" — per-output workspace squares + scroll/click navigation
    ├── title.rs         "title" — focused window app name (cleaned app_id / class)
    ├── clock.rs         "clock" — HH:MM · DD.MM.YY (optional seconds), opens "cal" popup
    ├── tray.rs          "tray" — #[cfg(feature = "tray")] collapsible `<` / `>` SNI drawer
    ├── cpu.rs           "cpu" — 5-block CPU meter, opens "sys" popup
    ├── eq.rs            "eq" — EQ 3-bar (46x22) CPU/RAM/TEMP meter, opens "sys" popup
    ├── ram.rs           "ram" — 5-block RAM meter, opens "sys" popup
    ├── temp.rs          "temp" — 4x11 vertical temp gauge + °C, opens "sys" popup
    ├── weather.rs       "weather" — 54x22 framed pill: 9x9@2x WMO icon + "NN°", opens "wx" panel
    ├── caffeine.rs      "caffeine" — 22x22 on/off chip holding a zwp_idle_inhibitor_v1 on the bar surface
    ├── sunset.rs        "sunset" — 22x22 on/off chip owning a wlsunset child (left = toggle, right = auto/forced night)
    ├── timer.rs         "timer" — focus/Pomodoro chip: 22x22 Pomodoro glyph when idle, framed MM:SS pill while running; left = start/pause, right = reset, wheel = preset
    ├── media.rs         "media" — #[cfg(feature = "mpris")] framed pill: playback glyph + "Artist - Title" cut to media.max_chars; left = play/pause, right = media panel, wheel = prev/next (250ms debounce)
    ├── vol.rs           "vol" — 9x9@2x speaker icon + XX%, opens "sound" popup / wheel / mute
    ├── backlight.rs     "backlight" — 3-tier 9x9@2x sun icon + XX%, scroll/click brightness step
    └── bat.rs           "bat" & "power" — 48x22 inline-fill battery, split-colour XX% label
```

### Runtime Flow

1. `main.rs` parses `lintel <command>` / `--shot` first; otherwise loads `Settings`, opens sysfs/proc readers only for enabled modules (`set.has_module(...)`, including `eq` opening `cpu`/`mem`/`temp`), initializes `Signals`, connects Wayland, creates `TrayController` (inactive — **no thread and no D-Bus connection yet**), `MprisController` (same: nothing opens until `start_mpris()` runs after `Signals::new` and only when `media` is on the bar), `VolController`, and non-blocking `UeventWatch::new()` (`NETLINK_KOBJECT_UEVENT`), starts `EventLoop`.
2. Each `event_loop.dispatch(...)` drains Wayland, compositor IPC, `UeventWatch` (`power_supply` → `Bat` + `cc` local; `backlight` → immediate read), timers (`clock` minute/second-aligned, `sys` 2s, `bat` 30s safety-net when netlink active / 2s fallback without netlink, `backlight` 500ms fallback only without netlink + 80ms post-action refresh, `weather` `refresh_mins` where `0` disables periodic polling, `cc` 1s local / 5s probe / 250ms action debounce / 3s `PWR` confirm while open, focus timer 1s only while `Running`), `inotify`, `worker_rx`, and the IPC control socket. The MPRIS session wakes only on its two match-ruled D-Bus signals, so a stopped player costs no wakeup.
3. `app.draw_dirty()` calls `render::draw_surf()` for each bar/popup/OSD surface that is dirty, configured, and not waiting on a `wl_surface.frame` callback. On exit, `App::shutdown()` (and `Drop`) cleanly stops `sunset_child` via `SIGTERM` with a bounded 100 ms wait.

---

## 3. Visual & Pixel-Grid Conventions (Yami Monochrome)

- **Bar geometry & themes**: `bar_h: 34`, `0px` corners (unless `bar_float: true`), 1px divider along the inner bar edge. Default dark preset `yami`: `#0E0E0E` bg, `#191717` panels, `#3A3634` border, `#C4BFBB` text, `#877F7C` dim labels, `#CFC9C4` accent, `#7FA563` charge. Built-in presets in `PRESETS`: `yami` (dark), `vesper` (dark), and `seoulbones-light` (light); `ThemeConfig` stores `{ mode, dark, light }` and caches the active `Theme` in `Settings.theme`.
- **Unified `2×2` pixel block grid**:
  - Built-in font (`"font": "pixel3x5"`, `"font_px": 14`): `scale = 2` → `10px` tall glyphs (`src/font/pixel3x5.rs`). Note `"pixel3x5"` glyphs are case-insensitive ASCII (rendered uppercase).
  - Launcher logos (`src/icons.rs`) come in five shapes, all painted at `scale = 2` through
    `LauncherLogo`: `7×7` `[u8; 7]` marks (`lintel`, `niri`, …) → `14×14px` via
    `draw_icon_7x7_canvas`, the two `8×8` `[u8; 8]` marks — `ICON_AI_CHIP` (`"chip"`, alias `"ai"`)
    and `ICON_SHIP` (flying saucer, `"ship"`, aliases `"saucer"`/`"ufo"`) → `16×16px` via
    `widen_u8_rows` + `draw_bits_canvas`, the `9×9` `u16` marks — `ICON_KAI_9` (回, `"kai"`, alias
    `"kai9"`, the default) and `ICON_KANJI_KAI` (開, `"kanji"`, alias `"open"`) → `18×18px`, and the
    `11×11` `ICON_LAUNCHER_ROCKET_11X11` (`"rocket"`, alias `"spaceship"`) → `22×22px`.
    `launcher.rs` pins the click box to `BOX = 22px` (only the `22px` rocket grows to `26px`) and
    frames it like every other chip — `theme.bg` fill + 1px `theme.border` — leaving `4px` of air
    around `7×7` art, `3px` around the `8×8` art and `2px` around `9×9`.
  - Status icons (`vol`, `backlight`): `9×9` (`[u16; 9]`) at `scale = 2` → `18×18px` via `draw_icon_9x9_canvas`.
  - Focus timer (`timer`): `8×8` Pomodoro pair — `ICON_POMO_TIMER_OFF` outlined (idle/paused),
    `ICON_POMO_TIMER_ON` filled (running/finished) — at `scale = 2` → `16×16px`. Idle reuses the
    shared `22×22` `draw_toggle_chip`; running/paused/finished expand to a framed pill (`PILL_PAD_X` +
    `18px` icon + `PILL_GAP` + `MM:SS` at `pill_box` height), and the vertical bar stacks the icon
    over `MM` and `SS` rows (`V_LINE_GAP` between them) via `STACK_GAP`: a one-line `MM:SS` does
    not fit the `34px` vertical bar at the glyph scale, so the seconds get their own row.
  - Media pill (`media`): framed `22px` pill — `8x8` playback glyph at `2×` (`16px`) + label;
    `Playing` frames `theme.accent` with the glyph lit, `Paused` keeps `theme.border`/`theme.dim`.
    The vertical bar reuses the shared `22×22` toggle chip (`draw_toggle_chip`). Collapses to
    `0px` without an active player.
  - Battery (`bat`/`power`): fixed `48×22` cell — `46×22` body with a 1px frame plus a `2×8` nub — the `44×20` inner track fills in whole pixels, so the cell never changes width. (`ICON_BAT_*` bitmaps were pruned from `src/icons.rs`.)
  - Tray applet icons (`nm-applet`, `blueman`, `fcitx5`): `9×9` / `13×7` bitmaps drawn at `2×` of their `1x` geometry via `draw_bits_scaled` → `18×18px` / `26×14px` (`applet_px` in `src/modules/tray.rs`), matching the native `16×13` IME badges. `2×` still fits the `34px` bar; `APPLET_SZ = 16` is the floor for raster `IconPixmap`s, so the drawer reads as large as the bar chips without outgrowing the caret.
  - `fcitx5` IME badges (`ICON_IME_EN_BOX` = `EN`, `ICON_IME_VI_BOX` = `VI`): `16×13` (`[u16; 13]`) outlined boxes (1px frame, 5×7 letters) drawn natively `1:1` via `draw_bits_canvas` (`AppletBitmap::native`), so the frame stays crisp instead of being resampled.
  - Battery icons: pruned (replaced by the inline-fill `48×22` battery bar in `src/modules/bat.rs`).
  - Weather icons (`ICON_WX_CLEAR`, `ICON_WX_CLOUD`, `ICON_WX_RAIN`, `ICON_WX_STORM`, `ICON_WX_NIGHT`): `9×9` (`[u16; 9]`) drawn at `2×` on the pill and hourly columns, `3×` (`27×27px`) in the panel hero tile.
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
   - `src/layout.rs` (add `pub const DIRTY_<NAME>: u32 = 1 << N;` and map it in `module_dirty_bit`).
     Bits `0..=14` are taken and `DIRTY_ALL = u32::MAX`; an id with no bit (`launcher`, `sep`) is
     never partially redrawn.
3. If the module needs new state/data:
   - Add types to `src/msg.rs` (`#[derive(PartialEq, Eq)]` so unchanged reads skip dirty marking).
   - Wire reader/IPC updates in `src/main.rs` and `src/app/` (`mod.rs::handle_worker_msg`, `timers.rs`, `toggles.rs`).
   - Add synthetic demo data in `src/shot.rs::fixture_state` so `--shot` previews the module.
   - `State` derives `Default`: build fixtures as `State { <only the non-default fields>, ..State::default() }`,
     so a new field needs no fixture edit unless a test actually sets it.
4. If enabled by default, add to `Settings::default()` (`src/config/mod.rs`), `config.example.json`, and `config::tests::deserializes_example_config`.

### Adding or Editing Pixel Icons (`src/icons.rs`)

- Prefer `[u16; H]` with `draw_bits_canvas(cv, x, y, w, rows, scale, argb)` rather than writing a new blitter loop.
- Avoid uneven underscore groupings in binary literals (e.g., write `0b011111111100`, not `0b0111_11111_100`) to satisfy `clippy::unusual_byte_groupings`.
- In unit tests, validate upper bounds with `row < (1u16 << w)` (NOT `row <= (1u16 << w) - 1`, which triggers `clippy::int_plus_one`).

### Working on the Media Pill (`"media"`, `mpris`)

- `src/data/mpris.rs` is **signal-only**: two scoped match rules (`NameOwnerChanged` on
  `org.freedesktop.DBus`, `PropertiesChanged` with path `/org/mpris/MediaPlayer2`) feed a session
  thread that owns the player registry. Never poll `playerctl`, never spawn a subprocess, never add
  a timer: a stopped player must cost zero wakeups.
- `PropertiesChanged` carries the **unique** sender (`:1.xx`), so the registry maps well-known bus
  names to their current owner and matches updates by owner. Parse `PlaybackStatus`/`Metadata`
  from the signal body itself; only `GetAll` when a key is `invalidated`.
- Selection is pure and unit-tested (`pick`/`cycle`): newest `Playing` wins, else the newest
  `Paused` with content, else nothing; `media.ignore` filters case-insensitively on bus name and
  identity, and a right-click pin yields as soon as another player starts.
- `WorkerMsg::Media` is only sent when the reduced `MediaState` changes; `App` then marks
  `DIRTY_MEDIA`. `measure()` returns `0` when the state is absent or `Stopped`, so `sep` prunes.
- Label formatting (`modules::media::format_label`) is stack-only: `Artist - Title`, control chars
  become spaces, cut on a `char` boundary with `..`, clamped to `media.max_chars` (8..=80) and to
  the 128-byte `StackStr`. `measure` and `draw` must use the same helper or the bar reflows.
- Right click opens `PopupKind::Media` (`popup/media.rs`: status header, title, artist, prev /
  play-pause / next; the header cycles players when `player_count > 1`). A `popup.media` entry in
  `config.json` remaps it like any other chip. The anchor goes through `popup::aligned_anchor` so
  the gap stays 8px, and the press serial is saved before `xdg_popup::grab`.
- `lintel popup media` anchors to the pill's `Act::MediaPlayPause` zone (there is no
  `PopupToggle(Media)` zone to find); `measure = 0` when the pill is gone, so re-layout drops it.
- Wheel skips tracks with a `250ms` cooldown (`InputState.last_media_scroll`) because one
  touchpad flick arrives as many axis events.

### Working on the System Tray (`#[cfg(feature = "tray")]`)

- `TrayController::new` must NOT spawn threads or connect to D-Bus. The watcher session starts from
  `App::start_tray_watcher()` in `main.rs` (after `Signals::new`) when `tray_lazy == false`, or on
  the first drawer open when it is `true`. `tray_lazy = true` restores the old behaviour: complete
  teardown on close, at the cost of waiting for applets to re-register (50 ms–1.9 s).
- The session thread tracks the registration list only while the drawer is closed: no
  `Properties.GetAll`, no pixmap decode, no `WorkerMsg::Tray*`. `TrayCmd::SetDrawerOpen` is the one
  place that fetches, and it fetches **concurrently** (`std::thread::scope`, one scoped thread per
  applet, `METHOD_TIMEOUT = 500 ms`), streaming `WorkerMsg::TrayItem` as each answer lands and
  closing with the authoritative `WorkerMsg::Tray`.
- One D-Bus round trip per applet: `query_sni_item` calls `org.freedesktop.DBus.Properties.GetAll`
  (`org.kde` then `org.ayatana`) and decodes the map in `parse_sni_props`, which runs
  `should_include_sni` **before** `IconPixmap` is downscaled. Hot signals map to
  `TrayCmd::RefreshOne` for the matching slot (coalesced with `try_recv`), never to a full sweep.
- `LocalWatcher` must never trigger `fetch_from_remote`: it reads a property from a watcher we own
  on the same blocking connection, which deadlocks. `run_tray_session` picks `fetch_all` when it won
  `org.kde.StatusNotifierWatcher` and `fetch_from_remote` only otherwise.
- Custom crisp applets (`pick_applet_icon` in `src/modules/tray.rs`) take precedence over raster `IconPixmap` so `nm-applet`, `blueman-tray`, and `fcitx5` match the pixel bar aesthetic; keyword matching uses zero-alloc ASCII case-insensitive byte helpers (`eq_ci`, `starts_with_ci`, `ends_with_ci`, `contains_ci`). General background apps (e.g., Antigravity) render their downscaled `16×16` `IconPixmap` or a single-letter box fallback.
- Applet slots are at least `APPLET_SZ = 16` wide (`16px` for the native `16×13` IME badges, `18px` for the `9×9` art at `2×`, `26px` for a `13×7` bitmap) and also carry the hit zone. Anything wider/taller than the `u16` row pitch must be pre-drawn at final size and flagged `native: true`. Always use `tray_item_size(item, st)` in both `TrayMod::measure` and `TrayMod::draw`.
- The drawer caret stays `2×` (`8×8` at `CHEV_SCALE = 2` → `16×16` in a `TOGGLE_W = CHEV_SZ` slot), so the toggle remains the most clickable target in the drawer.
- Icons are centred on their **ink band** (`ink_box`), not on the bitmap box: the `9×9` art carries empty padding rows (wifi's glyph starts on row 1), so box-centring made applets sit 1px off each other. `draw_tray_item` gets a cell rect that spans the bar on the centring axis and centres `(left, top, w, h)` of the lit pixels.
- Applet interaction (`src/input.rs`): left click calls `Activate(x, y)` (menu-only applets open
  `PopupKind::TrayMenu` instead), right click opens the `com.canonical.dbusmenu` panel (or calls
  `ContextMenu` when the applet exports none), middle click calls `SecondaryActivate`, and the wheel
  calls `Scroll(±1, "vertical")`. **Record `input.press_serial` on the right press before opening
  the menu**: `xdg_popup::grab` rejects a stale serial and the compositor dismisses the popup
  immediately.
- `TrayMenu` is deliberately absent from `PopupKind::ALL` and `PopupKind::parse`: it is opened from
  an applet, so `lintel popup tray-menu` and `--popup tray-menu` stay invalid. The panel is sized by
  `tray_menu_size` (rows + optional header, capped at `TRAY_MENU_MAX_H = 420`) and re-sized through
  `App::refresh_popup_geometry()` on every `nav_stack` push/pop. `close_popup()` clears
  `State.tray_menu` and the pending request; stale answers are dropped by `req_id`.
- `GetLayout` replies decode through `RawMenuNode`/`build_entries` (separator collapsing, mnemonic
  stripping, `toggle-type`/`toggle-state`), so the drawing rules stay unit-testable without a bus.

### Working on the OSD (`src/osd.rs`)

- Two designs, picked by `set.osd_style` (`osd_size(style)` owns the surface size):
  - `inline_fill` — `276x42` (1.5x of 184x28), anchored `BOTTOM` with margin `33`; a 38px inner
    track fills to `(272 * pct + 50) / 100` in `theme.accent` from `INLINE_FILL_X = 2`, and every
    icon/text pixel left of `split_x = INLINE_FILL_X + fill_w` uses `theme.bg` ink while the rest
    uses the normal text ink.
  - `micro_blade` (default) — `39x252` (1.5x of 26x168), anchored `RIGHT` with margin `18`; trough
    at `(6,6,27,192)`, fill column `(8, bottom-fill_h, 23, fill_h)` with `fill_h = (188 * pct +
    50) / 100`, 6x2 notches at `y = bottom - (188*p + 50)/100` for `p = 25,50,75`, 9x9 icon at
    `(6,213)` at scale `3`.
- Every design constant goes through `sc(v) = v*3/2` (font size through `scu`), so bumping
  `ZOOM_NUM`/`ZOOM_DEN` resizes the whole OSD without touching layout numbers.
- `Surf::create_osd` sets the anchor/margin/size from the style; a reload that changes
  `osd_style` closes the OSD so the next event recreates the surface at the right size.
- `osd_edge(style, bar_pos)` flips the OSD to the opposite edge when the bar already owns it
  (`micro_blade` on a right bar sits on the left; `inline_fill` on a bottom bar sits on the top),
  so the OSD never covers the bar. The compositor centres it on the other axis.
- Colours come only from theme tokens (`panel`/`accent`/`bg`/`border`/`text`/`dim`/`err`/`warn`);
  the fill is `accent` with `bg` ink, mute tints icon/value `err`, boosted volume `warn`.
- The whole surface is opaque (`Xrgb8888`) and `wl_surface.set_input_region` is empty so clicks
  pass through. `osd_icon` must stay in sync with `vol::pick_vol_icon_pct` /
  `backlight::pick_bl_icon`, so the OSD icon always matches the bar.
- Both styles share the `osd_timeout_ms` timer (default `1500`) rearmed on every new event; the
  bar keeps zero OSD timers while nothing is shown.

### Working on the Weather Pill & Panel (`src/weather.rs`, `src/modules/weather.rs`, `src/popup/wx.rs`)

- Data: Open-Meteo JSON fetched by a **one-shot** worker thread that shells out to `curl -fsS --max-time 8` (`LC_ALL=C`). No HTTP/TLS crate is added, nothing runs on the main thread, and the raw body is dropped right after `parse()` fills a `Copy` `WeatherSnapshot`. If a field is missing the parser substitutes a neutral default instead of failing.
- Polling: `App::request_weather` + `schedule_weather` arm a `calloop::timer::Timer` every `weather.refresh_mins` (`weather_refresh_delay(0)` returns `None`, disabling automatic periodic and backoff polling while keeping startup and manual refreshes working); a right/middle click on the pill forces an immediate refetch (`wx_inflight` / `wx_token` guard against stacking workers). Without any cached snapshot (and `refresh_mins > 0`) a failure backs off `30s → 120s → 300s` and the pill shows `--°`; with a cache the last numbers stay and `offline = true` turns the header into `OFFLINE` (`theme.err`).
- Pill: `54×22` box (`theme.panel` + `theme.border` frame, both switching to `accent` while the panel is open) at the bar's vertical centre, `9×9` icon at `x + 5`, `"NN°"` at `x + 27`. `measure()` returns `0` when `weather.lat`/`lon` are `0.0` so the module collapses cleanly.
- Panel: `wx` in `popup_size` → `280×266`; draw with `draw_wx_popup` (theme tokens only). Keep the hourly `+3h` columns at `x = 12 + i*51`, the "now" box tall enough to enclose the `y = 155` temperature row (48px), and the shared daily min/max bar guarded by `span.max(1)` with a minimum 8px lit span.
- `build_positioner` uses one rule for every popup including `wx` and `cc`: centred on the trigger along the bar and `POPUP_GAP = 8` px off the bar's inner edge (`SlideX|SlideY|FlipX|FlipY`). Changing the workspace count moves the pill, so `App` closes an open `wx` popup on workspace updates.

### Working on the Clickable Toggles (`caffeine`, `sunset`)

- Both chips share `modules::TOGGLE_BOX` (`22px` = 1px frame + `TOGGLE_PAD` + `8x8` art at `2x` +
  `TOGGLE_PAD` + 1px frame) and
  `modules::draw_toggle_chip`: `theme.panel` fill, frame `theme.accent` while live / `theme.border`
  while idle, art in `theme.text` (or `theme.warn` for sunset's forced night) / `toggle_off_ink`.
- Keep `TOGGLE_PAD >= 2`: the toggle glyphs light their outermost row/column (the mug's handle at
  column 8, the sunset horizon on row 4), so a tighter box makes the icon look like it spills over
  the frame.
- Icons come in pairs, `[u8; 8]` rows (the same `u8` packing as the timer and MPRIS art;
  `draw_toggle_chip` widens them to `u16` on the stack before `draw_bits_canvas`):
  `ICON_CAF_OFF`/`ICON_CAF_ON` (mug, steam + filled cup when on) and
  `ICON_SUNSET_OFF`/`ICON_SUNSET_ON` (sun, rays + reflection appear when on). Pick by state in
  `draw`, never by a shared "on" glyph, so the monochrome bar still shows the toggle at a glance.
- `caffeine` holds a `zwp_idle_inhibitor_v1` created on the first bar surface (`globals.bind` of
  `ZwpIdleInhibitManagerV1` in `main.rs`, `1..=1`). `App` tracks `idle_inhibitor_surf: Option<ObjectId>`
  so `repair_idle_inhibitor()` re-binds the inhibitor onto a surviving bar surface on
  `output_destroyed` / `closed` (or clears `caffeine` and marks `cc` dirty if none remain). While it
  exists niri stops sending idle, so `hypridle`/`swayidle` never reach lock/DPMS/suspend. **Never**
  replace this with `systemd-inhibit`: it does not stop a compositor-driven idler.
  `State.idle_inhibit` carries the compositor capability so `measure` returns `0` (chip collapses)
  when the global is missing.
- `sunset` spawns `Settings::sunset.cmd` (`wlsunset -t night -T day -l lat -L lon`); `lat/lon`
  default to `weather.lat/lon` via `SunsetCfg::coords`. Left click toggles, right click flips
  `Toggles::sunset_night`, and `SunsetCfg::temps` gives `-t night -T night + 1` for forced night:
  `wlsunset` refuses a high bound that is not strictly above the low one, and an equal pair makes
  the daemon exit instantly (the reaper then flips the chip off, which looks like a dead button).
- Stop with `SIGTERM`, never `SIGKILL`, so the daemon can drop its gamma ramps. Reaping runs on a
  1s calloop timer that is only armed while `sunset_child` exists (`sync_sunset_reaper`), and
  `App::shutdown()` (also called from `Drop`) sends `SIGTERM` with a bounded 100 ms `try_wait` loop
  on bar exit so we keep `Threads: 2` and never leave a zombie or orphan daemon.
- Toggling `caffeine` or `sunset` (and switching `sunset` mode while active) emits a synchronous
  desktop notification via `spawn::detached` (`notify-send -a lintel -t 2000 -h
  string:x-canonical-private-synchronous:lintel-caffeine|lintel-sunset`); `App::shutdown()` stays
  silent.
- **Spawn children through `spawn::command` or `spawn::detached`**, never
  `std::process::Command::new` directly (including `brightnessctl`, `pactl`, `wpctl`, `curl`,
  `sunset`, `launcher_cmd`, and control-centre tools): `main.rs` blocks `SIGTERM`/`SIGINT` before
  any worker starts (invariant 3) and that mask is inherited across `exec`, which would make every
  child we spawn impossible to terminate politely.

### Working on the Focus Timer (`src/modules/timer.rs`, `src/app/timers.rs`)

- `FocusTimer` (`src/msg.rs`) is `{ phase, remaining_s, preset_mins }`, all `Copy`/`Eq`. The chip
  changes size with `phase`: `22x22` (`TOGGLE_BOX`) while `Idle`, a framed `MM:SS` pill otherwise,
  so `measure` and `draw` must branch together or the bar reflows on every start/pause. The
  vertical pill is taller: icon + `STACK_GAP` + two time rows (`MM` over `SS`, `V_LINE_GAP`
  between), while `Finished` keeps one `DONE` row.
- The icon alone carries the mode: `Running` paints it `theme.err` (focus), `Finished` (the break
  rest window) paints it `theme.ok`; frame and text keep their phase palette. A theme whose `ok`
  is not green (the Yami default is warm grey) shows a grey break icon — set `"ok"` to a green to
  match the classic red/green Pomodoro cue.
- The 1s `calloop` timer is armed **only** while `Running` (`sync_focus_timer`) and removed on
  pause, reset, set, finish and `App::shutdown()`: the idle bar keeps waking once a minute for the
  clock, never once a second. Never replace this with an always-on 1s tick.
- Interactions: left click `timer_toggle` (start / pause / clear finished), right click
  `timer_reset`, wheel `timer_step_preset` over `PRESETS_MINS = [5, 10, 15, 25, 45, 50]`; the
  control socket adds `timer set <1..=99>`.
- `timer.dnd` runs `makoctl mode -a dnd` on start and `-r dnd` on every stop path (pause, reset,
  set, finish) **and** on exit while running; `timer.notify` fires one
  `notify-send lintel "Focus session complete"` on completion. All children go through
  `spawn::detached`.
- `timer_summary()` is the reply to `lintel timer …` (`timer idle 25m`, `timer running 24:59`, …);
  the `status` JSON instead carries `{ phase, remaining_s, preset_mins }`. Keep both grammars
  stable for scripts.

### Working on the Control Centre (`src/control_center/`)

- Split into `mod.rs` (re-exports & data model), `telemetry.rs` (`CcReader` `/proc/uptime` + `sysfs`
  battery with in-place `read_into`), `probe.rs` (concurrent `std::thread::scope` worker & PATH
  resolvers), and `draw.rs` (layout constants, compile-time assertions, zero-alloc `sink_label`, and
  `draw_*` helpers).
- Everything is authored on a `296x425` grid (`CC_H_PLAIN = 373` without an MPRIS player); every hit
  zone is pushed with slot `0`, and `--shot --popup cc` renders the panel offline.
- Timers keep the panel alive and `App::stop_cc()` / `close_popup()` tear down all of them:
  - a `1s` tick reads `/proc/uptime` (only marking dirty when `uptime / 60` changes) and the battery
    files in-place via `CcReader::read_into(&mut self.st.cc.bat)` (never cloning `name` when
    unchanged); `power_supply` netlink uevents also call `poll_cc_local()` while `cc` is open;
  - every fifth tick (`5s` cadence) fires one short-lived `lintel-cc` worker thread whose `probe()`
    runs `nmcli`, `bluetoothctl`, `powerprofilesctl`, `playerctl`, and `makoctl` concurrently via
    `std::thread::scope` (5 scoped threads joined before `lintel-cc` exits);
  - mutating actions (`Wifi`, `Bt`, `Profile`, `Dnd`, `MediaPrev`, `MediaPlayPause`, `MediaNext`)
    arm a `250ms` one-shot debounce (`schedule_cc_probe_soon`) to reconcile optimistic UI quickly;
  - a `3s` timer guards the two-step `PWR` button. An idle bar keeps `Threads: 2`.
- State sync: `toggle_caffeine`, `start_sunset`, `stop_sunset`, `reap_sunset`, and
  `poll_backlight_once` mark `"cc"` dirty; backlight OSD is suppressed while `"cc"` is open
  (mirroring `vol` while `"sound"` is open).
- `DND` only silences anything when the notification daemon defines the mode being toggled: `mako`
  needs `[mode=dnd]` + `invisible=1` in `~/.config/mako/config` (verified by pixel-diffing `grim`
  shots with the mode off and on). `makoctl mode -t dnd` flips it and `makoctl mode` prints one
  active mode per line, which `parse_dnd` matches.
- Right click on the `WIFI`/`BT` tile and the `MNT` footer button resolve their argv through
  `control_center::manager_argv` / `monitor_argv`. The configured `cc_wifi_tui` / `cc_bt_tui` is
  used only while **every** element that has to exist is on `PATH` — a `<terminal> -e <program>`
  pair is checked as a pair, so a stale `ghostty -e bluetui` stops being a dead button. Otherwise
  the first installed terminal + TUI wins, then a graphical manager, then the click stays inert
  (one `eprintln`, no child). Keep `config.example.json` on tools people actually ship
  (`nmtui`, `bluetoothctl`), never on a personal TUI.

### Adding or Modifying a Theme (`src/config/theme.rs`)

- **10 semantic tokens**: Surfaces (`bg`, `panel`, `border`), Inks (`text`, `dim`, `accent`), Status (`ok`, `warn`, `err`, `charge` defaulting to `DEFAULT_CHARGE = #7FA563`).
- **Adding a preset**: define a `pub const fn <name>() -> Self` on `Theme` and append a `ThemePreset { id, scheme, aliases, theme }` entry to `PRESETS`. Unit tests assert unique ids, `preset.theme.scheme() == preset.scheme`, and opposite `bg`/`text` polarity.
- **Dark/light contrast helpers**: never assume `t.bg` is dark ink on a filled surface or `t.accent` is bright. Use `t.contrast_ink(fill)` for text/icons painted over filled badges/tiles/bars, `t.status_ink(col)` for status foregrounds on light backgrounds, and `t.charge_border()` for charging battery frames.
- **Config forms**: `de_theme_config` accepts a preset string, a `{ mode, dark, light }` pair object (each side a preset or override object), or a single custom/override object (`"base"`, `"scheme"`, or inferred from `"bg"` luma). Always set `s.theme = s.theme_cfg.active()` when deserializing `Settings`.
- On hot reload (`App::apply_config_reload`), mark `bars`, `popup_surf`, and `osd_surf` dirty so an open panel or OSD flips polarity immediately.

### Touching the Battery (`src/modules/bat.rs`)

- The cell is fixed at `48×22` (`46` body + `2` nub) so load changes cannot jitter the layout; `measure` returns `BAT_TOTAL_W` for both orientations and `0` without a battery.
- `fill_width(pct)` rounds `pct * 44 / 100` to the nearest pixel and `bat_palette` derives every colour from `theme` tokens through `config::mix`, `Theme::contrast_ink`, `Theme::status_ink`, and `Theme::charge_border`. The charging state uses `theme.charge` (defaulting to `DEFAULT_CHARGE = CHARGE_GREEN = #7FA563`), so `theme.ok` stays free to tint the sys popup and users can still override `"charge"` per theme.
- The label inverts per pixel: `font::draw_split` flips the ink colour exactly at the fill edge (`SplitAxis::X`; vertical bars rotate the cell and use `SplitAxis::Y`, so the "over the fill" colour is the lower half). Keep `measure` and the glyph metrics in sync when changing `TEXT_SCALE`.
- The label is always `"{pct}%"` — no `+` while charging, which is a palette cue only; a vertical bar drops the `%` because the 22px cell cannot fit `100%`.
- Redraws are already gated on `Bat` equality in `main.rs` (both netlink `power_supply` uevents via `UeventWatch` and the 30s safety-net timer — 2s fallback without netlink — only mark `DIRTY_BAT` when `pct` or `charging` changed).

### Working on the Control Socket (`src/ipc/`, `src/cli.rs`)

- One line in, one line out over `$XDG_RUNTIME_DIR/lintel-$WAYLAND_DISPLAY.sock` (`LINTEL_SOCKET`
  overrides it; no runtime dir falls back to `/tmp/lintel-<uid>-…sock`, bound `0600`). A stale
  socket file from a crashed bar is replaced, a *live* one is refused: stealing it would leave two
  bars fighting over one path. `ipc::SocketFile` unlinks the path on drop.
- The bar never blocks on a client: the listener is non-blocking and level-triggered, each
  connection is its own `Generic<Client>` source that answers in place and returns
  `PostAction::Remove`, and `ipc::Slots` caps live connections at `MAX_CLIENTS`. Replies are one
  small line, so no thread and no queue are needed — the bar stays at `Threads: 2`.
- `calloop` hands the callback `&mut NoIoDrop<Client>`, which forbids mutating the fd. `Client`
  therefore keeps only its *buffer* behind a `RefCell` and reads/writes through `&UnixStream`.
- Commands are `ping`/`version`/`reload`/`status`/`clock-date [on|off|toggle]`/`popup <kind>|close`/
  `vol up|down|mute|<0..=150>`/`bl up|down|<1..=100>`/`bar show|hide|toggle`/
  `tray [open|close|toggle]`/`weather [refresh]`/`caffeine [on|off|toggle]`/
  `sunset [on|off|toggle]`/`sunset-night [on|off|toggle]`/
  `timer start|pause|toggle|reset|set <1..=99>`/`quit`. `ipc::parse` is the
  only grammar and `Cmd::to_line` is the only spelling, so the CLI cannot drift from the server:
  `cli::classify` parses argv with the same function and sends the canonical line.
- CLI order in `main.rs` matters: `lintel <command>` is dispatched **before** `shot::parse_shot_args`,
  because that parser rejects any bare word. Bare flags still fall through to `--shot`.
- Anything Wayland-specific lives in `impl ipc::Host for App` (`src/app/ipc.rs`); everything else is pure
  and unit-tested with a fake host. `popup` targets the focused workspace's output (falling back to
  the first bar surface), anchors to the chip that owns the panel (`Zones::find_rect`), and uses
  `synthetic_anchor()` on the bar's inner edge when that module is not configured. A failed bind
  logs once and the bar runs on without IPC — never fatal.

### Adding or Modifying Popups (`src/popup/`)

- Each panel owns a file (`src/popup/{cal,sys,sound,wx,tray_menu}.rs`); shared sizing, placement
  (`build_positioner`, `aligned_anchor`) and the `popup_size`/`draw_popup` dispatch stay in
  `src/popup/mod.rs`.
- Panel kinds are `msg::PopupKind`. A new panel goes into the enum plus `ALL`, `as_str` and
  `parse`; `popup_size`, `draw_popup`, the socket grammar and `--popup` all match on the enum, so
  the compiler lists every site that must know about it.
- Exception: `PopupKind::Settings` (`src/popup/settings.rs`, `640x436`, 5 tabs:
  `STYLE`/`LAYOUT`/`SLOTS`/`MODULES`/`SYSTEM`) opens via
  `Surf::create_centered_panel` (`Layer::Overlay`, `Anchor::empty()`, `exclusive_zone = -1`,
  `KeyboardInteractivity::Exclusive`, namespace `"lintel-settings"`) so it sits dead-centre on the
  output while keeping `Esc` and pointer clicks. Its edits mutate `Settings`, call
  `apply_config_reload`, and atomically patch `config.json` through `config::persist_config_patch`
  (plus `sync::apply_ecosystem_sync` when `sync_mako`/`sync_anyrun` is enabled).
- Register popup mapping in `modules::popup_action_for` (`src/modules/mod.rs`).
- Click bindings live in `src/input.rs`: left click fires `execute_action`, extra buttons are handled inline. The bar's volume chip (`Act::VolChip`, used when `popup.vol` is unmapped) is inert on the left and mutes on the right; the mute button *inside* the `sound` popup stays a left click (`Act::VolMute`).
- Define pure dimensions in `popup::popup_size(kind, &State)`.
- Draw via `draw_popup`, push zones with slot `0` onto `zones`, and handle interactive actions in `src/input.rs` / `src/app/popups.rs`.
- Opaque popups: `SKind::Popup` uses `wl_shm::Format::Xrgb8888` + `opaque_region` whenever `(theme.panel >> 24) == 0xFF && (theme.bg >> 24) == 0xFF` (`src/render.rs`), avoiding compositor alpha blending on solid 0px-corner panels.
- Vertical/horizontal air between popup and bar comes only from `popup::popup_gap_offset(bar_pos)` (`POPUP_GAP = 8`), so every popup — including `wx` and `cc` — clears the bar by the same 8px; never hardcode `set_offset` per kind.
- Chip-style modules (`clock`, `eq`, weather pill) light their 1px frame to `theme.accent` while their own popup is open: use `modules::popup_open_for(st, ID)` and keep `theme.border` otherwise, so the click always has visible feedback.

---

## 5. Build, Test, Visual Verification & Live Run

> **Note for sandboxed tool runners**: If the workspace command sandbox lacks `/bin/bash` in its default `PATH`, invoke shell commands with sandbox bypass enabled.

### 1) Format, Unit Tests & Clippy (Every Feature Set)

Run these after every code edit:

```bash
cargo fmt --check
cargo test
cargo test --no-default-features
cargo test --no-default-features --features mpris
cargo test --no-default-features --features tray
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --no-default-features -- -D warnings
cargo clippy --all-targets --no-default-features --features mpris -- -D warnings
cargo clippy --all-targets --no-default-features --features tray -- -D warnings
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
- `Pss` ~ `3.5–5.5 MB` (verified `~3.6–4.0 MB` idle at `c088c39`, `172`/`160` tests passing, well within `<= 8 MB` budget)
- `Threads: 2`
- `EXIT=0` with empty error log.

---

## 6. Known Pitfalls & Repo Hygiene

1. **User local config overrides**: `Settings::config_path()` prefers `$XDG_CONFIG_HOME/lintel/config.json` and only then `~/.config/lintel/config.json`. Even `--shot` reads it, and **`XDG_CONFIG_HOME` wins over `HOME`**, so clearing `HOME` alone still loads the session config. Verify defaults with `env -u XDG_CONFIG_HOME HOME=/tmp/lintel-empty-home …`, and check the user's real config when debugging what they actually see on screen.
2. **Never chain `cmd && ./target/release/lintel & PID=$!`**: In Bash, `&` backgrounds the entire `&&` pipeline or makes `$!` unreliable when chained. Always put `./target/release/lintel ... &` on its own line before `PID=$!`.
3. **Avoid substring collisions in tray icon matching**: `title` can contain words like `"Input Method"`, which falsely matched `"eth"` (`mETHod`) before it was fixed. Keep matches specific (`"ethernet"`, `icon_name.starts_with("eth")`, `"wired"`).
4. **Git workflow**:
   - Test live on `niri` before committing.
   - Stage specific files (`git add src/...`) — leave unrelated untracked files (such as `docs/PROGRESS.md`) untracked unless the user explicitly asks to include them.
   - Keep commits scoped with Conventional Commit messages (`feat(...):`, `fix(...):`, `docs: ...`).
