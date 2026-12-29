use meodesk::motion::{Controls, Motion, View};
use meodesk::{
    art::{Painter, Pose},
    domain::{catalog::cats, engine::CompanionEngine, types::*},
    platform::{self, layout, InputSensor, PlatformInputHook},
    storage::AtomicJsonStore,
    ui_panel::{render_break_nudge, PanelAction, UiPanel},
};
use std::{
    io,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::atomic::{AtomicU32, Ordering},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmFlush, Gdi::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        HiDpi::*,
        Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
        Shell::*,
        WindowsAndMessaging::*,
    },
};
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn refresh_period() -> f32 {
    let dc = GetDC(null_mut());
    if dc.is_null() {
        return 1. / 60.;
    }
    let hz = GetDeviceCaps(dc, VREFRESH as i32);
    ReleaseDC(null_mut(), dc);
    if hz > 1 {
        1. / hz as f32
    } else {
        1. / 60.
    }
}
/// Picks how many screen refreshes each frame lasts, so motion is evenly paced on any display.
/// It measures the compositor because the reported rate can be wrong: monitors may differ,
/// and laptops change their refresh rate on the fly.
struct Pacer {
    samples: [f32; 15],
    next: usize,
    last: Option<Instant>,
}
impl Pacer {
    fn new(period: f32) -> Self {
        Self {
            samples: [period; 15],
            next: 0,
            last: None,
        }
    }
    fn record(&mut self, period: f32) {
        self.samples[self.next] = period;
        self.next = (self.next + 1) % self.samples.len();
    }
    /// The slowest even pace that stays at about 50 fps or more, or every refresh below that.
    fn refreshes(&self) -> u32 {
        // The median ignores the odd late or missed refresh.
        let mut sorted = self.samples;
        sorted.sort_by(f32::total_cmp);
        (0.0204 / sorted[sorted.len() / 2]).clamp(1., 20.) as u32
    }
    /// Waits for the next frame. False when the compositor is not pacing us.
    unsafe fn wait(&mut self, full_rate: bool) -> bool {
        let start = Instant::now();
        for _ in 0..if full_rate { 1 } else { self.refreshes() } {
            if DwmFlush() < 0 {
                return false;
            }
            let now = Instant::now();
            if let Some(last) = self.last.replace(now) {
                self.record(now.duration_since(last).as_secs_f32());
            }
        }
        start.elapsed().as_micros() > 200
    }
}
fn date() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
const TRAY: u32 = WM_APP + 1;
const DISMISS: u32 = WM_APP + 3;
const MENU: u32 = WM_APP + 2;
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_CLOSE => {
            PostQuitMessage(0);
            0
        }
        WM_RBUTTONUP => {
            PostMessageW(h, MENU, 0, 0);
            0
        }
        TRAY => {
            if l as u32 == WM_RBUTTONUP {
                PostMessageW(h, MENU, 1, 0);
            } else if l as u32 == WM_LBUTTONUP {
                PostMessageW(h, MENU, 2, 0);
            }
            0
        }
        _ => {
            // Explorer restarted and dropped every tray icon.
            if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) {
                PostMessageW(h, MENU, 3, 0);
            }
            DefWindowProcW(h, m, w, l)
        }
    }
}
// Keep one top-down DIB per window and reuse it until the scale changes.
struct Surface {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    dst: *mut std::ffi::c_void,
}
impl Surface {
    unsafe fn new(pixels: &resvg::tiny_skia::Pixmap) -> io::Result<Self> {
        let size = SIZE {
            cx: pixels.width() as i32,
            cy: pixels.height() as i32,
        };
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = size.cx;
        info.bmiHeader.biHeight = -size.cy;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut dst = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut dst, null_mut(), 0);
        if bmp.is_null() {
            DeleteDC(dc);
            return Err(io::Error::last_os_error());
        }

