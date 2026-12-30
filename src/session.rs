//! What the app does, independent of the operating system. The `windows` and `desktop` modules
//! only create windows, forward events here, and wait between frames.

use std::{
    collections::BTreeMap,
    fs::File,
    io,
    sync::mpsc,
    time::{Duration, Instant, SystemTime},
};

use meodesk::{
    art::Pose,
    breaks::BreakTimer,
    domain::{
        catalog::MAX_CATS,
        engine::CompanionEngine,
        types::{DailyStats, TypingSound, UserSettings},
    },
    meow::MeowTurns,
    motion::{Controls, Motion, View},
    peek::{Fade, Peek},
    platform::{self, layout, FullscreenWatch, PlatformInputHook, Rect, TapKind},
    storage::AtomicJsonStore,
    ui::{PanelAction, UiPanel},
};

use crate::{sfx, tray_menu::TrayCommand};

/// The size of a cat window at the smallest size setting, in logical pixels.
const CAT_SIZE: (f32, f32) = (148., 84.);
/// How far one notch of the mouse wheel scrolls the panel: one row of gear.
pub const SCROLL_STEP: f32 = 92.;
/// The click that closes the panel must not open it again.
pub const REOPEN_DELAY_MS: u64 = 180;
/// How long a break reminder stays.
pub const NUDGE_TIME: Duration = Duration::from_secs(12);
/// Space between cats that stand side by side.
const CAT_GAP: i32 = 8;
/// Fast typing presses space almost together with the last letter, and both must be heard. More
/// keys than this at once are a program or a whole hand, and would only be loud.
const MAX_KEYS_AT_ONCE: u32 = 3;
const AT_ONCE_MS: u64 = 25;
/// Opens in the browser, so the app itself never goes online.
const NEWEST_VERSION: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest");
/// One missed save is usually a virus scanner holding the file. Speak up when it persists.
const FAILED_SAVES_BEFORE_WARNING: u32 = 3;

