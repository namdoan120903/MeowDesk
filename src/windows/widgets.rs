//! Native Win32 layered window wrappers for the Windows app: cat pets, settings panel,
//! break reminder nudge, and DPI scaling helpers.

use std::{io, time::Instant};

use meodesk::{
    art::{Painter, Pose},
    domain::{engine::CompanionEngine, types::UserSettings},
    platform::{layout, Rect},
    ui::{render_break_nudge, UiPanel},
};
use resvg::tiny_skia::Pixmap;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    UI::{
        HiDpi::{GetDpiForSystem, GetDpiForWindow},
        WindowsAndMessaging::{
            SetForegroundWindow, SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SW_HIDE,
            SW_SHOW, SW_SHOWNOACTIVATE, WS_EX_NOACTIVATE,
        },
    },
};

use super::{layered::LayeredWindow, NUDGE_CLASS, PANEL_CLASS};
use crate::session::{PanelWindow, PetState, PetWindow, NUDGE_TIME};

pub(super) fn system_scale() -> f32 {
    // SAFETY: no preconditions.
    let dpi = unsafe { GetDpiForSystem() };
    dpi as f32 / 96.
}

pub(super) fn window_scale(hwnd: HWND) -> f32 {
    // SAFETY: returns 0 only for an invalid handle.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi > 0 {
        dpi as f32 / 96.
    } else {
        system_scale()
    }
}

pub(super) fn scaled_size((w, h): (i32, i32), scale: f32) -> (u32, u32) {
    (
        (w as f32 * scale).round().max(1.) as u32,
        (h as f32 * scale).round().max(1.) as u32,
    )
}

pub(super) fn clamp_to_area((x, y): (i32, i32), (w, h): (u32, u32), area: Rect) -> (i32, i32) {
    let (w, h) = (w as i32, h as i32);
    (
        x.clamp(area.left, (area.right - w).max(area.left)),
        y.clamp(area.top, (area.bottom - h).max(area.top)),
    )
}

/// Whether the user wants animations, from the accessibility settings.
pub(super) fn animations_enabled() -> bool {
    let mut enabled = 1_i32;
    // SAFETY: this action writes one BOOL to the pointer.
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0) };
    enabled != 0
}

pub(super) fn size_of_picture(picture: &Pixmap) -> (u32, u32) {
    (picture.width(), picture.height())
}

pub(super) struct Pet {
    pub(super) state: PetState,
    pub(super) window: LayeredWindow,
    pub(super) art: Painter,
    pub(super) scale: f32,
    /// A new window has no picture, so it stays hidden until the first one is ready.
    pub(super) painted: bool,
}

impl Pet {
    pub(super) fn rescale(&mut self, logical: (i32, i32), scale: f32) -> io::Result<()> {
        let size = scaled_size(logical, scale);
        self.window.resize(size)?;
        self.art = Painter::new(size.0, size.1);
        self.scale = scale;
        self.state.drawn = None;
        Ok(())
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
        self.window.rect()
    }

    fn move_to(&mut self, pos: (i32, i32)) {
        self.window.move_to(pos);
    }

    fn set_visible(&self, visible: bool) {
        let command = if visible { SW_SHOWNOACTIVATE } else { SW_HIDE };
        self.window.show(command);
    }

    fn set_click_through(&self, on: bool) {
        self.window.set_click_through(on);
    }

    fn paint(&mut self, pose: Pose, alpha: u8, settings: &UserSettings) -> io::Result<()> {
        let id = &self.state.id;
        self.art
            .draw(id, &settings.outfit(id), pose, settings.desk_skin);
        self.window.present(&self.art.pixels, alpha)?;
        if !self.painted {
            self.painted = true;
            self.set_visible(true);
        }
        Ok(())
    }
}

pub(super) struct Panel {
    pub(super) window: LayeredWindow,
    pub(super) ui: UiPanel,
    pub(super) visible: bool,
    pub(super) hidden_since: Instant,
}

impl Panel {
    pub(super) fn create() -> io::Result<Self> {
        let ui = UiPanel::new(system_scale());
        let size = size_of_picture(ui.pixels());
        let title = "MeowDesk · Settings";
        Ok(Self {
            window: LayeredWindow::create(PANEL_CLASS, title, 0, size, (0, 0))?,
            ui,
            visible: false,
            hidden_since: Instant::now(),
        })
    }

    pub(super) fn show(
        &mut self,
        pets: &[Pet],
        cat: usize,
        area: Rect,
        engine: &CompanionEngine,
    ) -> io::Result<()> {
        let scale = window_scale(pets[cat].window.handle());
        if (scale - self.ui.dpi()).abs() > 0.01 {
            self.ui.set_dpi(scale);
            self.window.resize(size_of_picture(self.ui.pixels()))?;
        }
        let others: Vec<_> = pets
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != cat)
            .map(|(_, p)| p.rect())
            .collect();
        let (w, h) = size_of_picture(self.ui.pixels());
        let pos = layout::panel_origin(pets[cat].rect(), area, w as i32, h as i32, &others);
        self.window.set_pos(pos);
        self.present(engine)?;
        self.visible = true;
        self.window.show(SW_SHOW);
        // SAFETY: the window is alive. Focus is what lets a click elsewhere close the panel.
        unsafe { SetForegroundWindow(self.window.handle()) };
        Ok(())
    }

    pub(super) fn present(&mut self, engine: &CompanionEngine) -> io::Result<()> {
        self.ui.render(&engine.snapshot());
        self.window.present(self.ui.pixels(), 255)
    }

    /// Mouse position in panel units.
    pub(super) fn local(&self, l: LPARAM) -> (f32, f32) {
        let x = (l & 0xFFFF) as i16;
        let y = ((l >> 16) & 0xFFFF) as i16;
        (f32::from(x) / self.ui.dpi(), f32::from(y) / self.ui.dpi())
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
            self.ui.on_pointer_leave();
            self.window.show(SW_HIDE);
        }
    }

    fn repaint(&mut self, engine: &CompanionEngine) {
        // Drawing can fail briefly while the display changes. The next repaint retries.
        let _ = self.present(engine);
    }
}

pub(super) struct Nudge {
    /// Id of the cat it belongs to.
    pub(super) cat: String,
    pub(super) window: LayeredWindow,
    pub(super) expires_at: Instant,
}

impl Nudge {
    pub(super) fn show(cat: &Pet, area: Rect) -> io::Result<Self> {
        let picture = render_break_nudge(window_scale(cat.window.handle()));
        let size = size_of_picture(&picture);
        let pos = layout::nudge_origin(cat.rect(), area, size.0 as i32, size.1 as i32);
        let title = "MeowDesk · Break";
        let mut window = LayeredWindow::create(NUDGE_CLASS, title, WS_EX_NOACTIVATE, size, pos)?;
        window.present(&picture, 255)?;
        window.show(SW_SHOWNOACTIVATE);
        Ok(Self {
            cat: cat.state.id.clone(),
            window,
            expires_at: Instant::now() + NUDGE_TIME,
        })
    }
}
