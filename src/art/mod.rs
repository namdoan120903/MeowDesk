//! Draws a cat with its gear at its desk.

mod layers;
mod pose;

use std::f32::consts::PI;

use layers::{Layers, Placement};
pub use pose::{Face, Pose};
use resvg::tiny_skia::{Color, Pixmap, PixmapPaint, Transform};

use crate::domain::{
    catalog::{find_cat, DeskTheme},
    types::CatOutfit,
};

/// The size of every drawing, in art units.
pub const ART_W: f32 = 222.;
pub const ART_H: f32 = 124.;

/// The middle of the drawings in `assets/vfx`.
const EFFECT_CENTER: (f32, f32) = (114., 24.);
/// Fainter layers than this are left out.
const INVISIBLE: f32 = 0.02;

/// The point on the desk that the body leans and stretches around.
const BODY_PIVOT: (f32, f32) = (114., 106.);

/// The parts that stay the same across most mouse and typing frames. Those below and above the
/// eyes are kept apart, so following the cursor redraws only the eyes.
struct Background {
    cat: String,
    desk: DeskTheme,
    gear: CatOutfit,
    /// What `pixels` shows, and what `under` and `over` show.
    pose: Pose,
    body: Pose,
    pixels: Pixmap,
    under: Pixmap,
    over: Pixmap,
}

pub struct Painter {
    layers: Layers,
    background: Option<Background>,
    pub pixels: Pixmap,
}

