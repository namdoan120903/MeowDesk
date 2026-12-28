# MeoDesk

100% pure-Rust cross-platform desktop pets using transparent OS windows, `resvg`, `tiny-skia`, and `fontdue`. Zero WebView, zero Node.js, single process.

![Desktop pet](docs/current.png)

## Build and run

### Windows x64
Install the Rust toolchain and a Windows linker:
```powershell
cargo test --locked
.\release.ps1
.\target\release\meodesk.exe
```
`target\release\meodesk.exe` is a single standalone executable with no external runtime or DLL dependencies.

### macOS
Install the Rust toolchain and Xcode Command Line Tools:
```bash
cargo test --locked
cargo build --release --locked
./target/release/meodesk
```
> For global keyboard/mouse reactions outside the pet window, grant **Input Monitoring / Accessibility** permission in *System Settings → Privacy & Security* (without it, MeoDesk gracefully falls back to cursor tracking).

### Ubuntu / Linux
Install GTK3, AppIndicator, and X11 dev libraries, then build:
```bash
sudo apt-get update
sudo apt-get install -y libgtk-3-dev libayatana-appindicator3-dev libx11-dev pkg-config
cargo test --locked
cargo build --release --locked
./target/release/meodesk
```

## Usage

Right-click a cat for Stats, Cats, Gear, and Settings. Drag to move. The tray menu includes click-through, local app usage tracking, sounds, position controls, and exit. App usage tracking is opt-in. The keyboard hook counts activity and maps keys to paws without storing text.

Data directories:
- **Windows:** `%LOCALAPPDATA%\MeoDeskNative`
- **macOS:** `~/Library/Application Support/MeoDesk`
- **Linux:** `$XDG_DATA_HOME/meodesk` (or `~/.local/share/meodesk`)

## Development

- `src/motion.rs` models input, expression timers, and interpolation (`tests/canvas.json` replays 14 channels over 160 steps of 16 ms).
- `src/art.rs` composites SVG layers at the 222 × 124 viewBox. Run `cargo run --example preview` for a still catalog at `target/preview.png`.
- `src/ui_panel.rs` renders the 4-tab Settings Panel (Stats, Cats, Gear, Settings) in pure Rust using `tiny-skia`, `resvg`, and `fontdue`.
