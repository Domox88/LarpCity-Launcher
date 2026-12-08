# LarpCity Launcher (Public Edition)

Lightweight, native **Rust + Windows WebView2** desktop launcher for **[LarpCity (`larpcity/larp`)](https://github.com/larpcity/larp)** (~3.7 MB single `.exe`, ~38 MB RAM, zero Electron bloat).

## Features
- **1-Click Install & Auto-Updater:** Downloads official Windows NVIDIA `FULL` or `UPDATE` packages directly from `larpcity/larp` GitHub Releases with automatic **SHA-256 verification**.
- **Release Channels:** Switch between **Stable** (official releases) and **Experimental** (includes release candidates & pre-releases).
- **Combined Pending Changelogs:** View the latest release notes or a combined timeline of all pending updates when multiple versions behind.
- **Build from Source / PR (Optional):** Clone `larpcity/larp` (`main`, any branch/tag, or any GitHub PR `#number`), compile `larp.exe` + replacement shaders via `cargo build --release -p larp`, and automatically bootstrap required runtime DLLs (`D3D12`, `dlss`, `fsr`) if missing.
- **Smart First-Run Auto-Defaults:** Detects GPU & VRAM on first launch and picks safe stream budget and console profile defaults automatically.
- **Pre-Launch Config & Graphics Editor:** Dropdown menus for all major `LARP_*` startup flags, console profile, frame-rate cap, stream budget presets, plus direct `settings.ini` editor with quick presets and 1-click `[untested]` reset.
- **1-Click Component & DLL Installers:** Automatically fetch & install official **NVIDIA DLSS**, **AMD FSR**, **NVIDIA Streamline SDK**, **MFG Unlocker** (RTX 30 DLSS-FG), and apply the **NVIDIA Shader Heap** (`nv-profile`).
- **Live Activity Log:** Real-time `larp.exe` stdout/stderr streaming and `logs\play.log` filtering.

## Requirements
- Windows 10 / 11 (x64) with Microsoft Edge WebView2 Runtime (built into Windows 11).
- [Visual C++ 2015–2022 x64 Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe) (required by `larp.exe`).
- Your own legally supplied game dump (`game_scarlett_master.exe`). **This launcher contains no game files, copyrighted assets, or proprietary DLLs.**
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
