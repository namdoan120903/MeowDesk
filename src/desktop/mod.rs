//! The macOS and Linux app: `tao` events in, transparent windows out.

mod surface;
mod tray;

use std::{
    io,
    time::{Duration, Instant},
};

use meodesk::{
    art::{Painter, Pose},
    domain::{engine::CompanionEngine, types::UserSettings},
    platform::{layout, Rect},
    ui::{
        render_break_nudge, PanelAction, UiPanel, NUDGE_LOGICAL_H, NUDGE_LOGICAL_W,
        PANEL_LOGICAL_H, PANEL_LOGICAL_W,
    },
};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event::{ElementState, Event, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopWindowTarget},
    keyboard::KeyCode,
    window::{Window, WindowBuilder},
};
use tray_icon::menu::MenuId;

#[cfg(target_os = "macos")]
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS, WindowBuilderExtMacOS};
#[cfg(target_os = "linux")]
use tao::platform::unix::WindowBuilderExtUnix;

use self::{
    surface::NativeSurface,
    tray::{MenuChoice, Tray},
};
use crate::session::{
    Activity, Held, PanelWindow, PetState, PetWindow, Session, NUDGE_TIME, REOPEN_DELAY_MS,
    SCROLL_STEP,
};

type Target = EventLoopWindowTarget<MenuId>;

const FRAME: Duration = Duration::from_millis(16);
/// The system moves a dragged window by itself, so a recent move is the sign of a drag.
const DRAG_ENDS_AFTER: Duration = Duration::from_secs(1);

/// A borderless, transparent window that stays on top.
fn build_window(
    target: &Target,
    title: &str,
    (w, h): (f64, f64),
    pos: (i32, i32),
    visible: bool,
    shadow: bool,
) -> io::Result<Window> {
    let builder = WindowBuilder::new()
        .with_title(title)
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top(true)
        .with_resizable(false)
        .with_visible(visible)
        .with_inner_size(LogicalSize::new(w, h))
        .with_position(LogicalPosition::new(pos.0, pos.1));
    #[cfg(target_os = "macos")]
    let builder = builder.with_has_shadow(shadow);
    #[cfg(target_os = "linux")]
    let builder = {
        let _ = shadow; // The window manager decides.
        builder.with_skip_taskbar(true)
    };
    builder.build(target).map_err(io::Error::other)
}

struct Pet {
    state: PetState,
    window: Window,
    surface: NativeSurface,
    art: Painter,
    pos: (i32, i32),
    size: (i32, i32),
}

impl Pet {
    /// Position inside the cat, from 0 to 1.
    fn relative(&self, position: tao::dpi::PhysicalPosition<f64>) -> (f32, f32) {
        let p = position.to_logical::<f32>(self.window.scale_factor());
        (p.x / self.size.0 as f32, p.y / self.size.1 as f32)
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
        // Not every Wayland compositor supports this. The cat then stays clickable.
        let _ = self.window.set_ignore_cursor_events(on);
    }

    fn paint(&mut self, pose: Pose, alpha: u8, settings: &UserSettings) -> io::Result<()> {
        let id = &self.state.id;
        self.art
            .draw(id, &settings.outfit(id), pose, settings.desk_skin);
        if alpha == u8::MAX {
            self.surface.present(&self.window, &self.art.pixels);
        } else {
            // Premultiplied pixels fade by scaling every channel.
            let mut picture = self.art.pixels.clone();
            for v in picture.data_mut() {
                *v = (u16::from(*v) * u16::from(alpha) / 255) as u8;
            }
            self.surface.present(&self.window, &picture);
        }
        Ok(())
    }
}

struct Panel {
    window: Window,
    surface: NativeSurface,
    ui: UiPanel,
    visible: bool,
    cursor: (f32, f32),
}

impl Panel {
    fn create(target: &Target) -> io::Result<Self> {
        let size = (f64::from(PANEL_LOGICAL_W), f64::from(PANEL_LOGICAL_H));
        let window = build_window(target, "MeowDesk · Settings", size, (0, 0), false, true)?;
        Ok(Self {
            surface: NativeSurface::attach(&window),
            ui: UiPanel::new(window.scale_factor() as f32),
            window,
            visible: false,
            cursor: (0., 0.),
        })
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
        self.window.set_outer_position(LogicalPosition::new(x, y));
        self.repaint(engine);
        self.visible = true;
        self.window.set_visible(true);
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
            self.ui.on_pointer_leave();
            self.window.set_visible(false);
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
        let size = (f64::from(NUDGE_LOGICAL_W), f64::from(NUDGE_LOGICAL_H));
        let pos = layout::nudge_origin(cat.rect(), area, size.0 as i32, size.1 as i32);
        let window = build_window(target, "MeowDesk · Break", size, pos, true, true)?;
        let mut surface = NativeSurface::attach(&window);
        surface.present(&window, &render_break_nudge(window.scale_factor() as f32));
        Ok(Self {
            cat: cat.state.id.clone(),
            window,
            _surface: surface,
            expires_at: Instant::now() + NUDGE_TIME,
        })
    }
}

