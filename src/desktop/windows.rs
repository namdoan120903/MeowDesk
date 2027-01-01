//! Native `tao` window wrappers for the desktop (macOS/Linux) app: cat pets, settings panel,
//! and break reminder nudge.

use std::{
    io,
    time::{Duration, Instant},
};

use meodesk::{
    art::{Painter, Pose},
    domain::{engine::CompanionEngine, types::UserSettings},
    platform::{layout, Rect},
    ui::{
        render_break_nudge, UiPanel, NUDGE_LOGICAL_H, NUDGE_LOGICAL_W, PANEL_LOGICAL_H,
        PANEL_LOGICAL_W,
    },
};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    window::{CursorIcon, Window, WindowBuilder},
};

#[cfg(target_os = "macos")]
use meodesk::platform;
#[cfg(target_os = "macos")]
use tao::platform::macos::WindowBuilderExtMacOS;
#[cfg(target_os = "linux")]
use tao::platform::unix::WindowBuilderExtUnix;

use super::{surface::NativeSurface, Target};
use crate::session::{PanelWindow, PetState, PetWindow, NUDGE_TIME};

/// A hidden, borderless, transparent window that stays on top. Only one with `focus` takes the
/// keyboard away from the app that the user works in.
pub(super) fn build_window(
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
pub(super) fn device(side: i32, scale: f64) -> u32 {
    (f64::from(side) * scale).round().max(1.) as u32
}

pub(super) struct Pet {
    pub(super) state: PetState,
    pub(super) window: Window,
    pub(super) surface: NativeSurface,
    pub(super) art: Painter,
    pub(super) pos: (i32, i32),
    pub(super) size: (i32, i32),
    /// Device pixels per logical pixel, which the picture was made for.
    pub(super) scale: f64,
    /// A new window has no picture, so it stays hidden until the first one is ready.
    pub(super) painted: bool,
}

impl Pet {
    /// Makes sharp pictures again after the cat came to a display with another scale.
    pub(super) fn follow_scale(&mut self) {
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

pub(super) struct Panel {
    pub(super) window: Window,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub(super) pos: (i32, i32),
    pub(super) surface: NativeSurface,
    pub(super) ui: UiPanel,
    pub(super) visible: bool,
    pub(super) shown_since: Instant,
    pub(super) hidden_since: Instant,
    #[cfg(target_os = "linux")]
    pub(super) focused_since: Option<Instant>,
    /// When something else took the focus, after the panel had it for a while.
    #[cfg(target_os = "linux")]
    pub(super) unfocused_since: Option<Instant>,
    /// Accumulated scroll lines from GTK3 (`Up`/`Down`/`Smooth`), bypassing `tao`'s 0.0 wheel bug.
    #[cfg(target_os = "linux")]
    pub(super) scroll_lines: std::rc::Rc<std::cell::Cell<f32>>,
    pub(super) cursor: (f32, f32),
    /// Gets the focus back when the panel closes.
    #[cfg(target_os = "macos")]
    pub(super) before: Option<platform::FocusedApp>,
}

impl Panel {
    pub(super) fn create(target: &Target) -> io::Result<Self> {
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
    pub(super) fn is_new(&self) -> bool {
        self.shown_since.elapsed() < Duration::from_millis(400)
    }

    #[cfg(target_os = "linux")]
    pub(super) fn rect(&self) -> Rect {
        let (x, y) = self.pos;
        Rect::new(x, y, x + PANEL_LOGICAL_W as i32, y + PANEL_LOGICAL_H as i32)
    }

    pub(super) fn show(
        &mut self,
        pets: &[Pet],
        cat: usize,
        area: Rect,
        engine: &CompanionEngine,
    ) {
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

pub(super) struct Nudge {
    /// Id of the cat it belongs to.
    pub(super) cat: String,
    pub(super) window: Window,
    /// Holds the picture for as long as the window is open.
    _surface: NativeSurface,
    pub(super) expires_at: Instant,
}

impl Nudge {
    pub(super) fn show(target: &Target, cat: &Pet, area: Rect) -> io::Result<Self> {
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
