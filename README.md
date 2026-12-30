<div align="center">

# 🐾 MeowDesk

**Tiny desk cats that type when you type, chase your mouse, and nap when you're away.**  
100% Rust · No Electron · No WebView · One small file

[![Windows](https://img.shields.io/badge/Windows-x64-ffabc4?style=flat-square&logo=windows)](#-download)
[![macOS](https://img.shields.io/badge/macOS-arm64_%2F_x64-c5b5ff?style=flat-square&logo=apple)](#-download)
[![Linux](https://img.shields.io/badge/Linux-x64-88dacb?style=flat-square&logo=linux)](#-download)
[![License](https://img.shields.io/badge/License-MIT-ffd197?style=flat-square)](LICENSE)

<br/>

<img src="docs/demo.gif" alt="Three desk cats typing along, following the mouse, enjoying head pats, and napping" width="720" />

</div>

---

## ✨ Why MeowDesk?

- **Reacts to everything you do** — taps the paw that matches the side of the keyboard you use, slides its tiny mouse with your cursor, purrs with hearts when you pet its head, and naps with `zZ` when you go AFK.
- **Up to 4 cats at once** — mix & match 9 cats, 38 accessories, and 4 desk themes.
- **Stays out of your way** — steps aside for full-screen games and videos, and turns see-through when you point at a cat and hold **Ctrl**.
- **Treats and stats** — feed them fish, see your keys, clicks, pets, and naps for the day or the last 7 days, together or for each cat in its own little place, and save a picture of your week to share.
- **Gentle sounds** — each cat has its own real meow when you pet or feed it. Five real mechanical keyboard sounds, from a deep thock to a sharp click, are there for typing, off until you choose one.
- **Light** — a ~3 MB app using about 5 MB of its own memory (~15 MB in total with system libraries) and close to 0% CPU when idle. Measured on Windows.

<p align="center">
  <img src="docs/panel.png" alt="MeowDesk settings panel" width="320" />
</p>

---

## 🐱 The 9 Desk Cats

<p align="center">
  <img src="docs/cats.png" alt="All 9 MeowDesk cats" width="840" />
</p>

---

## 📦 Download

Get the latest version from [**Releases**](https://github.com/namdoan120903/MeowDesk/releases/latest):

| OS | File | How to install |
|---|---|---|
| **Windows x64** | `MeowDesk-Windows-x64-Setup.exe` | Double-click it. The cats appear by themselves. |
| **Ubuntu, Linux Mint, Debian** (x64) | `MeowDesk-Linux-x64.deb` | Double-click it and choose **Install**, then open MeowDesk from the menu. |
| **macOS** (Apple Silicon and Intel) | `MeowDesk-macOS.dmg` | Open it, drag MeowDesk to **Applications**, then open it from there. |

To update, install the new file over the old one. On Linux and macOS, open MeowDesk again after that.

Without installing: `MeowDesk-Windows-x64.exe` runs as it is, and `MeowDesk-Linux-x64.tar.gz` has a `meodesk` program for other Linux systems with GTK 3. Linux needs Ubuntu 22.04, Mint 21, Debian 12 or newer.

### First launch

The downloads are not code-signed, so your system may warn you the first time. You can compare the file with `SHA256SUMS.txt` on the release page, or [build it yourself](#%EF%B8%8F-build--run).

**Windows** — if SmartScreen appears, choose **More info → Run anyway**.

**macOS** — if macOS blocks the app, close the message, go to **System Settings → Privacy & Security**, and choose **Open Anyway** next to MeowDesk.

Then allow MeowDesk in **System Settings → Privacy & Security → Input Monitoring** so the cats can react to your typing. If they still do not, quit MeowDesk from the menu bar and open it again. After an update, you may have to remove MeowDesk from that list and allow it again.

**Linux** — there is nothing to set up on X11, which Linux Mint uses unless you choose otherwise.

On a Wayland session (the default on Ubuntu), an app cannot notice typing in most other apps. To let the cats react to all of it, choose one:

- Pick an X11 session, such as **Ubuntu on Xorg**, on the login screen, if your version still has it.
- Or run `sudo usermod -aG input $USER`, then restart the computer. This lets **every** program that you run read your keyboard, not only MeowDesk, so only do it if you are fine with that. To undo it, run `sudo gpasswd -d $USER input` and restart. On desktops that report a locked screen, such as GNOME and KDE, MeowDesk stops listening about a second after you lock it.

If you turned on click-through and see no tray icon to turn it off, start MeowDesk once more.

### Controls

**Right-click** a cat for settings · **Drag** to move it · **Hold Ctrl** over it to see and click what is behind · **Tray icon** to hide the cats, turn on click-through, or quit.

---

## 🔒 Privacy

The cats need to notice key presses, so here is exactly what happens:

- **Your typing is never recorded.** MeowDesk uses each key press to pick a paw, then only adds one to a counter. It does not save which keys you pressed.
- **Nothing leaves your computer.** There is no account, no telemetry, and no network code.
- **Full-screen hiding checks the size, state, and type of the front window.** It never reads app names or window titles.
- **App activity is off by default.** If you turn it on, MeowDesk also saves the names of the apps you use and for how long.

Settings and daily counts are plain JSON files that you can read or delete:

| OS | Folder |
|---|---|
| Windows | `%LOCALAPPDATA%\MeoDeskNative` |
| macOS | `~/Library/Application Support/MeoDesk` |
| Linux | `~/.local/share/meodesk` |

---

## 🛠️ Build & Run

You need [Rust](https://rustup.rs) 1.92 or newer.

```bash
# Windows / macOS
cargo run --release --locked

# Ubuntu (install GTK3 + X11 headers once)
sudo apt install -y libgtk-3-dev libx11-dev libxi-dev pkg-config
cargo run --release --locked
```

---

## 📄 License

[MIT](LICENSE). The bundled [Fredoka](https://github.com/hafontia/Fredoka-One) font uses the [SIL Open Font License](assets/fonts/OFL.txt). The cat and keyboard recordings are public domain ([credits](assets/sounds/CREDITS.md)).

Inspired by Bongo Cat.
