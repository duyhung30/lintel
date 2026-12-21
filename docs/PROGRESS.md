# Tiến độ dự án `lintel` & Đối chiếu `BAR-SPEC.md`

- **Cập nhật lần cuối**: 2026-12-21
- **Commit mới nhất đã kiểm chứng**: `f3ef04b` (nhánh `main`), sau đợt tách file `4197ee7` / `f3ef04b`
- **Tài liệu thiết kế đối chiếu**: [BAR-SPEC.md](BAR-SPEC.md), [AGENTS.md](../AGENTS.md)

---

## 1. Tổng quan tiến độ

Toàn bộ **8 bước nền tảng** trong [BAR-SPEC.md](BAR-SPEC.md), đợt **redesign Yami monochrome pixel**, toàn bộ nhóm **module & panel mới** (`weather`/`wx`, `eq`, `bat` inline-fill, `osd` right-edge rail, `caffeine`, `sunset`, `timer` Focus/Pomodoro, `control_center`/`cc`, `ipc`/`cli` mở rộng, `spawn`), đợt **tối ưu & vá lỗi** (`UeventWatch` netlink, concurrent `cc` probe, zero-alloc `sink_label`/`pick_applet_icon`, opaque popups, `eq` hot-reload, `sunset` shutdown, multi-output fixes), đợt **tách module** (`src/app/`, `src/control_center/`), **desktop notifications** (`notify-send`) khi bật/tắt `caffeine`/`sunset`, và đợt **tray watcher thường trực + dbusmenu** (watcher SNI eager mặc định với `tray_lazy` opt-out, fetch applet song song có streaming, refresh từng slot, popup `com.canonical.dbusmenu` với drill-down, sửa press-serial, giải mã ARGB native, applet `18px`, `aligned_anchor`) đã hoàn tất tại commit `2242b47` và được đồng bộ tài liệu tại `8eef441`.

---

## 2. Lịch sử các mốc đã hoàn thành

### Giai đoạn 1 — Nền tảng & 8 bước theo `BAR-SPEC.md` (`67b4e70` → `a50a972`)

| Mốc | Commit | Nội dung chính |
| --- | --- | --- |
| Init | `67b4e70` | Khởi tạo repo git, `Cargo.toml`, `rustfmt.toml`, `README.md`, `BAR-SPEC.md` |
| Step 1 | `2a3c8c9` | Skeleton `calloop` + `sctk` multi-output bar, hotplug `new_output`/`output_destroyed`, `opaque_region` |
| Step 2 | `fdb8d94` | `Canvas` software renderer, bộ icon pixel 1-bit `.rodata`, `Fonts` atlas `ab_glyph` (`<= 1 MB` / `<= 512` glyphs) |
| Step 3 | `5f8e0a9` | Layout 2 pass (ngang & dọc), `clock`, `bat`, `cpu` qua `pread()`, `InotifyWatch` hot-reload `config.json` |
| Step 4 | `b2751f7` | Backend `niri` (`EventStream` NDJSON) & `Hyprland` (`.socket.sock` + `.socket2.sock`), `ws` & `title` theo output |
| Step 5 | `6030e82` | Xử lý con trỏ/bánh xe chuột, `Zones` theo từng slot, `VolController` (`libpulse-binding` + fallback `pactl`/`wpctl`) |
| Step 6 | `56c6d8e` | `xdg_popup` (`cal`, `sound` slider/mute/chọn sink) + Overlay OSD tự ẩn theo timer |
| Step 7 | `45cd096` | Partial damage theo từng module slot, chế độ `--shot` (PNG không cần `image`), kiểm tra PSS |
| Step 8 | `a50a972` | System tray tùy chọn (`feature = "tray"`) qua `StatusNotifierWatcher` & `dbusmenu` |

### Giai đoạn 2 — Giao diện Yami & pixel font (`3e64f7a` → `6d323be`)