impl Painter {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            layers: Layers::new(width, height),
            background: None,
            pixels: Pixmap::new(width, height).expect("a window is never empty"),
        }
    }

    /// Draws a frame into `pixels`. Without a chosen desk the cat has its own.
    pub fn draw(&mut self, cat: &str, gear: &CatOutfit, pose: Pose, desk: Option<DeskTheme>) {
        if self.layers.sync_mods() {
            self.background = None;
        }
        let desk = DeskTheme::for_cat(cat, desk);
        self.draw_background(cat, gear, pose, desk);
        self.draw_hands(cat, pose, desk);
        if let Some(prop) = &gear.prop {
            self.layer(&format!("prop/{prop}"), Transform::identity(), 1.);
        }
        // A fish that the cat bites into shrinks to nothing.
        if pose.fish_visible && pose.fish_scale > 0.04 {
            let shift = (pose.fish_x - EFFECT_CENTER.0, pose.fish_y - EFFECT_CENTER.1);
            self.effect("fish", shift, pose.fish_rot, pose.fish_scale, 1.);
        }
        if pose.petting || pose.eating {
            self.draw_hearts(pose.vfx);
        } else if pose.asleep {
            self.draw_snores(pose.vfx);
        }
    }

    fn layer(&mut self, id: &str, transform: Transform, opacity: f32) {
        self.layers.draw(&mut self.pixels, id, transform, opacity);
    }

    /// Draws one part of a cat, falling back to the cat's `base` when a mod overrides only a
    /// subset of layers.
    fn cat_layer(&mut self, cat: &str, part: &str, transform: Transform, opacity: f32) {
        let id = format!("{cat}/{part}");
        if self.layers.has(&id) {
            self.layer(&id, transform, opacity);
            return;
        }
        if let Some(base) = find_cat(cat).and_then(|c| c.base) {
            self.layer(&format!("{base}/{part}"), transform, opacity);
        }
    }

    fn draw_background(&mut self, cat: &str, gear: &CatOutfit, pose: Pose, desk: DeskTheme) {
        // Leave out what is drawn on top, so that it never causes a redraw here.
        let still = Pose {
            dx: 0.,
            dy: 0.,
            travel: 0.,
            travel_y: 0.,
            click: false,
            wheel: 0.,
            keys: 0,
            key_y: [0.; 2],
            paw_y: [0.; 2],
            rot: [0.; 2],
            squish: [0.; 2],
            fish_visible: false,
            fish_x: 0.,
            fish_y: 0.,
            fish_rot: 0.,
            fish_scale: 0.,
            vfx: 0.,
            // Keep only whether the static keyboard desk belongs in the cached background.
            gamepad: if pose.gamepad > 0. { 1. } else { 0. },
            stick: [0.; 2],
            buttons: 0,
            gp_paw_r: [0.; 2],
            ..pose
        };
        let still_body = Pose {
            face: Face::default(),
            look: 0.,
            look_y: 0.,
            ..still
        };
        let known = self
            .background
            .take()
            .filter(|bg| bg.cat == cat && bg.desk == desk && bg.gear == *gear);
        if let Some(bg) = known.as_ref().filter(|bg| bg.pose == still) {
            copy(&bg.pixels, &mut self.pixels);
            self.background = known;
            return;
        }

        let body = self.layers.place(Placement {
            pivot: BODY_PIVOT,
            shift: (0., pose.lift + pose.purr),
            angle: pose.tilt,
            scale: (1. + pose.stretch, 1. + pose.compress),
        });
        let mut bg = match known {
            Some(bg) if bg.body == still_body => bg,
            old => {
                let mut bg = old.unwrap_or_else(|| Background {
                    cat: cat.to_string(),
                    desk,
                    gear: gear.clone(),
                    pose: still,
                    body: still_body,
                    pixels: self.pixels.clone(),
                    under: self.pixels.clone(),
                    over: self.pixels.clone(),
                });
                self.pixels.fill(Color::TRANSPARENT);
                self.draw_under_eyes(cat, gear, &pose, body);
                copy(&self.pixels, &mut bg.under);
                self.pixels.fill(Color::TRANSPARENT);
                self.draw_over_eyes(cat, gear, &pose, body, desk);
                copy(&self.pixels, &mut bg.over);
                bg.body = still_body;
                bg
            }
        };
        copy(&bg.under, &mut self.pixels);
        let look = if pose.face.can_look() {
            self.layers.shift(pose.look, pose.look_y)
        } else {
            Transform::identity()
        };
        self.cat_layer(cat, pose.face.layer(), body.pre_concat(look), 1.);
        let (paint, identity) = (PixmapPaint::default(), Transform::identity());
        self.pixels
            .draw_pixmap(0, 0, bg.over.as_ref(), &paint, identity, None);
        bg.pose = still;
        copy(&self.pixels, &mut bg.pixels);
        self.background = Some(bg);
    }

    fn draw_under_eyes(&mut self, cat: &str, gear: &CatOutfit, pose: &Pose, body: Transform) {
        let tail = self.layers.place(Placement {
            pivot: (171., 91.),
            angle: pose.tail,
            scale: (1., 1. + pose.tail_scale),
            ..Default::default()
        });
        let lean = self.layers.place(Placement {
            pivot: BODY_PIVOT,
            angle: pose.tilt,
            ..Default::default()
        });
        self.cat_layer(cat, "tail", lean.pre_concat(tail), 1.);
        let [left, right] = [(70., pose.ears[0]), (158., pose.ears[1])].map(|(x, angle)| {
            body.pre_concat(self.layers.place(Placement {
                pivot: (x, 45.),
                angle,
                ..Default::default()
            }))
        });
        for (part, transform) in [
            ("ear_base_l", left),
            ("ear_base_r", right),
            ("coat", body),
            ("ear_top_l", left),
            ("ear_top_r", right),
            ("outline", body),
        ] {
            self.cat_layer(cat, part, transform, 1.);
        }
        let info = find_cat(cat);
        if let Some(hat) = &gear.hat {
            let lower = info.as_ref().map_or(0., |c| c.hat_offset_y);
            let size = 1. + pose.hat_scale;
            let place = self.layers.place(Placement {
                pivot: (114., 30.),
                shift: (0., lower + pose.hat_y),
                angle: pose.hat_rot,
                scale: (size, size),
            });
            self.layer(&format!("hat/{hat}"), body.pre_concat(place), 1.);
        }
        let shy = info.as_ref().is_some_and(|c| c.shy_blush);
        let rosy = info.as_ref().is_some_and(|c| c.rosy_blush);
        let blush = if shy { pose.blush } else { 1. };
        if blush > 0.01 {
            self.cat_layer(cat, "blush", body, blush);
        }
        if rosy && pose.blush > INVISIBLE {
            self.cat_layer(cat, "blush", body, pose.blush);
        }
        self.cat_layer(cat, "whiskers", body, 1.);
    }

    fn draw_over_eyes(
        &mut self,
        cat: &str,
        gear: &CatOutfit,
        pose: &Pose,
        body: Transform,
        desk: DeskTheme,
    ) {
        if let Some(glasses) = &gear.glasses {
            self.layer(&format!("glasses/{glasses}"), body, 1.);
        }
        self.draw_mouth(cat, pose, body);
        if let Some(collar) = &gear.collar {
            self.layer(&format!("collar/{collar}"), body, 1.);
        }
        if pose.gamepad <= 0. {
            for part in ["base", "middle"] {
                let id = format!("{}/{part}", desk.folder());
                self.layer(&id, Transform::identity(), 1.);
            }
        }
    }

    fn draw_mouth(&mut self, cat: &str, pose: &Pose, body: Transform) {
        // How far it is open, the middle of the drawing, and its width and height when closed.
        let (part, open, y, (width, height), opacity) = if pose.mouth > INVISIBLE {
            let opacity = (pose.mouth * 1.3).min(1.);
            ("open", pose.mouth, 76., (0.76, 0.12), opacity)
        } else if pose.yawn > INVISIBLE {
            let opacity = (pose.yawn * 1.2).min(1.);
            ("yawning", pose.yawn, 78., (0.7, 0.2), opacity)
        } else {
            let opacity = (pose.blep * 1.2).min(0.95);
            ("tongue", pose.blep, 76., (0.76, 0.12), opacity)
        };
        if open > INVISIBLE {
            let place = self.layers.place(Placement {
                pivot: (114., y),
                scale: (width + (1. - width) * open, height + (1. - height) * open),
                ..Default::default()
            });
            self.cat_layer(cat, part, body.pre_concat(place), opacity);
        }
        let smile = if pose.yawn > 0.2 {
            (1. - pose.yawn).max(0.25)
        } else {
            1.
        };
        self.cat_layer(cat, "smile", body, smile);
    }

    /// The keys, the mouse, the Xbox gamepad (when active or swapping) and the paws on them.
    fn draw_hands(&mut self, cat: &str, pose: Pose, desk: DeskTheme) {
        let gp = pose.gamepad.clamp(0., 1.);
        let desk = desk.folder();

        // Phase 1 (0.0 -> 0.45): keyboard & mouse tuck down away.
        if gp < 0.45 {
            let stow = (gp / 0.45).clamp(0., 1.);
            let ease = stow * stow * (3. - 2. * stow);
            let opacity = (1. - ease).clamp(0., 1.);
            let desk_xform = if gp == 0. {
                Transform::identity()
            } else {
                self.layers.place(Placement {
                    pivot: (114., 116.),
                    shift: (0., ease * 24.),
                    angle: ease * -3.,
                    scale: (1. - ease * 0.08, 1. - ease * 0.08),
                })
            };
            if gp > 0. {
                for part in ["base", "middle"] {
                    self.layer(&format!("{desk}/{part}"), desk_xform, opacity);
                }
            }
            for (side, key) in ["left", "right"].into_iter().enumerate() {
                let lit = pose.keys >> side & 1;
                let shift = self.layers.shift(0., pose.key_y[side]);
                self.layer(
                    &format!("{desk}/{key}{lit}"),
                    desk_xform.pre_concat(shift),
                    opacity,
                );
            }
            let shift = self.layers.shift(pose.dx, pose.dy);
            let clicked = u8::from(pose.click);
            self.layer(
                &format!("{desk}/mouse{clicked}"),
                desk_xform.pre_concat(shift),
                opacity,
            );
        }

        // Phase 2 (0.42 -> 1.0): white Xbox controller pops up tilted face-up.
        if gp > 0.42 {
            let t = ((gp - 0.42) / 0.58).clamp(0., 1.);
            // Smooth ease-out with gentle cute pop overshoot.
            let inv = 1. - t;
            let pop = 1. - inv * inv * inv;
            let overshoot = (t * PI).sin() * 0.045 * inv;
            let scale = 0.86 + 0.14 * pop + overshoot;
            let opacity = (t * 2.4).min(1.);
            let gp_xform = if gp >= 0.999 {
                Transform::identity()
            } else {
                self.layers.place(Placement {
                    pivot: (114., 106.),
                    shift: (0., (1. - pop) * 26. - overshoot * 28.),
                    angle: (1. - pop) * 4.5,
                    scale: (scale, scale),
                })
            };
            self.layer("gamepad/body", gp_xform, opacity);
            self.draw_stick(pose.stick, gp_xform, opacity);
            for (bit, name) in ["btn_a", "btn_b", "btn_x", "btn_y"].into_iter().enumerate() {
                let down = (pose.buttons >> bit) & 1;
                self.layer(&format!("gamepad/{name}{down}"), gp_xform, opacity);
            }
        }

        // Paws: smoothly morph between keyboard/mouse resting poses and holding the Xbox controller.
        let [left_y, right_y] = pose.paw_y;
        let paw_blend = ((gp - 0.30) / 0.55).clamp(0., 1.);
        let paw_t = paw_blend * paw_blend * (3. - 2. * paw_blend);
        // Little lift in the middle of the swap while stowing the keyboard.
        let swap_hop = (gp * PI).sin() * -5.5;

        let kb_left = (0., left_y);
        let gp_left = (
            7.5 + pose.stick[0] * 3.8,
            1.0 + pose.stick[1] * 2.0 + left_y * 0.35,
        );
        let left_shift = (
            kb_left.0 + (gp_left.0 - kb_left.0) * paw_t,
            kb_left.1 + (gp_left.1 - kb_left.1) * paw_t + swap_hop,
        );
        let left_angle = pose.rot[0] * (1. - paw_t) + (-6. + pose.stick[0] * 6.) * paw_t;
        let left_scale = 1. - 0.14 * paw_t;

        let kb_right = (pose.travel, pose.travel_y + right_y + pose.wheel);
        let gp_right = (
            24.5 + pose.gp_paw_r[0],
            1.0 + pose.gp_paw_r[1] + right_y * 0.45,
        );
        let right_shift = (
            kb_right.0 + (gp_right.0 - kb_right.0) * paw_t,
            kb_right.1 + (gp_right.1 - kb_right.1) * paw_t + swap_hop,
        );
        let right_angle =
            pose.rot[1] * (1. - paw_t) + (6. + pose.gp_paw_r[0] * 0.4 + pose.rot[1] * 0.5) * paw_t;
        let right_scale = 1. - 0.14 * paw_t;

        for (side, paw, x, shift, angle, scale) in [
            (0, "paw_l", 62., left_shift, left_angle, left_scale),
            (1, "paw_r", 132., right_shift, right_angle, right_scale),
        ] {
            let place = self.layers.place(Placement {
                pivot: (x, 94.),
                shift,
                angle,
                scale: (scale, scale * (1. + pose.squish[side])),
            });
            self.cat_layer(cat, paw, place, 1.);
        }
    }

    /// Draws the chubby round left thumbstick cap gliding smoothly 360° inside its socket.
    fn draw_stick(&mut self, stick: [f32; 2], gp_xform: Transform, opacity: f32) {
        let len = (stick[0] * stick[0] + stick[1] * stick[1]).sqrt();
        let (sx, sy) = if len > 1. {
            (stick[0] / len, stick[1] / len)
        } else {
            (stick[0], stick[1])
        };
        let (dx, dy) = (sx * 4.0, sy * 2.1);
        let cap_scale = 1. + sy * 0.04;
        let cap_place = self.layers.place(Placement {
            pivot: (87.5, 106.0),
            shift: (dx, dy),
            angle: sx * 8.,
            scale: (cap_scale, cap_scale),
        });
        self.layer("gamepad/stick", gp_xform.pre_concat(cap_place), opacity);
    }

    /// Two hearts that float up slowly, one after the other.
    fn draw_hearts(&mut self, time: f32) {
        let u = (time * 0.45) % 1.;
        let shift = (9. + (u * 5.).sin() * 1.6, -1. - u * 12.);
        self.effect("heart", shift, 0., 1.1, (u * PI).sin() * 0.92);
        let u = (time * 0.45 + 0.5) % 1.;
        let shift = (23. + (u * 5.).cos() * 1.8, -5. - u * 11.);
        self.effect("heart", shift, 0., 1.35, (u * PI).sin() * 0.88);
    }

    fn draw_snores(&mut self, time: f32) {
        let u = (time * 0.22) % 1.;
        let shift = (25. + (u * 4.).sin() * 1.4, -3. - u * 12.);
        self.effect("z_pink", shift, 0., 0.72, (u * PI).sin() * 0.88);
        let u = (time * 0.22 + 0.48) % 1.;
        let shift = (37. + (u * 4.).cos() * 1.6, -9. - u * 13.);
        self.effect("z_mint", shift, 0., 0.95, (u * PI).sin() * 0.88);
    }

    fn effect(&mut self, name: &str, shift: (f32, f32), angle: f32, size: f32, opacity: f32) {
        if opacity > INVISIBLE {
            let place = self.layers.place(Placement {
                pivot: EFFECT_CENTER,
                shift,
                angle,
                scale: (size, size),
            });
            self.layer(&format!("vfx/{name}"), place, opacity);
        }
    }
}

