//! The macOS and Linux app: `tao` events in, transparent windows out.

mod clock;
mod surface;
mod tray;

use std::{
    io,
    time::{Duration, Instant},
};

use meodesk::{
    art::{Painter, Pose},
    domain::{engine::CompanionEngine, types::UserSettings},
    platform::{self, layout, Rect},
    ui::{
        render_break_nudge, PanelAction, UiPanel, NUDGE_LOGICAL_H, NUDGE_LOGICAL_W,
        PANEL_LOGICAL_H, PANEL_LOGICAL_W,
    },
};
#[cfg(not(target_os = "linux"))]
use tao::event::MouseScrollDelta;
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event::{ElementState, Event, MouseButton, StartCause, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    keyboard::KeyCode,
    window::{CursorIcon, Window, WindowBuilder},
};

#[cfg(target_os = "macos")]
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS, WindowBuilderExtMacOS};
#[cfg(target_os = "linux")]
use tao::platform::unix::WindowBuilderExtUnix;

use self::{
    clock::Clock,
    surface::NativeSurface,
    tray::{MenuChoice, Tray, TrayEvent},
};
use crate::session::{
    Activity, Held, PanelWindow, PetState, PetWindow, Session, NUDGE_TIME, REOPEN_DELAY_MS,
    SCROLL_STEP,
};

type Target = EventLoopWindowTarget<TrayEvent>;

const DESTROY_HIDDEN_PANEL_AFTER: Duration = Duration::from_secs(60);

/// A hidden, borderless, transparent window that stays on top. Only one with `focus` takes the
/// keyboard away from the app that the user works in.
fn build_window(
    target: &Target,
    title: &str,
    (w, h): (i32, i32),
    pos: (i32, i32),
    focus: bool,
) -> io::Result<Window> {
    let builder = WindowBuilder::new()
        .with_title(title)
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top(true)
        .with_visible_on_all_workspaces(true)
        .with_resizable(false)
        .with_visible(false)
        .with_focused(focus)
        .with_focusable(focus)
        .with_inner_size(LogicalSize::new(w, h))
        .with_position(LogicalPosition::new(pos.0, pos.1));
    #[cfg(target_os = "macos")]
    let builder = builder.with_has_shadow(false);
    #[cfg(target_os = "linux")]
    let builder = builder.with_skip_taskbar(true);
    let window = builder.build(target).map_err(io::Error::other)?;
    #[cfg(target_os = "macos")]
    NativeSurface::raise(&window, focus);
    Ok(window)
}

/// Device pixels for a length in logical ones.
fn device(side: i32, scale: f64) -> u32 {
    (f64::from(side) * scale).round().max(1.) as u32
}

struct Pet {
    state: PetState,
    window: Window,
    surface: NativeSurface,
    art: Painter,
    pos: (i32, i32),
    size: (i32, i32),
    /// Device pixels per logical pixel, which the picture was made for.
    scale: f64,
    /// A new window has no picture, so it stays hidden until the first one is ready.
    painted: bool,
}

impl Pet {
    /// Makes sharp pictures again after the cat came to a display with another scale.
    fn follow_scale(&mut self) {
        let scale = self.window.scale_factor();
        if (scale - self.scale).abs() > 0.01 {
            self.scale = scale;
            self.art = Painter::new(device(self.size.0, scale), device(self.size.1, scale));
            self.state.drawn = None;
        }
    }
}

impl PetWindow for Pet {
    fn state(&self) -> &PetState {
        &self.state
    }

    fn state_mut(&mut self) -> &mut PetState {
        &mut self.state
    }

    fn rect(&self) -> Rect {
        let (x, y) = self.pos;
        Rect::new(x, y, x + self.size.0, y + self.size.1)
    }

    fn move_to(&mut self, pos: (i32, i32)) {
        self.pos = pos;
        self.window
            .set_outer_position(LogicalPosition::new(pos.0, pos.1));
    }

    fn set_visible(&self, visible: bool) {
        self.window.set_visible(visible);
        if visible {
            // Some window managers choose a new place for a window that is shown again.
            self.window
                .set_outer_position(LogicalPosition::new(self.pos.0, self.pos.1));
        }
    }