| Commit | Thay đổi chính |
| --- | --- |
| `3e64f7a` → `d74a232` | Redesign monochrome góc vuông (`bar_h: 34`, `border` 1px), popup `sys` (sparkline 20 cột), module `launcher`, `sep`, `ram`, `temp`, `backlight`, alias `power`, `clean_app_name()` cho `title` |
| `afbccbb` → `4bda308` | Thêm built-in `pixel3x5` ASCII font, tùy chọn chọn `pixel3x5` hoặc TTF (`feature = "ttf"`), launcher logo `7x7` |
| `5b751d1` → `e1b2de0` | System tray lazy (`<`/`>` drawer, chỉ kết nối D-Bus khi mở), bộ lọc `tray_apps_only`/`tray_ignore`, icon pixel `9x9` & `EN`/`VI` IME badges, vẽ từng applet khi đăng ký và đặt timeout D-Bus |
| `6d323be` | Thêm hướng dẫn đóng góp & invariant tại [AGENTS.md](../AGENTS.md) |

### Giai đoạn 3 — Tính năng hoàn chỉnh (`6a34c6c` → `01f9757`)

| Commit | Tính năng |
| --- | --- |
| `6a34c6c`, `2a35da5`, `f7bae2a`, `35e710f` | Tự động ẩn `sep` không có module liền kề; đưa toàn bộ màu bề mặt về theme tokens (Yami palette trầm hơn); chỉnh tỷ lệ pin/caret/separator |
| `dad4d9d`, `0cf98ee` | Vẽ lại bolt sạc/crit; dựng lại OSD thành thanh dọc cạnh phải `50x216` (`1.2x` của lưới `42x180`, volume + backlight, 20 nấc, click-through) |
| `7fc6abf`, `f1ce836`, `c06e3a8` | Module `weather` (`54x22` framed pill, Open-Meteo qua `curl` worker) + panel `wx` (`280x266`, 5 cột `+3h`, 3 hàng ngày min-max); sửa layout pill dọc |
| `74360ce`, `095eab7`, `79226ce`, `79f45f0` | Module `eq` (`46x22`, 3 cột CPU/RAM/TEMP thay cụm rời mặc định); `vol` mở `sound` chuột trái / mute chuột phải; tray art `3/2`, hộp IME `16x13` native `1:1`, căn giữa theo vùng mực (`ink_box`); đưa `mix()` về `config.rs` |
| `63789db`, `9c88743`, `aa4d39c`, `5d4e5c4` | Pin `bat`/`power` `48x22` inline-fill với nhãn đổi màu theo pixel (`draw_split`); hoàn thiện căn chỉnh dọc cho pin, tray caret, `vol` và `backlight` framed pills |
| `a039060`, `1961d3c` | `src/spawn.rs` xóa signal mask kế thừa trước `exec`; chip bật/tắt `caffeine` (`zwp_idle_inhibitor_v1`) và `sunset` (`wlsunset`, chuột phải bật forced night) |
| `660a9b6`, `01f9757` | Control Centre (`cc`, `296x425` / `373` không có MPRIS) sau ô pin: session + `PWR` 2 bước, tile `WIFI`/`BT`/`CAF`/`SUN`/`DND`, slider 20 nấc, power profile, card pin, MPRIS, `MNT`; resolver `manager_argv`/`monitor_argv` kiểm tra cả cặp `<terminal> -e <tui>` trên `PATH` |
| `8049188`, `31f7f32` | `build_positioner` thống nhất một quy tắc: mọi panel (gồm `wx` và `cc`) căn giữa theo trigger và cách bar `POPUP_GAP = 8 px`; chuột phải `clock` dọc đổi `HH/MM` ↔ `dd/mm/yy` |
| `68d14cc` | Control socket IPC (`$XDG_RUNTIME_DIR/lintel-$WAYLAND_DISPLAY.sock` hoặc `LINTEL_SOCKET`) & CLI `lintel <command>` (`ping`, `version`, `reload`, `clock-date`, `popup`, `caffeine`, `sunset`, `quit`) |
| `30be455`, `1dbb27b`, `c602feb` | Bổ sung logo launcher `8x8` (`chip`, `ship`), `9x9` (`kai` — 回 mặc định, `kanji` — 開), `11x11` (`rocket`) trong khung chip |