/// The monitor under the center of `r`, or `None` when it was unplugged.
fn area_near(target: &Target, primary: Rect, r: Rect) -> Option<Rect> {
    if r.is_centered_in(&primary) {
        return Some(primary);
    }
    let main = target.primary_monitor();
    target
        .available_monitors()
        .filter(|m| main.as_ref() != Some(m))
        .map(|m| {
            let scale = m.scale_factor();
            let pos = m.position().to_logical::<i32>(scale);
            let size = m.size().to_logical::<i32>(scale);
            Rect::new(pos.x, pos.y, pos.x + size.width, pos.y + size.height)
        })
        .find(|area| r.is_centered_in(area))
}

struct App {
    session: Session,
    pets: Vec<Pet>,
    panel: Option<Panel>,
    nudge: Option<Nudge>,
    tray: Option<Tray>,
    fish: Option<usize>,
    /// The cursor inside the cat that saw it last, from 0 to 1.
    pet_cursor: (f32, f32),
    last_move: Option<Instant>,
    reopen_after_ms: u64,
    last_frame: Option<Instant>,
}

pub fn run() -> io::Result<()> {
    #[cfg_attr(target_os = "linux", allow(unused_mut))]
    let mut event_loop = EventLoopBuilder::<MenuId>::with_user_event().build();
    #[cfg(target_os = "macos")]
    event_loop.set_activation_policy(ActivationPolicy::Accessory);

    let Some(session) = Session::open()? else {
        return Ok(());
    };
    let mut app = App {
        session,
        pets: Vec::new(),
        panel: None,
        nudge: None,
        tray: Tray::new(event_loop.create_proxy()),
        fish: None,
        pet_cursor: (0., 0.),
        last_move: None,
        reopen_after_ms: 0,
        last_frame: None,
    };
    event_loop.run(move |event, target, flow| app.handle(event, target, flow))
}

