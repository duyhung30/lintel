# lintel

A lightweight, 100% event-driven Wayland status bar in Rust for **niri** and **Hyprland** (no UI toolkit, no GPU).

See [docs/BAR-SPEC.md](docs/BAR-SPEC.md) for the full architecture, protocols, invariants, performance budgets, and implementation plan.

## Build

```bash
# Default build (with PipeWire/PulseAudio volume support)
cargo build --release

# Without libpulse (uses pactl/wpctl fallback)
cargo build --release --no-default-features

# With System Tray (StatusNotifierWatcher + dbusmenu)
cargo build --release --features tray
```

## Configuration

Copy `config.example.json` to `~/.config/lintel/config.json`:

```bash
mkdir -p ~/.config/lintel
cp config.example.json ~/.config/lintel/config.json
```
