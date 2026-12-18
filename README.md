# GTA VI Native RetainedUI Minimap Speedometer

A lightweight, **100% in-engine RetainedUI** digital speedometer mod for **GTA VI** (`game_scarlett_master.exe` 1.0.2.1), written in pure Rust (`x86_64-pc-windows-gnu`, zero external crate dependencies).

## How It Works

Instead of drawing an external Win32/GDI/DirectWrite overlay window, this mod drives Rockstar's native bottom-left `GPS_DISTANCE`-styled `UIText` widget (`[CMinimap + 0x2D0]` = `TXT_Altimeter` inside `SP_Altimeter_Text`):

- **100% Native GTA VI Typography & Layout**: Uses `$font15` (`robin_pro_regular`), `#F9F9F9` fill, `#111111` 12px SDF stroke, `leftMargin=96`, `bottomMargin=96` (no background box), inheriting `UI_VISIBILITY_SLOT_RADAR` fade-in/out, pause/bigmap hiding, SafeZone scaling, and 4K dynamic Viewbox scaling automatically.
- **Zero-Slot Hook Architecture**:
  1. `.rdata` vtable swap on `CMinimap::vt[+0xC8]` (`0x0619EC68` -> `0x00B83EC0`).
  2. ±2GB near-cave `VirtualAlloc` + 5-byte `E8` patch at `0x00B8404A` (the sole callsite of `CMinimap::UpdateAltimeter` at `0x00B84870`).
- **Seamless Aircraft Handoff**: Hides `PAN_Arrow` (`0x20D9E1F5`) via `0x00B844A0(arrow, 0)` and suppresses attitude bars while in ground/sea vehicles, then restores `PAN_Arrow` and yields `[CMinimap + 0x2D0]` back to Rockstar's native aircraft altimeter whenever entering planes or helicopters (`vtype` in `{1, 5, 6}`).
- **Respects In-Game Measurement Settings**: Reads GTA VI's native Measurement System setting (`0x08FDC7F4` / `SHOULD_USE_METRIC_MEASUREMENTS`) so toggling Metric/Imperial in game settings updates `km/h` <-> `mph` instantaneously.
- **Authentic Visibility Gating**: Automatically hides when on foot, dead, paused, viewing the map/bigmap, HUD/radar disabled, in shop/wardrobe menus, or during screen fades, transitions, and non-gameplay cameras.

## Build

Requires Rust with the `x86_64-pc-windows-gnu` target and MinGW-w64 toolchain:

```bash
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

Output DLL: `target/x86_64-pc-windows-gnu/release/gtavi_minimap_speedometer.dll`

## Installation

Load `gtavi_minimap_speedometer.dll` (or rename to `.asi`) with your preferred GTA VI DLL/ASI loader. Logs lifecycle status (`Bound GTA VI module`, hooks, and `Native TXT_Altimeter bound!`) to `gtavi_speedometer.log` beside the DLL.
