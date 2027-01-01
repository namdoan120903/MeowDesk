//! Shared window traits, session state types, and pure helpers used by `session`.

use std::io;

use meodesk::{
    art::Pose,
    domain::{engine::CompanionEngine, types::UserSettings},
    motion::Motion,
    peek::Fade,
    platform::{self, Rect},
    ui::UiPanel,
};

/// Fast typing presses space almost together with the last letter, and both must be heard. More
/// keys than this at once are a program or a whole hand, and would only be loud.
const MAX_KEYS_AT_ONCE: u32 = 3;
const AT_ONCE_MS: u64 = 25;

/// The part of a cat window that is the same on every system.
pub struct PetState {
    pub id: String,
    pub motion: Motion,
    /// A full-screen app covers this cat's monitor.
    pub away: bool,
    /// Ctrl is held over this cat, so clicks go to the window behind it.
    pub faded: bool,
    pub(super) fade: Fade,
    /// What the window shows now, to skip frames that would look the same.
    pub drawn: Option<(Pose, u8)>,
}

pub trait PetWindow {
    fn state(&self) -> &PetState;
    fn state_mut(&mut self) -> &mut PetState;
    fn rect(&self) -> Rect;
    fn move_to(&mut self, pos: (i32, i32));
    fn set_visible(&self, visible: bool);
    fn set_click_through(&self, on: bool);
    fn paint(&mut self, pose: Pose, alpha: u8, settings: &UserSettings) -> io::Result<()>;
}

pub trait PanelWindow {
    fn ui_mut(&mut self) -> &mut UiPanel;
    fn is_visible(&self) -> bool;
    fn hide(&mut self);
    fn repaint(&mut self, engine: &CompanionEngine);
}

/// The cat that the user is dragging, or whose fish they hold.
#[derive(Clone, Copy, Default)]
pub struct Held {
    pub cat: Option<usize>,
    pub fish: Option<usize>,
}

impl Held {
    pub fn any(self) -> bool {
        self.cat.is_some() || self.fish.is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    /// Visible motion that needs smooth frames.
    Animating,
    /// Slow motion such as breathing.
    Ambient,
    /// Nothing moves. Holds how long to wait for input, in milliseconds.
    Resting(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveHealth {
    Unchanged,
    Failing,
    Recovered,
}

/// What the once-a-second update asks the window code to show.
pub struct Tick {
    /// The cat that should remind the user to take a break.
    pub break_due: Option<usize>,
    pub saves: SaveHealth,
}

/// Counts the keys that sound at about the same time.
#[derive(Default)]
pub(super) struct KeyBurst {
    since_ms: u64,
    keys: u32,
}

impl KeyBurst {
    pub(super) fn is_heard(&mut self, now: u64) -> bool {
        if now.saturating_sub(self.since_ms) >= AT_ONCE_MS {
            *self = Self {
                since_ms: now,
                keys: 0,
            };
        }
        self.keys += 1;
        self.keys <= MAX_KEYS_AT_ONCE
    }
}

pub(super) fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// The cat that stands for all of them: the first one the user can see.
pub(super) fn lead<P: PetWindow>(pets: &[P]) -> usize {
    pets.iter().position(|p| !p.state().away).unwrap_or(0)
}

/// The app may have been moved or replaced by a newer copy since the switch was turned on, so
/// let the system start this one from now on.
pub(super) fn refresh_auto_start() {
    // Test builds must not take the place of the real app.
    if cfg!(debug_assertions) {
        return;
    }
    // macOS runs a downloaded app from a temporary folder until the user moves it.
    let is_temporary = std::env::current_exe().is_ok_and(|exe| {
        exe.components()
            .any(|c| c.as_os_str() == "AppTranslocation")
    });
    if !is_temporary {
        // The app works without this, and tries again at the next start.
        let _ = platform::set_auto_start(true);
    }
}

/// When the once-a-second update counts as done. Being a little late must not add up, or
/// the counted time falls behind the clock. A long gap, such as sleep, is not made up for.
pub(super) fn tick_time(last: u64, now: u64) -> u64 {
    if now < last + 2000 {
        last + 1000
    } else {
        now
    }
}

pub(super) fn is_present<P: PetWindow>(pets: &[P], id: &str) -> bool {
    pets.iter().any(|p| p.state().id == id && !p.state().away)
}

pub(super) fn all_away<P: PetWindow>(pets: &[P]) -> bool {
    !pets.is_empty() && pets.iter().all(|p| p.state().away)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_right_after_a_letter_is_heard_but_a_flood_is_not() {
        let mut burst = KeyBurst::default();
        // The same frame can bring both keys.
        assert!([1_000, 1_000, 1_120, 1_136].map(|at| burst.is_heard(at)) == [true; 4]);
        let heard = (0..50).filter(|_| burst.is_heard(2_000)).count();
        assert_eq!(heard, MAX_KEYS_AT_ONCE as usize);
        assert!(burst.is_heard(2_000 + AT_ONCE_MS));
    }

    struct FakePet(PetState);

    impl PetWindow for FakePet {
        fn state(&self) -> &PetState {
            &self.0
        }
        fn state_mut(&mut self) -> &mut PetState {
            &mut self.0
        }
        fn rect(&self) -> Rect {
            Rect::new(0, 0, 148, 84)
        }
        fn move_to(&mut self, _: (i32, i32)) {}
        fn set_visible(&self, _: bool) {}
        fn set_click_through(&self, _: bool) {}
        fn paint(&mut self, _: Pose, _: u8, _: &UserSettings) -> io::Result<()> {
            Ok(())
        }
    }

    fn pets(away: &[bool]) -> Vec<FakePet> {
        let pet = |&away| {
            FakePet(PetState {
                id: "popcat".into(),
                motion: Motion::new("popcat", None, 1, 0),
                away,
                faded: false,
                fade: Fade::default(),
                drawn: None,
            })
        };
        away.iter().map(pet).collect()
    }

    #[test]
    fn late_updates_do_not_lose_time() {
        let (mut last, mut counted) = (0, 0);
        for now in (0..=600_000).step_by(60) {
            if now >= last + 1000 {
                last = tick_time(last, now);
                counted += 1;
            }
        }
        assert_eq!(counted, 600);
        // The computer slept, so the time in between is gone.
        assert_eq!(tick_time(5_000, 3_600_000), 3_600_000);
    }

    #[test]
    fn a_visible_cat_leads_while_others_are_behind_a_full_screen_app() {
        assert_eq!(lead(&pets(&[true, false, false])), 1);
        assert_eq!(lead(&pets(&[true, true])), 0);
        assert!(is_present(&pets(&[true, false]), "popcat"));
        assert!(!is_present(&pets(&[true]), "popcat"));
        assert!(!is_present(&pets(&[false]), "a cat that left"));
        assert!(all_away(&pets(&[true, true])));
        assert!(!all_away(&pets(&[true, false])));
        assert!(!all_away(&pets(&[])));
    }
}
