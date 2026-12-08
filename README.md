# Aurum Shell - Windows 11 26H2 WinPE Rescue Environment

A fast, lightweight, bootable **Windows 11 26H2 x64 WinPE** rescue and system-recovery image (839 MB) paired with a custom pure-Rust **Liquid Glass** desktop shell (`golden-shell`), native Finder, native Activity Monitor, and a curated modern dark-mode rescue toolkit.

Ready to boot on **UEFI & Legacy BIOS** via **Ventoy**, **Rufus**, or **Hyper-V** with no Desktop Window Manager (DWM), WebView2, WinUI 3/MSIX, or .NET runtime bloat.

[Download Latest WinPE ISO & Checksums (Releases)](https://github.com/qivarnq3g/aurum-shell/releases/latest)

![Aurum Shell Desktop and Control Center](assets/golden-shell-preview.png)

![Aurum Shell Native Finder](assets/golden-shell-finder-preview.png)

## Downloads

Grab the ready-to-boot ISO or standalone shell binary from [Releases](https://github.com/qivarnq3g/aurum-shell/releases/latest):

| File | Size | Description |
|---|---|---|
| `Win11PE_Rescue_x64.iso` | 839 MB | Bootable Windows 11 26H2 x64 WinPE rescue ISO (UEFI + BIOS, Ventoy/Rufus ready) |
| `golden-shell-x64.exe` | 1.62 MB | Standalone MIT-licensed pure-Rust desktop shell binary |
| `SHA256SUMS.txt` | 178 B | SHA-256 verification checksums for all release files |

## What Is Inside the WinPE Image

### Custom Pure-Rust Desktop Shell (`golden-shell`)
- **Liquid Glass CPU Compositor**: Analytic signed-distance-field (SDF) bevel refraction, chromatic edge dispersion, pre-mixed half-resolution backdrop caching, and specular rim lighting running on CPU with zero GPU/DWM requirement.
- **Spring-Physics Dock & Menu Bar**: 60 FPS critically-damped magnification, launch bounce, auto-hide slide, Finder separation with active indicator, Control Center, and live RAM/volume menus.
- **Native Rust Finder**: Frosted dark sidebar with Favorites and mounted drives, instant navigation, live search, multi-column sorting, keyboard navigation, new folder creation, 2-click safe delete, and one-click Terminal / Explorer++ launch.
- **Native Rust Activity Monitor**: Single-syscall process enumeration via `NtQuerySystemInformation` (reads RAM and CPU usage even for protected system processes), live 60-sample CPU/RAM sparklines, drives view, search, and End Task (`Ctrl+Shift+Esc` / `Ctrl+Alt+Del`).
- **Win32 Mac Window Chrome**: Rounded window corners (`CreateRoundRectRgn`) with synchronized dark titlebar overlays, working Close/Minimize/Maximize traffic lights, and zero-redraw drag tracking.
- **Clean Desktop & Work-Area Guard**: Automatically hides legacy WinXShell desktop icons, keeps windows strictly below the top Menu Bar and above the Dock, and provides instant hotkeys (`Win+E` for Finder, `Win+S` for Gonavo).

### Bundled Rescue & Recovery Toolkit

| Category | Included Tools |
|---|---|
| OS Deployment & Bootable USB | WinNTSetup x64, Rufus 4.16p, DISM++ x64 |
| Partitioning & Boot Repair | DiskGenius, BOOTICE, NT6Repair, DiskPart |
| Disk Health & Space Analysis | CrystalDiskInfo (trimmed, Dark/VI), WinDirStat 2.9.3 x64 |
| File Management & Search | Native Rust Finder, Explorer++ 1.5 (Dark + Fluent icons), [Gonavo](https://github.com/qivarnq3g/gonavo) (Rust NTFS launcher) |
| Archive, Editor & Docs | 7-Zip-zstd 26.05 (Zstd/Brotli/LZ4), Notepad3 7.26 (Dark), SumatraPDF 3.6.1 (Dark) |
| System Diagnostics & Security | Native Activity Monitor, System Informer 4.0 (Dark), Windows Login Unlocker (WLU x64), Registry Editor |
| Networking | PENetwork Manager (LAN / Wi-Fi) |
| Fast Rust CLI Utilities (`System32`) | `rg` (ripgrep), `fd`, `dua`, `dust`, `gping` |

## How to Boot & Use

### Option 1: Bootable USB (Ventoy or Rufus)
1. Download `Win11PE_Rescue_x64.iso` from [Releases](https://github.com/qivarnq3g/aurum-shell/releases/latest) and verify its hash against `SHA256SUMS.txt`.
2. **Ventoy**: Copy `Win11PE_Rescue_x64.iso` directly onto your Ventoy USB drive.
3. **Rufus**: Select `Win11PE_Rescue_x64.iso` in Rufus and write to USB (GPT/UEFI or MBR/BIOS).
4. Boot your PC from USB. Default shortcuts inside WinPE:
   - `Win + E`: Open native Finder
   - `Win + S`: Open Gonavo quick launcher
   - `Ctrl + Shift + Esc` or `Ctrl + Alt + Del`: Open Activity Monitor

### Option 2: Boot-Test in Hyper-V
Place `Win11PE_Rescue_x64.iso` in `out\Win11PE_Rescue_x64.iso` and run:

```powershell
powershell -ExecutionPolicy Bypass -File .\Test-HyperV.ps1
```

The script automatically creates a Generation 2 Hyper-V VM with Dynamic Memory (1.5 GB startup, auto-scales up to 3 GB) and opens the VM console. Run `.\Test-HyperV.ps1 -Clean` afterward to remove the test VM.

### Option 3: Safe Desktop Preview on Regular Windows 11
Preview the Rust shell without modifying your Windows taskbar or desktop icons:

```powershell
.\Preview-GoldenShell.ps1
```

Press `Esc` or select `Quit Preview` in the top-left menu to close.

## Measured Performance

Measured on `golden-shell.exe` (`x86-64-v2`, LTO, `opt-level = 3`, 1280x800):

| Workload | Measured Time | Notes |
|---|---|---|
| Wallpaper decode + 5-pass blur (1280x800) | 51.79 ms | Row-major running column-sum blur with integer reciprocal |
| 60 magnified Liquid Glass Dock frames | 204.37 ms | 3.41 ms/frame (293.6 FPS max) |
| 60 native Finder frames | 70.05 ms | 1.17 ms/frame (856.5 FPS max), cached window backdrop |
| 60 native Activity Monitor frames | 66.78 ms | 1.11 ms/frame (898.4 FPS max), cached window backdrop |
| 100x full-screen RGBA to BGRA upload swizzle | 20.69 ms | 0.21 ms/frame via SSSE3 `_mm_shuffle_epi8` |
| 10x live process snapshots (220 processes) | 25.20 ms | 2.52 ms/sample via single `NtQuerySystemInformation` syscall |

Run the built-in benchmark locally:

```powershell
.\golden-shell\target\release\golden-shell.exe --bench bench.txt --wallpaper .\assets\golden-gate-wallpaper.jpg
Get-Content bench.txt
```

## Build from Source

### Build `golden-shell` (Rust MSVC x64)

```powershell
Set-Location .\golden-shell
cargo test --release
cargo build --release
```

### Rebuild the Full WinPE ISO Locally
1. Place a Windows 11 26H2 x64 ISO at `iso\Windows11_26H2_x64_en-us.iso` and extract [PhoenixPE](https://github.com/PhoenixPE/PhoenixPE) into `PhoenixPE\`.
2. Copy the built `golden-shell.exe` into `Target\Program Files\GoldenShell\` and apply the boot/config files from `winpe-overlay\` into your PhoenixPE target tree.
3. Run `.\Start-Build.ps1` to mount the Windows ISO and launch PEBakery.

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
├── winpe-overlay/         Optimized WinPE loader scripts & dark-mode presets
├── assets/                Golden Gate wallpaper and rendered previews
├── Start-Build.ps1        Mounts Windows 11 ISO and launches PEBakery
├── Test-HyperV.ps1        Creates and boots a Dynamic Memory Hyper-V test VM
└── Preview-GoldenShell.ps1 Safe windowed preview on regular Windows 11
```

## License

- `golden-shell/` and PowerShell scripts: **MIT License** (see [LICENSE](LICENSE)).
- Loader integration scripts in `winpe-overlay/Windows/System32/PhoenixPE*.au3` retain their original **MIT License** headers from the PhoenixPE project.
- Third-party tools bundled inside the prebuilt `Win11PE_Rescue_x64.iso` release asset remain the property of their respective authors under their own licenses.
