<div align="center">

# 🐾 MeowDesk

### A tiny cat that keeps you company while you work.

It types when you type, follows your mouse, and naps when you step away.<br/>
Nine cats, and most have a funny habit of their own.

<img src="docs/demo.gif" alt="Three desk cats typing along, following the mouse, enjoying head pats, and napping" width="720" />

<a href="https://github.com/namdoan120903/MeowDesk/releases/latest/download/MeowDesk-Windows-x64-Setup.exe"><img src="https://img.shields.io/badge/Download-Windows-ffabc4?style=for-the-badge&labelColor=2b2638" alt="Download for Windows" height="34" /></a>
<a href="https://github.com/namdoan120903/MeowDesk/releases/latest/download/MeowDesk-macOS.dmg"><img src="https://img.shields.io/badge/Download-macOS-c5b5ff?style=for-the-badge&labelColor=2b2638&logo=apple&logoColor=white" alt="Download for macOS" height="34" /></a>
<a href="https://github.com/namdoan120903/MeowDesk/releases/latest/download/MeowDesk-Linux-x64.deb"><img src="https://img.shields.io/badge/Download-Linux-88dacb?style=for-the-badge&labelColor=2b2638&logo=linux&logoColor=white" alt="Download for Linux" height="34" /></a>

Free and open source · No account · No ads · Works offline

</div>

## 🐾 Every cat is somebody

<p align="center">
  <img src="docs/quirks.gif" alt="Mochi tilts its head, Ginger sleeps with its tongue out, Shadow plays cool when petted, Calico stalks the cursor, Oreo pokes the mouse, Brioche dozes off while typing, Pudding melts when petted, Latte types along with you, and Butler loves head pats" width="600" />
</p>

Calico hunts your cursor, Brioche falls asleep in the middle of typing, and Shadow pretends not to enjoy being petted, but the tail gives it away.

<table>
<tr>
<td width="50%" align="center" valign="top">
<img src="docs/cats.png" alt="Mochi, Ginger, Shadow, Calico, Oreo, Brioche, Pudding, Latte and Butler, all dressed up" width="390" /><br/>
<b>🎀 Dress them up</b><br/>
9 cats, 38 accessories, and 4 desk themes.<br/>Keep up to 4 cats on your desk.
</td>
<td width="50%" align="center" valign="top">
<img src="docs/panel.png" alt="The stats page with working time, keys, clicks, pets, naps and treats" width="286" /><br/>
<b>🌙 See how your day went</b><br/>
Your cats level up as you work.<br/>Save a picture of your week to share.
</td>
</tr>
<tr>
<td align="center" valign="top">
<img src="docs/gamepad.gif" alt="A cat puts its keyboard away and plays with a white gamepad" width="390" /><br/>
<b>🎮 They play when you play</b><br/>
Pick up an Xbox controller, and your cat gets one too.<br/><i>Windows only for now.</i>
</td>
<td valign="top">
<b>🎧 Real mechanical keys, real meows</b><br/><br/>
<b>Thock</b> · deep and full<br/>
<b>Creamy</b> · round and smooth<br/>
<b>Poppy</b> · lubed Gateron Yellow<br/>
<b>Clacky</b> · Gateron Baby Kangaroo<br/>
<b>Clicky</b> · Cherry MX Blue<br/><br/>
All recorded on real keyboards. And each of the 9 cats has its own voice, from a real cat. Pet or feed one to hear it.
</td>
</tr>
</table>

## 💗 Good company, not another distraction

- **It only reacts.** No chat bubbles, no daily quests, and no hungry cat waiting for you.
- **It gets out of the way.** It hides on the screen where a game or video is full-screen. Hold **Ctrl** over a cat to see and click what is behind it.
- **It is quiet.** Typing sounds stay off until you choose one.
- **It looks after you.** After 45 minutes of work, a small note suggests a stretch and some water. You can turn it off.
- **It is light.** The download is under 5 MB, and it uses close to 0% CPU when idle.

## 🔒 Your typing stays private

- **It never records what you type.** A key press moves a paw and adds one to a counter. That's all.
- **It never shows which key you pressed**, so it gives nothing away on calls or streams.
- **Nothing leaves your computer.** There is no network code at all. **Check for updates** only opens the download page in your browser. [Read the source](src).
- **App activity is off** unless you turn it on.

## ⚙️ Under the hood

For the curious: **100% Rust. No Electron, no WebView, no game engine.**

