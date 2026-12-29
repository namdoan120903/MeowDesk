---
name: meodesk-asset-artist
description: >-
  Studio-grade 2D illustration workflow for creating or upgrading MeoDesk cats,
  hats, glasses, collars, desk skins, and props in the Native Rust + SVG
  architecture (Nano Banana concept reference -> crisp cel-shaded vectors &
  exported SVGs for resvg). Use whenever adding or polishing visual assets in
  MeoDesk.
---

# MeoDesk Artist Asset Pipeline (Native Rust + SVG)

Follow this studio workflow whenever adding or upgrading any MeoDesk asset
(cat, hat, glasses, collar, desk skin, prop, or micro-VFX) so every item looks
hand-illustrated by a professional 2D game artist — zero primitive shapes, zero
"AI slop", and 100% sharp on both the Native Rust `resvg` overlay and the Panel.

---

## 1. Visual Style Bible (Non-Negotiable)

- **Aesthetic:** Cozy Japanese chibi desktop-pet illustration (Bongo Cat Deluxe /
  Neko Atsume feel).
- **Light Direction:** Consistent **top-left key light** across every cat, desk
  object, and accessory.
  - Highlights sit on upper-left curves.
  - Cel shadows wrap along lower-right / underside curves.
- **Line-Weight Hierarchy:**
  - Outer silhouette contour: `OUTLINE` (`#201e26`), `lineWidth` `2.1–2.5` (hats/props/glasses/collars), `2.9–3.2` (paws, keyboard, mouse, cat body).
  - Interior crease / texture / fold lines: thinner `1.1–1.6` in a **darker hue of the same surface color** (never pure black).
  - Give every path its own `stroke` (never let a colored inner stroke end up on the next shape, e.g., orange dimple bleeding onto a green leaf!).
- **Clean Character vs Detailed Accessories Rule:**
  - Keep the **cat face/forehead, paws, keyboard, and mouse clean & minimalist** — NO forehead highlight blobs, NO blurry white sheen ovals on paws, NO gray smudge shadows on white keycaps.
  - Apply crisp **2–3 tone cel-shading** to **hats, collars, props, and glasses**.
- **Cute First (Chibi Proportions & Eyes):**
  - **Soulful Large Pupils:** For colored-iris cats (like Siamese or Tuxedo), keep the dark pupil **large (~80–85% of the eye radius)** with only a delicate colored rim (`~0.8–1.0px`) and crisp white catchlights — NEVER draw tiny pupils inside huge colored circles (looks wide-eyed/creepy).
  - **Natural Ear Silhouettes:** For drooping/folded ears (like Scottish Fold), give the cat a dedicated `outline.svg` so the ear flaps can **drape freely outward and downward over the upper cheeks** without being sliced by the standard cheek outline.
  - **Temple-Free Stylish Glasses:** Do not add side temple arms to frameless/bold glasses like `Heart` or `Shades` where the clean silhouette looks better without them.
  - **Chubby & Symmetric:** Short chunky feet whose fill stays visible inside the stroke, round ~1:1 critter proportions, puffy hats seated snugly down to `y ≈ 20–22` (zero floating).

---

## 2. Coordinate Space & Anchors (`222 × 124` Illustration Grid, `viewBox="-26 -12 222 124"`)

- **Hats (`assets/hat/<id>.svg`):**
  - Anchor: `[88, 18]`. Seat lower band/brim down to `y ≈ 20–22` (`offset: [x, 2..4]`).
- **Glasses (`assets/glasses/<id>.svg`):**
  - Anchor: `[88, 54]`, left eye `(58, 54)`, right eye `(118, 54)`.
- **Collars (`assets/collar/<id>.svg`):**
  - Anchor: `[88, 76]`. Keep small (`scale: 0.76–0.82`), mathematically centered at `x = 88`, and lowered (`offset: [0, 3..4]`) so there is clear breathing room below the `w` mouth (`y = 64`).
- **Desk Props (`assets/prop/<id>.svg`):**
  - Anchor: `[13, 100]` (`1.14x` scale, `translate(-22, 6)`, grounded desk contact shadow). Base must touch `y ≈ 99–100`. Keep props planted steadily on the desk (no jarring bounce on keystrokes).
- **Registration:**
  - Add the drawing as `assets/{hat,glasses,collar,prop}/<id>.svg`, or `assets/<cat_id>/<part>.svg` for cats.
  - Add metadata entry in `assets/gear.json` (or `assets/cats.json` for new cats).
  - `build.rs` auto-embeds all `.svg` files from `assets/{hat,glasses,collar,prop,vfx,desk,desk_pink,desk_matcha,desk_dark,<cat_id>}/`.

---

## 3. Mandatory 4-Stage Studio Artist Flow

### Stage 1 — Web Visual Reference Research (`search_web`)
Verify real-world / official silhouette, anatomy, and iconic details before generating or drawing anything.

### Stage 2 — Style-Locked Concept Art via Nano Banana (`agy`)
1. Render the current cats as a clean reference without text:
   ```powershell
   cargo run --example preview reference   # makes target/reference.png
   ```
2. Copy it into an empty temporary folder, and run `agy -p "<prompt>"` there. Ask for exactly one
   image, made with its image generation tool, with `reference.png` as the **input image**.
   `agy` does not say which image model it used, so do not claim one.
- Send only `reference.png`. Never send private files.
- **No text/labels** in the prompt (labels make web/AI models drift toward poster style).
- Lock explicitly to: flat 2D minimalist Bongo Cat vector style, thick uniform `#201e26` outline, wide low body in one piece with the head, exactly two round front paws, 3-key keyboard seen from the front, no nose, zero gradients, no 3D render.
- Inspect the concept next to `reference.png`. The concept is only an idea for the new part: when they disagree on proportions or colors, **the existing drawings win**.

### Stage 3 — Author the Native SVG
1. Write the SVG by hand with the same `width`, `height` and `viewBox` as the other drawings.
   - **Never** use gradients, filters or embedded bitmaps (use clipped flat cel-shading layers).
   - Never change an existing drawing unless the user asked for it. Show a picture first.
2. Sync metadata in `assets/gear.json` (or `assets/cats.json` for new cats).

### Stage 4 — Honest Pixel-Level QA on Real `resvg` Renderer + Release Build
1. Run Rust tests (verifies all embedded SVG layers are visible, catalog renders cleanly, and animation cache matches fresh frames):
   ```powershell
   cargo test --locked
   cargo run --example preview reference
   ```
2. Inspect `target/gear.png` (every cat and every piece of gear, made by the same command) at high resolution against this strict checklist:
   - [ ] Matches the Nano Banana concept silhouette & cuteness?
   - [ ] Any floating hat, sliced ear outline, or leaked stroke color?
   - [ ] Eyes large & soulful (no creepy tiny pupils)?
   - [ ] Collars small, centered at `x = 88`, with breathing room below the mouth?
   - [ ] Paws clean (no blurry white sheen)?
3. Build the native release binary. If `meodesk.exe` is running, the file is locked: ask the user to
   quit it from the tray, and never stop it yourself.
   ```powershell
   cargo build --release --locked
   ```
   Output: `target/release/meodesk.exe`.