### Giai đoạn 4 — Vá lỗi & tối ưu hóa (`d2087c2` → `7e5b3eb`)

| Commit | Nội dung chính |
| --- | --- |
| `d2087c2` | `cc`: chạy đồng thời 5 CLI probes bằng `std::thread::scope` trong worker `lintel-cc`; `sink_label()` zero-alloc; thêm `CcReader::read_into(&mut CcBatt) -> bool` tránh clone tên pin mỗi giây |
| `9b3551f` | Thêm `UeventWatch` / `UeventFlags` (`NETLINK_KOBJECT_UEVENT`, non-blocking, drain `[u8; 4096]`); chuẩn hóa toàn bộ `brightnessctl`/`pactl`/`wpctl`/`curl` qua `spawn::command`/`spawn::detached`; `pick_applet_icon()` zero-alloc ASCII case-insensitive; `SKind::Popup` dùng `Xrgb8888` + `opaque_region` khi `theme.panel` & `theme.bg` đều đặc |
| `d693e86` | Mở reader & hot-reload cho `"eq"`; `App::shutdown()` (`Drop`) gửi `SIGTERM` cho `sunset_child` (wait tối đa 100 ms); đồng bộ live `"cc"` cho `caffeine`/`sunset`/`backlight` và ẩn OSD backlight khi `cc` mở; `weather.refresh_mins = 0` tắt timer định kỳ/backoff; `ipc_popup` chọn output đang focus & `repair_idle_inhibitor()` re-bind `caffeine` khi mất output; `cc` uptime chỉ redraw theo phút (`uptime / 60`), debounce 250 ms sau action, probe định kỳ 5 s (thay cho 3 s) |
| `7e5b3eb` | Gắn `UeventWatch` vào `calloop` (`power_supply` → `bat` + `cc` local; `backlight` → poll ngay; hạ `bat_poll` về 30 s khi có netlink / 2 s fallback; bỏ timer 500 ms `bl_token` khi có netlink, giữ 80 ms refresh); đổi `poll_cc_local` sang `reader.read_into(&mut self.st.cc.bat)` |

### Giai đoạn 5 — Refactor tách module (`942e075` → `ebd7c00`) — Đã hoàn thành

| Commit | Nội dung chính |
| --- | --- |
| `942e075` | Tách `src/app.rs` → `src/app/{mod,toggles,timers,popups,control_center,ipc,wayland}.rs` (giữ nguyên hành vi) |
| `ebd7c00` | Tách `src/control_center.rs` → `src/control_center/{mod,telemetry,probe,draw}.rs` (giữ nguyên hành vi) |

### Giai đoạn 6 — Focus/Pomodoro Timer, mở rộng CLI/IPC & hoàn thiện (`9ce9eee` → `c088c39`)

| Commit | Nội dung chính |
| --- | --- |
| `9ce9eee`, `ef74912` | Module Focus/Pomodoro `timer` (`ICON_POMO_TIMER_OFF`/`ON`, chip `22x22` khi idle / pill `MM:SS` khi chạy, timer 1 s chỉ bật khi `Running` — 0 wakeup khi idle, preset `[5, 10, 15, 25, 45, 50]`, tùy chọn `makoctl` DND + `notify-send`) |
| `2c7657e`, `98a3526`, `7766b39` | Mở rộng CLI/IPC: `vol`, `bl`, `bar show\|hide\|toggle`, `status` JSON, `tray`, `weather refresh`, `sunset-night`, `timer`, nhận `toggle` cho các lệnh boolean, fallback `show_osd` khi bar đang ẩn |
| `eac3b80`, `8eba9d8` | Giữ config đang chạy nếu JSON reload lỗi (`Settings::try_load`/`from_json_str`); đổi sang enum `PopupKind`, mở rộng `dirty_mask: u32` (`DIRTY_ALL = u32::MAX`), `#[derive(Default)]` cho `State` |
| `c088c39` | Thêm thông báo desktop đồng bộ (`notify-send -a lintel -t 2000 -h string:x-canonical-private-synchronous:<tag>`) khi bật/tắt `caffeine`/`sunset` hoặc đổi chế độ forced night của `sunset` (im lặng khi `App::shutdown()`) |

