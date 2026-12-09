<div align="center">

# 🏝️ NotchIsland (Rust Dynamic Island for macOS)

**A lightweight (~600 KB), native 120Hz Apple-style Dynamic Island for macOS — written in pure Rust + AppKit.**

[![Rust](https://img.shields.io/badge/Rust-1.85%2B-orange?logo=rust)](https://www.rust-lang.org/)
[![macOS](https://img.shields.io/badge/macOS-12%2B%20(Apple%20Silicon%20%2F%20Intel)-black?logo=apple)](https://www.apple.com/macos/)
[![Binary Size](https://img.shields.io/badge/Binary-~600%20KB-brightgreen)](#)
[![Zero Electron](https://img.shields.io/badge/Native-AppKit%20%2F%20objc2-blue)](#)

<br />

![NotchIsland Hero Preview](assets/hero-preview.jpg)

</div>

---

## ✨ Features

- **Native macOS `NSPanel` & 120Hz ProMotion Spring Physics**
  - Automatically detects MacBook Pro / Air physical notch dimensions (`safeAreaInsets` + `auxiliaryTopLeftArea` / `auxiliaryTopRightArea`) and blends seamlessly with pure OLED black and concave top ears.
  - Fixed transparent canvas architecture with zero window-resize jitter, asymmetric Apple spring animations, and Adaptive FPS (120Hz during transitions, 30fps for live animations, idle near 0% CPU).
  - Strict notch-only hover trigger — never interferes with browser tabs or menu bar icons.
  - Non-activating panel (`NSWindowStyleMask::NonactivatingPanel`) so clicking controls never steals focus from your active app.

- **♫ Now Playing & Media Controls**
  - Supports **Spotify**, **Apple Music**, and **YouTube / YouTube Music / Spotify Web / SoundCloud** across **Google Chrome, Brave, and Safari**.
  - Real track duration, elapsed / remaining timestamps, clickable progress scrubber, live 6-bar waveform visualizer, album artwork, **`-5s` / `+5s`** seek, and **`|◀` / `▶/❚❚` / `▶|`** transport controls.

- **⚡ System Telemetry & Auto Volume HUD**
  - Real-time **Clock & Date**, **Battery level & charging indicator**, **Apple Activity Rings for CPU & RAM** (via native macOS Mach FFI), and an interactive **Apple Control Center Volume Slider**.
  - **Auto Volume HUD**: Automatically pops a sleek compact volume bar next to the notch whenever you press hardware volume keys (read via native CoreAudio FFI).

- **⏱ Pomodoro & Countdown Timer**
  - Circular Apple Orange countdown ring, quick presets (`1m`, `5m`, `15m`, `25m`), live compact countdown next to the notch while running, and audio alert when time's up.

- **📋 Clipboard History + Global Shortcut**
  - Automatically tracks recent copied text snippets with 1-click **Copy** (icon + green checkmark feedback), per-item **Delete (`×`)**, and **Clear All**.
  - System-wide macOS **Global Hotkey (`⌥⌘V` by default)** via Carbon `RegisterEventHotKey` — open/close Clipboard from any app without Accessibility permissions.

- **📞 Incoming Call Alerts (Multi-App)**
  - iPhone Dynamic Island-style incoming & active call banner with brand-colored pulsing avatar rings and **Accept / Decline / Mute / End** controls for **FaceTime, Zalo, WeChat, Telegram, Discord, Messenger, and WhatsApp**.

- **🎨 6 Built-in Apple-Grade Themes & Settings GUI**
  - Click the gear icon (`⚙`) right inside the island to switch live between **Apple OLED**, **Midnight**, **Aurora**, **Sakura**, **Sunset**, and **Monochrome** — each with matching keylight rim, waveform gradient, progress bar, and accent tint (while seamlessly blending to pure `#000000` inside the hardware notch when collapsed).
  - Customize **Compact Mode** (`Slim Wings` / `Hidden` / `Under Notch`), **Notch Width Fit (`−`/`+` pt)**, **Clipboard Shortcut** (`⌥⌘V`, `⌃⌥V`, `⇧⌘V`, `Off`), **Auto Volume HUD**, and **Clipboard Auto-Save** — persisted to `~/.config/rust-dynamic-island/config.ini`.

<div align="center">

![NotchIsland Features Showcase](assets/features-showcase.jpg)

</div>

---

## 🚀 Quick Start

### Prerequisites
- macOS 12+ (Apple Silicon or Intel)
- Rust toolchain (`rustup` / `cargo`) & Xcode Command Line Tools

### Build & Run
```bash
git clone https://github.com/dung-nguyentrung/notch-island-rs.git
cd notch-island-rs
cargo build --release
./target/release/rust-dynamic-island
```

### Build & Install as a macOS `.app` (`/Applications/NotchIsland.app`)
```bash
./scripts/bundle_app.sh --install
open /Applications/NotchIsland.app
```

---

## ⌨️ Controls & Shortcuts

| Action | Trigger |
| --- | --- |
| Expand Dynamic Island | Move cursor inside the black notch area |
| Open / Close Clipboard | `⌥⌘V` (customizable in `⚙` Settings) |
| Pin / Unpin Expanded | Menu bar `◉` → **Pin / Unpin Expanded** |
| Open Settings | Click **`⚙`** inside the island or Menu bar `◉` → **Settings...** |
| Quit | Menu bar `◉` → **Quit Dynamic Island** |

---

## 🔐 Optional macOS Permissions

- **YouTube / Browser Progress & Seek**: In Chrome/Brave, enable *View → Developer → Allow JavaScript from Apple Events* (in Safari: *Develop → Allow JavaScript from Apple Events*) so the island can read exact video timestamps and seek `-5s`/`+5s`.
- **Incoming Call Detection (Zalo, WeChat, Telegram, Discord)**: Grant **Accessibility** access in *System Settings → Privacy & Security → Accessibility* if you want the island to detect other apps' call windows and click Accept/Decline for you.

---

## 🧩 Project Structure

```text
src/
├── main.rs       # NSApplication (Accessory policy) & NSStatusBar menu
├── island.rs     # NSPanel window, notch geometry detection, 120Hz Adaptive FPS loop
├── view.rs       # Custom NSView (CoreGraphics/AppKit Apple HIG renderer & hit-testing)
├── spring.rs     # Damped harmonic oscillator spring physics
├── media.rs      # Spotify, Apple Music & Browser (Chrome/Brave/Safari) Now Playing + controls
├── system.rs     # CoreAudio FFI Volume HUD, Mach FFI CPU/RAM, Battery & Clock
├── theme.rs      # 6 Apple-grade themes (OLED, Midnight, Aurora, Sakura, Sunset, Monochrome)
├── timer.rs      # Pomodoro / countdown timer & completion sound
├── clipboard.rs  # NSPasteboard history manager (copy, delete, clear)
├── call.rs       # Multi-app incoming call watcher (FaceTime, Zalo, WeChat, Telegram, Discord, Messenger)
├── hotkey.rs     # Native Carbon RegisterEventHotKey global shortcut
└── config.rs     # Persistent user settings (~/.config/rust-dynamic-island/config.ini)
```

---

## 📄 License & Disclaimer

Licensed under the [MIT License](LICENSE).

> **Disclaimer:** NotchIsland is an independent open-source project and is not affiliated with, endorsed by, or sponsored by Apple Inc., Spotify, Zalo, WeChat, Telegram, Discord, or Meta. macOS, MacBook, Dynamic Island, and all third-party product names are trademarks of their respective owners.
