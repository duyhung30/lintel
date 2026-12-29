# lintel

A lightweight, 100% event-driven Wayland status bar in Rust for **niri** and **Hyprland**.
No UI toolkit, no GPU: every surface is a `zwlr_layer_surface_v1` painted by a small software
canvas, and every value comes from a non-blocking socket, a pre-opened `pread()`, or a background
worker — never from a blocking call on the event-loop thread.

See [docs/BAR-SPEC.md](docs/BAR-SPEC.md) for the architecture, protocols, invariants and
performance budgets.

## Features

- **Modules**: `launcher`, `ws`, `title`, `clock` (`cal` popup), `tray`, `cpu` / `ram` / `temp` /
  `eq` (`sys` popup), `weather` (`wx` panel), `vol` (`sound` popup), `backlight`, `bat` / `power`
  (control centre), `caffeine`, `sunset`, `timer`, `media`, `sep`.
- **Panels** are real `xdg_popup` surfaces (calendar, system sparklines, audio sink list, weather
  panel, player controls, and a control centre with volume/backlight ladders, power profile,
  battery and MPRIS), plus a centered 5-tab **Bar Settings** overlay (`settings`, `640×436`, opened
  by left-clicking the `launcher` chip; right click still runs `launcher_cmd`) with theme/mode/opacity,
  layout mockup, Left/Center/Right slot editor, module toggles, bar profiles, and `mako`/`anyrun`
  theme sync.
- **Multi-output** bars with per-surface hit zones, horizontal or vertical, HiDPI.
- **Hot reload**: saving `~/.config/lintel/config.json` applies without a restart; a file that does
  not parse is logged and ignored, so a half-written edit never resets the bar.
- **Tray menu**: left click activates an applet, right click opens its `com.canonical.dbusmenu`
  menu (middle click = secondary action, wheel = scroll); the drawer fetches all applets in
  parallel, so reopening is instant.
- **Media pill**: `media` shows the active MPRIS player (`Artist - Title`) from D-Bus signals
  alone — no `playerctl`, no polling, no timer — and collapses to nothing when nothing plays.
  Right click opens player controls (prev / play-pause / next, header cycles players).
- **CLI / IPC**: every action is also a command (`lintel popup cc`, `lintel vol 50`,
  `lintel timer start`, `lintel media next`, …).
- Idle cost: ~4 MB PSS and 2 threads with the tray closed; no subprocess polling.

## Requirements

- A Wayland compositor implementing `wlr-layer-shell`, `xdg-shell` and `wl_shm`: **niri** or
  **Hyprland**.
- A stable Rust toolchain to build.

Optional runtime tools, needed only by the features you enable:

| Feature | Needs |
| --- | --- |
| Volume (default build) | libpulse at build time (works on PipeWire and PulseAudio) |
| Volume (`--no-default-features`) | `pactl`, `wpctl` |
| Backlight changes | `brightnessctl` for writes (reads come from sysfs) |
| Weather | `curl` |
| Control centre | `nmcli`, `bluetoothctl`, `powerprofilesctl`, `playerctl` — each optional, the panel degrades without it |
| Media pill | nothing: MPRIS2 is read over D-Bus (the `cc` panel still uses `playerctl` for its own card) |
| Do Not Disturb | `makoctl` plus a `[mode=dnd]` block in mako's config |
| Sunset | `wlsunset` |
| Timer & toggle notifications (caffeine, sunset) | `notify-send` |
| Launcher / Wi-Fi / BT manager | whatever `launcher_cmd` and `cc_wifi_tui` / `cc_bt_tui` point at |

## Build

```bash
cargo build --release                        # default: pulse + ttf + tray + mpris
cargo build --release --no-default-features  # drops libpulse, TTF fonts, tray and mpris
```

Features: `pulse` (libpulse-binding), `ttf` (`ab_glyph`), `tray` (zbus SNI host), `mpris`
(zbus MPRIS2 listener). All four are default; `tray` and `mpris` share the optional `zbus`.

## Run

```bash
./target/release/lintel
```

Autostart it from the compositor config:

```kdl
// niri: config.kdl
spawn-at-startup "lintel"
```