impl App {
    fn handle(&mut self, event: Event<'_, MenuId>, target: &Target, flow: &mut ControlFlow) {
        if self.session.rebuild {
            self.create_pets(target);
        }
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
                    self.handle_panel_event(event, target);
                    true
                } else if let Some(cat) = self.pets.iter().position(|p| p.window.id() == window_id)
                {
                    self.handle_pet_event(cat, event)
                } else {
                    true
                }
            }
            Event::UserEvent(id) => self.handle_menu(&id),
            Event::LoopDestroyed => {
                // The app is closing, so there is nobody left to tell about a failure.
                let _ = self.session.close();
                return;
            }
            Event::MainEventsCleared => true,
            _ => return,
        };
        if !stay {
            *flow = ControlFlow::Exit;
            return;
        }
        if let Some(cat) = self.session.open_panel.take() {
            self.toggle_panel(cat, target);
        }
        self.session.poll_input(&self.pets);
        self.tick(target);
        let wait = self.draw_frame();
        *flow = ControlFlow::WaitUntil(Instant::now() + wait);
    }

    fn create_pets(&mut self, target: &Target) {
        self.session.rebuild = false;
        self.pets.clear();
        self.fish = None;
        let size = self.session.cat_size();
        let primary = meodesk::platform::query_primary_work_area().unwrap_or(self.session.area);
        let places = self
            .session
            .place_cats(size, |r| area_near(target, primary, r));
        for (i, (id, pos)) in places.into_iter().enumerate() {
            let logical = (f64::from(size.0), f64::from(size.1));
            let Ok(window) = build_window(target, "MeowDesk", logical, pos, true, false) else {
                continue;
            };
            let dpi = window.scale_factor();
            let pixels = |side: i32| (f64::from(side) * dpi).round().max(1.) as u32;
            let rect = Rect::new(pos.0, pos.1, pos.0 + size.0, pos.1 + size.1);
            let pet = Pet {
                state: self.session.new_pet_state(i, id, rect),
                surface: NativeSurface::attach(&window),
                art: Painter::new(pixels(size.0), pixels(size.1)),
                window,
                pos,
                size,
            };
            pet.set_click_through(self.session.settings().ghost_lock);
            if self.session.hidden || pet.state.away {
                pet.set_visible(false);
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

    fn handle_panel_event(&mut self, event: WindowEvent, target: &Target) {
        let Some(panel) = &mut self.panel else {
            return;
        };
        let engine = &self.session.engine;
        match event {
            WindowEvent::CloseRequested | WindowEvent::Focused(false) => {
                if panel.visible {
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
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                let (x, y) = panel.cursor;
                let action = panel.ui.on_click(x, y, &engine.snapshot());
                if action == PanelAction::None && panel.ui.is_dirty() {
                    panel.repaint(engine);
                }
                let primary = self.session.area;
                let near = |r| area_near(target, primary, r);
                self.session.apply(action, &mut self.pets, panel, near);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let distance = match delta {
                    MouseScrollDelta::LineDelta(_, lines) => lines * SCROLL_STEP,
                    MouseScrollDelta::PixelDelta(pixels) => pixels.y as f32,
                    _ => 0.,
                };
                if panel.ui.on_scroll(distance) {
                    panel.repaint(engine);
                }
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
            WindowEvent::CursorMoved { position, .. } => {
                self.pet_cursor = pet.relative(position);
                if self.fish == Some(cat) && self.session.move_fish(pet, self.pet_cursor) {
                    self.fish = None;
                }
            }
            WindowEvent::MouseInput { state, button, .. } => match (button, state) {
                (MouseButton::Left, ElementState::Pressed) => {
                    let (x, y) = self.pet_cursor;
                    if pet.state.motion.try_grab_fish(x, y) {
                        self.fish = Some(cat);
                    } else {
                        // The system may refuse when the button is already up again.
                        let _ = pet.window.drag_window();
                    }
                }
                (MouseButton::Left, ElementState::Released) => {
                    if let Some(cat) = self.fish.take() {
                        self.session.release_fish(&mut self.pets[cat]);
                    }
                }
                (MouseButton::Right, ElementState::Released) => {
                    self.session.open_panel = Some(cat);
                }
                _ => {}
            },
            WindowEvent::Moved(position) => {
                let p = position.to_logical::<f64>(pet.window.scale_factor());
                let pos = (p.x.round() as i32, p.y.round() as i32);
                if pos != pet.pos {
                    pet.pos = pos;
                    self.session.remember_position(&pet.state.id, pos);
                    self.last_move = Some(Instant::now());
                }
            }
            _ => {}
        }
        true
    }

    /// Returns false when the user chose to quit.
    fn handle_menu(&mut self, id: &MenuId) -> bool {
        match self.tray.as_ref().and_then(|t| t.choice(id)) {
            Some(MenuChoice::Quit) => return false,
            Some(MenuChoice::Command(command)) => {
                self.session
                    .run_tray_command(command, &mut self.pets, self.panel.as_mut());
            }
            None => {}
        }
        true
    }

    fn toggle_panel(&mut self, cat: usize, target: &Target) {
        if let Some(panel) = self.panel.as_mut().filter(|p| p.visible) {
            panel.hide();
            return;
        }
        if self.session.now_ms() < self.reopen_after_ms || cat >= self.pets.len() {
            return;
        }
        if self.panel.is_none() {
            self.panel = Panel::create(target).ok();
        }
        if let Some(panel) = &mut self.panel {
            let area = area_near(target, self.session.area, self.pets[cat].rect())
                .unwrap_or(self.session.area);
            self.session.load_past_days(&mut panel.ui);
            panel.show(&self.pets, cat, area, &self.session.engine);
        }
    }

    /// The once-a-second work.
    fn tick(&mut self, target: &Target) {
        // A cat that is held still does not move, but it is still in the user's hand.
        if self.last_move.is_some() {
            let held = self.session.input.left_button_held();
            self.last_move = self
                .last_move
                .filter(|t| t.elapsed() < DRAG_ENDS_AFTER)
                .map(|t| if held { Instant::now() } else { t });
        }
        let dragging = self.fish.is_some() || self.last_move.is_some();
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
            let area = area_near(target, self.session.area, rect).unwrap_or(self.session.area);
            self.nudge = Nudge::show(target, &self.pets[cat], area).ok();
        }
    }

    /// Draws one frame. Returns how long to wait for the next one.
    fn draw_frame(&mut self) -> Duration {
        // The reminder leaves with its cat, or it would cover a full-screen app.
        self.nudge.take_if(|n| {
            Instant::now() >= n.expires_at || !self.session.is_visible(&self.pets, &n.cat)
        });
        let frame = Instant::now();
        let dt = self
            .last_frame
            .replace(frame)
            .map_or(FRAME, |last| frame.duration_since(last))
            .as_secs_f32();
        // The system drags windows by itself, so the session only hears about the fish.
        let held = Held {
            cat: None,
            fish: self.fish,
        };
        match self.session.step(&mut self.pets, dt, held) {
            Activity::Animating => FRAME,
            Activity::Ambient => Duration::from_millis(50),
            Activity::Resting(ms) => {
                self.last_frame = None;
                Duration::from_millis(ms.into())
            }
        }
    }
}