        let old = SelectObject(dc, bmp);
        if old.is_null() {
            DeleteObject(bmp);
            DeleteDC(dc);
            return Err(io::Error::last_os_error());
        }
        Ok(Self { dc, bmp, old, dst })
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}
struct Pet {
    motion: Motion,
    surface: Surface,
    h: HWND,
    id: String,
    art: Painter,
    last: Option<Pose>,
    pos: POINT,
}
impl Drop for Pet {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.h);
        }
    }
}
impl Pet {
    unsafe fn create(
        id: String,
        pos: POINT,
        scale: (i32, i32),
        motion: Motion,
    ) -> io::Result<Self> {
        let name = wide("MeoDeskNative");
        let art = Painter::window(scale.0 as u32, scale.1 as u32);
        let surface = Surface::new(&art.pixels)?;
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            name.as_ptr(),
            name.as_ptr(),
            WS_POPUP,
            pos.x,
            pos.y,
            1,
            1,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            motion,
            h,
            id,
            art,
            surface,
            pos,
            last: None,
        })
    }
    unsafe fn paint(&mut self, pose: Pose, settings: &UserSettings) -> io::Result<()> {
        if self.last.is_some_and(|drawn| pose.looks_like(&drawn)) {
            return Ok(());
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
        let p = &self.art.pixels;
        let size = SIZE {
            cx: p.width() as i32,
            cy: p.height() as i32,
        };
        let surface = &self.surface;
        let dst = surface.dst;
        let dc = surface.dc;
        // Both formats use premultiplied alpha. Windows expects BGRA.
        for (out, c) in std::slice::from_raw_parts_mut(dst.cast::<[u8; 4]>(), p.pixels().len())
            .iter_mut()
            .zip(p.pixels())
        {
            *out = [c.blue(), c.green(), c.red(), c.alpha()];
        }

        let blend = BLENDFUNCTION {
            BlendOp: 0,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: 1,
        };
        let ok = UpdateLayeredWindow(
            self.h,
            null_mut(),
            &self.pos,
            &size,
            dc,
            &POINT { x: 0, y: 0 },
            0,
            &blend,
            ULW_ALPHA,
        );
        let err = io::Error::last_os_error();

        if ok == 0 {
            return Err(err);
        }
        if self.last.is_none() {
            ShowWindow(self.h, SW_SHOWNOACTIVATE);
        }
        self.last = Some(pose);
        Ok(())
    }
}
unsafe fn entry(menu: HMENU, id: usize, label: &str, checked: bool) {
    AppendMenuW(
        menu,
        if checked { MF_CHECKED } else { MF_STRING },
        id,
        wide(label).as_ptr(),
    );
}
struct Panel {
    h: HWND,
    surface: Surface,
    ui: UiPanel,
    pos: POINT,
    visible: bool,
    hidden_since: Option<Instant>,
}
impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.h);
        }
    }
}
impl Panel {
    unsafe fn create() -> io::Result<Self> {
        let dpi = GetDpiForSystem() as f32 / 96.0;
        let ui = UiPanel::new(dpi);
        let surface = Surface::new(&ui.pixels)?;
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            wide("MeoDeskPanel").as_ptr(),
            wide("MeowDesk · Settings").as_ptr(),
            WS_POPUP,
            -32000,
            -32000,
            ui.pixels.width() as i32,
            ui.pixels.height() as i32,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            h,
            surface,
            ui,
            pos: POINT { x: -32000, y: -32000 },
            visible: false,
            hidden_since: None,
        })
    }

    unsafe fn paint(&mut self, engine: &CompanionEngine) -> io::Result<()> {
        let snap = engine.snapshot();
        self.ui.render(&snap);
        let p = &self.ui.pixels;
        let size = SIZE {
            cx: p.width() as i32,
            cy: p.height() as i32,
        };
        for (out, c) in std::slice::from_raw_parts_mut(
            self.surface.dst.cast::<[u8; 4]>(),
            p.pixels().len(),
        )
        .iter_mut()
        .zip(p.pixels())
        {
            *out = [c.blue(), c.green(), c.red(), c.alpha()];
        }
        let blend = BLENDFUNCTION {
            BlendOp: 0,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: 1,
        };
        let ok = UpdateLayeredWindow(
            self.h,
            null_mut(),
            &self.pos,
            &size,
            self.surface.dc,
            &POINT { x: 0, y: 0 },
            0,
            &blend,
            ULW_ALPHA,
        );
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    unsafe fn show(
        &mut self,
        anchor_idx: usize,
        pets: &[Pet],
        area: platform::Rect,
        engine: &CompanionEngine,
    ) -> io::Result<()> {
        let dpi = GetDpiForSystem() as f32 / 96.0;
        if (dpi - self.ui.dpi()).abs() > 0.01 {
            self.ui.set_dpi(dpi);
            self.surface = Surface::new(&self.ui.pixels)?;
        }
        let w = self.ui.pixels.width() as i32;
        let h = self.ui.pixels.height() as i32;
        let idx = anchor_idx.min(pets.len().saturating_sub(1));
        let anchor = pets[idx].rect();
        let others: Vec<_> = pets
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != idx)
            .map(|(_, p)| p.rect())
            .collect();
        let (x, y) = layout::panel_origin(anchor, area, w, h, &others);
        self.pos = POINT { x, y };
        self.ui.mark_dirty();
        self.paint(engine)?;
        self.visible = true;
        self.hidden_since = None;
        ShowWindow(self.h, SW_SHOW);
        SetForegroundWindow(self.h);
        Ok(())
    }

    unsafe fn hide(&mut self) {
        if self.visible {
            self.visible = false;
            self.hidden_since = Some(Instant::now());
            self.ui.on_pointer_leave();
            ShowWindow(self.h, SW_HIDE);
        }
    }
}
unsafe extern "system" fn panel_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_CLOSE || m == WM_ACTIVATE && (w & 65535) == 0 {
        PostMessageW(h, DISMISS, 0, 0);
        return 0;
    }
    DefWindowProcW(h, m, w, l)
}
impl Pet {
    fn rect(&self) -> platform::Rect {
        platform::Rect::new(
            self.pos.x,
            self.pos.y,
            self.pos.x + self.art.pixels.width() as i32,
            self.pos.y + self.art.pixels.height() as i32,
        )
    }
}
unsafe fn tray_menu(pet: &Pet, s: &UserSettings, hidden: bool) -> i32 {
    let root = CreatePopupMenu();
    entry(root, 10, if hidden { "Show Cats" } else { "Hide Cats" }, false);
    entry(root, 1, "Open MeowDesk Panel", false);
    entry(root, 2, "Reset Cat Position", false);
    AppendMenuW(root, MF_SEPARATOR, 0, null());
    entry(root, 3, "Click-Through Mode", s.ghost_lock);
    entry(
        root,
        4,
        "App Usage Tracking",
        s.smart_focus_consent == SmartFocusConsent::Granted,
    );
    entry(root, 5, "Sound Effects", s.sound_enabled);
    entry(root, 6, "Switch Corner", false);
    AppendMenuW(root, MF_SEPARATOR, 0, null());
    entry(root, 9, "Quit MeowDesk", false);
    let mut pt = zeroed();
    GetCursorPos(&mut pt);
    SetForegroundWindow(pet.h);
    let id = TrackPopupMenu(
        root,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        0,
        pet.h,
        null(),
    );
    DestroyMenu(root);
    PostMessageW(pet.h, WM_NULL, 0, 0);
    id
}