| Part | How it works |
|---|---|
| **Drawing** | SVG art, rendered with [resvg](https://github.com/linebender/resvg) into see-through windows |
| **Windows** | Win32 directly, with raw input for the keyboard and mouse, and XInput for controllers |
| **macOS and Linux** | [tao](https://github.com/tauri-apps/tao) windows, with native input code for each system |
| **Size** | One program, with all the art, fonts, and sounds inside |

Want to look around or change something? [Build it yourself](#build) with one command.

## 📦 Download

| Your computer | | How to install |
|---|---|---|
| **Windows** | [**Download**](https://github.com/namdoan120903/MeowDesk/releases/latest/download/MeowDesk-Windows-x64-Setup.exe) | Double-click it. Your cats appear by themselves. |
| **macOS** | [**Download**](https://github.com/namdoan120903/MeowDesk/releases/latest/download/MeowDesk-macOS.dmg) | Open it and drag MeowDesk to **Applications**. |
| **Ubuntu, Mint, Debian** | [**Download**](https://github.com/namdoan120903/MeowDesk/releases/latest/download/MeowDesk-Linux-x64.deb) | Double-click it and choose **Install**. |

**Seeing a warning?** MeowDesk is not code-signed, so your system may ask first. On Windows, choose **More info → Run anyway**. For macOS and Linux, open the help below.

**Then:** right-click a cat for settings, and drag it wherever you like.

> The macOS version has had little testing on real Macs so far. If something looks wrong, please [tell us](https://github.com/namdoan120903/MeowDesk/issues).

<details>
<summary><b>🍎 macOS: open it the first time, and let the cats see your typing</b></summary>

<br/>

1. If macOS blocks the app, close the message, go to **System Settings → Privacy & Security**, and choose **Open Anyway** next to MeowDesk.
2. In **Privacy & Security → Input Monitoring**, allow MeowDesk.
3. If the cats still do not react, quit MeowDesk from the menu bar and open it again.

After an update, you may have to remove MeowDesk from that list and allow it again.

</details>

<details>
<summary><b>🐧 Linux: the cats don't react to my typing</b></summary>

<br/>

You need Ubuntu 22.04, Mint 21, Debian 12, or newer. On X11, which Linux Mint uses unless you choose otherwise, there is nothing to set up.

On Wayland, the default on Ubuntu, an app cannot notice typing in most other apps. Choose one:

- Pick an X11 session, such as **Ubuntu on Xorg**, on the login screen, if your version still has it.
- Or run `sudo usermod -aG input $USER`, then restart the computer. This lets **every** program that you run read your keyboard, not only MeowDesk, so only do it if you are fine with that. To undo it, run `sudo gpasswd -d $USER input` and restart. On desktops that report a locked screen, such as GNOME and KDE, MeowDesk stops listening about a second after you lock it.

If you turned on click-through and see no tray icon to turn it off, start MeowDesk once more.

</details>

<details>
<summary><b>🔄 Updating, and running without installing</b></summary>

<br/>

To see if there is a new version, open **Settings** and choose **Check for updates**. It opens the download page in your browser. Then install the new file over the old one. On Linux and macOS, open MeowDesk again after that.

The [release page](https://github.com/namdoan120903/MeowDesk/releases/latest) also has `MeowDesk-Windows-x64.exe`, which runs as it is, `MeowDesk-Linux-x64.tar.gz` for other Linux systems with GTK 3, and `SHA256SUMS.txt` to check your download.

</details>

<details>
<summary><b>📁 What it saves, and where</b></summary>

<br/>

Settings and daily counts are plain JSON files that you can read or delete. If you turn on app activity, the names of the apps you use and for how long are saved there too. Checking for full-screen apps only reads the size, state, and type of windows, never their names or titles.

| | Folder |
|---|---|
| Windows | `%LOCALAPPDATA%\MeoDeskNative` |
| macOS | `~/Library/Application Support/MeoDesk` |
| Linux | `~/.local/share/meodesk` |

</details>

<a id="build"></a>

<details open>
<summary><b>🛠️ Build it yourself</b></summary>

<br/>

You need [Rust](https://rustup.rs) 1.92 or newer.

```bash
# Ubuntu only, once
sudo apt install -y libgtk-3-dev libx11-dev libxi-dev pkg-config

cargo run --release --locked
```

</details>

---

<div align="center">

If a cat made you smile, a ⭐ helps others find it.

<sub>[MIT](LICENSE) · [Fredoka](https://github.com/hafontia/Fredoka-One) font under the [SIL Open Font License](assets/fonts/OFL.txt) · Public domain [cat and keyboard recordings](assets/sounds/CREDITS.md) · Inspired by Bongo Cat</sub>

</div>
