//! The Windows app: window messages in, layered windows out.

mod layered;
mod pacer;
mod tray;

use std::{
    cell::RefCell,
    io,
    ptr::{null, null_mut},
    rc::{Rc, Weak},
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
    time::{Duration, Instant},
};

use meodesk::{
    art::{Painter, Pose},
    domain::{engine::CompanionEngine, types::UserSettings},
    platform::{layout, work_area_near, Rect},
    ui::{render_break_nudge, PanelAction, UiPanel},
};
use resvg::tiny_skia::Pixmap;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Controls::WM_MOUSELEAVE,
        HiDpi::{
            GetDpiForSystem, GetDpiForWindow, SetProcessDpiAwarenessContext,
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        },
        Input::KeyboardAndMouse::{
            GetCapture, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
            VK_ESCAPE,
        },
        WindowsAndMessaging::{
            DefWindowProcW, DispatchMessageW, MessageBoxW, MsgWaitForMultipleObjectsEx,
            PeekMessageW, PostMessageW, PostQuitMessage, RegisterWindowMessageW,
            SetForegroundWindow, SystemParametersInfoW, TranslateMessage, IDC_ARROW, IDC_HAND,
            MB_ICONERROR, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT,
            SPI_GETCLIENTAREAANIMATION, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, WM_ACTIVATE, WM_APP,
            WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENDSESSION, WM_KEYDOWN, WM_LBUTTONDOWN,
            WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONUP, WM_SETTINGCHANGE,
            WS_EX_NOACTIVATE,
        },
    },
};

use self::{
    layered::{register_class, wide, LayeredWindow},
    pacer::{refresh_period, Pacer},
    tray::{MenuChoice, Tray, TRAY_MESSAGE},
};
use crate::{
    session::{
        Activity, Held, PanelWindow, PetState, PetWindow, SaveHealth, Session, NUDGE_TIME,
        REOPEN_DELAY_MS, SCROLL_STEP,
    },
    tray_menu::SAVE_WARNING,
};

const PET_CLASS: &str = "MeoDeskNative";
const PANEL_CLASS: &str = "MeoDeskPanel";
const NUDGE_CLASS: &str = "MeoDeskNudge";

/// Posted to a cat window. The `wParam` is one of the `PET_*` values.
const PET_EVENT: u32 = WM_APP + 2;
const PET_RIGHT_CLICK: WPARAM = 0;
const PET_TRAY_MENU: WPARAM = 1;
const PET_TRAY_CLICK: WPARAM = 2;
/// Posted to the panel or the break reminder when it should close.
const DISMISS: u32 = WM_APP + 3;
/// Posted to a cat window when it moves onto a monitor with a different DPI. `wParam` is the DPI.
const PET_DPI: u32 = WM_APP + 4;

const DESTROY_HIDDEN_PANEL_AFTER: Duration = Duration::from_secs(60);
/// Set in the `wParam` of mouse messages while the main button is down.
const MK_LBUTTON: WPARAM = 1;

/// Id of the message that Explorer sends to everyone after it restarted.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

// An open menu or message box runs its own message loop, which loses posted messages.
// These must not get lost, so the next round of the main loop looks at them instead.
static TRAY_LOST: AtomicBool = AtomicBool::new(false);
static DISPLAY_CHANGED: AtomicBool = AtomicBool::new(false);
static SETTINGS_CHANGED: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// For the few messages that need an answer before the window procedure returns.
    static APP: RefCell<Weak<RefCell<App>>> = const { RefCell::new(Weak::new()) };
}

/// Windows may end this process as soon as it has the answer to its last message.
fn save_before_shutdown() {
    let Some(app) = APP.with_borrow(Weak::upgrade) else {
        return;
    };
    // The app is only busy in the middle of a system call. Then the last regular save has to do.
    if let Ok(mut app) = app.try_borrow_mut() {
        // Nobody is left to hear about a failure.
        let _ = app.session.save_everything();
    };
}

fn post(window: HWND, message: u32, value: WPARAM) {
    // SAFETY: posting has no preconditions, and a window that is gone only makes it fail.
    unsafe { PostMessageW(window, message, value, 0) };
}

/// Passes a message to the default handler.
fn default_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: called only by window procedures, with the arguments Windows gave them.
    unsafe { DefWindowProcW(h, m, w, l) }
}