struct BreakNudge {
    h: HWND,
    _surface: Surface,
    expires_at: Instant,
}
impl Drop for BreakNudge {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.h);
        }
    }
}
impl BreakNudge {
    unsafe fn show(anchor: platform::Rect, area: platform::Rect) -> io::Result<Self> {
        let dpi = GetDpiForSystem() as f32 / 96.0;
        let pixmap = render_break_nudge(dpi);
        let surface = Surface::new(&pixmap)?;
        let w = pixmap.width() as i32;
        let h = pixmap.height() as i32;
        let x = ((anchor.left + anchor.right - w) / 2)
            .clamp(area.left + 8, (area.right - w - 8).max(area.left));
        let y = (anchor.top - h - 8).clamp(area.top + 8, (area.bottom - h - 8).max(area.top));
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            wide("MeoDeskNudge").as_ptr(),
            wide("MeowDesk · Break").as_ptr(),
            WS_POPUP,
            x,
            y,
            w,
            h,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        for (out, c) in std::slice::from_raw_parts_mut(
            surface.dst.cast::<[u8; 4]>(),
            pixmap.pixels().len(),
        )
        .iter_mut()
        .zip(pixmap.pixels())
        {
            *out = [c.blue(), c.green(), c.red(), c.alpha()];
        }
        let blend = BLENDFUNCTION {
            BlendOp: 0,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: 1,
        };
        let pos = POINT { x, y };
        let size = SIZE { cx: w, cy: h };
        UpdateLayeredWindow(
            hwnd,
            null_mut(),
            &pos,
            &size,
            surface.dc,
            &POINT { x: 0, y: 0 },
            0,
            &blend,
            ULW_ALPHA,
        );
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        Ok(Self {
            h: hwnd,
            _surface: surface,
            expires_at: Instant::now() + std::time::Duration::from_secs(12),
        })
    }
}
unsafe extern "system" fn nudge_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_LBUTTONUP || m == WM_RBUTTONUP || m == WM_CLOSE {
        PostMessageW(h, DISMISS, 0, 0);
        return 0;
    }
    DefWindowProcW(h, m, w, l)
}