### Giai đoạn 7 — Tray watcher thường trực & dbusmenu (`2242b47` → `8eef441`)

| Commit | Nội dung chính |
| --- | --- |
| `2242b47` | Watcher SNI eager mặc định (`start_tray_watcher()` sau `Signals::new`): chỉ theo dõi danh sách đăng ký khi drawer đóng, không `Properties.GetAll`/decode pixmap/`WorkerMsg`; `tray_lazy: true` khôi phục vòng đời open/close cũ. Fetch mọi applet đồng thời (`std::thread::scope`, `METHOD_TIMEOUT = 500 ms`), stream `WorkerMsg::TrayItem` rồi chốt bằng `WorkerMsg::Tray`; một `Properties.GetAll` mỗi item (`org.kde` rồi `org.ayatana`) với fallback `Get` từng property và lọc `should_include_sni` trước khi downscale. `NewIcon`/`NewStatus`/`NewTitle` → `TrayCmd::RefreshOne` cho đúng slot (coalesce bằng `try_recv`). Chuột phải mở panel `com.canonical.dbusmenu` (`GetLayout`, submenu drill-down, checkmark, separator, bỏ mnemonic), trái `Activate`, giữa `SecondaryActivate`, bánh xe `Scroll`; giữ press-serial của chuột phải để `xdg_popup::grab` không bị từ chối. Giải mã `IconPixmap` theo thứ tự byte native (ARGB32), applet art `2×` (`APPLET_SZ = 16`, `9×9` → `18×18`), popup applet qua `aligned_anchor` giữ `POPUP_GAP = 8 px` |
| `8eef441` | Đồng bộ [AGENTS.md](../AGENTS.md), [README.md](../README.md), [docs/BAR-SPEC.md](BAR-SPEC.md), [config.example.json](../config.example.json): watcher eager + `tray_lazy`, `TrayMenu`/`TrayMenuEntry`, invariant `APPLET_SZ = 16`/`2×`, vòng lặp `calloop` và bảng nguồn `Tray` |

### Giai đoạn 8 — Tách file lớn (`4197ee7` → `f3ef04b`)

| Commit | Nội dung chính |
| --- | --- |
| `4197ee7` | `src/data/tray.rs` (~1.700 dòng) → `src/data/tray/{mod,watcher,dbusmenu}.rs`: `mod.rs` giữ `TrayController`/`TrayFilter` và lớp fetch + parse property, `watcher.rs` giữ registry/refresh dispatch, `dbusmenu.rs` giữ `GetLayout` + dựng `TrayMenuEntry`. Public path không đổi (`resolve_registered_item` re-export), 12 test giữ nguyên. |
| `f3ef04b` | `src/popup.rs` (~1.500 dòng) → `src/popup/{mod,cal,sys,sound,wx,tray_menu}.rs`: `mod.rs` giữ `popup_size`/`draw_popup` dispatch cùng `build_positioner`/`aligned_anchor`/`fit_label`, mỗi panel một file. Public path không đổi, 12 test giữ nguyên. |

Kiểm chứng sau khi merge: `cargo test` **186** / `--no-default-features` **160**, clippy `-D warnings` cả hai feature set, `cargo build --release`; `--shot` bar + `cal/sys/sound/wx/cc` cho ra PNG **byte-identical** so với trước khi tách; bar live `Pss 4912 kB` / `Threads 7`, `SIGTERM` exit 0.

### Giai đoạn 9 — Media pill MPRIS (`media`, `mpris`) — chưa commit

