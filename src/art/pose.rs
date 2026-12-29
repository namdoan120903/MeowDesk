/// The eyes of a cat. Each one is a drawing of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Face {
    #[default]
    Open,
    Sleepy,
    Closed,
    Grin,
    /// Sees a treat.
    Sparkle,
}

impl Face {
    /// The name of its drawing.
    pub(super) fn layer(self) -> &'static str {
        match self {
            Self::Open => "eyes",
            Self::Sleepy => "sleepy_eyes",
            Self::Closed => "closed",
            Self::Grin => "grin",
            Self::Sparkle => "sparkle",
        }
    }

    /// Whether the eyes can look around.
    pub(super) fn can_look(self) -> bool {
        matches!(self, Self::Open | Self::Sleepy | Self::Sparkle)
    }
}

/// Everything that changes in the picture of a cat. Lengths are in art units, angles in
/// degrees, and pairs hold the left side first.
#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub face: Face,
    /// The lit keys. The first bit is the left one and the second bit the right one.
    pub keys: u8,
    pub click: bool,
    /// How far the right paw is off its place while it strokes the mouse wheel.
    pub wheel: f32,
    pub ears: [f32; 2],
    pub blush: f32,
    /// How far the right paw has moved from the keyboard to the mouse.
    pub travel: f32,
    pub travel_y: f32,
    /// The place of the mouse on its pad.
    pub dx: f32,
    pub dy: f32,
    pub tail: f32,
    pub tail_scale: f32,
    pub lift: f32,
    /// How far the whole body leans to the right.
    pub tilt: f32,
    pub look: f32,
    pub look_y: f32,
    pub rot: [f32; 2],
    pub squish: [f32; 2],
    pub paw_y: [f32; 2],
    pub key_y: [f32; 2],
    pub stretch: f32,
    pub compress: f32,
    pub purr: f32,
    pub mouth: f32,
    pub yawn: f32,
    pub blep: f32,
    pub hat_rot: f32,
    pub hat_scale: f32,
    pub hat_y: f32,
    pub petting: bool,
    pub asleep: bool,
    pub eating: bool,
    pub fish_visible: bool,
    pub fish_x: f32,
    pub fish_y: f32,
    pub fish_rot: f32,
    pub fish_scale: f32,
    /// How long the hearts or "z" have been floating, in seconds.
    pub vfx: f32,
    /// Blend from keyboard/mouse (0) to the tilted-up white Xbox gamepad (1).
    pub gamepad: f32,
    /// Left analog stick deflection in [-1, 1] for (x, y). +x right, +y down.
    pub stick: [f32; 2],
    /// Pressed Xbox face buttons: bit 0 = A, 1 = B, 2 = X, 3 = Y.
    pub buttons: u8,
    /// Right paw reach toward the active face button(s), in art units.
    pub gp_paw_r: [f32; 2],
}

/// The values of a pose, grouped by how much each may differ without being noticed.
#[derive(PartialEq)]
struct Parts {
    exact: (Face, u8, u8, [bool; 5]),
    lengths: [f32; 18],
    angles: [f32; 8],
    scales: [f32; 7],
    amounts: [f32; 8],
}

impl Pose {
    /// True when drawing `self` instead of `drawn` could not be noticed. Easing tails and slow
    /// floating produce many such frames. Compare with the last drawn pose so steps never add up.
    pub fn looks_like(&self, drawn: &Self) -> bool {
        let (a, b) = (self.parts(), drawn.parts());
        a.exact == b.exact
            // An art unit is about 0.7 to 1.5 pixels.
            && near(&a.lengths, &b.lengths, 0.06)
            // The longest rotating part is about 50 units.
            && near(&a.angles, &b.angles, 0.08)
            // These apply across at most about 100 units.
            && near(&a.scales, &b.scales, 0.001)
            && near(&a.amounts, &b.amounts, 0.01)
    }

    fn parts(&self) -> Parts {
        // Without `..`, so a new field cannot be forgotten here.
        let Self {
            face,
            keys,
            click,
            wheel,
            ears,
            blush,
            travel,
            travel_y,
            dx,
            dy,
            tail,
            tail_scale,
            lift,
            tilt,
            look,
            look_y,
            rot,
            squish,
            paw_y,
            key_y,
            stretch,
            compress,
            purr,
            mouth,
            yawn,
            blep,
            hat_rot,
            hat_scale,
            hat_y,
            petting,
            asleep,
            eating,
            fish_visible,
            fish_x,
            fish_y,
            fish_rot,
            fish_scale,
            vfx,
            gamepad,
            stick,
            buttons,
            gp_paw_r,
        } = *self;
        Parts {
            exact: (
                face,
                keys,
                buttons,
                [click, petting, asleep, eating, fish_visible],
            ),
            lengths: [
                travel,
                travel_y,
                dx,
                dy,
                lift,
                look,
                look_y,
                paw_y[0],
                paw_y[1],
                key_y[0],
                key_y[1],
                purr,
                hat_y,
                fish_x,
                fish_y,
                wheel,
                gp_paw_r[0],
                gp_paw_r[1],
            ],
            angles: [
                ears[0], ears[1], tail, tilt, rot[0], rot[1], hat_rot, fish_rot,
            ],
            scales: [
                tail_scale, squish[0], squish[1], stretch, compress, hat_scale, fish_scale,
            ],
            amounts: [blush, mouth, yawn, blep, vfx, gamepad, stick[0], stick[1]],
        }
    }
}

fn near(a: &[f32], b: &[f32], limit: f32) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_like_skips_only_invisible_steps() {
        let drawn = Pose::default();
        let at = |look| Pose { look, ..drawn };
        assert!(at(0.05).looks_like(&drawn));
        assert!(!at(0.1).looks_like(&drawn));
        let clicked = Pose {
            click: true,
            ..drawn
        };
        assert!(!clicked.looks_like(&drawn));
    }
}