extern "system" fn pet_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        // SAFETY: no preconditions.
        WM_CLOSE => unsafe { PostQuitMessage(0) },
        WM_RBUTTONUP => post(h, PET_EVENT, PET_RIGHT_CLICK),
        TRAY_MESSAGE => match l as u32 {
            WM_RBUTTONUP => post(h, PET_EVENT, PET_TRAY_MENU),
            WM_LBUTTONUP => post(h, PET_EVENT, PET_TRAY_CLICK),
            _ => {}
        },
        WM_DISPLAYCHANGE => DISPLAY_CHANGED.store(true, Ordering::Relaxed),
        WM_DPICHANGED => post(h, PET_DPI, w & 0xFFFF),
        WM_SETTINGCHANGE => {
            SETTINGS_CHANGED.store(true, Ordering::Relaxed);
            return default_proc(h, m, w, l);
        }
        WM_ENDSESSION if w != 0 => save_before_shutdown(),
        _ => {
            if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) {
                TRAY_LOST.store(true, Ordering::Relaxed);
            }
            return default_proc(h, m, w, l);
        }
    }
    0
}

extern "system" fn panel_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let deactivated = m == WM_ACTIVATE && w & 0xFFFF == 0;
    if m == WM_CLOSE || deactivated {
        post(h, DISMISS, 0);
        return 0;
    }
    default_proc(h, m, w, l)
}

extern "system" fn nudge_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if matches!(m, WM_LBUTTONUP | WM_RBUTTONUP | WM_CLOSE) {
        post(h, DISMISS, 0);
        return 0;
    }
    default_proc(h, m, w, l)
}

fn system_scale() -> f32 {
    // SAFETY: no preconditions.
    let dpi = unsafe { GetDpiForSystem() };
    dpi as f32 / 96.
}

fn window_scale(hwnd: HWND) -> f32 {
    // SAFETY: returns 0 only for an invalid handle.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi > 0 {
        dpi as f32 / 96.
    } else {
        system_scale()
    }
}

fn scaled_size((w, h): (i32, i32), scale: f32) -> (u32, u32) {
    (
        (w as f32 * scale).round().max(1.) as u32,
        (h as f32 * scale).round().max(1.) as u32,
    )
}

fn clamp_to_area((x, y): (i32, i32), (w, h): (u32, u32), area: Rect) -> (i32, i32) {
    let (w, h) = (w as i32, h as i32);
    (
        x.clamp(area.left, (area.right - w).max(area.left)),
        y.clamp(area.top, (area.bottom - h).max(area.top)),
    )
}

/// Whether the user wants animations, from the accessibility settings.
fn animations_enabled() -> bool {
    let mut enabled = 1_i32;
    // SAFETY: this action writes one BOOL to the pointer.
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0) };
    enabled != 0
}

fn size_of_picture(picture: &Pixmap) -> (u32, u32) {
    (picture.width(), picture.height())
}

struct Pet {
    state: PetState,
    window: LayeredWindow,
    art: Painter,
    scale: f32,
    /// A new window has no picture, so it stays hidden until the first one is ready.
    painted: bool,
}

