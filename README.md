# LarpCity Launcher

Lightweight, native **Rust + Windows WebView2** desktop launcher for **[LarpCity (`larpcity/larp`)](https://github.com/larpcity/larp)** (~4 MB single standalone `.exe`, ~38 MB RAM, zero Electron bloat).

## Features
- **Automatic NVIDIA, AMD & Intel Arc GPU Detection:** Detects your discrete GPU and true 64-bit VRAM automatically, picking the matching **Windows NVIDIA**, **Windows AMD**, or **Windows Intel Arc** build track from `larpcity/larp` (with manual `Auto / NVIDIA / AMD / Intel Arc` switching in Updates & Settings).
- **1-Click Install & Auto-Updater:** Downloads official `FULL` or `UPDATE` packages directly from `git.larpcity.xyz/larpcity/larp` (with automatic GitHub mirror fallback) and automatic **SHA-256 verification** while preserving your saves, settings, and shader cache.
- **Release Channels & Combined Pending Changelogs:** Switch between **Stable** and **Experimental** (RCs / pre-releases), and view either the latest release notes or a combined changelog across all pending updates.
- **Built-In Launcher Self-Updater:** Automatically checks for new `LarpCityLauncher` releases on GitHub and updates + restarts itself in 1 click with SHA-256 verification.
- **Saved Config Profiles & Split Play Button:** Save snapshots of your Launch Options + Graphics (`settings.ini`) settings (e.g. a `Main` profile vs. test configs), import/export as JSON, and launch directly with any profile from the Play button dropdown.
- **Pre-Launch Config & Live-Synced Graphics Editor:** Toggles & dropdowns for `options.ini`, console profile, expanded FPS caps, stream budget presets, and `LARP_*` flags, plus a direct `settings.ini` editor that auto-syncs in-game `F10` changes back into the launcher.
- **1-Click Component & DLL Installers:** Automatically fetch & install official **NVIDIA DLSS**, **AMD FSR**, **NVIDIA Streamline SDK** (production `bin/x64` DLLs), **MFG Unlocker**, **OptiScaler** (auto-configured `dxgi.dll` + `OptiScaler.ini` for RTX 20/30 2x–6x XeFG, plus 1-click remove), and apply the **NVIDIA Shader Heap** (`nv-profile`).
- **Build from Source / PR (Optional):** Developer section in Settings checks prerequisites (`git`, `cargo`, MSVC, Windows SDK `dxc`) with direct download links, clones `larpcity/larp` (`main`, any branch/tag, or any GitHub PR `#number`), compiles `larp.exe` + shaders, and bootstraps missing runtime DLLs automatically.
- **Live Activity Log:** Real-time `larp.exe` stdout/stderr streaming and `logs\play.log` filtering.

## Requirements
- Windows 10 / 11 (x64) with Microsoft Edge WebView2 Runtime (built into Windows 11).
- [Visual C++ 2015–2022 x64 Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe) (required by `larp.exe`).
- **This launcher contains no game files, copyrighted assets, or proprietary DLLs.**
- *Only if using "Build from Source":* `git`, Rust (`stable`), Visual Studio 2022 C++ Build Tools, and Windows 10/11 SDK (`dxc.exe`).

## Portable Mode
`LarpCityLauncher.exe` is a single standalone executable (no installer or external asset folders needed).
- By default, settings live in `%APPDATA%\LarpCityLauncher\config.json` and the WebView2 cache in `%LOCALAPPDATA%\LarpCityLauncher\WebView2`.
- **Fully Portable Mode:** Create an empty `portable.txt` file next to `LarpCityLauncher.exe` to store `config.json` and `WebView2\` directly in the same folder.

## Building the Launcher
```powershell
cargo build --release
# Output: target\release\LarpCityLauncher.exe
```

## Disclaimer & License
LarpCity Launcher is an independent, open-source community frontend licensed under the [MIT License](LICENSE). It contains no game files, proprietary assets, or third-party binaries. Users must supply their own legally obtained files.