/// The part of a cat window that is the same on every system.
pub struct PetState {
    pub id: String,
    pub motion: Motion,
    /// A full-screen app covers this cat's monitor.
    pub away: bool,
    /// Ctrl is held over this cat, so clicks go to the window behind it.
    pub faded: bool,
    fade: Fade,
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

pub struct Session {
    pub engine: CompanionEngine,
    pub input: PlatformInputHook,
    /// The user hid the cats.
    pub hidden: bool,
    /// The cat windows must be created again.
    pub rebuild: bool,
    /// Open the panel next to this cat, or close it when it is open.
    pub open_panel: Option<usize>,
    /// Usable area of the primary monitor.
    pub area: Rect,
    store: AtomicJsonStore,
    /// Keeps a second copy of the app from using the same files.
    _instance: File,
    taps: mpsc::Receiver<TapKind>,
    started: Instant,
    controls: Controls,
    /// The main mouse button is down.
    holding: bool,
    /// The cat ate the fish that the button held, so nothing is held any more.
    hold_is_over: bool,
    pointer_moved: bool,
    last_right_click: u32,
    key_burst: KeyBurst,
    meows: MeowTurns,
    last_tick_ms: u64,
    breaks: BreakTimer,
    positions: BTreeMap<String, (i32, i32)>,
    saved_positions: BTreeMap<String, (i32, i32)>,
    unsaved_days: Vec<DailyStats>,
    failed_saves: u32,
    fullscreen: FullscreenWatch,
    covered: Option<Rect>,
    peek: Peek,
    rects: Vec<(String, Rect)>,
    buddies: Vec<(String, i8)>,
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// The cat that stands for all of them: the first one the user can see.
fn lead<P: PetWindow>(pets: &[P]) -> usize {
    pets.iter().position(|p| !p.state().away).unwrap_or(0)
}

/// The app may have been moved or replaced by a newer copy since the switch was turned on, so
/// let the system start this one from now on.
fn refresh_auto_start() {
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
fn tick_time(last: u64, now: u64) -> u64 {
    if now < last + 2000 {
        last + 1000
    } else {
        now
    }
}

fn is_present<P: PetWindow>(pets: &[P], id: &str) -> bool {
    pets.iter().any(|p| p.state().id == id && !p.state().away)
}

fn all_away<P: PetWindow>(pets: &[P]) -> bool {
    !pets.is_empty() && pets.iter().all(|p| p.state().away)
}

impl Session {
    /// Returns `None` when the app is already running. That copy then shows its cats.
    pub fn open() -> io::Result<Option<Self>> {
        let store = AtomicJsonStore::new(platform::data_dir()?)?;
        let Some(instance) = store.lock_instance()? else {
            store.request_show()?;
            return Ok(None);
        };
        store.take_show_request();

        let profile = store.load_or_default_profile()?;
        let engine = CompanionEngine::new(profile, store.load_or_default_today(&today())?);
        let positions = store.load_positions()?;
        if engine.settings().auto_start {
            refresh_auto_start();
        }

        let (tap_sender, taps) = mpsc::sync_channel(128);
        let input = PlatformInputHook::start(tap_sender);
        let mut controls = Controls::default();
        controls.cursor = input.cursor_pos();
        Ok(Some(Self {
            engine,
            input,
            hidden: false,
            rebuild: true,
            open_panel: None,
            area: Rect::new(0, 0, 1024, 768),
            store,
            _instance: instance,
            taps,
            started: Instant::now(),
            controls,
            holding: false,
            hold_is_over: false,
            pointer_moved: false,
            last_right_click: 0,
            key_burst: KeyBurst::default(),
            meows: MeowTurns::default(),
            last_tick_ms: 0,
            breaks: BreakTimer::new(SystemTime::now()),
            saved_positions: positions.clone(),
            positions,
            unsaved_days: Vec::new(),
            failed_saves: 0,
            fullscreen: FullscreenWatch::new(),
            covered: None,
            peek: Peek::default(),
            rects: Vec::with_capacity(MAX_CATS),
            buddies: Vec::new(),
        }))
    }

    pub fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    pub fn settings(&self) -> &UserSettings {
        self.engine.settings()
    }

    /// Stops input and writes everything that is not saved yet.
    pub fn close(&mut self) -> io::Result<()> {
        self.input.shutdown();
        self.save_everything()
    }

    /// Writes everything that is not saved yet. Quick enough for when the computer shuts down.
    pub fn save_everything(&mut self) -> io::Result<()> {
        self.save_old_days();
        let positions = self.save_positions();
        self.save().and(positions)
    }

    /// Keeps the days that cannot be written now, to try again later.
    fn save_old_days(&mut self) {
        let store = &self.store;
        self.unsaved_days
            .retain(|day| store.save_day_stats_atomic(day).is_err());
    }

    fn save_positions(&mut self) -> io::Result<()> {
        if self.positions != self.saved_positions {
            self.store.save_positions(&self.positions)?;
            self.saved_positions.clone_from(&self.positions);
        }
        Ok(())
    }

    fn save(&self) -> io::Result<()> {
        self.store
            .save_all(self.engine.profile(), self.engine.today())
    }

    // Cat windows

    /// The size of a cat window in logical pixels.
    pub fn cat_size(&self) -> (i32, i32) {
        let scale = self.settings().scale;
        let side = |length: f32| (length * scale).round() as i32;
        (side(CAT_SIZE.0), side(CAT_SIZE.1))
    }

    /// Ids and positions for new cat windows of this size. `near` finds the usable area
    /// of the monitor closest to a rectangle.
    pub fn place_cats(
        &mut self,
        (w, h): (i32, i32),
        near: impl Fn(Rect) -> Option<Rect>,
    ) -> Vec<(String, (i32, i32))> {
        self.area = platform::query_primary_work_area().unwrap_or(self.area);
        let area = self.area;
        let area_at = |(x, y)| near(Rect::new(x, y, x + w, y + h)).unwrap_or(area);
        let settings = self.engine.settings();
        let first = self
            .positions
            .get(&settings.active_cats[0])
            .copied()
            .unwrap_or_else(|| layout::compute_overlay_origin(area, (w, h), settings.corner, 12));
        let home = area_at(first);
        settings
            .active_cats
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let saved = self.positions.get(id).copied();
                let bounds = saved.map_or(home, area_at);
                let (x, y) = saved.unwrap_or_else(|| {
                    let offset = i as i32 * (w + CAT_GAP);
                    let left = first.0 - offset;
                    let x = if left >= home.left {
                        left
                    } else {
                        first.0 + offset
                    };
                    (x, first.1)
                });
                let pos = (
                    x.clamp(bounds.left, (bounds.right - w).max(bounds.left)),
                    y.clamp(bounds.top, (bounds.bottom - h).max(bounds.top)),
                );
                (id.clone(), pos)
            })
            .collect()
    }

