# Creating Mods for MeowDesk

MeowDesk supports **data-only mods** (JSON, SVG, and WAV) so anyone can add custom cats, hats, glasses, collars, desk props, recolors, and meow voices without compiling code.

## Where mods go

Open **Settings → Mods** inside MeowDesk to open your mods folder directly, or go to:

| OS | Folder |
|---|---|
| Windows | `%LOCALAPPDATA%\MeoDeskNative\mods` |
| macOS | `~/Library/Application Support/MeoDesk/mods` |
| Linux | `~/.local/share/meodesk/mods` |

You can also override this path with the `MEODESK_MODS_DIR` environment variable. After adding or editing a mod, click **Settings → Reload** to hot-reload immediately without restarting MeowDesk. Diagnostic messages and any skipped mod files are recorded in `meodesk.log` inside the data folder.

## Try the example mod

Copy [`examples/mods/sakura_pack`](../examples/mods/sakura_pack) into your `mods/` folder and restart MeowDesk. It adds:

- **Sakura** (`sakura_mochi`): a pastel cherry-blossom cat that inherits eyes, mouth, and animations from Mochi (`bongo_classic`).
- **Sakura** hat (`sakura_blossom`): a swaying cherry blossom.
- **Dango** desk prop (`dango`): a three-color hanami dango skewer.

## Mod pack layout

Each pack is a folder inside `mods/` containing `mod.json`, `cats.json`, and/or `gear.json`:

```text
mods/
└── my_pack/
    ├── mod.json              # Optional metadata (name, author, version, description)
    ├── cats.json             # Optional list of new or overridden cats
    ├── gear.json             # Optional list of new or overridden gear
    ├── my_cat/               # SVG layers for a custom cat
    │   ├── coat.svg
    │   ├── tail.svg
    │   └── ...
    ├── hat/
    │   └── my_hat.svg
    ├── glasses/
    ├── collar/
    ├── prop/
    └── meow/
        └── my_cat.wav        # Optional 16-bit PCM WAV voice clip
```

Packs load in alphabetical folder order. An art-only or sound-only pack still needs a `mod.json` (even `{}`) to be recognized as a pack folder. Providing an SVG with the same path as a built-in asset (for example `hat/sprout.svg` or `bongo_classic/coat.svg`) overrides the built-in art.

## `cats.json` fields

```json
[
  {
    "id": "sakura_mochi",
    "name": "Sakura",
    "personality": "gentle",
    "quirk": "tiltHead",
    "tagline": "Dreamy",
    "deskSkin": "pink",
    "base": "bongo_classic",
    "hatOffsetY": 0,
    "shyBlush": false,
    "rosyBlush": true
  }
]
```

- `id`: Letters, digits, `_`, or `-` (max 48 chars).
- `personality`: `gentle`, `goofy`, `aloof`, `curious`, `playful`, or `lazy`.
- `quirk` *(optional)*: `tiltHead`, `sleepBlep`, `playCool`, `stalk`, `pokeMouse`, `dozeOff`, or `melt`.
- `deskSkin`: `cream`, `pink`, `matcha`, or `dark`.
- `base` *(optional)*: Built-in cat id (e.g. `bongo_classic`, `popcat`, `smudge_table`, `catjam`, `polite_ollie`, `loaf_bread`, `scottish_fold`, `siamese`, `tuxedo`) to inherit any missing SVG layers and meow clip from. This lets you make a new cat by only drawing the layers you want to change (such as `coat.svg`, `tail.svg`, `ear_base_l.svg`, `ear_base_r.svg`, `paw_l.svg`, `paw_r.svg`).
- `hatOffsetY` *(optional, default `0`)*: Vertical offset in art units for hats (e.g. `3` for lower heads like Brioche).
- `shyBlush` *(optional, default `false`)*: Show blush only when happy.
- `rosyBlush` *(optional, default `false`)*: Draw extra blush when happy.

All 20 cat SVG layers: `coat`, `outline`, `tail`, `ear_base_l`, `ear_base_r`, `ear_top_l`, `ear_top_r`, `eyes`, `sleepy_eyes`, `closed`, `grin`, `sparkle`, `blush`, `whiskers`, `smile`, `open`, `yawning`, `tongue`, `paw_l`, `paw_r`.

## `gear.json` fields

```json
[
  {
    "id": "sakura_blossom",
    "name": "Sakura",
    "slot": "hat",
    "motion": "sway"
  }
]
```

- `slot`: `hat`, `glasses`, `collar`, or `prop`.
- `motion` *(hats only, optional)*: `still`, `bounce`, `droop`, or `sway`.

## SVG canvas & limits

- Canvas size: `width="222" height="124" viewBox="-26 -12 222 124"`.
- Outline color used by built-in art: `#201e26`.
- Safety limits: max 256 KB per JSON file, 512 KB per SVG file, 2 MB per WAV file (16-bit PCM, 8–192 kHz, max 10 seconds), 256 SVGs and 64 WAVs per pack, and 64 packs total. Invalid or oversized files are skipped safely without crashing the app.