    fn set_click_through(&self, on: bool) {
        self.surface.set_click_through(&self.window, on);
    }

    fn paint(&mut self, pose: Pose, alpha: u8, settings: &UserSettings) -> io::Result<()> {
        let id = &self.state.id;
        self.art
            .draw(id, &settings.outfit(id), pose, settings.desk_skin);
        self.surface
            .present_with_alpha(&self.window, &self.art.pixels, alpha);
        if !self.painted {
            self.painted = true;
            self.set_visible(true);
        }
        Ok(())
    }
}

struct Panel {
    window: Window,
    pos: (i32, i32),
    surface: NativeSurface,
    ui: UiPanel,
    visible: bool,
    shown_since: Instant,
    hidden_since: Instant,
    #[cfg(target_os = "linux")]
    focused_since: Option<Instant>,
    /// When something else took the focus, after the panel had it for a while.
    #[cfg(target_os = "linux")]
    unfocused_since: Option<Instant>,
    /// Accumulated scroll lines from GTK3 (`Up`/`Down`/`Smooth`), bypassing `tao`'s 0.0 wheel bug.
    #[cfg(target_os = "linux")]
    scroll_lines: std::rc::Rc<std::cell::Cell<f32>>,
    cursor: (f32, f32),
    /// Gets the focus back when the panel closes.
    #[cfg(target_os = "macos")]
    before: Option<platform::FocusedApp>,
}

impl Panel {
    fn create(target: &Target) -> io::Result<Self> {
        let size = (PANEL_LOGICAL_W as i32, PANEL_LOGICAL_H as i32);
        let window = build_window(target, "MeowDesk · Settings", size, (0, 0), true)?;
        #[cfg(target_os = "linux")]
        let scroll_lines = {
            NativeSurface::focus_when_shown(&window);
            NativeSurface::watch_scroll(&window)
        };
        Ok(Self {
            surface: NativeSurface::attach(&window, size, false),
            ui: UiPanel::new(window.scale_factor() as f32),
            window,
            pos: (0, 0),
            visible: false,
            shown_since: Instant::now(),
            hidden_since: Instant::now(),
            #[cfg(target_os = "linux")]
            focused_since: None,
            #[cfg(target_os = "linux")]
            unfocused_since: None,
            #[cfg(target_os = "linux")]
            scroll_lines,
            cursor: (0., 0.),
            #[cfg(target_os = "macos")]
            before: None,
        })
    }

    /// Whether it opened so recently that nobody can want it closed yet.
    fn is_new(&self) -> bool {
        self.shown_since.elapsed() < Duration::from_millis(400)
    }

    #[cfg(target_os = "linux")]
    fn rect(&self) -> Rect {
        let (x, y) = self.pos;
        Rect::new(x, y, x + PANEL_LOGICAL_W as i32, y + PANEL_LOGICAL_H as i32)
    }

    fn show(&mut self, pets: &[Pet], cat: usize, area: Rect, engine: &CompanionEngine) {
        let others: Vec<_> = pets
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != cat)
            .map(|(_, p)| p.rect())
            .collect();
        let (w, h) = (PANEL_LOGICAL_W as i32, PANEL_LOGICAL_H as i32);
        let (x, y) = layout::panel_origin(pets[cat].rect(), area, w, h, &others);
        self.pos = (x, y);
        self.window.set_outer_position(LogicalPosition::new(x, y));
        self.repaint(engine);
        self.visible = true;
        self.shown_since = Instant::now();
        #[cfg(target_os = "linux")]
        {
            self.focused_since = None;
            self.unfocused_since = None;
        }
        #[cfg(target_os = "macos")]
        {
            self.before = platform::FocusedApp::now();
        }
        self.window.set_visible(true);
        // Some window managers choose a new place for a window that is shown again.
        self.window.set_outer_position(LogicalPosition::new(x, y));
        self.window.set_focus();
    }
}

impl PanelWindow for Panel {
    fn ui_mut(&mut self) -> &mut UiPanel {
        &mut self.ui
    }

    fn is_visible(&self) -> bool {
        self.visible
    }