    pub fn new_pet_state(&self, index: usize, id: String, rect: Rect) -> PetState {
        let hat = self.settings().outfit(&id).hat;
        // Different seeds keep the cats from blinking in step.
        let seed = chrono::Local::now().timestamp_micros() as u64 + index as u64;
        let now = self.now_ms();
        let mut motion = Motion::new(&id, hat.as_deref(), seed, now);
        motion.resume_nap(&self.controls, now);
        PetState {
            motion,
            id,
            away: self.is_covered(rect),
            faded: false,
            fade: Fade::default(),
            drawn: None,
        }
    }

    fn is_covered(&self, rect: Rect) -> bool {
        self.covered.is_some_and(|area| rect.is_centered_in(&area))
    }

    pub fn remember_position(&mut self, id: &str, pos: (i32, i32)) {
        self.positions.insert(id.to_string(), pos);
    }

    pub fn set_hidden<P: PetWindow>(&mut self, hidden: bool, pets: &[P]) {
        self.hidden = hidden;
        for pet in pets {
            pet.set_visible(!hidden && !pet.state().away);
        }
    }

    /// The cat that a break reminder belongs to, or `None` while no cat is visible.
    pub fn visible_lead<P: PetWindow>(&self, pets: &[P]) -> Option<usize> {
        pets.iter()
            .position(|p| !p.state().away)
            .filter(|_| !self.hidden)
    }

    /// Whether the user can see this cat now.
    pub fn is_visible<P: PetWindow>(&self, pets: &[P], id: &str) -> bool {
        !self.hidden && is_present(pets, id)
    }

    // Fish treats

    pub fn move_fish<P: PetWindow>(&mut self, pet: &mut P, (nx, ny): (f32, f32)) -> bool {
        let eaten = pet.state_mut().motion.move_fish(nx, ny, self.now_ms());
        if eaten {
            self.hold_is_over = true;
            self.meow(&pet.state().id);
        }
        eaten
    }

    pub fn release_fish<P: PetWindow>(&mut self, pet: &mut P) {
        if pet.state_mut().motion.release_fish(self.now_ms()) {
            self.meow(&pet.state().id);
        }
    }

    // Sounds

    /// The cat stays quiet when it meowed a moment ago.
    fn meow(&mut self, id: &str) {
        let now = self.now_ms();
        if self.settings().hears_cats() && self.meows.may_start(id, now) {
            self.meow_now(id, now);
        }
    }

    fn meow_now(&mut self, id: &str, now: u64) {
        if let Some(length) = sfx::meow(id, self.settings().volume) {
            self.meows.started(id, now, length);
        }
    }

    /// Lets the user hear what they just chose in the panel.
    fn preview_sounds(&mut self, prev: &UserSettings, cat: &str) {
        let next = self.settings();
        let louder = prev.volume != next.volume;
        let typing = next.heard_typing();
        if louder {
            self.hear_sounds(cat);
        } else if typing != prev.heard_typing() {
            sfx::typing_sample(typing, next.volume);
        } else if next.hears_cats() && !prev.hears_cats() {
            self.preview_meow(cat);
        }
    }

    /// Plays the typing sound, or a meow when typing is silent.
    fn hear_sounds(&mut self, cat: &str) {
        let settings = self.settings();
        let typing = settings.heard_typing();
        if typing != TypingSound::Off {
            sfx::typing_sample(typing, settings.volume);
        } else if settings.hears_cats() {
            self.preview_meow(cat);
        }
    }

    fn preview_meow(&mut self, cat: &str) {
        let now = self.now_ms();
        if !self.meows.is_busy(now) {
            self.meow_now(cat, now);
        }
    }

    // Commands

    pub fn run_tray_command<P: PetWindow>(
        &mut self,
        command: TrayCommand,
        pets: &mut [P],
        panel: Option<&mut impl PanelWindow>,
    ) {
        let mut settings = self.settings().clone();
        command.change(&mut settings);
        match command {
            TrayCommand::ToggleHidden => {
                self.set_hidden(!self.hidden, pets);
                if let Some(panel) = panel.filter(|_| self.hidden) {
                    panel.hide();
                }
                return;
            }
            TrayCommand::OpenPanel => {
                if self.hidden {
                    self.set_hidden(false, pets);
                }
                self.open_panel = Some(lead(pets));
                // The panel cannot be reached from a cat that ignores clicks.
                settings.ghost_lock = false;
            }
            TrayCommand::ResetPositions => {
                self.positions.clear();
                self.rebuild = true;
                return;
            }
            TrayCommand::ToggleClickThrough
            | TrayCommand::ToggleAppTracking
            | TrayCommand::ToggleSound
            | TrayCommand::SwitchCorner => {}
        }
        self.change_settings(settings, pets, panel);
    }