fn save(store: &AtomicJsonStore, e: &CompanionEngine) -> io::Result<()> {
    store.save_all(e.profile(), e.today())
}
pub unsafe fn run() -> io::Result<()> {
    let result = run_app();
    if let Err(e) = &result {
        // Release builds have no console, so an error would otherwise be invisible.
        MessageBoxW(
            null_mut(),
            wide(&format!("MeowDesk stopped because of an error:\n{e}")).as_ptr(),
            wide("MeowDesk").as_ptr(),
            MB_ICONERROR,
        );
    }
    result
}
unsafe fn run_app() -> io::Result<()> {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    TASKBAR_CREATED.store(
        RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        Ordering::Relaxed,
    );
    let name = wide("MeoDeskNative");
    let class = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: GetModuleHandleW(null()),
        hCursor: LoadCursorW(null_mut(), IDC_HAND),
        lpszClassName: name.as_ptr(),
        ..zeroed()
    };
    if RegisterClassW(&class) == 0 {
        return Err(io::Error::last_os_error());
    }
    let panel_name = wide("MeoDeskPanel");
    let panel_class = WNDCLASSW {
        lpfnWndProc: Some(panel_proc),
        hInstance: GetModuleHandleW(null()),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: panel_name.as_ptr(),
        ..zeroed()
    };
    if RegisterClassW(&panel_class) == 0 {
        return Err(io::Error::last_os_error());
    }
    let nudge_name = wide("MeoDeskNudge");
    let nudge_class = WNDCLASSW {
        lpfnWndProc: Some(nudge_proc),
        hInstance: GetModuleHandleW(null()),
        hCursor: LoadCursorW(null_mut(), IDC_HAND),
        lpszClassName: nudge_name.as_ptr(),
        ..zeroed()
    };
    if RegisterClassW(&nudge_class) == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut panel: Option<Panel> = None;
    let mut nudge: Option<BreakNudge> = None;
    let mut hidden = false;
    let mut next_break_secs: u32 = 45 * 60;
    let mut ignore_until = 0;
    let mut last_click = 0;
    let base = platform::data_dir()?;
    let store = AtomicJsonStore::new(base)?;
    // Two running copies would overwrite each other's progress.
    let Some(_instance) = store.lock_instance()? else {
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
        active.push(all[0].id.clone())
    }
    profile.equip_mode = EquipMode::Pinned(active[0].clone());
    let mut engine =
        CompanionEngine::new(profile, store.load_or_default_today(&date())?, all.clone());
    let mut positions = store.load_positions()?;
    let mut saved_positions = positions.clone();
    let mut unsaved_days: Vec<DailyStats> = Vec::new();
    let mut failed_saves = 0;
    let mut failure: Option<io::Error> = None;
    let (tx, rx) = std::sync::mpsc::sync_channel(128);
    let input = PlatformInputHook::start(tx);
    let start = Instant::now();
    let mut tick = 0;
    let mut controls = Controls::default();
    controls.cursor = input.cursor_pos();
    let mut last_sound = 0;
    let mut level = engine.snapshot().level;
    let mut animations: i32 = 1;
    SystemParametersInfoW(
        SPI_GETCLIENTAREAANIMATION,
        0,
        (&mut animations as *mut i32).cast(),
        0,
    );
    let mut mood = CatMood::ChillVibing;
    let mut area = platform::Rect::new(0, 0, 1024, 768);
    let mut moved = false;
    let mut rects: Vec<(String, platform::Rect)> = Vec::with_capacity(4);
    let mut buddies = Vec::new();
    let mut drag = None;
    let mut fish_drag: Option<usize> = None;
    let mut pets: Vec<Pet> = vec![];
    let mut tray: NOTIFYICONDATAW = zeroed();
    tray.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    tray.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    tray.uCallbackMessage = TRAY;
    tray.uID = 1;
    let png = include_bytes!("../assets/tray.png");
    tray.hIcon = CreateIconFromResourceEx(
        png.as_ptr(),
        png.len() as u32,
        1,
        0x30000,
        0,
        0,
        LR_DEFAULTSIZE,
    );
    if tray.hIcon.is_null() {
        tray.hIcon = LoadIconW(null_mut(), IDI_APPLICATION);
    }
    let tip = wide("MeowDesk · Right-click to open settings");
    tray.szTip[..tip.len()].copy_from_slice(&tip);
    let mut reset = true;
    // Use the display period for the first step after input wakes a settled cat.
    let mut period = refresh_period();
    let mut previous = None;
    let mut synced = false;
    let mut pacer = Pacer::new(period);
    'app: loop {
        if reset {
            Shell_NotifyIconW(NIM_DELETE, &tray);
            pets.clear();
            drag = None;
            fish_drag = None;
            let s = &engine.profile().settings;
            area =
                platform::query_primary_work_area().unwrap_or(platform::Rect::new(0, 0, 1024, 768));
            let dpi = GetDpiForSystem() as f32 / 96.;
            let w = ((148. * s.scale).round() * dpi).round() as i32;
            let h = ((84. * s.scale).round() * dpi).round() as i32;
            let scale = (w, h);
            let (mx, my) = positions
                .get(&s.active_cats[0])
                .copied()
                .unwrap_or_else(|| layout::compute_overlay_origin(area, (w, h), s.corner, 12));
            let near = |x: i32, y: i32| {
                platform::work_area_near(platform::Rect::new(x, y, x + w, y + h)).unwrap_or(area)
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
                let pos = POINT {
                    x: x.clamp(bounds.left, (bounds.right - w).max(bounds.left)),
                    y: y.clamp(bounds.top, (bounds.bottom - h).max(bounds.top)),
                };
                let now = start.elapsed().as_millis() as u64;
                let motion = Motion::new(
                    id,
                    s.cat_outfits.get(id).and_then(|o| o.hat.as_deref()),
                    chrono::Local::now().timestamp_micros() as u64 + i as u64,
                    now,
                );
                match Pet::create(id.clone(), pos, scale, motion) {
                    Ok(pet) => pets.push(pet),
                    Err(e) => failure = Some(e),
                }
            }
            // Leave through the normal exit so progress is saved first.
            if pets.is_empty() {
                break 'app;
            }
            failure = None;
            tray.hWnd = pets[0].h;
            if Shell_NotifyIconW(NIM_ADD, &tray) != 0 && s.ghost_lock {
                for p in &pets {
                    SetWindowLongW(
                        p.h,
                        GWL_EXSTYLE,
                        GetWindowLongW(p.h, GWL_EXSTYLE) | WS_EX_TRANSPARENT as i32,
                    );
                }
            }
            reset = false;
        }
        let mut open_anchor: Option<usize> = None;
        let mut pending_action = PanelAction::None;
        let mut msg: MSG = zeroed();
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.message == WM_DISPLAYCHANGE {
                period = refresh_period();
                pacer = Pacer::new(period);
                previous = None;
            }
            if msg.message == WM_QUIT {
                break 'app;
            }
            if msg.message == DISMISS && nudge.as_ref().is_some_and(|n| n.h == msg.hwnd) {
                nudge = None;
                continue;
            }
            if let Some(v) = &mut panel {
                if msg.hwnd == v.h {
                    match msg.message {
                        DISMISS => {
                            if v.visible {
                                v.hide();
                                ignore_until = start.elapsed().as_millis() + 180;
                            }
                            continue;
                        }
                        WM_MOUSEMOVE => {
                            let lx = (msg.lParam & 0xFFFF) as i16 as f32 / v.ui.dpi();
                            let ly = ((msg.lParam >> 16) & 0xFFFF) as i16 as f32 / v.ui.dpi();
                            if v.ui.on_pointer_move(lx, ly) {
                                let _ = v.paint(&engine);
                            }
                            continue;
                        }
                        WM_LBUTTONUP => {
                            let lx = (msg.lParam & 0xFFFF) as i16 as f32 / v.ui.dpi();
                            let ly = ((msg.lParam >> 16) & 0xFFFF) as i16 as f32 / v.ui.dpi();
                            pending_action = v.ui.on_click(lx, ly, &engine.snapshot());
                            if matches!(pending_action, PanelAction::None) && v.ui.is_dirty() {
                                let _ = v.paint(&engine);
                            }
                            continue;
                        }
                        WM_MOUSEWHEEL => {
                            let delta = ((msg.wParam >> 16) as i16) as f32 / 120.0 * 36.0;
                            if v.ui.on_scroll(delta) {
                                let _ = v.paint(&engine);
                            }
                            continue;
                        }
                        WM_KEYDOWN => {
                            if msg.wParam == 0x1B {
                                v.hide();
                            }
                            continue;
                        }
                        _ => {}
                    }
                }
            }
            if let Some(i) = pets.iter().position(|p| p.h == msg.hwnd) {
                let p = &mut pets[i];
                match msg.message {
                    MENU => {
                        if msg.wParam == 0 {
                            open_anchor = Some(i);
                            continue;
                        }
                        if msg.wParam == 3 {
                            // Every cat window reports this; adding twice is harmless.
                            Shell_NotifyIconW(NIM_ADD, &tray);
                            continue;
                        }
                        if msg.wParam == 2 {
                            // Left-click tray icon restores hidden cats immediately.
                            if hidden {
                                hidden = false;
                                for pet in &pets {
                                    ShowWindow(pet.h, SW_SHOWNOACTIVATE);
                                }
                            } else {
                                open_anchor = Some(0);
                            }
                            continue;
                        }
                        let mut s = engine.profile().settings.clone();
                        let cmd = tray_menu(p, &s, hidden);
                        match cmd {
                            10 => {
                                hidden = !hidden;
                                if hidden {
                                    if let Some(v) = &mut panel {
                                        v.hide();
                                    }
                                    nudge = None;
                                    for pet in &pets {
                                        ShowWindow(pet.h, SW_HIDE);
                                    }
                                } else {
                                    for pet in &pets {
                                        ShowWindow(pet.h, SW_SHOWNOACTIVATE);
                                    }
                                }
                                continue;
                            }
                            1 => {
                                if hidden {
                                    hidden = false;
                                    for pet in &pets {
                                        ShowWindow(pet.h, SW_SHOWNOACTIVATE);
                                    }
                                }
                                if panel.as_ref().is_some_and(|v| v.visible) {
                                    if let Some(v) = &mut panel {
                                        v.hide();
                                    }
                                } else {
                                    open_anchor = Some(0);
                                    if s.ghost_lock {
                                        s.ghost_lock = false;
                                        reset = true;
                                    }
                                }
                            }
                            2 => {
                                positions.clear();
                                reset = true
                            }
                            3 => {
                                s.ghost_lock = !s.ghost_lock;
                                if let Some(v) = &mut panel {
                                    v.hide();
                                }
                                reset = true
                            }
                            4 => {
                                s.smart_focus_consent =
                                    if s.smart_focus_consent == SmartFocusConsent::Granted {
                                        SmartFocusConsent::Denied
                                    } else {
                                        SmartFocusConsent::Granted
                                    }
                            }
                            5 => s.sound_enabled = !s.sound_enabled,
                            6 => {
                                s.corner = if s.corner == CornerAnchor::BottomLeft {
                                    CornerAnchor::BottomRight
                                } else {
                                    CornerAnchor::BottomLeft
                                };
                                positions.clear();
                                reset = true
                            }
                            9 => break 'app,
                            _ => continue,
                        }
                        engine.update_settings(s);
                        let _ = save(&store, &engine);
                    }
                    WM_LBUTTONDOWN => {
                        let (x, y) = input.cursor_pos();
                        let r = p.rect();
                        let nx = (x - r.left) as f32 / (r.right - r.left).max(1) as f32;
                        let ny = (y - r.top) as f32 / (r.bottom - r.top).max(1) as f32;
                        if p.motion.try_grab_fish(nx, ny) {
                            fish_drag = Some(i);
                            SetCapture(p.h);
                        } else {
                            drag = Some((i, x - p.pos.x, y - p.pos.y));
                            SetCapture(p.h);
                        }
                    }
                    WM_LBUTTONUP => {
                        ReleaseCapture();
                        if let Some(idx) = fish_drag.take() {
                            let now_ms = start.elapsed().as_millis() as u64;
                            if idx < pets.len()
                                && pets[idx].motion.release_fish(now_ms)
                                && engine.profile().settings.sound_enabled
                            {
                                crate::sfx::play(None);
                            }
                        }
                        drag = None;
                    }
                    WM_MOUSEMOVE => {
                        if fish_drag == Some(i) {
                            let (x, y) = input.cursor_pos();
                            let r = p.rect();
                            let nx = (x - r.left) as f32 / (r.right - r.left).max(1) as f32;
                            let ny = (y - r.top) as f32 / (r.bottom - r.top).max(1) as f32;
                            let now_ms = start.elapsed().as_millis() as u64;
                            if p.motion.move_fish(nx, ny, now_ms) {
                                ReleaseCapture();
                                fish_drag = None;
                                if engine.profile().settings.sound_enabled {
                                    crate::sfx::play(None);
                                }
                            }
                        } else if let Some((idx, dx, dy)) = drag {
                            if idx == i {
                                let (x, y) = input.cursor_pos();
                                p.pos = POINT {
                                    x: x - dx,
                                    y: y - dy,
                                };
                                SetWindowPos(
                                    p.h,
                                    null_mut(),
                                    p.pos.x,
                                    p.pos.y,
                                    0,
                                    0,
                                    SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
                                );
                                positions.insert(p.id.clone(), (p.pos.x, p.pos.y));
                            }
                        }
                    }
                    _ => {}
                }
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let (seq, x, y) = input.last_right_click();
        if seq != last_click {
            last_click = seq;
            if engine.profile().settings.ghost_lock && !hidden {
                if let Some(idx) = pets.iter().position(|p| p.rect().contains(x, y)) {
                    open_anchor = Some(idx);
                }
            }
        }
        if let Some(anchor_idx) = open_anchor {
            if panel.as_ref().is_some_and(|v| v.visible) {
                if let Some(v) = &mut panel {
                    v.hide();
                }
            } else if start.elapsed().as_millis() >= ignore_until {
                if panel.is_none() {
                    match Panel::create() {
                        Ok(v) => panel = Some(v),
                        Err(e) => {
                            MessageBoxW(
                                null_mut(),
                                wide(&e.to_string()).as_ptr(),
                                wide("MeowDesk").as_ptr(),
                                MB_ICONERROR,
                            );
                        }
                    }
                }
                if let Some(v) = &mut panel {
                    let near = platform::work_area_near(pets[anchor_idx].rect()).unwrap_or(area);
                    let _ = v.show(anchor_idx, &pets, near, &engine);
                }
            }
        }
        let settings_update = match pending_action {
            PanelAction::None => None,
            PanelAction::Close => {
                if let Some(v) = &mut panel {
                    v.hide();
                }
                None
            }
            PanelAction::HideCats => {
                hidden = true;
                nudge = None;
                if let Some(v) = &mut panel {
                    v.hide();
                }
                for pet in &pets {
                    ShowWindow(pet.h, SW_HIDE);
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
                if let Some(v) = &mut panel {
                    v.hide();
                }
                None
            }
            PanelAction::AlignCats => {
                let main = pets[0].rect();
                let near = platform::work_area_near(main).unwrap_or(area);
                let xs = layout::aligned_positions(main, near, pets.len() - 1);
                for (pet, x) in pets.iter_mut().zip(xs) {
                    pet.pos = POINT { x, y: main.top };
                    positions.insert(pet.id.clone(), (x, main.top));
                    SetWindowPos(
                        pet.h,
                        null_mut(),
                        x,
                        main.top,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
                    );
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
                engine.update_settings(s);
                if let Some(mode) = equip_mode {
                    engine.set_equip_mode(mode);
                }
                let _ = save(&store, &engine);
                if let Some(v) = &mut panel {
                    if hide_after {
                        v.hide();
                    } else if v.visible {
                        v.ui.mark_dirty();
                        let _ = v.paint(&engine);
                    }
                }
            }
        }
        if reset {
            continue 'app;
        }

        let now = start.elapsed().as_millis() as u64;
        // While hidden and silent, poll slowly instead of waking for every input.
        if !hidden || engine.profile().settings.sound_enabled {
            input.acknowledge();
        }
        let point = input.cursor_pos();
        if point != controls.cursor {
            controls.pointer(point, area, now);
            moved = true;
        }
        for event in rx.try_iter() {
            if engine.profile().settings.sound_enabled
                && now - last_sound >= 55
                && !matches!(
                    event,
                    platform::TapKind::LeftPawUp | platform::TapKind::RightPawUp
                )
            {
                crate::sfx::play(Some(event));
                last_sound = now;
            }
            controls.event(event, now)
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
                crate::sfx::play(None)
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
                let near = platform::work_area_near(main).unwrap_or(area);
                nudge = BreakNudge::show(main, near).ok();
                next_break_secs = snap.streak_seconds + 45 * 60;
            }
            if nudge.as_ref().is_some_and(|n| Instant::now() >= n.expires_at) {
                nudge = None;
            }
            // A briefly locked file must not close the app. Keep the data and retry.
            unsaved_days.retain(|day| store.save_day_stats_atomic(day).is_err());
            if now / 60000 != tick / 60000 {
                failed_saves = if save(&store, &engine).is_ok() { 0 } else { failed_saves + 1 };
                // One miss is usually a scanner holding the file. Speak up when it persists.
                if failed_saves == 3 {
                    let mut note = tray;
                    note.uFlags = NIF_INFO;
                    note.dwInfoFlags = NIIF_WARNING;
                    let title = wide("MeowDesk");
                    let text = wide("Progress can't be saved. Check disk space and folder access.");
                    note.szInfoTitle[..title.len()].copy_from_slice(&title);
                    note.szInfo[..text.len()].copy_from_slice(&text);
                    Shell_NotifyIconW(NIM_MODIFY, &note);
                }
            }
            if store.take_show_request() && hidden {
                hidden = false;
                for pet in &pets {
                    ShowWindow(pet.h, SW_SHOWNOACTIVATE);
                }
            }
            if positions != saved_positions && drag.is_none() && store.save_positions(&positions).is_ok() {
                saved_positions = positions.clone();
            }
            tick = now;
            if let Some(v) = &mut panel {
                if v.visible {
                    v.ui.mark_dirty();
                    let _ = v.paint(&engine);
                } else if v
                    .hidden_since
                    .is_some_and(|t| t.elapsed().as_secs() >= 60)
                {
                    panel = None;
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
            let dragging = drag.is_some_and(|d| d.0 == i);
            if moved && !dragging && fish_drag != Some(i) && !s.ghost_lock {
                p.motion.hover(
                    (point.0 - rect.left) as f32 / (rect.right - rect.left) as f32,
                    (point.1 - rect.top) as f32 / (rect.bottom - rect.top) as f32,
                    now,
                )
            }
            let pose = p.motion.step(
                &controls,
                now,
                if animations == 0 { f32::INFINITY } else { dt },
                View {
                    rect,
                    drag: dragging,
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
            // Presenting can fail briefly while the display changes. The next step retries.
            let _ = p.paint(pose, s);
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
        // Wait once for the entire batch, never once per pet. The hook thread
        // collects input while DWM presents, so the next step reads the newest point.
        if animate {
            // Dragging follows the cursor at the full refresh rate.
            let blocked = pacer.wait(drag.is_some() || fish_drag.is_some());
            // One instant return just means the frame ended right at a refresh.
            if blocked || synced {
                synced = blocked;
                continue;
            }
            // A disabled compositor or a non-blocking remote session must not spin.
            pacer = Pacer::new(period);
            let left = (period.max(1. / 60.) - frame.elapsed().as_secs_f32()).max(0.001);
            std::thread::sleep(std::time::Duration::from_secs_f32(left));
        } else {
            if !ambient {
                previous = None;
            }
            pacer.last = None;
            synced = false;
            MsgWaitForMultipleObjectsEx(
                0,
                null(),
                if hidden {
                    250
                } else if ambient {
                    50
                } else if now - controls.activity < 750 {
                    16
                } else {
                    60
                },
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
        }
    }
    Shell_NotifyIconW(NIM_DELETE, &tray);
    input.shutdown();
    for day in &unsaved_days {
        let _ = store.save_day_stats_atomic(day);
    }
    if positions != saved_positions {
        let _ = store.save_positions(&positions);
    }
    let saved = save(&store, &engine);
    failure.map_or(saved, Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fps(pacer: &Pacer, hz: f32) -> f32 {
        hz / pacer.refreshes() as f32
    }

    #[test]
    fn common_refresh_rates_get_a_steady_smooth_pace() {
        for hz in [
            50., 59.94, 60., 75., 85., 90., 100., 120., 144., 155., 160., 165., 170., 175., 180., 185.,
            200., 240., 280., 300., 360., 480., 500., 540.,
        ] {
            let mut pacer = Pacer::new(1. / hz);
            let expected = pacer.refreshes();
            assert!((48. ..=101.).contains(&fps(&pacer, hz)), "{hz} Hz");
            // Timer noise and an occasional missed refresh must not change the pace.
            for i in 0..500 {
                let noise = [0., 0.00008, -0.00006, 0.00003, -0.00008][i % 5];
                let missed = if i % 11 == 0 { 2. } else { 1. };
                pacer.record(missed / hz + noise);
                // Above 300 Hz one refresh more or less is under 3.4 ms.
                let slack = (hz > 300.) as u32;
                let drift = pacer.refreshes().abs_diff(expected);
                assert!(drift <= slack, "{hz} Hz, refresh {i}");
            }
        }
        assert_eq!(Pacer::new(1. / 185.).refreshes(), 3);
        assert_eq!(Pacer::new(1. / 30.).refreshes(), 1);
    }

    #[test]
    fn pace_follows_the_measured_rate_not_the_reported_one() {
        // Reported as 185 Hz while the compositor really runs at 60, then the reverse.
        let mut pacer = Pacer::new(1. / 185.);
        (0..8).for_each(|_| pacer.record(1. / 60.));
        assert_eq!(pacer.refreshes(), 1);
        (0..8).for_each(|_| pacer.record(1. / 185.));
        assert_eq!(pacer.refreshes(), 3);
    }

    /// Run on a real display: cargo test --bin meodesk -- --ignored --nocapture
    #[test]
    #[ignore]
    fn measure_this_display() {
        unsafe {
            let mut pacer = Pacer::new(refresh_period());
            let start = Instant::now();
            let blocked = (0..150).filter(|_| pacer.wait(false)).count();
            let fps = 150. / start.elapsed().as_secs_f32();
            let hz = 1. / refresh_period();
            println!("reported {hz:.0} Hz, {} refreshes per frame, {fps:.1} fps, blocked {blocked}/150", pacer.refreshes());
        }
    }
}