/// Copies a picture into another one of the same size.
fn copy(from: &Pixmap, to: &mut Pixmap) {
    to.data_mut().copy_from_slice(from.data());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::catalog::{cats, items};

    #[test]
    fn every_part_has_a_drawing() {
        let has = |id: String| {
            let found = layers::ART.binary_search_by_key(&id.as_str(), |art| art.0);
            assert!(found.is_ok(), "{id}.svg is missing");
        };
        for cat in cats().iter() {
            for part in [
                "blush",
                "closed",
                "coat",
                "ear_base_l",
                "ear_base_r",
                "ear_top_l",
                "ear_top_r",
                "eyes",
                "grin",
                "open",
                "outline",
                "paw_l",
                "paw_r",
                "sleepy_eyes",
                "smile",
                "sparkle",
                "tail",
                "tongue",
                "whiskers",
                "yawning",
            ] {
                has(format!("{}/{part}", cat.id));
            }
        }
        for item in items().iter() {
            has(format!("{}/{}", item.slot.folder(), item.id));
        }
        for desk in DeskTheme::ALL {
            for part in [
                "base", "middle", "left0", "left1", "right0", "right1", "mouse0", "mouse1",
            ] {
                has(format!("{}/{part}", desk.folder()));
            }
        }
        for effect in ["fish", "heart", "z_mint", "z_pink"] {
            has(format!("vfx/{effect}"));
        }
        for part in [
            "body", "stick", "btn_a0", "btn_a1", "btn_b0", "btn_b1", "btn_x0", "btn_x1", "btn_y0",
            "btn_y1",
        ] {
            has(format!("gamepad/{part}"));
        }
    }

    #[test]
    fn cache_matches_fresh_frames() {
        let mut painter = Painter::new(278, 158);
        let mut gear = CatOutfit::default();
        let names = [
            "popcat",
            "popcat",
            "popcat",
            "popcat",
            "bongo_classic",
            "scottish_fold",
            "scottish_fold",
            "scottish_fold",
            "scottish_fold",
        ];
        for (i, cat) in names.into_iter().enumerate() {
            if i == 2 {
                gear.hat = Some("wizard".into());
            }
            let pose = Pose {
                travel: i as f32 * 7.5,
                dx: i as f32,
                look: if i > 2 { 1. } else { 0. },
                tilt: [0., 4.][usize::from(i == 1 || i == 6)],
                wheel: [0., -2.][i % 2],
                blush: [0., 0.8][usize::from(i == 7)],
                face: [Face::Open, Face::Sparkle][usize::from(i > 6)],
                ..Default::default()
            };
            painter.draw(cat, &gear, pose, None);
            let mut fresh = Painter::new(278, 158);
            fresh.draw(cat, &gear, pose, None);
            assert!(painter.pixels == fresh.pixels, "frame {i}");
        }
    }

    #[test]
    fn pressed_keys_are_visible_on_every_cat() {
        for cat in cats().iter() {
            let mut painter = Painter::new(333, 186);
            painter.draw(&cat.id, &CatOutfit::default(), Pose::default(), None);
            assert_eq!(painter.pixels.pixels()[0].alpha(), 0);
            let idle = painter.pixels.clone();
            let typing = Pose {
                keys: 3,
                ..Default::default()
            };
            painter.draw(&cat.id, &CatOutfit::default(), typing, None);
            assert!(idle != painter.pixels, "{}", cat.id);
        }
    }
}