    pub fn apply<P: PetWindow>(
        &mut self,
        action: PanelAction,
        pets: &mut [P],
        panel: &mut impl PanelWindow,
        near: impl Fn(Rect) -> Option<Rect>,
    ) {
        match action {
            PanelAction::None => {}
            PanelAction::Close => panel.hide(),
            PanelAction::HideCats => {
                self.set_hidden(true, pets);
                panel.hide();
            }
            PanelAction::FeedCat(only) => {
                let now = self.now_ms();
                for pet in pets.iter_mut().map(P::state_mut) {
                    if only.as_deref().is_none_or(|id| id == pet.id) {
                        pet.motion.feed(now);
                    }
                }
                // The panel opens beside the cats, so the falling fish can be seen.
                panel.repaint(&self.engine);
            }
            PanelAction::AlignCats => self.align(pets, near),
            PanelAction::ShareWeek => {
                if let Some(path) = panel.ui_mut().save_week_image(&self.engine.snapshot()) {
                    platform::reveal_file(&path);
                }
                panel.repaint(&self.engine);
            }
            PanelAction::ShowUpdates => {
                platform::open_link(NEWEST_VERSION);
                panel.repaint(&self.engine);
            }
            PanelAction::HearSounds => {
                if let Some(cat) = pets.get(lead(pets)) {
                    self.hear_sounds(&cat.state().id);
                }
                panel.repaint(&self.engine);
            }
            PanelAction::UpdateSettings(settings) => {
                let before = self.settings().clone();
                self.change_settings(settings, pets, Some(panel));
                if let Some(cat) = pets.get(lead(pets)) {
                    self.preview_sounds(&before, &cat.state().id);
                }
            }
        }
    }

    /// Lines the cats up beside one that is visible, so none lands behind a full-screen app.
    fn align<P: PetWindow>(&mut self, pets: &mut [P], near: impl Fn(Rect) -> Option<Rect>) {
        let lead = lead(pets);
        let Some(main) = pets.get(lead).map(P::rect) else {
            return;
        };
        let area = near(main).unwrap_or(self.area);
        let xs = layout::aligned_positions(main, area, pets.len() - 1);
        let order = std::iter::once(lead).chain((0..pets.len()).filter(|&i| i != lead));
        for (i, x) in order.zip(xs) {
            pets[i].move_to((x, main.top));
            self.positions
                .insert(pets[i].state().id.clone(), (x, main.top));
        }
    }

    /// Every change of a setting goes through here, from the panel and from the tray.
    fn change_settings<P: PetWindow>(
        &mut self,
        mut next: UserSettings,
        pets: &mut [P],
        panel: Option<&mut impl PanelWindow>,
    ) {
        let before = self.settings().clone();
        // When the system refuses, the switch stays where it was.
        if before.auto_start != next.auto_start
            && platform::set_auto_start(next.auto_start).is_err()
        {
            next.auto_start = before.auto_start;
        }
        self.engine.set_settings(next);
        let next = self.engine.settings();
        if before.corner != next.corner {
            self.positions.clear();
        }
        self.rebuild |= before.active_cats != next.active_cats
            || before.scale != next.scale
            || before.ghost_lock != next.ghost_lock
            || before.corner != next.corner;
        for pet in pets.iter_mut().map(P::state_mut) {
            let outfit = next.outfit(&pet.id);
            if before.outfit(&pet.id) != outfit || before.desk_skin != next.desk_skin {
                pet.motion.set_hat(outfit.hat.as_deref());
                pet.drawn = None;
            }
        }
        // A failure is reported by the save that follows within a minute.
        let _ = self.save();
        let Some(panel) = panel.filter(|panel| panel.is_visible()) else {
            return;
        };
        // Close the panel to show that the cats ignore clicks from now on.
        if self.settings().ghost_lock && !before.ghost_lock {
            panel.hide();
        } else {
            panel.ui_mut().mark_dirty();
            panel.repaint(&self.engine);
        }
    }

    pub fn load_past_days(&self, ui: &mut UiPanel) {
        let today = &self.engine.today().date;
        ui.set_past_days(self.store.days_before(today, 6, &self.unsaved_days).ok());
    }

    // Frames