| Hạng mục | Nội dung |
| --- | --- |
| Feature | `mpris = ["dep:zbus"]`, nằm trong `default` cùng `pulse`/`ttf`/`tray`; `zbus` dùng chung với `tray` |
| Worker | `src/data/mpris.rs`: session thread + hai watch thread, mỗi thread một match rule (`NameOwnerChanged`, `PropertiesChanged` tại `/org/mpris/MediaPlayer2`); registry map well-known name ↔ unique owner, chọn player theo `Playing` mới nhất rồi `Paused` có nội dung; lệnh `PlayPause`/`Next`/`Previous`/`CyclePlayer`/`UpdateIgnore`/`Close` |
| Module | `src/modules/media.rs`: pill `22px` (glyph 16px + `Artist - Title`, cắt theo `char` với `..`, `StackStr<128>`), chip `22x22` cho bar dọc, `measure = 0` khi không có player; zone `Act::MediaPlayPause` |
| Panel | `PopupKind::Media` (`src/popup/media.rs`, 240x96): header trạng thái + `‹ player ›` (zone cycle khi >1 player), title/artist truncate, 3 nút prev/play-pause/next; mở bằng chuột phải trên pill (hoặc `lintel popup media`, neo vào zone pill), refresh khi state đổi |
| Tương tác | trái = play/pause; phải = `popup.media` nếu cấu hình, ngược lại cycle khi >1 player, ngược lại `cc` (anchor qua `aligned_anchor`, lưu press-serial); wheel = prev/next với cooldown 250ms |
| IPC | `lintel media [play-pause|next|prev|cycle]` (bare = status), field `media` trong `status` JSON |
| Config | `media.max_chars` (clamp 8..=80), `media.show_artist`, `media.ignore` (substring không phân biệt hoa thường trên bus name/identity) |

Kiểm chứng: `cargo test` **208** (default), **162** (`--no-default-features`), **183** (`--features mpris`), **186** (`--features tray`); `cargo clippy --all-targets -D warnings` sạch ở cả 4 bộ; `cargo build --release`. Live (config tạm, `LINTEL_SOCKET=/tmp/mpris-test.sock`): reload khi có player Chromium đang phát → `lintel media` trả `media playing: Saturday Night Live - Variety's Actors on Actors - SNL`, `status.media` có `bus/identity/status/title/artist/players`; thêm `ignore` → `media none` và pill biến mất; `Pss 4803 kB` / `Threads 8` khi chỉ có `media` + clock + vol; `quit` sạch (log `bye`, không process sót). `--shot` bar ngang/dọc render pill đúng; `--shot --popup media` render panel 240x96. Live với fake player: panel neo dưới pill, đổi `PLAYING`→`PAUSED` theo `PropertiesChanged`, `NO PLAYER` sau khi player thoát (ảnh chụp từng trạng thái).

---

## 3. Trạng thái kiểm thử & số liệu thực tế (tại `f3ef04b`)

### Đã kiểm chứng tự động & live trên `niri`

- **Format**: `cargo fmt --check` sạch (exit `0`).
- **Unit tests**:
  - Default (`pulse`, `ttf`, `tray`): **186 passed / 0 failed**.
  - `--no-default-features`: **160 passed / 0 failed**.
