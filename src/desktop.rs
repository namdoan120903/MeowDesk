#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::{
    io,
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

use meodesk::{
    art::{Painter, Pose},
    domain::{catalog::cats, engine::CompanionEngine, types::*},
    motion::{Controls, Motion, View},
    platform::{self, layout, InputSensor, PlatformInputHook},
    storage::AtomicJsonStore,
    ui_panel::{
        render_break_nudge, PanelAction, UiPanel, NUDGE_LOGICAL_H, NUDGE_LOGICAL_W,
        PANEL_LOGICAL_H, PANEL_LOGICAL_W,
    },
};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event::{ElementState, Event, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    keyboard::KeyCode,
    window::{Window, WindowBuilder},
};
use tray_icon::{
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    Icon, TrayIcon, TrayIconBuilder,
};

#[cfg(target_os = "macos")]
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS, WindowBuilderExtMacOS};

#[cfg(target_os = "linux")]
use tao::platform::unix::WindowBuilderExtUnix;

#[derive(Debug, Clone)]
enum UserEvent {
    TrayMenu(tray_icon::menu::MenuId),
}

fn date() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

fn save(store: &AtomicJsonStore, e: &CompanionEngine) -> io::Result<()> {
    store.save_all(e.profile(), e.today())
}

fn build_tray_icon() -> Option<Icon> {
    const SVG: &str = include_str!("../assets/icon.svg");
    let tree = resvg::usvg::Tree::from_str(SVG, &Default::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(64, 64)?;
    resvg::render(&tree, resvg::tiny_skia::Transform::identity(), &mut pixmap.as_mut());
    Icon::from_rgba(pixmap.data().to_vec(), 64, 64).ok()
}

#[cfg(target_os = "macos")]
mod native_surface {
    use core_graphics::base::{
        kCGBitmapByteOrderDefault, kCGImageAlphaPremultipliedLast, kCGRenderingIntentDefault,
    };
    use core_graphics::color_space::CGColorSpace;
    use core_graphics::data_provider::CGDataProvider;
    use core_graphics::image::CGImage;
    use foreign_types_shared::ForeignType;
    use objc2::msg_send;
    use objc2::runtime::{AnyObject, Bool};
    use std::sync::Arc;
    use tao::platform::macos::WindowExtMacOS;
    use tao::window::Window;

    pub struct NativeSurface;

    impl NativeSurface {
        pub fn attach(window: &Window) -> Self {
            unsafe {
                let ns_view = window.ns_view() as *mut AnyObject;
                if !ns_view.is_null() {
                    let _: () = msg_send![ns_view, setWantsLayer: Bool::YES];
                }
            }
            Self
        }

        pub fn present(&mut self, window: &Window, pixmap: &resvg::tiny_skia::Pixmap) {
            let w = pixmap.width() as usize;
            let h = pixmap.height() as usize;
            let provider = CGDataProvider::from_buffer(Arc::new(pixmap.data().to_vec()));
            let cs = CGColorSpace::create_device_rgb();
            let image = CGImage::new(
                w,
                h,
                8,
                32,
                w * 4,
                &cs,
                kCGBitmapByteOrderDefault | kCGImageAlphaPremultipliedLast,
                &provider,
                false,
                kCGRenderingIntentDefault,
            );
            unsafe {
                let ns_view = window.ns_view() as *mut AnyObject;
                if !ns_view.is_null() {
                    let layer: *mut AnyObject = msg_send![ns_view, layer];
                    if !layer.is_null() {
                        let ptr = image.as_ptr() as *const AnyObject;
                        let _: () = msg_send![layer, setContents: ptr];
                    }
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod native_surface {
    use gtk::prelude::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use tao::platform::unix::WindowExtUnix;
    use tao::window::Window;

    struct FrameData {
        width: i32,
        height: i32,
        bgra: Vec<u8>,
    }

    pub struct NativeSurface {
        area: gtk::DrawingArea,
        frame: Rc<RefCell<FrameData>>,
    }

    impl NativeSurface {
        pub fn attach(window: &Window) -> Self {
            let gtk_win = window.gtk_window();
            if let Some(screen) = GtkWindowExt::screen(gtk_win) {
                if let Some(visual) = screen.rgba_visual() {
                    gtk_win.set_visual(Some(&visual));
                }
            }
            gtk_win.set_app_paintable(true);

            let frame = Rc::new(RefCell::new(FrameData {
                width: 0,
                height: 0,
                bgra: Vec::new(),
            }));
            let area = gtk::DrawingArea::new();
            area.set_app_paintable(true);

            let frame_draw = frame.clone();
            area.connect_draw(move |widget, cr| {
                cr.set_operator(gtk::cairo::Operator::Source);
                cr.set_source_rgba(0.0, 0.0, 0.0, 0.0);
                let _ = cr.paint();

                let f = frame_draw.borrow();
                if f.width > 0 && f.height > 0 && f.bgra.len() == (f.width * f.height * 4) as usize
                {
                    let data = f.bgra.clone();
                    if let Ok(surf) = gtk::cairo::ImageSurface::create_for_data(
                        data,
                        gtk::cairo::Format::ARgb32,
                        f.width,
                        f.height,
                        f.width * 4,
                    ) {
                        let alloc = widget.allocation();
                        let sx = alloc.width() as f64 / f.width as f64;
                        let sy = alloc.height() as f64 / f.height as f64;
                        cr.scale(sx, sy);
                        let _ = cr.set_source_surface(&surf, 0.0, 0.0);
                        cr.set_operator(gtk::cairo::Operator::Over);
                        let _ = cr.paint();
                    }
                }
                gtk::glib::Propagation::Proceed
            });

            if let Some(vbox) = window.default_vbox() {
                vbox.pack_start(&area, true, true, 0);
            } else {
                gtk_win.add(&area);
            }
            area.show();

            Self { area, frame }
        }

        pub fn present(&mut self, _window: &Window, pixmap: &resvg::tiny_skia::Pixmap) {
            let w = pixmap.width() as i32;
            let h = pixmap.height() as i32;
            let mut f = self.frame.borrow_mut();
            f.width = w;
            f.height = h;
            f.bgra.resize(pixmap.pixels().len() * 4, 0);
            for (dst, c) in f.bgra.chunks_exact_mut(4).zip(pixmap.pixels()) {
                dst[0] = c.blue();
                dst[1] = c.green();
                dst[2] = c.red();
                dst[3] = c.alpha();
            }
            drop(f);
            self.area.queue_draw();
        }
    }
}

struct DesktopPet {
    id: String,
    window: Window,
    surface: native_surface::NativeSurface,
    art: Painter,
    motion: Motion,
    last: Option<Pose>,
    pos: (i32, i32),
    size: (i32, i32),
}

impl DesktopPet {
    fn create(
        target: &EventLoopWindowTarget<UserEvent>,
        id: String,
        pos: (i32, i32),
        logical_size: (i32, i32),
        motion: Motion,
        ghost_lock: bool,
    ) -> io::Result<Self> {
        let mut builder = WindowBuilder::new()
            .with_title("MeowDesk")
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top(true)
            .with_resizable(false)
            .with_inner_size(LogicalSize::new(logical_size.0 as f64, logical_size.1 as f64))
            .with_position(LogicalPosition::new(pos.0 as f64, pos.1 as f64));

        #[cfg(target_os = "macos")]
        {
            builder = builder.with_has_shadow(false);
        }
        #[cfg(target_os = "linux")]
        {
            builder = builder.with_skip_taskbar(true);
        }

        let window = builder
            .build(target)
            .map_err(|e| io::Error::other(e.to_string()))?;
        let _ = window.set_ignore_cursor_events(ghost_lock);

        let scale = window.scale_factor();
        let pw = (logical_size.0 as f64 * scale).round().max(1.0) as u32;
        let ph = (logical_size.1 as f64 * scale).round().max(1.0) as u32;
        let art = Painter::window(pw, ph);
        let surface = native_surface::NativeSurface::attach(&window);

        Ok(Self {
            id,
            window,
            surface,
            art,
            motion,
            last: None,
            pos,
            size: logical_size,
        })
    }

    fn rect(&self) -> platform::Rect {
        platform::Rect::new(
            self.pos.0,
            self.pos.1,
            self.pos.0 + self.size.0,
            self.pos.1 + self.size.1,
        )
    }

    fn paint(&mut self, pose: Pose, settings: &UserSettings) {
        if self.last.is_some_and(|drawn| pose.looks_like(&drawn)) {
            return;
        }
        self.art.draw_with_desk(
            &self.id,
            settings
                .cat_outfits
                .get(&self.id)
                .unwrap_or(&Default::default()),
            pose,
            settings.desk_skin.as_deref(),
        );
        self.surface.present(&self.window, &self.art.pixels);
        self.last = Some(pose);
    }
}

struct DesktopPanel {
    window: Window,
    surface: native_surface::NativeSurface,
    ui: UiPanel,
    visible: bool,
    cursor: (f32, f32),
}

impl DesktopPanel {
    fn create(target: &EventLoopWindowTarget<UserEvent>) -> io::Result<Self> {
        let mut builder = WindowBuilder::new()
            .with_title("MeowDesk · Settings")
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top(true)
            .with_resizable(false)
            .with_visible(false)
            .with_inner_size(LogicalSize::new(
                PANEL_LOGICAL_W as f64,
                PANEL_LOGICAL_H as f64,
            ));

        #[cfg(target_os = "macos")]
        {
            builder = builder.with_has_shadow(true);
        }
        #[cfg(target_os = "linux")]
        {
            builder = builder.with_skip_taskbar(true);
        }

        let window = builder
            .build(target)
            .map_err(|e| io::Error::other(e.to_string()))?;
        let scale = window.scale_factor() as f32;
        let ui = UiPanel::new(scale);
        let surface = native_surface::NativeSurface::attach(&window);

        Ok(Self {
            window,
            surface,
            ui,
            visible: false,
            cursor: (0.0, 0.0),
        })
    }

    fn paint(&mut self, engine: &CompanionEngine) {
        let scale = self.window.scale_factor() as f32;
        self.ui.set_dpi(scale);
        self.ui.render(&engine.snapshot());
        self.surface.present(&self.window, &self.ui.pixels);
    }

    fn show(
        &mut self,
        anchor_idx: usize,
        pets: &[DesktopPet],
        area: platform::Rect,
        engine: &CompanionEngine,
    ) {
        let idx = anchor_idx.min(pets.len().saturating_sub(1));
        let anchor = pets[idx].rect();
        let others: Vec<_> = pets
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != idx)
            .map(|(_, p)| p.rect())
            .collect();
        let (x, y) = layout::panel_origin(
            anchor,
            area,
            PANEL_LOGICAL_W as i32,
            PANEL_LOGICAL_H as i32,
            &others,
        );
        self.window
            .set_outer_position(LogicalPosition::new(x as f64, y as f64));
        self.ui.mark_dirty();
        self.paint(engine);
        self.visible = true;
        self.window.set_visible(true);
        self.window.set_focus();
    }

    fn hide(&mut self) {
        if self.visible {
            self.visible = false;
            self.ui.on_pointer_leave();
            self.window.set_visible(false);
        }
    }
}

struct DesktopNudge {
    window: Window,
    _surface: native_surface::NativeSurface,
    expires_at: Instant,
}

impl DesktopNudge {
    fn show(
        target: &EventLoopWindowTarget<UserEvent>,
        anchor: platform::Rect,
        area: platform::Rect,
    ) -> io::Result<Self> {
        let w = NUDGE_LOGICAL_W as i32;
        let h = NUDGE_LOGICAL_H as i32;
        let x = ((anchor.left + anchor.right - w) / 2)
            .clamp(area.left + 8, (area.right - w - 8).max(area.left));
        let y = (anchor.top - h - 8).clamp(area.top + 8, (area.bottom - h - 8).max(area.top));
        let mut builder = WindowBuilder::new()
            .with_title("MeowDesk · Break")
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top(true)
            .with_resizable(false)
            .with_inner_size(LogicalSize::new(
                NUDGE_LOGICAL_W as f64,
                NUDGE_LOGICAL_H as f64,
            ))
            .with_position(LogicalPosition::new(x as f64, y as f64));
        #[cfg(target_os = "macos")]
        {
            builder = builder.with_has_shadow(true);
        }
        #[cfg(target_os = "linux")]
        {
            builder = builder.with_skip_taskbar(true);
        }
        let window = builder
            .build(target)
            .map_err(|e| io::Error::other(e.to_string()))?;
        let scale = window.scale_factor() as f32;
        let pixmap = render_break_nudge(scale);
        let mut surface = native_surface::NativeSurface::attach(&window);
        surface.present(&window, &pixmap);
        Ok(Self {
            window,
            _surface: surface,
            expires_at: Instant::now() + Duration::from_secs(12),
        })
    }
}

const TRAY_TIP: &str = "MeowDesk · Right-click a cat to open settings";

struct TrayState {
    _tray: TrayIcon,
    hide_item: MenuItem,
    open_id: tray_icon::menu::MenuId,
    reset_id: tray_icon::menu::MenuId,
    ghost_item: CheckMenuItem,
    focus_item: CheckMenuItem,
    sound_item: CheckMenuItem,
    corner_id: tray_icon::menu::MenuId,
    quit_id: tray_icon::menu::MenuId,
}

impl TrayState {
    fn new(s: &UserSettings, proxy: EventLoopProxy<UserEvent>) -> Option<Self> {
        let menu = Menu::new();
        let hide_item = MenuItem::new("Hide Cats", true, None);
        let open_item = MenuItem::new("Open MeowDesk Panel", true, None);
        let reset_item = MenuItem::new("Reset Cat Position", true, None);
        let ghost_item = CheckMenuItem::new("Click-Through Mode", true, s.ghost_lock, None);
        let focus_item = CheckMenuItem::new(
            "App Usage Tracking",
            true,
            s.smart_focus_consent == SmartFocusConsent::Granted,
            None,
        );
        let sound_item = CheckMenuItem::new("Sound Effects", true, s.sound_enabled, None);
        let corner_item = MenuItem::new("Switch Corner", true, None);
        let quit_item = MenuItem::new("Quit MeowDesk", true, None);

        let _ = menu.append_items(&[
            &hide_item,
            &open_item,
            &reset_item,
            &PredefinedMenuItem::separator(),
            &ghost_item,
            &focus_item,
            &sound_item,
            &corner_item,
            &PredefinedMenuItem::separator(),
            &quit_item,
        ]);

        let mut builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(TRAY_TIP);
        if let Some(icon) = build_tray_icon() {
            builder = builder.with_icon(icon);
        }
        let tray = builder.build().ok()?;

        MenuEvent::set_event_handler(Some(Arc::new(move |ev| {
            let _ = proxy.send_event(UserEvent::TrayMenu(ev.id));
        })));

        Some(Self {
            _tray: tray,
            hide_item,
            open_id: open_item.id().clone(),
            reset_id: reset_item.id().clone(),
            ghost_item,
            focus_item,
            sound_item,
            corner_id: corner_item.id().clone(),
            quit_id: quit_item.id().clone(),
        })
    }

    fn sync_checks(&self, s: &UserSettings) {
        self.ghost_item.set_checked(s.ghost_lock);
        self.focus_item
            .set_checked(s.smart_focus_consent == SmartFocusConsent::Granted);
        self.sound_item.set_checked(s.sound_enabled);
    }
}

/// Usable area of the monitor under the center of `r`; the primary one if it was unplugged.
fn area_near(
    target: &EventLoopWindowTarget<UserEvent>,
    primary: platform::Rect,
    r: platform::Rect,
) -> platform::Rect {
    let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    if primary.contains(x, y) {
        return primary;
    }
    let main = target.primary_monitor();
    target
        .available_monitors()
        .filter(|m| main.as_ref() != Some(m))
        .map(|m| {
            let scale = m.scale_factor();
            let pos = m.position().to_logical::<i32>(scale);
            let size = m.size().to_logical::<i32>(scale);
            platform::Rect::new(pos.x, pos.y, pos.x + size.width, pos.y + size.height)
        })
        .find(|area| area.contains(x, y))
        .unwrap_or(primary)
}

pub fn run() -> io::Result<()> {
    #[allow(unused_mut)]
    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    #[cfg(target_os = "macos")]
    event_loop.set_activation_policy(ActivationPolicy::Accessory);

    let proxy = event_loop.create_proxy();

    let base = platform::data_dir()?;
    let store = AtomicJsonStore::new(base)?;
    // Two running copies would overwrite each other's progress.
    let Some(instance) = store.lock_instance()? else {
        // Bring back hidden cats, so opening the app again always shows something.
        return store.request_show();
    };
    store.take_show_request();
    let mut profile = store.load_or_default_profile()?;
    let all = cats();
    let active = &mut profile.settings.active_cats;
    active.retain(|id| all.iter().any(|c| c.id == *id));
    active.truncate(4);
    if active.is_empty() {
        active.push(all[0].id.clone());
    }
    profile.equip_mode = EquipMode::Pinned(active[0].clone());
    let mut engine =
        CompanionEngine::new(profile, store.load_or_default_today(&date())?, all.clone());

    let mut positions = store.load_positions()?;
    let mut saved_positions = positions.clone();
    let mut unsaved_days: Vec<DailyStats> = Vec::new();
    let mut failed_saves = 0;

    let tray = TrayState::new(&engine.profile().settings, proxy);

    let (tx, rx) = mpsc::sync_channel(128);
    let input = PlatformInputHook::start(tx);
    let start = Instant::now();
    let mut tick: u64 = 0;
    let mut controls = Controls::default();
    controls.cursor = input.cursor_pos();
    let mut last_sound: u64 = 0;
    let mut level = engine.snapshot().level;
    let mut mood = CatMood::ChillVibing;
    let mut area =
        platform::query_primary_work_area().unwrap_or(platform::Rect::new(0, 0, 1280, 800));
    let mut moved = false;
    let mut rects: Vec<(String, platform::Rect)> = Vec::with_capacity(4);
    let mut buddies: Vec<(String, i8)> = Vec::new();
    let mut pets: Vec<DesktopPet> = Vec::new();
    let mut fish_drag: Option<usize> = None;
    let mut pet_cursor: (f32, f32) = (0.0, 0.0);
    let mut panel: Option<DesktopPanel> = None;
    let mut nudge: Option<DesktopNudge> = None;
    let mut hidden = false;
    let mut next_break_secs: u32 = 45 * 60;
    let mut ignore_until: u128 = 0;
    let mut last_click: u32 = 0;
    let mut reset = true;
    let mut previous: Option<Instant> = None;
    let period = 1.0 / 60.0f32;

    event_loop.run(move |event, target, control_flow| {
        // Hold the instance lock for as long as the event loop runs.
        let _ = &instance;
        if reset {
            pets.clear();
            let s = &engine.profile().settings;
            area = platform::query_primary_work_area()
                .unwrap_or(platform::Rect::new(0, 0, 1280, 800));
            let w = (148.0 * s.scale).round() as i32;
            let h = (84.0 * s.scale).round() as i32;
            let (mx, my) = positions
                .get(&s.active_cats[0])
                .copied()
                .unwrap_or_else(|| layout::compute_overlay_origin(area, (w, h), s.corner, 12));
            let near = |x: i32, y: i32| {
                area_near(target, area, platform::Rect::new(x, y, x + w, y + h))
            };
            let home = near(mx, my);
            for (i, id) in s.active_cats.iter().enumerate() {
                let saved = positions.get(id).copied();
                let bounds = saved.map_or(home, |(x, y)| near(x, y));
                let (x, y) = saved.unwrap_or((
                    if mx - i as i32 * (w + 8) >= home.left {
                        mx - i as i32 * (w + 8)
                    } else {
                        mx + i as i32 * (w + 8)
                    },
                    my,
                ));
                let pos = (
                    x.clamp(bounds.left, (bounds.right - w).max(bounds.left)),
                    y.clamp(bounds.top, (bounds.bottom - h).max(bounds.top)),
                );
                let now = start.elapsed().as_millis() as u64;
                let motion = Motion::new(
                    id,
                    s.cat_outfits.get(id).and_then(|o| o.hat.as_deref()),
                    chrono::Local::now().timestamp_micros() as u64 + i as u64,
                    now,
                );
                if let Ok(pet) =
                    DesktopPet::create(target, id.clone(), pos, (w, h), motion, s.ghost_lock)
                {
                    if hidden {
                        pet.window.set_visible(false);
                    }
                    pets.push(pet);
                }
            }
            if let Some(t) = &tray {
                t.sync_checks(s);
            }
            reset = false;
        }

        let mut open_anchor: Option<usize> = None;
        let mut pending_action = PanelAction::None;

        match event {
            Event::WindowEvent {
                window_id,
                event: win_event,
                ..
            } => {
                let is_nudge = nudge
                    .as_ref()
                    .is_some_and(|n| n.window.id() == window_id);
                if is_nudge {
                    if matches!(
                        win_event,
                        WindowEvent::CloseRequested
                            | WindowEvent::MouseInput {
                                state: ElementState::Released,
                                ..
                            }
                    ) {
                        nudge = None;
                    }
                    return;
                }
                let is_panel = panel
                    .as_ref()
                    .is_some_and(|p| p.window.id() == window_id);
                if is_panel {
                    if let Some(p) = &mut panel {
                        match win_event {
                            WindowEvent::CloseRequested | WindowEvent::Focused(false) => {
                                if p.visible {
                                    p.hide();
                                    ignore_until = start.elapsed().as_millis() + 180;
                                }
                            }
                            WindowEvent::CursorMoved { position, .. } => {
                                let scale = p.window.scale_factor() as f32;
                                let lx = position.x as f32 / scale;
                                let ly = position.y as f32 / scale;
                                p.cursor = (lx, ly);
                                if p.ui.on_pointer_move(lx, ly) {
                                    p.paint(&engine);
                                }
                            }
                            WindowEvent::CursorLeft { .. } => {
                                if p.ui.on_pointer_leave() {
                                    p.paint(&engine);
                                }
                            }
                            WindowEvent::MouseInput {
                                state: ElementState::Released,
                                button: MouseButton::Left,
                                ..
                            } => {
                                let (lx, ly) = p.cursor;
                                pending_action = p.ui.on_click(lx, ly, &engine.snapshot());
                                if matches!(pending_action, PanelAction::None) && p.ui.is_dirty() {
                                    p.paint(&engine);
                                }
                            }
                            WindowEvent::MouseWheel { delta, .. } => {
                                let dy = match delta {
                                    MouseScrollDelta::LineDelta(_, y) => y * 36.0,
                                    MouseScrollDelta::PixelDelta(pos) => pos.y as f32,
                                    _ => 0.0,
                                };
                                if p.ui.on_scroll(dy) {
                                    p.paint(&engine);
                                }
                            }
                            WindowEvent::KeyboardInput { event: key_ev, .. } => {
                                if key_ev.state == ElementState::Pressed
                                    && key_ev.physical_key == KeyCode::Escape
                                {
                                    p.hide();
                                }
                            }
                            _ => {}
                        }
                    }
                } else if let Some(idx) = pets.iter().position(|p| p.window.id() == window_id) {
                    match win_event {
                        WindowEvent::CursorMoved { position, .. } => {
                            let scale = pets[idx].window.scale_factor() as f32;
                            let nx = (position.x as f32 / scale) / pets[idx].size.0.max(1) as f32;
                            let ny = (position.y as f32 / scale) / pets[idx].size.1.max(1) as f32;
                            pet_cursor = (nx, ny);
                            if fish_drag == Some(idx) {
                                let now_ms = start.elapsed().as_millis() as u64;
                                if pets[idx].motion.move_fish(nx, ny, now_ms) {
                                    fish_drag = None;
                                    if engine.profile().settings.sound_enabled {
                                        crate::sfx::play(None);
                                    }
                                }
                            }
                        }
                        WindowEvent::MouseInput {
                            state: ElementState::Pressed,
                            button: MouseButton::Left,
                            ..
                        } => {
                            if pets[idx].motion.try_grab_fish(pet_cursor.0, pet_cursor.1) {
                                fish_drag = Some(idx);
                            } else {
                                let _ = pets[idx].window.drag_window();
                            }
                        }
                        WindowEvent::MouseInput {
                            state: ElementState::Released,
                            button: MouseButton::Left,
                            ..
                        } => {
                            if let Some(fi) = fish_drag.take() {
                                let now_ms = start.elapsed().as_millis() as u64;
                                if fi < pets.len()
                                    && pets[fi].motion.release_fish(now_ms)
                                    && engine.profile().settings.sound_enabled
                                {
                                    crate::sfx::play(None);
                                }
                            }
                        }
                        WindowEvent::MouseInput {
                            state: ElementState::Released,
                            button: MouseButton::Right,
                            ..
                        } => {
                            open_anchor = Some(idx);
                        }
                        WindowEvent::Moved(phys) => {
                            let scale = pets[idx].window.scale_factor();
                            let lx = (phys.x as f64 / scale).round() as i32;
                            let ly = (phys.y as f64 / scale).round() as i32;
                            pets[idx].pos = (lx, ly);
                            positions.insert(pets[idx].id.clone(), (lx, ly));
                        }
                        WindowEvent::CloseRequested => {
                            *control_flow = ControlFlow::Exit;
                            return;
                        }
                        _ => {}
                    }
                }
            }
            Event::UserEvent(UserEvent::TrayMenu(id)) => {
                if let Some(t) = &tray {
                    let mut s = engine.profile().settings.clone();
                    let mut changed = true;
                    if id == *t.hide_item.id() {
                        hidden = !hidden;
                        t.hide_item
                            .set_text(if hidden { "Show Cats" } else { "Hide Cats" });
                        if hidden {
                            if let Some(p) = &mut panel {
                                p.hide();
                            }
                            nudge = None;
                            for pet in &pets {
                                pet.window.set_visible(false);
                            }
                        } else {
                            for pet in &pets {
                                pet.window.set_visible(true);
                            }
                        }
                        changed = false;
                    } else if id == t.open_id {
                        if hidden {
                            hidden = false;
                            t.hide_item.set_text("Hide Cats");
                            for pet in &pets {
                                pet.window.set_visible(true);
                            }
                        }
                        if panel.as_ref().is_some_and(|p| p.visible) {
                            if let Some(p) = &mut panel {
                                p.hide();
                            }
                        } else {
                            open_anchor = Some(0);
                            if s.ghost_lock {
                                s.ghost_lock = false;
                                reset = true;
                            }
                        }
                    } else if id == t.reset_id {
                        positions.clear();
                        reset = true;
                    } else if id == *t.ghost_item.id() {
                        s.ghost_lock = !s.ghost_lock;
                        if let Some(p) = &mut panel {
                            p.hide();
                        }
                        reset = true;
                    } else if id == *t.focus_item.id() {
                        s.smart_focus_consent =
                            if s.smart_focus_consent == SmartFocusConsent::Granted {
                                SmartFocusConsent::Denied
                            } else {
                                SmartFocusConsent::Granted
                            };
                    } else if id == *t.sound_item.id() {
                        s.sound_enabled = !s.sound_enabled;
                    } else if id == t.corner_id {
                        s.corner = if s.corner == CornerAnchor::BottomLeft {
                            CornerAnchor::BottomRight
                        } else {
                            CornerAnchor::BottomLeft
                        };
                        positions.clear();
                        reset = true;
                    } else if id == t.quit_id {
                        *control_flow = ControlFlow::Exit;
                        return;
                    } else {
                        changed = false;
                    }
                    if changed {
                        t.sync_checks(&s);
                        engine.update_settings(s);
                        let _ = save(&store, &engine);
                    }
                }
            }
            Event::LoopDestroyed => {
                input.shutdown();
                for day in &unsaved_days {
                    let _ = store.save_day_stats_atomic(day);
                }
                if positions != saved_positions {
                    let _ = store.save_positions(&positions);
                }
                let _ = save(&store, &engine);
                return;
            }
            Event::MainEventsCleared => {}
            _ => return,
        }

        let (seq, rx_pos, ry_pos) = input.last_right_click();
        if seq != last_click {
            last_click = seq;
            if engine.profile().settings.ghost_lock && !hidden {
                if let Some(idx) = pets.iter().position(|p| p.rect().contains(rx_pos, ry_pos)) {
                    open_anchor = Some(idx);
                }
            }
        }

        if let Some(anchor_idx) = open_anchor.filter(|&i| i < pets.len()) {
            if panel.as_ref().is_some_and(|p| p.visible) {
                if let Some(p) = &mut panel {
                    p.hide();
                }
            } else if start.elapsed().as_millis() >= ignore_until {
                if panel.is_none() {
                    if let Ok(p) = DesktopPanel::create(target) {
                        panel = Some(p);
                    }
                }
                if let Some(p) = &mut panel {
                    let near = area_near(target, area, pets[anchor_idx].rect());
                    p.show(anchor_idx, &pets, near, &engine);
                }
            }
        }

        let settings_update = match pending_action {
            PanelAction::None => None,
            PanelAction::Close => {
                if let Some(p) = &mut panel {
                    p.hide();
                }
                None
            }
            PanelAction::HideCats => {
                hidden = true;
                nudge = None;
                if let Some(p) = &mut panel {
                    p.hide();
                }
                for pet in &pets {
                    pet.window.set_visible(false);
                }
                if let Some(t) = &tray {
                    t.hide_item.set_text("Show Cats");
                }
                None
            }
            PanelAction::FeedCat(target_opt) => {
                let now_ms = start.elapsed().as_millis() as u64;
                for pet in &mut pets {
                    if target_opt.as_deref().is_none_or(|id| id == pet.id) {
                        pet.motion.feed(now_ms);
                    }
                }
                if let Some(p) = &mut panel {
                    p.hide();
                }
                None
            }
            PanelAction::AlignCats => {
                if !pets.is_empty() {
                    let main = pets[0].rect();
                    let near = area_near(target, area, main);
                    let xs = layout::aligned_positions(main, near, pets.len() - 1);
                    for (pet, x) in pets.iter_mut().zip(xs) {
                        pet.pos = (x, main.top);
                        positions.insert(pet.id.clone(), (x, main.top));
                        pet.window
                            .set_outer_position(LogicalPosition::new(x as f64, main.top as f64));
                    }
                }
                None
            }
            PanelAction::UpdateSettings(s) => Some((s, None)),
            PanelAction::UpdateCats(s, m) => Some((s, Some(m))),
        };
        if let Some((s, equip_mode)) = settings_update {
            let valid = !s.active_cats.is_empty()
                && s.active_cats.len() <= 4
                && s.active_cats
                    .iter()
                    .all(|id| all.iter().any(|cat| &cat.id == id))
                && (1.0..=1.5).contains(&s.scale);
            if valid {
                let prev = &engine.profile().settings;
                if prev.auto_start != s.auto_start {
                    platform::set_auto_start(s.auto_start);
                }
                if prev.corner != s.corner {
                    positions.clear();
                }
                let hide_after = s.ghost_lock;
                reset = reset
                    || prev.active_cats != s.active_cats
                    || prev.scale != s.scale
                    || prev.ghost_lock != s.ghost_lock
                    || prev.corner != s.corner;
                if !reset {
                    for pet in &mut pets {
                        let outfit = s.cat_outfits.get(&pet.id);
                        if prev.cat_outfits.get(&pet.id) != outfit
                            || prev.desk_skin != s.desk_skin
                        {
                            pet.motion.set_hat(outfit.and_then(|o| o.hat.as_deref()));
                            pet.last = None;
                        }
                    }
                }
                if let Some(t) = &tray {
                    t.sync_checks(&s);
                }
                engine.update_settings(s);
                if let Some(mode) = equip_mode {
                    engine.set_equip_mode(mode);
                }
                let _ = save(&store, &engine);
                if let Some(p) = &mut panel {
                    if hide_after {
                        p.hide();
                    } else if p.visible {
                        p.ui.mark_dirty();
                        p.paint(&engine);
                    }
                }
            }
        }

        let now = start.elapsed().as_millis() as u64;
        input.acknowledge();
        let point = input.cursor_pos();
        if point != controls.cursor {
            controls.pointer(point, area, now);
            moved = true;
        }
        for ev in rx.try_iter() {
            if engine.profile().settings.sound_enabled
                && now.saturating_sub(last_sound) >= 55
                && !matches!(
                    ev,
                    platform::TapKind::LeftPawUp | platform::TapKind::RightPawUp
                )
            {
                crate::sfx::play(Some(ev));
                last_sound = now;
            }
            controls.event(ev, now);
        }
        controls.settle(now);

        if now >= tick + 1000 {
            let s = &engine.profile().settings;
            let sample =
                platform::sample_foreground_app(s.smart_focus_consent, s.browser_keyword_nudge);
            if let Some(day) = store.change_day(engine.today(), &date(), &mut unsaved_days) {
                engine.set_today(day);
            }
            // Until the new day can be read, keep counting on the current one.
            let day = engine.today().date.clone();
            let (snap, _) = engine.tick_with_app(
                &day,
                input.drain_delta(),
                sample.as_ref().map(|a| a.0),
                sample.as_ref().and_then(|a| a.1.as_deref()),
            );
            if snap.level > level && snap.settings.sound_enabled {
                crate::sfx::play(None);
            }
            level = snap.level;
            mood = snap.mood;
            if snap.streak_seconds < 60 {
                next_break_secs = 45 * 60;
            } else if snap.settings.break_reminder
                && !hidden
                && snap.streak_seconds >= next_break_secs
                && !pets.is_empty()
            {
                let main = pets[0].rect();
                nudge = DesktopNudge::show(target, main, area_near(target, area, main)).ok();
                next_break_secs = snap.streak_seconds + 45 * 60;
            }
            if nudge.as_ref().is_some_and(|n| Instant::now() >= n.expires_at) {
                nudge = None;
            }
            // A briefly locked file must not close the app. Keep the data and retry.
            unsaved_days.retain(|day| store.save_day_stats_atomic(day).is_err());
            if now / 60000 != tick / 60000 {
                let failed_before = failed_saves;
                failed_saves = if save(&store, &engine).is_ok() { 0 } else { failed_saves + 1 };
                if let Some(t) = &tray {
                    if failed_saves == 3 {
                        let _ = t._tray.set_tooltip(Some("MeowDesk · Progress can't be saved"));
                    } else if failed_saves == 0 && failed_before >= 3 {
                        let _ = t._tray.set_tooltip(Some(TRAY_TIP));
                    }
                }
            }
            if store.take_show_request() && hidden {
                hidden = false;
                if let Some(t) = &tray {
                    t.hide_item.set_text("Hide Cats");
                }
                for pet in &pets {
                    pet.window.set_visible(true);
                }
            }
            if positions != saved_positions && store.save_positions(&positions).is_ok() {
                saved_positions = positions.clone();
            }
            tick = now;
            if let Some(p) = &mut panel {
                if p.visible {
                    p.ui.mark_dirty();
                    p.paint(&engine);
                }
            }
        }

        let s = &engine.profile().settings;
        let frame = Instant::now();
        let dt = previous.map_or(period, |last: Instant| {
            frame.duration_since(last).as_secs_f32()
        });
        previous = Some(frame);

        if rects.len() != pets.len()
            || rects
                .iter()
                .zip(&pets)
                .any(|(r, p)| r.0 != p.id || r.1 != p.rect())
        {
            rects.clear();
            rects.extend(pets.iter().map(|p| (p.id.clone(), p.rect())));
            buddies = layout::compute_buddy_directions(&rects, 48);
        }

        let mut animate = false;
        let mut ambient = false;
        let mut pet_events: Vec<(String, u32, u32, u32)> = Vec::new();
        for (i, p) in pets.iter_mut().enumerate().filter(|_| !hidden) {
            let rect = rects[i].1;
            if moved && fish_drag != Some(i) && !s.ghost_lock {
                p.motion.hover(
                    (point.0 - rect.left) as f32 / (rect.right - rect.left).max(1) as f32,
                    (point.1 - rect.top) as f32 / (rect.bottom - rect.top).max(1) as f32,
                    now,
                );
            }
            let pose = p.motion.step(
                &controls,
                now,
                dt,
                View {
                    rect,
                    drag: false,
                    buddy: buddies[i].1,
                    follow: s.follow_cursor,
                    mood,
                },
            );
            let (ep, en, et) = p.motion.take_events();
            if ep > 0 || en > 0 || et > 0 {
                pet_events.push((p.id.clone(), ep, en, et));
            }
            animate |= p.motion.animating && !p.motion.ambient;
            ambient |= p.motion.ambient;
            p.paint(pose, s);
        }
        for (id, ep, en, et) in pet_events {
            for _ in 0..ep {
                engine.record_pet(&id);
            }
            for _ in 0..en {
                engine.record_nap(&id);
            }
            for _ in 0..et {
                engine.record_treat(&id);
            }
        }
        moved = false;

        let wait_ms = if animate {
            16
        } else if ambient {
            50
        } else if hidden {
            previous = None;
            250
        } else {
            previous = None;
            if now.saturating_sub(controls.activity) < 750 {
                16
            } else {
                60
            }
        };
        *control_flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(wait_ms));
    });
}