    /// Reads what the user did since the last frame.
    pub fn poll_input<P: PetWindow>(&mut self, pets: &[P]) {
        self.poll_right_click(pets);
        let now = self.now_ms();
        // Nobody sees the cats behind a full-screen app, so they are quiet there too.
        let (typing, volume) = (self.settings().heard_typing(), self.settings().volume);
        let sound = typing != TypingSound::Off && !all_away(pets);
        // While nothing is shown or heard, wake up slowly instead of for every input.
        if sound || !self.is_paused(pets) {
            self.input.acknowledge();
        }
        let point = self.input.cursor_pos();
        if point != self.controls.cursor {
            self.controls.pointer(point, self.area, now);
            self.pointer_moved = true;
        }
        for tap in self.taps.try_iter() {
            let key = matches!(tap, TapKind::LeftPaw | TapKind::RightPaw);
            if sound && key && self.key_burst.is_heard(now) {
                sfx::key(typing, volume);
            }
            self.controls.event(tap, now);
        }
        self.holding = self.input.left_button_held();
        self.hold_is_over &= self.holding;
        let down = self.holding && !self.hold_is_over;
        self.controls.hold_button(down, now);
        self.controls.gamepad(self.input.gamepad_state(), now);
        self.controls.settle(now);
    }

    /// Click-through cats get no clicks of their own, but a right-click still opens the panel.
    fn poll_right_click<P: PetWindow>(&mut self, pets: &[P]) {
        let (count, (x, y)) = self.input.last_right_click();
        if count == self.last_right_click {
            return;
        }
        self.last_right_click = count;
        if self.settings().ghost_lock && !self.hidden {
            let clicked = |p: &P| {
                let state = p.state();
                !state.away && !state.faded && p.rect().contains(x, y)
            };
            self.open_panel = pets.iter().position(clicked).or(self.open_panel);
        }
    }

    fn is_paused<P: PetWindow>(&self, pets: &[P]) -> bool {
        self.hidden || all_away(pets)
    }

    /// Updates statistics, saves, and looks for full-screen apps. Runs once a second.
    pub fn tick<P: PetWindow>(
        &mut self,
        pets: &mut [P],
        mut panel: Option<&mut impl PanelWindow>,
        dragging: bool,
    ) -> Option<Tick> {
        let now = self.now_ms();
        if now < self.last_tick_ms + 1000 {
            return None;
        }
        let last = self.last_tick_ms;
        self.last_tick_ms = tick_time(last, now);
        let minute_passed = self.last_tick_ms / 60_000 != last / 60_000;

        let day_changed = self.start_new_day();
        self.watch_fullscreen(pets, dragging);
        self.count_second();
        // While no cat is visible the reminder waits, and comes when one is back.
        let lead = self
            .visible_lead(pets)
            .filter(|_| self.settings().break_reminder);
        let streak = self.engine.streak_seconds();
        let is_due = self.breaks.take_due(streak, lead.is_some());
        let break_due = lead.filter(|_| is_due);

        // A briefly locked file must not close the app. Keep the data and retry.
        self.save_old_days();
        let saves = if minute_passed {
            self.save_and_report()
        } else {
            SaveHealth::Unchanged
        };
        // Wait for the end of a drag instead of writing every step.
        if !dragging {
            // Tried again in a second.
            let _ = self.save_positions();
        }
        if self.store.take_show_request() {
            // Some Linux desktops show no tray icon, so this is the way to get the cats back.
            if cfg!(target_os = "linux") && self.settings().ghost_lock {
                self.run_tray_command(TrayCommand::OpenPanel, pets, panel.as_deref_mut());
            } else if self.hidden {
                self.set_hidden(false, pets);
            }
        }
        if let Some(panel) = panel.as_mut().filter(|p| p.is_visible()) {
            if day_changed || !panel.ui_mut().has_past_days() {
                self.load_past_days(panel.ui_mut());
            }
            panel.ui_mut().mark_dirty();
            panel.repaint(&self.engine);
        }
        Some(Tick { break_due, saves })
    }

    fn start_new_day(&mut self) -> bool {
        let next = self
            .store
            .change_day(self.engine.today(), &today(), &mut self.unsaved_days);
        let changed = next.is_some();
        if let Some(day) = next {
            self.engine.set_today(day);
        }
        changed
    }

    fn watch_fullscreen<P: PetWindow>(&mut self, pets: &mut [P], dragging: bool) {
        self.covered = if self.settings().hide_in_fullscreen {
            self.fullscreen.poll()
        } else {
            None
        };
        // Never pull a cat away while the user is holding it.
        if dragging {
            return;
        }
        for pet in pets {
            let away = self.is_covered(pet.rect());
            if away != pet.state().away {
                pet.state_mut().away = away;
                pet.set_visible(!self.hidden && !away);
            }
        }
    }