- **Clippy (`--all-targets -D warnings`)**: **0 warnings** cho cả default lẫn `--no-default-features`.
- **Release build**: `cargo build --release` thành công; binary đã strip kích thước **`~3.5 MB`** (`3,510,776` bytes, kèm `tray`, trong ngưỡng `<= 4.5 MB`).
- **Render offline (`T9`)**: `HOME=/tmp/lintel-empty-home ./target/release/lintel --shot ...` đã kiểm tra trực quan cả bar (`1280`, scale 1) và `--popup cc` — căn chỉnh đúng lưới pixel Yami, không tràn/cắt.
- **Chạy live trên `niri` (`T1` một phần, `T8`, `T11`, `T13`, `T14`, `T15`, `T16`)** với socket cách ly (`98a3526` full IPC suite + `c088c39` toggle notifications):
  - `niri msg layers`: `Namespace: "lintel"`, `Keyboard interactivity: none`.
  - IPC: `ping` → `pong`, `status` JSON, `popup cc` → `cc opened`, `popup close` → `popup closed`, `vol`/`bl`/`bar`/`tray`/`weather refresh`/`sunset-night`/`timer`/`toggle`.
  - Bộ nhớ & threads (clean `HOME`, tray eager mặc định):
    - Idle: **`Pss: ~4.9 MB` (trong ngưỡng `<= 8 MB`)** / **`Threads: 7`** — watcher SNI thường trực giữ `lintel-tray-ctl` + `lintel-tray-watch` (và các thread nội bộ `zbus`) sống khi drawer đóng.
    - Với `"tray_lazy": true`: session D-Bus teardown khi đóng drawer, idle trở lại **`Threads: 2`** (`lintel`, `lintel-vol`), đổi lại phải chờ applet đăng ký lại khi mở.
    - Mốc trước đợt tray (tray lazy): khởi động `Pss: 3614 kB` / `Threads: 3` (`lintel`, `lintel-vol`, `lintel-weather` tạm thời); mở `cc` `Pss: 4180 kB` / `Threads: 5`; idle `Pss: 3638–4012 kB` (~3.6–3.9 MB) / `Threads: 2`.
  - `kill -TERM`: **`EXIT=0`**, stderr `0` bytes, không sót tiến trình zombie.
- **Kiểm tra tuân thủ invariant (`git diff 01f9757..7e5b3eb`)**: điểm gọi `Command::new` duy nhất còn lại trong `src/` là `src/spawn.rs:12`; không có `sh -c`; `Signals` được tạo trước worker threads.

### Giai đoạn 10 — OSD hai kiểu (`inline_fill` / `micro_blade`, chưa commit)

- `osd_style` mới trong `Settings`, mặc định `micro_blade`; `osd_timeout_ms` mặc định đổi `1200 → 1500`.
- `src/osd.rs` viết lại, vẽ ở **1.5x** (`sc(v) = v*3/2`): `inline_fill` 276x42 (anchor `BOTTOM`,
  margin 33) với track `accent` và mực `bg` đảo tại `split_x`; `micro_blade` 39x252 (anchor
  `RIGHT`, margin 18) với rãnh `(6,6,27,192)`, cột fill đáy-lên và khấc 25/50/75%. Màu lấy từ theme
  token; icon dùng lại tier của bar và vẽ ở scale 3.
- `Surf::create_osd` nhận `OsdStyle` để đặt anchor/margin/size; reload đổi `osd_style` đóng OSD cũ.
- Kiểm chứng: `cargo test` **212** (default), **165** (`--no-default-features`), **186** (`--features
  mpris`), **189** (`--features tray`); clippy `-D warnings` sạch 4 bộ; `cargo build --release` OK.
- Live (isolated `LINTEL_SOCKET`, chụp `grim`): blade ở cạnh phải đúng 40%/55%, notch sáng khi vượt
  ngưỡng; pill đáy giữa đúng 70%/mute (san hô, không fill)/130% (fill đầy, icon `warn`); tự ẩn sau
  1.5 s; đổi style qua inotify-reload đóng OSD cũ rồi mở đúng kiểu mới; bar thật của bạn chạy mặc
  định `micro_blade`, `Pss 4882 kB` / `Threads 7`, log rỗng.

### Các hạng mục còn cần kiểm thử thủ công / E2E live