    fn hide(&mut self) {
        if self.visible {
            self.visible = false;
            self.hidden_since = Instant::now();
            #[cfg(target_os = "linux")]
            self.scroll_lines.set(0.0);
            self.ui.on_pointer_leave();
            self.window.set_visible(false);
            #[cfg(target_os = "macos")]
            if let Some(app) = self.before.take() {
                app.restore();
            }
        }
    }

    fn repaint(&mut self, engine: &CompanionEngine) {
        self.ui.set_dpi(self.window.scale_factor() as f32);
        self.ui.render(&engine.snapshot());
        self.surface.present(&self.window, self.ui.pixels());
    }
}

struct Nudge {
    /// Id of the cat it belongs to.
    cat: String,
    window: Window,
    /// Holds the picture for as long as the window is open.
    _surface: NativeSurface,
    expires_at: Instant,
}

impl Nudge {
    fn show(target: &Target, cat: &Pet, area: Rect) -> io::Result<Self> {
        let size = (NUDGE_LOGICAL_W as i32, NUDGE_LOGICAL_H as i32);
        let pos = layout::nudge_origin(cat.rect(), area, size.0, size.1);
        let window = build_window(target, "MeowDesk · Break", size, pos, false)?;
        window.set_cursor_icon(CursorIcon::Hand);
        let mut surface = NativeSurface::attach(&window, size, true);
        surface.present(&window, &render_break_nudge(window.scale_factor() as f32));
        window.set_visible(true);
        window.set_outer_position(LogicalPosition::new(pos.0, pos.1));
        Ok(Self {
            cat: cat.state.id.clone(),
            window,
            _surface: surface,
            expires_at: Instant::now() + NUDGE_TIME,
        })
    }
}

/// What changes when a monitor is plugged in, taken away, or set up differently.
type Displays = Vec<((i32, i32), (u32, u32), f64)>;

fn displays(target: &Target) -> Displays {
    target
        .available_monitors()
        .map(|m| {
            let (at, size) = (m.position(), m.size());
            ((at.x, at.y), (size.width, size.height), m.scale_factor())
        })
        .collect()
}

fn refresh_rate(target: &Target) -> f32 {
    let monitor = target.primary_monitor();
    let monitor = monitor.or_else(|| target.available_monitors().next());
    let rates = monitor.map(|m| {
        m.video_modes()
            .map(|mode| f32::from(mode.refresh_rate()))
            .fold(0., f32::max)
    });
    rates.unwrap_or(0.)
}

/// A cat being dragged, and where on the cat the cursor grabbed it.
struct Drag {
    cat: usize,
    grab: (i32, i32),
    grip: Grip,
}

/// How long the user has been holding a cat or a fish.
#[derive(Clone, Copy)]
struct Grip {
    since: Instant,
    /// The window heard that the button went up.
    released: bool,
}

impl Grip {
    fn new() -> Self {
        Self {
            since: Instant::now(),
            released: false,
        }
    }

    /// Whether it is over. Ask this before reading where the cursor is, because then that is
    /// where the mouse let go. The release can also happen where this app does not see it.
    fn is_over(self, input: &platform::PlatformInputHook) -> bool {
        // The input thread needs a moment to see the button as well.
        let is_new = !self.released && self.since.elapsed() < Duration::from_millis(100);
        !is_new && !input.left_button_held()
    }
}

/// Watches GTK screen signals on Linux so `tick()` only queries XRandR monitors when a display
/// is actually plugged in, unplugged, or resized.
#[cfg(target_os = "linux")]
struct DisplayWatch {
    dirty: std::rc::Rc<std::cell::Cell<bool>>,
    signals: Option<(
        gtk::gdk::Screen,
        gtk::glib::SignalHandlerId,
        gtk::glib::SignalHandlerId,
    )>,
}

#[cfg(target_os = "linux")]
impl DisplayWatch {
    fn new() -> Self {
        let dirty = std::rc::Rc::new(std::cell::Cell::new(false));
        let signals = gtk::gdk::Screen::default().map(|screen| {
            let d1 = dirty.clone();
            let s1 = screen.connect_monitors_changed(move |_| d1.set(true));
            let d2 = dirty.clone();
            let s2 = screen.connect_size_changed(move |_| d2.set(true));
            (screen, s1, s2)
        });
        Self { dirty, signals }
    }

