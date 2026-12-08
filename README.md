# Aurum Shell

Pure-Rust desktop shell and Windows 11 WinPE rescue toolkit featuring a Liquid Glass UI, native Finder, native Activity Monitor, and macOS-style Win32 window chrome.

Built to run inside bare-bones **Windows 11 26H2 WinPE** with zero Desktop Window Manager (DWM), zero WebView2, zero WinUI 3/MSIX, and zero .NET runtime dependencies. Everything compiles into a single static **1.62 MB** x64 executable (`golden-shell.exe`) powered by Win32 layered windows, `tiny-skia`, `fontdue`, and `x86-64-v2` SIMD routines.

![Aurum Shell Desktop and Control Center](assets/golden-shell-preview.png)

![Aurum Shell Native Finder](assets/golden-shell-finder-preview.png)

## Highlights

- **Liquid Glass Compositor on CPU**: Analytic signed-distance-field (SDF) bevel refraction, chromatic edge dispersion, pre-mixed 4-byte-aligned half-res backdrop caching, and specular rim lighting running completely without GPU/DWM acceleration.
- **Spring-Physics Dock**: 60 FPS critically-damped spring magnification, 3-hop launch bounce, press squash, smooth auto-hide slide, Finder separation with active dot, and cached 128x128 icons.
- **Native Rust Finder**: Frosted dark sidebar with Favorites and mounted drives, instant directory navigation, Back/Forward/Up history, live search, multi-column sorting, keyboard navigation, new folder creation, 2-click safe delete, and one-click Terminal / Explorer++ launch.
- **Native Rust Activity Monitor**: Single-syscall process enumeration via `NtQuerySystemInformation` (reads working set RAM and CPU usage even for protected system processes), live 60-sample CPU/RAM sparklines, drives overview, search, and process termination.
- **Win32 Mac Window Chrome**: Rounded corners (`CreateRoundRectRgn`) and synchronized dark titlebar overlays with working Close/Minimize/Maximize traffic lights, zero-redraw drag tracking, and a live toggle in the menu bar.
- **Work-Area Enforcement**: Real-time `SetWinEventHook` clamping keeps app windows strictly below the top Menu Bar and above the Dock, and hides legacy WinXShell desktop icons cleanly.
- **WinPE Boot & Dark-Mode Overlay**: Optimized `PhoenixPE.au3` startup script, `WinXShell.lua` hotkeys (`Win+E` for Finder, `Win+S` for Gonavo), and dark-mode presets for Explorer++, Notepad3, SumatraPDF, and System Informer.

## Measured Performance

Measured on `golden-shell.exe` (`x86-64-v2`, LTO, `opt-level = 3`, 1280x800):

| Workload | Result | Notes |
|---|---|---|
| Wallpaper decode + 5-pass blur (1280x800) | 51.79 ms | Row-major running column-sum blur with integer reciprocal |
| 60 magnified Liquid Glass Dock frames | 204.37 ms | 3.41 ms/frame (293.6 FPS max) |
| 60 native Finder frames | 70.05 ms | 1.17 ms/frame (856.5 FPS max), cached shadow/backdrop |
| 60 native Activity Monitor frames | 66.78 ms | 1.11 ms/frame (898.4 FPS max), cached shadow/backdrop |
| 100x full-screen RGBA to BGRA upload swizzle | 20.69 ms | 0.21 ms/frame via SSSE3 `_mm_shuffle_epi8` |
| 10x live process snapshots (220 processes) | 25.20 ms | 2.52 ms/sample via single `NtQuerySystemInformation` syscall |

Run the built-in benchmark yourself:

```powershell
.\golden-shell\target\release\golden-shell.exe --bench bench.txt --wallpaper .\assets\golden-gate-wallpaper.jpg
Get-Content bench.txt
```

## Repository Layout

```text
.
├── golden-shell/          Pure-Rust desktop shell (MIT)
│   ├── .cargo/            Static CRT + x86-64-v2 SIMD build config
│   ├── Cargo.toml
│   └── src/
│       ├── main.rs        Event loop, adaptive timer, WinEvent hooks, CLI
│       ├── glass.rs       Liquid Glass SDF shader, blur, icon cache
│       ├── ui.rs          Menu Bar, Dock layout, Control Center, popovers
│       ├── finder.rs      Native dark file manager
│       ├── monitor.rs     Native dark Activity Monitor
│       ├── chrome.rs      Win32 rounded corners + traffic-light overlays
│       ├── sysinfo.rs     NtQuerySystemInformation sampler, drives, hooks
│       ├── text.rs        Zero-alloc glyph cache + O(N) text truncation
│       ├── win.rs         SSSE3 DIBSection upload & zero-redraw window move
│       └── config.rs      JSON configuration and app resolvers
├── winpe-overlay/         WinPE boot/hotkey scripts & dark-mode app configs
├── assets/                Wallpaper and rendered previews
├── Start-Build.ps1        Mounts Windows 11 ISO and launches PEBakery
├── Test-HyperV.ps1        Creates/boots a Dynamic Memory Hyper-V Gen 2 test VM
└── Preview-GoldenShell.ps1 Safe windowed preview on regular Windows 11
```

## Quick Start

### 1. Build from Source

Requires Rust (MSVC toolchain) on Windows x64:

```powershell
Set-Location .\golden-shell
cargo test --release
cargo build --release
```

### 2. Preview on Windows 11

Launch a safe preview without touching your desktop shell or taskbar:

```powershell
.\Preview-GoldenShell.ps1
```

Press `Esc` or choose `Quit Preview` from the top-left menu to exit.

### 3. Integrate with a PhoenixPE Windows 11 Rescue Build

This repository does **not** redistribute Microsoft Windows binaries, ISOs, or third-party proprietary rescue apps. To build a full bootable WinPE ISO locally:

1. Place your own Windows 11 x64 ISO at `iso\Windows11_26H2_x64_en-us.iso` and extract [PhoenixPE](https://github.com/PhoenixPE/PhoenixPE) into `PhoenixPE\`.
2. Copy `golden-shell.exe` into `Target\Program Files\GoldenShell\` and apply the files from `winpe-overlay\` into your PhoenixPE target tree.
3. Add your preferred portable rescue utilities (for example: 7-Zip-zstd, Explorer++, Notepad3, SumatraPDF, System Informer, Rufus, WinDirStat, CrystalDiskInfo, [Gonavo](https://github.com/qivarnq3g/gonavo), and Rust CLI tools `rg`, `fd`, `dua`, `dust`, `gping`).
4. Run `.\Start-Build.ps1` to build and `.\Test-HyperV.ps1` to boot-test in Hyper-V.

## License

- `golden-shell/` and project scripts: **MIT License** (see [LICENSE](LICENSE)).
- Loader integration scripts under `winpe-overlay/Windows/System32/PhoenixPE*.au3` retain their original **MIT License** headers from the PhoenixPE project.