    fn count_second(&mut self) {
        if self.breaks.slept(SystemTime::now()) {
            self.engine.take_break();
        }
        let app = platform::sample_foreground_app(self.settings().smart_focus_consent);
        self.engine.tick(self.input.drain_delta(), app.as_ref());
    }

    fn save_and_report(&mut self) -> SaveHealth {
        let failed_before = self.failed_saves;
        self.failed_saves = if self.save().is_ok() {
            0
        } else {
            failed_before + 1
        };
        if self.failed_saves == FAILED_SAVES_BEFORE_WARNING {
            SaveHealth::Failing
        } else if self.failed_saves == 0 && failed_before >= FAILED_SAVES_BEFORE_WARNING {
            SaveHealth::Recovered
        } else {
            SaveHealth::Unchanged
        }
    }

    /// Moves every visible cat forward by `dt` seconds and draws what changed.
    /// An infinite `dt` jumps to the end of each motion.
    pub fn step<P: PetWindow>(&mut self, pets: &mut [P], dt: f32, held: Held) -> Activity {
        let now = self.now_ms();
        let paused = self.is_paused(pets);
        self.update_buddies(pets);
        let settings = self.engine.settings();
        let may_peek = settings.peek_with_ctrl && !paused && !held.any();
        let peeking = self.peek.update(may_peek && self.input.ctrl_held(), now);

        let (mut animating, mut ambient) = (false, false);
        let mut events = Vec::new();
        for (i, window) in pets.iter_mut().enumerate() {
            if self.hidden || window.state().away {
                continue;
            }
            let rect = window.rect();
            let (x, y) = self.controls.cursor;
            let faded = peeking && rect.contains(x, y);
            if faded != window.state().faded {
                window.set_click_through(faded || settings.ghost_lock);
            }
            let pet = window.state_mut();
            pet.faded = faded;
            animating |= pet.fade.step(faded, dt);

            let untouched = held.cat != Some(i) && held.fish != Some(i);
            if self.pointer_moved && untouched && !settings.ghost_lock && !faded {
                let (nx, ny) = rect.relative(x, y);
                pet.motion.hover(nx, ny, now);
            }
            let view = View {
                drag: held.cat == Some(i),
                buddy: self.buddies[i].1,
                follow: settings.follow_cursor,
                place: rect,
                mood: self.engine.mood(),
                focused: self.engine.is_deep_work(),
            };
            let pose = pet.motion.step(&self.controls, now, dt, view);
            events.push((pet.id.clone(), pose.petting, pet.motion.take_moments()));
            animating |= pet.motion.animating && !pet.motion.ambient;
            ambient |= pet.motion.ambient;

            let alpha = pet.fade.alpha();
            let same = |(drawn, a): &(Pose, u8)| *a == alpha && pose.looks_like(drawn);
            // Drawing can fail briefly while the display changes. The next step retries.
            if !pet.drawn.as_ref().is_some_and(same) && window.paint(pose, alpha, settings).is_ok()
            {
                window.state_mut().drawn = Some((pose, alpha));
            }
        }
        self.pointer_moved = false;
        for (id, petting, moments) in events {
            if petting {
                self.meow(&id);
            }
            self.engine.record_moments(&id, moments);
        }

        if animating {
            Activity::Animating
        } else if ambient {
            Activity::Ambient
        } else if paused {
            Activity::Resting(250)
        } else if !self.holding && now.saturating_sub(self.controls.activity) < 750 {
            Activity::Resting(16)
        } else {
            Activity::Resting(60)
        }
    }

    /// Cats look at neighbours, which only changes when one of them moves.
    fn update_buddies<P: PetWindow>(&mut self, pets: &[P]) {
        let unchanged = self.rects.len() == pets.len()
            && self
                .rects
                .iter()
                .zip(pets)
                .all(|((id, rect), pet)| *id == pet.state().id && *rect == pet.rect());
        if !unchanged {
            self.rects.clear();
            self.rects
                .extend(pets.iter().map(|p| (p.state().id.clone(), p.rect())));
            self.buddies = layout::compute_buddy_directions(&self.rects, 48);
        }
    }
}

/// Counts the keys that sound at about the same time.
#[derive(Default)]
struct KeyBurst {
    since_ms: u64,
    keys: u32,
}

impl KeyBurst {
    fn is_heard(&mut self, now: u64) -> bool {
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