    fn take_dirty(&self) -> bool {
        // If no GDK screen was available at startup, fall back to checking as before.
        self.signals.is_none() || self.dirty.replace(false)
    }
}

#[cfg(target_os = "linux")]
impl Drop for DisplayWatch {
    fn drop(&mut self) {
        use gtk::prelude::ObjectExt;
        if let Some((screen, s1, s2)) = self.signals.take() {
            screen.disconnect(s1);
            screen.disconnect(s2);
        }
    }
}

struct App {
    session: Session,
    pets: Vec<Pet>,
    panel: Option<Panel>,
    nudge: Option<Nudge>,
    tray: Option<Tray>,
    proxy: EventLoopProxy<TrayEvent>,
    drag: Option<Drag>,
    /// The cat whose fish the user holds.
    fish: Option<(usize, Grip)>,
    reopen_after_ms: u64,
    animations: bool,
    displays: Displays,
    #[cfg(target_os = "linux")]
    display_watch: DisplayWatch,
    clock: Clock,
    last_frame: Option<Instant>,
    /// The next frame starts then, however many events come before.
    due: Option<Instant>,
    #[cfg(target_os = "linux")]
    alarm: clock::Alarm,
    /// Whether the current frame needs smooth VSync pacing.
    #[cfg(target_os = "linux")]
    vsync: bool,
    /// How many clicks there were until the last frame.
    #[cfg(target_os = "linux")]
    presses: u32,
    #[cfg(target_os = "macos")]
    refreshes: clock::Refreshes,
}

pub fn run() -> io::Result<()> {
    #[cfg(target_os = "linux")]
    platform::prefer_x11();
    #[cfg_attr(target_os = "linux", allow(unused_mut))]
    let mut event_loop = EventLoopBuilder::<TrayEvent>::with_user_event().build();
    #[cfg(target_os = "macos")]
    {
        event_loop.set_activation_policy(ActivationPolicy::Accessory);
        event_loop.set_activate_ignoring_other_apps(false);
    }

    let Some(session) = Session::open()? else {
        return Ok(());
    };
    #[cfg(target_os = "linux")]
    platform::hear_quit_signals();
    let mut app = App {
        session,
        pets: Vec::new(),
        panel: None,
        nudge: None,
        tray: None,
        proxy: event_loop.create_proxy(),
        drag: None,
        fish: None,
        reopen_after_ms: 0,
        animations: platform::animations_enabled(),
        displays: displays(&event_loop),
        #[cfg(target_os = "linux")]
        display_watch: DisplayWatch::new(),
        clock: Clock::new(refresh_rate(&event_loop)),
        last_frame: None,
        due: None,
        #[cfg(target_os = "linux")]
        alarm: clock::Alarm::default(),
        #[cfg(target_os = "linux")]
        vsync: false,
        #[cfg(target_os = "linux")]
        presses: 0,
        #[cfg(target_os = "macos")]
        refreshes: clock::Refreshes::new(),
    };
    event_loop.run(move |event, target, flow| app.handle(event, target, flow))
}

impl App {
    fn handle(&mut self, event: Event<'_, TrayEvent>, target: &Target, flow: &mut ControlFlow) {
        let stay = match event {
            Event::WindowEvent {
                window_id, event, ..
            } => {
                if self
                    .nudge
                    .as_ref()
                    .is_some_and(|n| n.window.id() == window_id)
                {
                    self.handle_nudge_event(&event);
                    true
                } else if self
                    .panel
                    .as_ref()
                    .is_some_and(|p| p.window.id() == window_id)
                {
                    self.handle_panel_event(event);
                    true
                } else if let Some(cat) = self.pets.iter().position(|p| p.window.id() == window_id)
                {
                    self.handle_pet_event(cat, event)
                } else {
                    true
                }
            }
            // macOS wants the tray icon to be made after the loop has started.
            Event::NewEvents(StartCause::Init) => {
                self.tray = Tray::new(self.proxy.clone());
                true
            }
            Event::UserEvent(event) => self.handle_tray(event),
            Event::LoopDestroyed => {
                // The app is closing, so there is nobody left to tell about a failure.
                let _ = self.session.close();
                return;
            }
            // One frame for all the events that came together.
            Event::MainEventsCleared => {
                #[cfg(target_os = "linux")]
                if platform::asked_to_quit() {
                    *flow = ControlFlow::Exit;
                    return;
                }
                self.update(target);
                let due = self.due.unwrap_or_else(Instant::now);
                #[cfg(target_os = "linux")]
                {
                    let area = (!self.session.hidden)
                        .then(|| {
                            self.pets
                                .iter()
                                .find(|p| p.painted && !p.state.away)
                                .map(|p| p.surface.drawing_area())
                        })
                        .flatten()
                        .or_else(|| {
                            self.panel
                                .as_ref()
                                .filter(|p| p.visible)
                                .map(|p| p.surface.drawing_area())
                        });
                    self.alarm.schedule(due, area, self.vsync);
                }
                #[cfg(target_os = "macos")]
                self.refreshes.run(self.last_frame.is_some());
                *flow = ControlFlow::WaitUntil(due);
                true
            }
            _ => true,
        };
        if !stay {
            *flow = ControlFlow::Exit;
        }
    }