impl Pet {
    fn rescale(&mut self, logical: (i32, i32), scale: f32) -> io::Result<()> {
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

struct Panel {
    window: LayeredWindow,
    ui: UiPanel,
    visible: bool,
    hidden_since: Instant,
}

impl Panel {
    fn create() -> io::Result<Self> {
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

    fn show(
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

    fn present(&mut self, engine: &CompanionEngine) -> io::Result<()> {
        self.ui.render(&engine.snapshot());
        self.window.present(self.ui.pixels(), 255)
    }

    /// Mouse position in panel units.
    fn local(&self, l: LPARAM) -> (f32, f32) {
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

struct Nudge {
    /// Id of the cat it belongs to.
    cat: String,
    window: LayeredWindow,
    expires_at: Instant,
}

impl Nudge {
    fn show(cat: &Pet, area: Rect) -> io::Result<Self> {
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

/// A cat being dragged, and where on the cat the cursor grabbed it.
struct Drag {
    cat: usize,
    grab: (i32, i32),
}

struct App {
    session: Session,
    pets: Vec<Pet>,
    panel: Option<Panel>,
    nudge: Option<Nudge>,
    tray: Tray,
    /// The user asked for the tray menu, which belongs to this window.
    open_menu: Option<HWND>,
    drag: Option<Drag>,
    fish: Option<usize>,
    reopen_after_ms: u64,
    animations: bool,
    /// Reported seconds per refresh. Used for the first frame after a rest.
    period: f32,
    pacer: Pacer,
    last_frame: Option<Instant>,
    /// The compositor blocked the last wait, so it is setting the pace.
    synced: bool,
}

pub fn run() -> io::Result<()> {
    let result = run_app();
    if let Err(e) = &result {
        // Release builds have no console, so an error would otherwise be invisible.
        show_error(&format!("MeowDesk stopped because of an error:\n{e}"));
    }
    result
}

fn show_error(text: &str) {
    let (text, title) = (wide(text), wide("MeowDesk"));
    // SAFETY: both strings are null-terminated and outlive the call.
    unsafe { MessageBoxW(null_mut(), text.as_ptr(), title.as_ptr(), MB_ICONERROR) };
}

fn run_app() -> io::Result<()> {
    // SAFETY: called before any window exists, and the string outlives its call.
    let taskbar_created = unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        RegisterWindowMessageW(wide("TaskbarCreated").as_ptr())
    };
    TASKBAR_CREATED.store(taskbar_created, Ordering::Relaxed);
    register_class(PET_CLASS, Some(pet_proc), IDC_HAND)?;
    register_class(PANEL_CLASS, Some(panel_proc), IDC_ARROW)?;
    register_class(NUDGE_CLASS, Some(nudge_proc), IDC_HAND)?;

    let Some(session) = Session::open()? else {
        return Ok(());
    };
    let period = refresh_period();
    let app = Rc::new(RefCell::new(App {
        session,
        pets: Vec::new(),
        panel: None,
        nudge: None,
        tray: Tray::new(),
        open_menu: None,
        drag: None,
        fish: None,
        reopen_after_ms: 0,
        animations: animations_enabled(),
        period,
        pacer: Pacer::new(period),
        last_frame: None,
        synced: false,
    }));
    APP.set(Rc::downgrade(&app));
    let result = run_loop(&app);
    // Save even when the loop failed.
    let saved = app.borrow_mut().session.close();
    result.and(saved)
}

fn run_loop(app: &RefCell<App>) -> io::Result<()> {
    loop {
        // Window procedures run while messages are fetched, so the app is not borrowed then.
        while let Some(message) = next_message() {
            if !app.borrow_mut().handle_message(&message) {
                return Ok(());
            }
            let open_menu = app.borrow_mut().open_menu.take();
            if open_menu.is_some_and(|window| !show_tray_menu(app, window)) {
                return Ok(());
            }
        }
        app.borrow_mut().update()?;
    }
}

/// Returns false when the user chose to quit.
fn show_tray_menu(app: &RefCell<App>, window: HWND) -> bool {
    let (settings, hidden) = {
        let session = &app.borrow().session;
        (session.settings().clone(), session.hidden)
    };
    // The app is not borrowed while the menu is open, so a shutdown can still save.
    match tray::ask(window, &settings, hidden) {
        Some(MenuChoice::Quit) => return false,
        Some(MenuChoice::Command(command)) => {
            let app = &mut *app.borrow_mut();
            app.session
                .run_tray_command(command, &mut app.pets, app.panel.as_mut());
        }
        None => {}
    }
    true
}

fn next_message() -> Option<MSG> {
    // SAFETY: zero is valid for every field of a message.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    // SAFETY: `msg` is a live local, and null selects all windows of this thread.
    let is_waiting = unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0;
    is_waiting.then_some(msg)
}

impl App {
    /// One round of the main loop, after all messages were handled.
    fn update(&mut self) -> io::Result<()> {
        if DISPLAY_CHANGED.swap(false, Ordering::Relaxed) {
            self.period = refresh_period();
            self.pacer = Pacer::new(self.period);
            self.last_frame = None;
            // A monitor may be gone, and with it the place of a cat.
            self.session.rebuild = true;
        }
        if SETTINGS_CHANGED.swap(false, Ordering::Relaxed) {
            self.animations = animations_enabled();
        }
        if TRAY_LOST.swap(false, Ordering::Relaxed) && self.tray.add() {
            self.allow_click_through();
        }
        // Another window took the mouse away and may get the end of the click.
        // SAFETY: no preconditions.
        if self.held().any() && unsafe { GetCapture() }.is_null() {
            self.let_go();
        }
        if self.session.rebuild {
            self.create_pets()?;
        }
        if let Some(cat) = self.session.open_panel.take() {
            self.toggle_panel(cat);
        }
        self.session.poll_input(&self.pets);
        self.tick();
        self.draw_frame();
        Ok(())
    }

    fn create_pets(&mut self) -> io::Result<()> {
        self.session.rebuild = false;
        self.pets.clear();
        self.drag = None;
        self.fish = None;
        let logical = self.session.cat_size();
        let initial_scale = system_scale();
        let size = scaled_size(logical, initial_scale);
        let places = self
            .session
            .place_cats((size.0 as i32, size.1 as i32), work_area_near);
        let mut failure = None;
        for (i, (id, pos)) in places.into_iter().enumerate() {
            match LayeredWindow::create(PET_CLASS, PET_CLASS, WS_EX_NOACTIVATE, size, pos) {
                Ok(mut window) => {
                    let scale = window_scale(window.handle());
                    let (actual_size, actual_scale) = if (scale - initial_scale).abs() > 0.01 {
                        let s = scaled_size(logical, scale);
                        if window.resize(s).is_ok() {
                            let area = work_area_near(window.rect()).unwrap_or(self.session.area);
                            let clamped = clamp_to_area(pos, s, area);
                            window.set_bounds(clamped, s);
                            (s, scale)
                        } else {
                            (size, initial_scale)
                        }
                    } else {
                        (size, initial_scale)
                    };
                    self.pets.push(Pet {
                        state: self.session.new_pet_state(i, id, window.rect()),
                        window,
                        art: Painter::new(actual_size.0, actual_size.1),
                        scale: actual_scale,
                        painted: false,
                    });
                }
                Err(e) => failure = Some(e),
            }
        }
        let Some(first) = self.pets.first() else {
            return Err(failure.unwrap_or_else(|| io::Error::other("there are no cats to show")));
        };
        if self.tray.attach(first.window.handle()) {
            self.allow_click_through();
        }
        Ok(())
    }

    /// Call this once there is a tray icon. Without one there would be no way to turn
    /// click-through off again.
    fn allow_click_through(&self) {
        if self.session.settings().ghost_lock {
            for pet in &self.pets {
                pet.set_click_through(true);
            }
        }
    }

    /// Returns false when the app should quit.
    fn handle_message(&mut self, msg: &MSG) -> bool {
        if msg.message == WM_QUIT {
            return false;
        }
        let is_target = |window: &LayeredWindow| window.handle() == msg.hwnd;
        let to_nudge = self.nudge.as_ref().is_some_and(|n| is_target(&n.window));
        let to_panel = self.panel.as_ref().is_some_and(|p| is_target(&p.window));
        if to_nudge && msg.message == DISMISS {
            self.nudge = None;
            return true;
        }
        if to_panel && self.handle_panel_message(msg) {
            return true;
        }
        if let Some(cat) = self.pets.iter().position(|p| is_target(&p.window)) {
            if msg.message == PET_EVENT {
                self.handle_pet_event(cat, msg.wParam);
                return true;
            }
            if msg.message == PET_DPI {
                self.handle_pet_dpi(cat, msg.wParam as u32);
                return true;
            }
            self.handle_pet_mouse(cat, msg.message, msg.wParam);
        }
        // SAFETY: `msg` was filled by PeekMessageW.
        unsafe {
            TranslateMessage(msg);
            DispatchMessageW(msg);
        }
        true
    }

    /// Returns whether the message was used up.
    fn handle_panel_message(&mut self, msg: &MSG) -> bool {
        let Some(panel) = &mut self.panel else {
            return false;
        };
        let engine = &self.session.engine;
        match msg.message {
            DISMISS => {
                if panel.visible {
                    panel.hide();
                    self.reopen_after_ms = self.session.now_ms() + REOPEN_DELAY_MS;
                }
            }
            WM_MOUSEMOVE => {
                notify_when_mouse_leaves(msg.hwnd);
                let (x, y) = panel.local(msg.lParam);
                if panel.ui.on_pointer_move(x, y) {
                    panel.repaint(engine);
                }
            }
            WM_MOUSELEAVE => {
                if panel.ui.on_pointer_leave() {
                    panel.repaint(engine);
                }
            }
            WM_LBUTTONDOWN => {
                let (x, y) = panel.local(msg.lParam);
                panel.ui.on_press(x, y);
            }
            WM_LBUTTONUP => {
                let (x, y) = panel.local(msg.lParam);
                let action = panel.ui.on_click(x, y, &engine.snapshot());
                if action == PanelAction::None && panel.ui.is_dirty() {
                    panel.repaint(engine);
                }
                self.session
                    .apply(action, &mut self.pets, panel, work_area_near);
            }
            WM_MOUSEWHEEL => {
                let steps = f32::from((msg.wParam >> 16) as i16) / 120.;
                panel.ui.on_scroll(steps * SCROLL_STEP);
            }
            WM_KEYDOWN => {
                if msg.wParam == usize::from(VK_ESCAPE) {
                    panel.hide();
                }
            }
            _ => return false,
        }
        true
    }

    fn handle_pet_event(&mut self, cat: usize, event: WPARAM) {
        match event {
            PET_RIGHT_CLICK => self.session.open_panel = Some(cat),
            PET_TRAY_CLICK => {
                if self.session.hidden {
                    self.session.set_hidden(false, &self.pets);
                } else {
                    self.session.open_panel =
                        Some(self.session.visible_lead(&self.pets).unwrap_or(0));
                }
            }
            PET_TRAY_MENU => self.open_menu = Some(self.pets[cat].window.handle()),
            _ => {}
        }
    }

    fn handle_pet_dpi(&mut self, cat: usize, dpi: u32) {
        if dpi == 0 {
            return;
        }
        let scale = dpi as f32 / 96.;
        let old = self.pets[cat].scale;
        if (scale - old).abs() <= 0.01 {
            return;
        }
        let logical = self.session.cat_size();
        if self.pets[cat].rescale(logical, scale).is_ok() {
            let size = scaled_size(logical, scale);
            let pos = if let Some(drag) = self.drag.as_mut().filter(|d| d.cat == cat) {
                let ratio = scale / old;
                drag.grab = (
                    (drag.grab.0 as f32 * ratio).round() as i32,
                    (drag.grab.1 as f32 * ratio).round() as i32,
                );
                let (cx, cy) = self.session.input.cursor_pos();
                (cx - drag.grab.0, cy - drag.grab.1)
            } else {
                let rect = self.pets[cat].rect();
                let area = work_area_near(rect).unwrap_or(self.session.area);
                clamp_to_area((rect.left, rect.top), size, area)
            };
            self.pets[cat].window.set_bounds(pos, size);
            let id = self.pets[cat].state.id.clone();
            self.session.remember_position(&id, pos);
        }
    }

    fn handle_pet_mouse(&mut self, cat: usize, message: u32, keys: WPARAM) {
        let (x, y) = self.session.input.cursor_pos();
        let rect = self.pets[cat].rect();
        let relative = rect.relative(x, y);
        match message {
            WM_LBUTTONDOWN => {
                let pet = &mut self.pets[cat];
                if pet.state.motion.try_grab_fish(relative.0, relative.1) {
                    self.fish = Some(cat);
                } else {
                    let grab = (x - rect.left, y - rect.top);
                    self.drag = Some(Drag { cat, grab });
                }
                // SAFETY: the window belongs to this thread.
                unsafe { SetCapture(pet.window.handle()) };
            }
            WM_LBUTTONUP => {
                release_mouse();
                self.let_go();
            }
            // The click ended where this app could not see it.
            WM_MOUSEMOVE if keys & MK_LBUTTON == 0 => self.let_go(),
            WM_MOUSEMOVE => {
                if self.fish == Some(cat) {
                    if self.session.move_fish(&mut self.pets[cat], relative) {
                        release_mouse();
                        self.fish = None;
                    }
                } else if let Some(drag) = self.drag.as_ref().filter(|d| d.cat == cat) {
                    let pos = (x - drag.grab.0, y - drag.grab.1);
                    let pet = &mut self.pets[cat];
                    pet.move_to(pos);
                    self.session.remember_position(&pet.state.id, pos);
                }
            }
            _ => {}
        }
    }

    /// Ends the drag of a cat or a fish.
    fn let_go(&mut self) {
        if let Some(cat) = self.fish.take() {
            self.session.release_fish(&mut self.pets[cat]);
        }
        self.drag = None;
    }

    fn toggle_panel(&mut self, cat: usize) {
        if let Some(panel) = self.panel.as_mut().filter(|p| p.visible) {
            panel.hide();
            return;
        }
        if self.session.now_ms() < self.reopen_after_ms || cat >= self.pets.len() {
            return;
        }
        if self.panel.is_none() {
            match Panel::create() {
                Ok(panel) => self.panel = Some(panel),
                Err(e) => return show_error(&e.to_string()),
            }
        }
        if let Some(panel) = &mut self.panel {
            let area = work_area_near(self.pets[cat].rect()).unwrap_or(self.session.area);
            self.session.load_past_days(&mut panel.ui);
            // Opening can fail briefly while the display changes. The user can click again.
            let _ = panel.show(&self.pets, cat, area, &self.session.engine);
        }
    }

    fn held(&self) -> Held {
        Held {
            cat: self.drag.as_ref().map(|d| d.cat),
            fish: self.fish,
        }
    }

    /// The once-a-second work.
    fn tick(&mut self) {
        let dragging = self.held().any();
        let Some(tick) = self
            .session
            .tick(&mut self.pets, self.panel.as_mut(), dragging)
        else {
            return;
        };
        self.stay_above_games();
        if let Some(cat) = tick.break_due {
            let rect = self.pets[cat].rect();
            let area = work_area_near(rect).unwrap_or(self.session.area);
            self.nudge = Nudge::show(&self.pets[cat], area).ok();
        }
        if tick.saves == SaveHealth::Failing {
            self.tray.warn(SAVE_WARNING);
        }
        let unused =
            |p: &Panel| !p.visible && p.hidden_since.elapsed() >= DESTROY_HIDDEN_PANEL_AFTER;
        if self.panel.as_ref().is_some_and(unused) {
            self.panel = None;
        }
    }

    /// Keeps the cats visible in games, unless the user wants them to step aside.
    fn stay_above_games(&self) {
        // An open panel belongs above the cats.
        let panel_open = self.panel.as_ref().is_some_and(|p| p.visible);
        if panel_open || self.session.settings().hide_in_fullscreen {
            return;
        }
        for pet in self.pets.iter().filter(|p| p.painted && !p.state.away) {
            pet.window.stay_above_games();
        }
        if let Some(nudge) = &self.nudge {
            nudge.window.stay_above_games();
        }
    }

    /// Draws one frame and waits until the next one is due.
    fn draw_frame(&mut self) {
        // The reminder leaves with its cat, or it would cover a full-screen app.
        self.nudge.take_if(|n| {
            Instant::now() >= n.expires_at || !self.session.is_visible(&self.pets, &n.cat)
        });

        let frame = Instant::now();
        let elapsed = self
            .last_frame
            .replace(frame)
            .map_or(self.period, |last| frame.duration_since(last).as_secs_f32());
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
        match self.session.step(&mut self.pets, dt, held) {
            _ if scrolling => self.wait_for_refresh(true, frame),
            // Dragging follows the cursor at the full refresh rate.
            Activity::Animating => self.wait_for_refresh(held.any(), frame),
            Activity::Ambient => self.wait_for_input(50),
            Activity::Resting(ms) => {
                self.last_frame = None;
                self.wait_for_input(ms);
            }
        }
    }

    /// Waits once for all cats. Input gathers meanwhile, so the next frame reads the newest.
    fn wait_for_refresh(&mut self, full_rate: bool, frame: Instant) {
        let blocked = self.pacer.wait(full_rate);
        // One instant return just means that the frame ended right at a refresh.
        if blocked || self.synced {
            self.synced = blocked;
            return;
        }
        // A disabled compositor or a remote session does not block, and must not spin.
        self.pacer = Pacer::new(self.period);
        let left = self.period.max(1. / 60.) - frame.elapsed().as_secs_f32();
        std::thread::sleep(Duration::from_secs_f32(left.max(0.001)));
    }

    fn wait_for_input(&mut self, ms: u32) {
        self.pacer.pause();
        self.synced = false;
        // SAFETY: there are no handles to wait for, so the pointer may be null.
        unsafe { MsgWaitForMultipleObjectsEx(0, null(), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
    }
}

/// Asks for one `WM_MOUSELEAVE`. Asking again before it came changes nothing.
fn notify_when_mouse_leaves(window: HWND) {
    let mut request = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: window,
        dwHoverTime: 0,
    };
    // SAFETY: `request` is a live local with its size filled in.
    unsafe { TrackMouseEvent(&mut request) };
}

fn release_mouse() {
    // SAFETY: no preconditions.
    unsafe { ReleaseCapture() };
}
