<div align="center">

# 🐾 MeoDesk

**Tiny bongo-cat desktop buddies written in 100% pure Rust.**  
Zero WebView · Zero Electron · **1 Process** · **~3 MB RAM** · **0% Idle CPU**

[![Windows](https://img.shields.io/badge/Windows-1_standalone_.exe-ffabc4?style=flat-square&logo=windows)](#download)
[![macOS](https://img.shields.io/badge/macOS-arm64_%2F_x64-c5b5ff?style=flat-square&logo=apple)](#download)
[![Ubuntu](https://img.shields.io/badge/Ubuntu-x64-88dacb?style=flat-square&logo=ubuntu)](#download)
[![Rust](https://img.shields.io/badge/100%25_Rust-resvg_%2B_tiny--skia-ffd197?style=flat-square&logo=rust)](#build--run)

<br/>

<img src="docs/current.png" alt="MeoDesk on desktop" width="280" />
&nbsp;&nbsp;&nbsp;
<img src="docs/panel.png" alt="MeoDesk pure-Rust settings panel" width="320" />

</div>

---

## ✨ Why MeoDesk?

- **Reacts to everything you do** — taps paws to your real keyboard zones, slides its tiny mouse with your cursor, purrs with hearts when you pet its head, and naps with `zZ` when you go AFK.
- **Up to 4 cats at once** — mix & match 9 cats, 34 accessories, and 4 desk themes.
- **Built-in pure-Rust HUD** — right-click any cat for instant Stats (`keys`, `clicks`, `pets`, `naps` per cat + local opt-in app activity), Cats, Gear, and Settings.
- **Absurdly light** — ~1.9 MB binary, **1 process**, **~3.2 MB RAM** idle, **0.0% idle CPU**, zero telemetry.

---

## 🐱 The 9 Desk Cats

<p align="center">
  <img src="docs/cats.png" alt="All 9 MeoDesk cats" width="840" />
</p>

## 🎩 All 34 Accessories

<p align="center">
  <img src="docs/gear.png" alt="All 34 MeoDesk accessories" width="840" />
</p>

---

## 📦 Download

Grab the latest binary from [**Releases**](https://github.com/namdoan120903/MeowDesk/releases/latest):

| OS | File | Run |
|---|---|---|
| **Windows x64** | `MeoDesk-Windows-x64.exe` | Double-click and go |
| **macOS** | `MeoDesk-macOS-arm64.tar.gz` / `x64` | Extract & run `./meodesk` *(grant Input Monitoring for global keys)* |
| **Ubuntu x64** | `MeoDesk-Ubuntu-x64.tar.gz` | Extract & run `./meodesk` |

Right-click a cat to customize · Drag to move · Tray icon for click-through, sound, and quit.

---

## 🛠️ Build & Run

```bash
# Windows / macOS
cargo run --release --locked

# Ubuntu (install GTK3 + AppIndicator + X11 headers once)
sudo apt install -y libgtk-3-dev libayatana-appindicator3-dev libx11-dev pkg-config
cargo run --release --locked
```

---

## 📄 License

[MIT](LICENSE)