| Test | Trạng thái | Ghi chú |
| --- | --- | --- |
| `T1` (`Hyprland` & hotplug vật lý) | Chưa test live | Mới kiểm chứng live trên `niri`; logic `Hyprland`, hotplug và `repair_idle_inhibitor` đã qua unit test/review |
| `T2` (Click đa màn hình thực tế) | Chưa test live | Đã kiểm chứng phân tách `Zones` theo `Surf` trong unit test và `ipc_popup` chọn output đang focus |
| `T3` (`pidstat -u 60 1` idle CPU) | Chưa đo trực tiếp | Chưa chạy đo liên tục 60 s (cần kiểm chứng cả cấu hình mặc định lẫn tắt các module timer) |
| `T4` (Hot-reload `inotify` live bằng nvim atomic save) | Chưa test live | Đã có unit test `inotify_detects_atomic_rename_saves` |
| `T5`, `T6`, `T10` (Tương tác popup `cal`/`sys`/`sound`, đóng băng worker, OSD từ phím cứng) | Chưa test live đầy đủ | Đã test live mở/đóng `cc` qua IPC và unit test render/hit-zone; cần soak thêm thao tác chuột thực & OSD phần cứng |
| `T7` (`scale=2` & bar dọc live trên compositor) | Chưa test live | Đã kiểm chứng qua `--shot` và unit test `two_pass_horizontal_and_vertical_draw` |
| `T12` / `T15` (Weather mất mạng thực tế & `wlsunset`/idle soak) | Chưa test live đầy đủ | Đã kiểm chứng unit test parser/`weather_refresh_delay` và code review shutdown; cần thử thực tế khi ngắt mạng và để máy chạm ngưỡng idle |

---

## 4. Trạng thái đồng bộ tài liệu

Cả [docs/BAR-SPEC.md](BAR-SPEC.md), [AGENTS.md](../AGENTS.md), [README.md](../README.md) và [config.example.json](../config.example.json) đã được cập nhật đồng bộ với commit `2242b47` (`8eef441`):
- Cập nhật danh sách file layout (`src/app/`, `src/control_center/`, `src/modules/timer.rs`), dependencies (`default = ["pulse", "ttf", "tray"]`, `ab_glyph` optional, `zbus` features, `wayland-protocols` `unstable`), core types (`PopupKind`, `FocusTimer`/`TimerPhase`, `State::default()`, `dirty_mask: u32`, `WorkerMsg`, `Act`, `Surf`, `Module::measure`).
- Đồng bộ vòng lặp `calloop`: `UeventWatch` netlink + fallback 30s/2s (`bat`) và 500ms (`backlight`), `weather.refresh_mins = 0`, `cc` (1s `read_into` + uptime theo phút, 5s concurrent probe `std::thread::scope`, 250ms debounce, 3s `PWR`), `sunset` reaper & `App::shutdown()`, focus `timer` (1s chỉ khi `Running`), thông báo đồng bộ `notify-send` cho `caffeine`/`sunset`, và Control Socket IPC mở rộng (`status`, `vol`, `bl`, `bar`, `tray`, `weather`, `sunset-night`, `timer`, `toggle`).
- Đồng bộ popup opacity (`Xrgb8888` cho popup nền đặc), quy tắc `build_positioner` thống nhất (`POPUP_GAP = 8 px`, căn giữa cả `wx` và `cc`), giữ config cũ khi reload JSON lỗi, fallback `show_osd` khi bar ẩn, và chuẩn `spawn::command`/`spawn::detached`.
- Đồng bộ JSON schema mẫu với [config.example.json](../config.example.json) (gồm `"timer"`, `"tray_lazy"`) và bổ sung các acceptance test `T13`–`T16`.
- Đợt tray (`2242b47`, tài liệu `8eef441`): watcher SNI eager mặc định và `tray_lazy` opt-out, `APPLET_SZ = 16` với art `2×` (`18×18`), `TrayMenu`/`TrayMenuEntry`, `Act::TrayMenuClick`/`TrayMenuSubmenu`/`TrayMenuBack`, `WorkerMsg::TrayMenu`, press-serial cho `xdg_popup::grab`, giải mã ARGB32 native, và bảng nguồn `Tray` với `Properties.GetAll` song song + `com.canonical.dbusmenu`.