    /// One round of the main loop, after all events were handled.
    fn update(&mut self, target: &Target) {
        let now = Instant::now();
        #[cfg(target_os = "linux")]
        let panel_scrolled = self
            .panel
            .as_mut()
            .filter(|p| p.visible)
            .is_some_and(|panel| {
                let lines = panel.scroll_lines.replace(0.0);
                if lines != 0.0 {
                    panel.ui.on_scroll(lines * SCROLL_STEP);
                    true
                } else {
                    false
                }
            });
        #[cfg(not(target_os = "linux"))]
        let panel_scrolled = false;
        // A moving mouse sends events much faster than anyone can see frames. When resting or
        // ambient on Linux, fresh input wakes the loop immediately so key sounds and paws react
        // without waiting for the rest of the sleep interval.
        #[cfg(target_os = "linux")]
        let wake_now = panel_scrolled || (self.session.input.take_input_pending() && !self.vsync);
        #[cfg(not(target_os = "linux"))]
        let wake_now = panel_scrolled;
        if self.last_frame.is_some()
            && !wake_now
            && self.due.is_some_and(|due| !self.clock.is_time(now, due))
        {
            return;
        }
        if self.session.rebuild {
            self.create_pets(target);
        }
        if let Some(cat) = self.session.open_panel.take() {
            self.toggle_panel(cat, target);
        }
        self.session.poll_input(&self.pets);
        self.follow_drag();
        self.follow_fish();
        #[cfg(target_os = "linux")]
        self.watch_panel();
        self.tick(target);
        self.pets.iter_mut().for_each(Pet::follow_scale);
        self.draw_frame(now);
        let held = self.held();
        let cursor = self.session.input.cursor_pos();
        for (i, pet) in self.pets.iter().enumerate() {
            // The one in the hand must hear when it is let go.
            if held.cat != Some(i) && held.fish != Some(i) {
                let at = pet.rect().relative(cursor.0, cursor.1);
                pet.surface.follow(&pet.window, &pet.art.pixels, at);
            }
        }
    }

    fn held(&self) -> Held {
        Held {
            cat: self.drag.as_ref().map(|d| d.cat),
            fish: self.fish.map(|(cat, _)| cat),
        }
    }

    /// Moves the cat that the user holds.
    fn follow_drag(&mut self) {
        let Some(Drag { cat, grab, grip }) = self.drag else {
            return;
        };
        let is_over = grip.is_over(&self.session.input);
        let (x, y) = self.session.input.cursor_pos();
        let pos = (x - grab.0, y - grab.1);
        let pet = &mut self.pets[cat];
        if pos != pet.pos {
            pet.move_to(pos);
            self.session.remember_position(&pet.state.id, pos);
        }
        if is_over {
            self.let_go();
        }
    }

    /// Moves the fish that the user holds. The window is no help here: on Linux it reports the
    /// top left corner for every place outside of it, and the fish would jump there.
    fn follow_fish(&mut self) {
        let Some((cat, grip)) = self.fish else {
            return;
        };
        let is_over = grip.is_over(&self.session.input);
        let (x, y) = self.session.input.cursor_pos();
        let pet = &mut self.pets[cat];
        let at = pet.rect().relative(x, y);
        if self.session.move_fish(pet, at) {
            self.fish = None;
        } else if is_over {
            self.let_go();
        }
    }