```ini
# Hyprland: hyprland.conf
exec-once = lintel
```

The control socket lives at `$XDG_RUNTIME_DIR/lintel-$WAYLAND_DISPLAY.sock`; set `LINTEL_SOCKET`
to override it.

## Configuration

```bash
mkdir -p ~/.config/lintel
cp config.example.json ~/.config/lintel/config.json
```

- Layout: `bar_pos` (`top`/`bottom`/`left`/`right`), `bar_h`, `bar_margin`, `bar_float`, `opaque`,
  `show_seconds`, `osd_timeout_ms`, `osd_style` (`micro_blade` default, or `inline_fill`).
- `bar_left`, `bar_center`, `bar_right`: module ids in draw order. `sep` only draws between two
  visible neighbours, so a collapsed module never leaves a dangling rule.
- Fonts: `font` (`"pixel3x5"` for the built-in bitmap font, or a TTF name), `font_px`, `font_path`,
  `font_fallbacks`, `pixel_font`.
- `theme`: accepts a preset name (`yami`, `vesper`, `seoulbones-light`), a dark/light pair
  `{ "mode": "dark"|"light", "dark": ..., "light": ... }` (each side a preset or override object),
  or a custom object (`"base"` / `"scheme"` + overrides). Tokens: `bg`, `panel`, `border`, `text`,
  `dim`, `accent`, `ok`, `warn`, `err`, `charge`. `lintel status` reports `"theme_mode"`.
- `popup`: module id → panel, one of `cal`, `sys`, `sound`, `wx`, `cc`.
- Module settings: `weather` (`lat`, `lon`, `city`, `refresh_mins`, `0` disables polling),
  `sunset` (`cmd`, `day_temp`, `night_temp`), `timer` (`default_mins`, `dnd`, `notify`),
  `media` (`max_chars`, `show_artist`, `ignore` — bus-name/identity substrings), plus
  `tray_apps_only`, `tray_ignore`, and `tray_lazy` (keep the watcher alive while the drawer is
  closed; set it to `true` to release D-Bus and keep the 2-thread idle).
- Launchers and control-centre tools: `launcher_cmd`, `launcher_logo`, `cc_wifi_tui`,
  `cc_bt_tui`.

## CLI / IPC

`lintel <command>` talks to the running bar over the control socket. `lintel help` prints the
list below:

```text
ping                       print `pong` when the bar answers
version                    print the bar's version
reload                     re-read ~/.config/lintel/config.json now
status                     print bar state as single-line JSON
clock-date [on|off|toggle] switch a vertical clock between HH/MM and dd/mm/yy
popup <kind>               open cal | sys | sound | wx | cc | settings | media (again to close)
popup close                close the open panel
vol up|down|mute|<0..=150> control audio volume
bl up|down|<1..=100>       control screen backlight
bar show|hide|toggle       show or hide the bar
tray [open|close|toggle]   open or close the system tray drawer
weather [refresh]          trigger an immediate weather fetch
caffeine [on|off|toggle]   hold or release the idle inhibitor
sunset [on|off|toggle]     start, stop, or flip the gamma daemon
sunset-night [on|off|toggle]  flip forced night ramp
timer [start|pause|toggle|reset|set <1..=99>]  control the focus timer
media [play-pause|next|prev|cycle]  control the active MPRIS player (bare = status)
quit                       stop the bar
```

## Offline preview

Render a PNG without a compositor (it reads the same config file):

```bash
./target/release/lintel --shot /tmp/bar.png                     # 1920px wide, current config
env -u XDG_CONFIG_HOME HOME=/tmp/empty ./target/release/lintel --shot /tmp/bar.png  # defaults
./target/release/lintel --shot /tmp/cc.png --popup cc --no-media
```

Flags: `--width`, `--height`, `--scale <n>`, `--pos top|bottom|left|right`, `--popup <kind>`,
`--tab style|layout|slots|modules|system`, `--no-media`, `--clock-date`.

## Checks

```bash
cargo fmt --check
cargo test
cargo test --no-default-features
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --no-default-features -- -D warnings
```