    /// Ends the drag of a cat or a fish.
    fn let_go(&mut self) {
        if let Some((cat, _)) = self.fish.take() {
            self.session.release_fish(&mut self.pets[cat]);
        }
        self.drag = None;
    }

    fn create_pets(&mut self, target: &Target) {
        self.session.rebuild = false;
        #[cfg(target_os = "linux")]
        self.alarm.stop_vsync();
        self.pets.clear();
        self.drag = None;
        self.fish = None;
        let size = self.session.cat_size();
        let places = self.session.place_cats(size, platform::work_area_near);
        for (i, (id, pos)) in places.into_iter().enumerate() {
            let Ok(window) = build_window(target, "MeowDesk", size, pos, false) else {
                continue;
            };
            window.set_cursor_icon(CursorIcon::Hand);
            let scale = window.scale_factor();
            let rect = Rect::new(pos.0, pos.1, pos.0 + size.0, pos.1 + size.1);
            let pet = Pet {
                state: self.session.new_pet_state(i, id, rect),
                surface: NativeSurface::attach(&window, size, true),
                art: Painter::new(device(size.0, scale), device(size.1, scale)),
                window,
                pos,
                size,
                scale,
                painted: false,
            };
            // Without a tray icon there would be no way to turn this off again.
            if self.session.settings().ghost_lock && self.tray.is_some() {
                pet.set_click_through(true);
            }
            self.pets.push(pet);
        }
    }

    fn handle_nudge_event(&mut self, event: &WindowEvent) {
        let clicked = matches!(
            event,
            WindowEvent::MouseInput {
                state: ElementState::Released,
                ..
            }
        );
        if clicked || matches!(event, WindowEvent::CloseRequested) {
            self.nudge = None;
        }
    }

    /// Closes the panel when the user goes on to something else. On Linux an input method or the
    /// window manager can take the focus for a moment, or never give it, so losing it does not
    /// mean that by itself.
    #[cfg(target_os = "linux")]
    fn watch_panel(&mut self) {
        const GONE: Duration = Duration::from_millis(150);
        let presses = self.session.input.presses();
        let clicked = std::mem::replace(&mut self.presses, presses) != presses;
        let Some(panel) = self.panel.as_mut().filter(|p| p.visible) else {
            return;
        };
        let left = panel.unfocused_since.is_some_and(|at| at.elapsed() >= GONE);
        let (x, y) = self.session.input.cursor_pos();
        // The click that opened the panel from the tray may only be counted now.
        let clicked_elsewhere = clicked
            && !panel.is_new()
            && !panel.rect().contains(x, y)
            && !self.pets.iter().any(|p| p.rect().contains(x, y));
        if left || clicked_elsewhere {
            panel.hide();
            self.reopen_after_ms = self.session.now_ms() + REOPEN_DELAY_MS;
        }
    }

    fn handle_panel_event(&mut self, event: WindowEvent) {
        let Some(panel) = &mut self.panel else {
            return;
        };
        let engine = &self.session.engine;
        #[cfg_attr(target_os = "linux", allow(unreachable_patterns))]
        match event {
            #[cfg(target_os = "linux")]
            WindowEvent::Focused(focused) => {
                const STEADY: Duration = Duration::from_millis(400);
                let had_it = panel.focused_since.take();
                panel.unfocused_since = None;
                if focused {
                    panel.focused_since = Some(Instant::now());
                } else if had_it.is_some_and(|at| at.elapsed() >= STEADY) {
                    panel.unfocused_since = Some(Instant::now());
                } else if panel.visible && panel.is_new() {
                    NativeSurface::focus(&panel.window);
                }
            }
            // The window manager can choose another place.
            #[cfg(target_os = "linux")]
            WindowEvent::Moved(position) if panel.visible => {
                let p = position.to_logical::<f64>(panel.window.scale_factor());
                panel.pos = (p.x.round() as i32, p.y.round() as i32);
            }
            WindowEvent::CloseRequested | WindowEvent::Focused(false) => {
                if panel.visible {
                    // The user already chose where the focus goes.
                    #[cfg(target_os = "macos")]
                    {
                        panel.before = None;
                    }
                    panel.hide();
                    self.reopen_after_ms = self.session.now_ms() + REOPEN_DELAY_MS;
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = position.to_logical::<f32>(panel.window.scale_factor());
                panel.cursor = (p.x, p.y);
                if panel.ui.on_pointer_move(p.x, p.y) {
                    panel.repaint(engine);
                }
            }
            WindowEvent::CursorLeft { .. } => {
                if panel.ui.on_pointer_leave() {
                    panel.repaint(engine);
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => panel.ui.on_press(panel.cursor.0, panel.cursor.1),
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                let (x, y) = panel.cursor;
                let action = panel.ui.on_click(x, y, &engine.snapshot());
                if action == PanelAction::None && panel.ui.is_dirty() {
                    panel.repaint(engine);
                }
                self.session
                    .apply(action, &mut self.pets, panel, platform::work_area_near);
            }
            // On Linux, `Panel::scroll_lines` handles GTK3 scroll directly (`Up`/`Down`/`Smooth`).
            #[cfg(not(target_os = "linux"))]
            WindowEvent::MouseWheel { delta, .. } => {
                let distance = match delta {
                    MouseScrollDelta::LineDelta(_, lines) => lines * SCROLL_STEP,
                    MouseScrollDelta::PixelDelta(pixels) => {
                        pixels.to_logical::<f32>(panel.window.scale_factor()).y
                    }
                    _ => 0.,
                };
                panel.ui.on_scroll(distance);
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && event.physical_key == KeyCode::Escape =>
            {
                panel.hide();
            }
            _ => {}
        }
    }

    /// Returns false when the app should quit.
    fn handle_pet_event(&mut self, cat: usize, event: WindowEvent) -> bool {
        let pet = &mut self.pets[cat];
        match event {
            WindowEvent::CloseRequested => return false,
            WindowEvent::MouseInput { state, button, .. } => match (button, state) {
                (MouseButton::Left, ElementState::Pressed) => {
                    // The window hears no movement while clicks pass through it.
                    let at = self.session.input.cursor_pos();
                    let (x, y) = pet.rect().relative(at.0, at.1);
                    if pet.state.motion.try_grab_fish(x, y) {
                        self.fish = Some((cat, Grip::new()));
                    } else {
                        let (x, y) = self.session.input.cursor_pos();
                        let grab = (x - pet.pos.0, y - pet.pos.1);
                        self.drag = Some(Drag {
                            cat,
                            grab,
                            grip: Grip::new(),
                        });
                        // The next frame shows it at once.
                        self.due = None;
                    }
                }
                (MouseButton::Left, ElementState::Released) => {
                    let drag = self.drag.as_mut().map(|drag| &mut drag.grip);
                    if let Some(grip) = drag.or(self.fish.as_mut().map(|(_, grip)| grip)) {
                        // The next frame brings the cat or the fish to where the mouse is, and
                        // ends this.
                        grip.released = true;
                        self.due = None;
                    }
                }
                // With click-through on, the session hears the right-clicks. A cat still gets them
                // as well when there is no tray icon, and two of them would close the panel again.
                (MouseButton::Right, ElementState::Released)
                    if !self.session.settings().ghost_lock =>
                {
                    self.session.open_panel = Some(cat);
                }
                _ => {}
            },
            // The window manager can move a window as well.
            WindowEvent::Moved(position) if self.drag.is_none() => {
                let p = position.to_logical::<f64>(pet.window.scale_factor());
                let pos = (p.x.round() as i32, p.y.round() as i32);
                if pos != pet.pos && pet.painted {
                    pet.pos = pos;
                    if self.session.input.left_button_held() {
                        self.session.remember_position(&pet.state.id, pos);
                    }
                }
            }
            _ => {}
        }
        true
    }

    /// Returns false when the user chose to quit.
    fn handle_tray(&mut self, event: TrayEvent) -> bool {
        match self.tray.as_ref().and_then(|t| t.choice(&event)) {
            Some(MenuChoice::Quit) => return false,
            Some(MenuChoice::Command(command)) => {
                self.session
                    .run_tray_command(command, &mut self.pets, self.panel.as_mut());
            }
            Some(MenuChoice::Open) if self.session.hidden => {
                self.session.set_hidden(false, &self.pets);
            }
            Some(MenuChoice::Open) => {
                self.session.open_panel = Some(self.session.visible_lead(&self.pets).unwrap_or(0));
            }
            None => {}
        }
        true
    }

    fn toggle_panel(&mut self, cat: usize, target: &Target) {
        if let Some(panel) = self.panel.as_mut().filter(|p| p.visible) {
            // One click can arrive twice.
            if !panel.is_new() {
                panel.hide();
            }
            return;
        }
        if self.session.now_ms() < self.reopen_after_ms || cat >= self.pets.len() {
            return;
        }
        if self.panel.is_none() {
            self.panel = Panel::create(target).ok();
        }
        if let Some(panel) = &mut self.panel {
            let area = platform::work_area_near(self.pets[cat].rect()).unwrap_or(self.session.area);
            self.session.load_past_days(&mut panel.ui);
            panel.show(&self.pets, cat, area, &self.session.engine);
        }
    }

    /// The once-a-second work.
    fn tick(&mut self, target: &Target) {
        let dragging = self.held().any();
        let tick = self
            .session
            .tick(&mut self.pets, self.panel.as_mut(), dragging);
        if let Some(tray) = &mut self.tray {
            tray.sync(self.session.settings(), self.session.hidden);
        }
        let Some(tick) = tick else {
            return;
        };
        if let Some(tray) = &self.tray {
            tray.show_health(tick.saves);
        }
        if let Some(cat) = tick.break_due {
            let rect = self.pets[cat].rect();
            let area = platform::work_area_near(rect).unwrap_or(self.session.area);
            self.nudge = Nudge::show(target, &self.pets[cat], area).ok();
        }
        let unused =
            |p: &Panel| !p.visible && p.hidden_since.elapsed() >= DESTROY_HIDDEN_PANEL_AFTER;
        if self.panel.as_ref().is_some_and(unused) {
            self.panel = None;
        }
        self.animations = platform::animations_enabled();
        #[cfg(target_os = "linux")]
        let check_displays = self.display_watch.take_dirty();
        #[cfg(not(target_os = "linux"))]
        let check_displays = true;
        if check_displays {
            let displays = displays(target);
            if displays != self.displays {
                self.displays = displays;
                self.clock = Clock::new(refresh_rate(target));
                #[cfg(target_os = "macos")]
                {
                    self.refreshes = clock::Refreshes::new();
                }
                // A monitor may be gone, and with it the place of a cat.
                self.session.rebuild = true;
            }
        }
    }

    /// Draws one frame, and decides when the next one starts.
    fn draw_frame(&mut self, now: Instant) {
        // The reminder leaves with its cat, or it would cover a full-screen app.
        self.nudge.take_if(|n| {
            Instant::now() >= n.expires_at || !self.session.is_visible(&self.pets, &n.cat)
        });
        let elapsed = self
            .last_frame
            .replace(now)
            .map_or(self.clock.frame(), |last| now.duration_since(last))
            .as_secs_f32();
        let dt = if self.animations {
            elapsed
        } else {
            f32::INFINITY
        };
        let scrolling = self
            .panel
            .as_mut()
            .is_some_and(|p| p.visible && p.ui.glide(dt));
        if let Some(panel) = self.panel.as_mut().filter(|_| scrolling) {
            panel.repaint(&self.session.engine);
        }
        let held = self.held();
        let activity = self.session.step(&mut self.pets, dt, held);
        #[cfg(target_os = "linux")]
        {
            self.vsync = scrolling || matches!(activity, Activity::Animating);
        }
        let due = match activity {
            _ if scrolling => self.clock.next(now, true),
            // Dragging follows the cursor at the full refresh rate.
            Activity::Animating => self.clock.next(now, held.any()),
            Activity::Ambient => {
                // Input may start the next frame earlier.
                now + Duration::from_millis(50)
            }
            Activity::Resting(ms) => {
                self.last_frame = None;
                now + Duration::from_millis(ms.into())
            }
        };
        self.due = Some(due);
    }
}
