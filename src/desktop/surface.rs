//! Shows a picture in a transparent window.

pub use native::NativeSurface;

#[cfg(target_os = "macos")]
mod native {
    use core_graphics::base::{
        kCGBitmapByteOrderDefault, kCGImageAlphaPremultipliedLast, kCGRenderingIntentDefault,
    };
    use core_graphics::color_space::{kCGColorSpaceSRGB, CGColorSpace};
    use core_graphics::data_provider::CGDataProvider;
    use core_graphics::image::CGImage;
    use foreign_types_shared::ForeignType;
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send, sel};
    use resvg::tiny_skia::Pixmap;
    use std::cell::Cell;
    use std::sync::Arc;
    use tao::platform::macos::WindowExtMacOS;
    use tao::window::Window;

    #[link(name = "QuartzCore", kind = "framework")]
    extern "C" {}

    pub struct NativeSurface {
        click_through: Cell<bool>,
        /// What the window was last told about clicks.
        passes: Cell<Option<bool>>,
        /// Reused across frames so `CGColorSpaceCreateWithName` is not called every frame.
        color_space: CGColorSpace,
    }

    impl NativeSurface {
        pub fn attach(window: &Window, _size: (i32, i32), _overlay: bool) -> Self {
            // SAFETY: the view belongs to a live window, and this is the main thread.
            unsafe {
                let ns_view = window.ns_view() as *mut AnyObject;
                if !ns_view.is_null() {
                    let _: () = msg_send![ns_view, setWantsLayer: Bool::YES];
                    // NSViewLayerContentsRedrawNever: AppKit would replace the picture with
                    // what the view draws by itself, which is nothing.
                    let _: () = msg_send![ns_view, setLayerContentsRedrawPolicy: 0_isize];
                }
            }
            // SAFETY: `kCGColorSpaceSRGB` is a system constant.
            let color_space = CGColorSpace::create_with_name(unsafe { kCGColorSpaceSRGB })
                .unwrap_or_else(CGColorSpace::create_device_rgb);
            Self {
                click_through: Cell::new(false),
                passes: Cell::new(None),
                color_space,
            }
        }

        /// Puts a window above normal windows and next to full-screen apps, without animations
        /// of its own. The one that takes the focus goes above the others, which never do.
        pub fn raise(window: &Window, takes_focus: bool) {
            // NSStatusWindowLevel is 25.
            let level: isize = if takes_focus { 26 } else { 25 };
            // NSWindowCollectionBehavior: CanJoinAllSpaces, Stationary, IgnoresCycle and
            // FullScreenAuxiliary.
            const BEHAVIOR: usize = 1 | 1 << 4 | 1 << 6 | 1 << 8;
            const NO_ANIMATION: isize = 2;
            let ns_window = window.ns_window() as *mut AnyObject;
            if ns_window.is_null() {
                return;
            }
            // SAFETY: the window is alive, this is the main thread, and the types match. The last
            // call is not documented, so it is only made when the window knows it.
            unsafe {
                let _: () = msg_send![ns_window, setLevel: level];
                let _: () = msg_send![ns_window, setCollectionBehavior: BEHAVIOR];
                let _: () = msg_send![ns_window, setAnimationBehavior: NO_ANIMATION];
                let prevents = sel!(_setPreventsActivation:);
                let known: bool = msg_send![ns_window, respondsToSelector: prevents];
                if known && !takes_focus {
                    let _: () = msg_send![ns_window, _setPreventsActivation: true];
                }
            }
        }

        /// Lets every click go to what is behind the window.
        pub fn set_click_through(&self, window: &Window, on: bool) {
            self.click_through.set(on);
            self.pass_clicks(window, on);
        }

        /// Lets clicks through where the picture is empty. `cursor` is inside the window, from 0
        /// to 1.
        pub fn follow(&self, window: &Window, picture: &Pixmap, cursor: (f32, f32)) {
            let x = (cursor.0 * picture.width() as f32) as i32;
            let y = (cursor.1 * picture.height() as f32) as i32;
            let is_inside = x >= 0 && y >= 0 && x < picture.width() as i32;
            let pixel = picture.pixel(x.max(0) as u32, y.max(0) as u32);
            let hits = is_inside && pixel.is_some_and(|c| c.alpha() > 0);
            self.pass_clicks(window, self.click_through.get() || !hits);
        }

        fn pass_clicks(&self, window: &Window, on: bool) {
            // The cat stays clickable when this fails.
            if self.passes.replace(Some(on)) != Some(on) {
                let _ = window.set_ignore_cursor_events(on);
            }
        }

        pub fn present_with_alpha(&mut self, window: &Window, pixmap: &Pixmap, alpha: u8) {
            let w = pixmap.width() as usize;
            let h = pixmap.height() as usize;
            let bytes = if alpha == u8::MAX {
                pixmap.data().to_vec()
            } else {
                let a = u16::from(alpha);
                pixmap
                    .data()
                    .iter()
                    .map(|&v| (u16::from(v) * a / 255) as u8)
                    .collect()
            };
            let provider = CGDataProvider::from_buffer(Arc::new(bytes));
            let image = CGImage::new(
                w,
                h,
                8,
                32,
                w * 4,
                &self.color_space,
                kCGBitmapByteOrderDefault | kCGImageAlphaPremultipliedLast,
                &provider,
                false,
                kCGRenderingIntentDefault,
            );
            // SAFETY: as above, and the layer retains the image. Disabling implicit Core
            // Animation actions prevents a 0.25s crossfade transaction on every frame update.
            unsafe {
                let ns_view = window.ns_view() as *mut AnyObject;
                if !ns_view.is_null() {
                    let layer: *mut AnyObject = msg_send![ns_view, layer];
                    if !layer.is_null() {
                        let ptr = image.as_ptr() as *const AnyObject;
                        let _: () = msg_send![class!(CATransaction), begin];
                        let _: () = msg_send![class!(CATransaction), setDisableActions: Bool::YES];
                        let _: () = msg_send![layer, setContents: ptr];
                        let _: () = msg_send![class!(CATransaction), commit];
                    }
                }
            }
        }

        pub fn present(&mut self, window: &Window, pixmap: &Pixmap) {
            self.present_with_alpha(window, pixmap, u8::MAX);
        }
    }
}

#[cfg(target_os = "linux")]
mod native {
    use gtk::{cairo, gdk, glib, prelude::*};
    use resvg::tiny_skia::Pixmap;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::sync::Once;
    use std::time::{Duration, Instant};
    use tao::platform::unix::WindowExtUnix;
    use tao::window::Window;

    /// How often the clickable shape follows the picture. Cats do not change much.
    const SHAPE_EVERY: Duration = Duration::from_millis(250);

    /// Strips any GTK theme background, border or client-side shadow from transparent windows.
    fn install_transparent_css() {
        static INSTALLED: Once = Once::new();
        INSTALLED.call_once(|| {
            let Some(screen) = gdk::Screen::default() else {
                return;
            };
            let provider = gtk::CssProvider::new();
            let _ = provider.load_from_data(
                b"window, window.background {\n\
                    background-color: transparent;\n\
                    background-image: none;\n\
                    border: none;\n\
                    box-shadow: none;\n\
                  }\n\
                  decoration {\n\
                    box-shadow: none;\n\
                    margin: 0px;\n\
                    border: none;\n\
                    border-radius: 0px;\n\
                  }\n",
            );
            gtk::StyleContext::add_provider_for_screen(
                &screen,
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        });
    }

    pub struct NativeSurface {
        area: gtk::DrawingArea,
        /// The picture that is shown, reused across frames to avoid per-frame allocations.
        frame: Rc<RefCell<Option<cairo::ImageSurface>>>,
        /// When the clickable shape was last set.
        shaped: Cell<Option<Instant>>,
        /// Whether the desktop can show windows that are partly transparent.
        see_through: Rc<Cell<bool>>,
        /// Whether `see_through` changed since the last `follow`.
        composited_changed: Rc<Cell<bool>>,
        /// Disconnected on drop so `gdk::Screen` never accumulates dead closures.
        composited_signal: Option<(gdk::Screen, glib::SignalHandlerId)>,
        /// The picture changed after the input shape was last set.
        outdated: Cell<bool>,
        /// The picture changed after the window was last cut to its shape.
        uncut: Cell<bool>,
        /// Last alpha passed to `present_with_alpha`, used for non-composited shape cutting.
        last_alpha: Cell<u8>,
        click_through: Cell<bool>,
        /// Last applied input shape rectangles, to skip identical XShape round-trips.
        last_input_bars: RefCell<Vec<cairo::RectangleInt>>,
        /// Reusable scratch buffer for building region rectangles.
        scratch_bars: RefCell<Vec<cairo::RectangleInt>>,
    }

    impl Drop for NativeSurface {
        fn drop(&mut self) {
            if let Some((screen, id)) = self.composited_signal.take() {
                screen.disconnect(id);
            }
        }
    }

    impl NativeSurface {
        /// `size` is the size of the window in logical pixels. `overlay` selects a shadowless
        /// floating window type for cats and nudges so compositors like Muffin do not draw a
        /// rectangular drop shadow around transparent art.
        pub fn attach(window: &Window, size: (i32, i32), overlay: bool) -> Self {
            install_transparent_css();
            let gtk_win = window.gtk_window();
            // Not a normal window, so tiling window managers leave it where it is. `Notification`
            // also suppresses Muffin/Mutter server-side drop shadows on transparent overlays.
            gtk_win.set_type_hint(if overlay {
                gdk::WindowTypeHint::Notification
            } else {
                gdk::WindowTypeHint::Utility
            });
            gtk_win.set_skip_pager_hint(true);

            let frame = Rc::new(RefCell::new(None::<cairo::ImageSurface>));
            let area = gtk::DrawingArea::new();
            // A window that cannot be resized gets the size that its content asks for, and not
            // the one that it was created with.
            area.set_size_request(size.0, size.1);
            let shown = frame.clone();
            area.connect_draw(move |widget, cr| {
                cr.set_operator(cairo::Operator::Source);
                if let Some(picture) = &*shown.borrow() {
                    // One pixel of the picture is one pixel of the screen. With `Operator::Source`
                    // painting the surface replaces every pixel directly, so a separate clear pass
                    // is only needed before the first frame exists.
                    let scale = 1. / f64::from(widget.scale_factor());
                    cr.scale(scale, scale);
                    let _ = cr.set_source_surface(picture, 0., 0.);
                    let _ = cr.paint();
                } else {
                    cr.set_source_rgba(0., 0., 0., 0.);
                    let _ = cr.paint();
                }
                glib::Propagation::Proceed
            });
            if let Some(vbox) = window.default_vbox() {
                vbox.pack_start(&area, true, true, 0);
                vbox.show();
            } else {
                gtk_win.add(&area);
            }
            area.show();
            // The box around the area draws on the window itself. GTK takes the input shape of
            // the window away when it realizes the box, so do that before there is a shape, and
            // not when the window is shown. Click-through would be lost otherwise.
            area.realize();

            let has_alpha = gtk_win.visual().is_none_or(|v| v.depth() == 32);
            let initial_see_through = has_alpha && area.screen().is_none_or(|s| s.is_composited());
            let see_through = Rc::new(Cell::new(initial_see_through));
            let composited_changed = Rc::new(Cell::new(false));
            let composited_signal = area.screen().map(|screen| {
                let st = see_through.clone();
                let changed = composited_changed.clone();
                let win_weak = gtk_win.downgrade();
                let id = screen.connect_composited_changed(move |s| {
                    let alpha = win_weak
                        .upgrade()
                        .is_none_or(|w| w.visual().is_none_or(|v| v.depth() == 32));
                    let now = alpha && s.is_composited();
                    if st.replace(now) != now {
                        changed.set(true);
                    }
                });
                (screen, id)
            });

            Self {
                area,
                frame,
                shaped: Cell::new(None),
                see_through,
                composited_changed,
                composited_signal,
                outdated: Cell::new(true),
                uncut: Cell::new(true),
                last_alpha: Cell::new(u8::MAX),
                click_through: Cell::new(false),
                last_input_bars: RefCell::new(Vec::new()),
                scratch_bars: RefCell::new(Vec::new()),
            }
        }

        pub fn drawing_area(&self) -> &gtk::DrawingArea {
            &self.area
        }

        /// Captures both discrete mouse-wheel (`Up`/`Down`) and smooth touchpad scroll events on
        /// Linux. `tao` 0.38 omits `SMOOTH_SCROLL_MASK` and only reads `event.delta()`, which is
        /// always `(0.0, 0.0)` for discrete wheel ticks in GTK3.
        pub fn watch_scroll(window: &Window) -> Rc<Cell<f32>> {
            let gtk_win = window.gtk_window();
            gtk_win.add_events(gdk::EventMask::SCROLL_MASK | gdk::EventMask::SMOOTH_SCROLL_MASK);
            let pending = Rc::new(Cell::new(0.0_f32));
            let acc = pending.clone();
            gtk_win.connect_scroll_event(move |_, event| {
                let lines = match event.direction() {
                    gdk::ScrollDirection::Up => 1.0_f32,
                    gdk::ScrollDirection::Down => -1.0_f32,
                    gdk::ScrollDirection::Smooth => -event.delta().1 as f32,
                    _ => 0.0_f32,
                };
                if lines != 0.0 {
                    acc.set(acc.get() + lines);
                }
                glib::Propagation::Proceed
            });
            pending
        }

        pub fn present(&mut self, window: &Window, pixmap: &Pixmap) {
            self.present_with_alpha(window, pixmap, u8::MAX);
        }

        pub fn present_with_alpha(&mut self, window: &Window, pixmap: &Pixmap, alpha: u8) {
            let (w, h) = (pixmap.width() as i32, pixmap.height() as i32);
            let mut slot = self.frame.borrow_mut();
            let needs_new = slot
                .as_ref()
                .is_none_or(|s| s.width() != w || s.height() != h);
            if needs_new {
                *slot = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).ok();
            }
            let wrote = slot
                .as_mut()
                .is_some_and(|surface| write_surface(surface, pixmap, alpha));
            if !wrote {
                // If Cairo still holds a temporary reference (`BorrowError::NonExclusive`),
                // allocate a fresh surface so the frame is never silently dropped.
                if let Ok(mut fresh) = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h) {
                    let _ = write_surface(&mut fresh, pixmap, alpha);
                    *slot = Some(fresh);
                }
            }
            drop(slot);
            self.area.queue_draw();

            self.last_alpha.set(alpha);
            self.outdated.set(true);
            self.uncut.set(true);
            self.follow(window, pixmap, (0., 0.));
        }

        /// Lets clicks through where the picture is empty.
        pub fn follow(&self, window: &Window, pixmap: &Pixmap, _cursor: (f32, f32)) {
            let changed = self.composited_changed.replace(false);
            let see_through = self.see_through.get();
            if changed {
                self.outdated.set(true);
                self.uncut.set(true);
                self.last_input_bars.borrow_mut().clear();
            }
            if !self.outdated.get() && !self.uncut.get() && !changed {
                return;
            }
            let gtk_win = window.gtk_window();
            let scale = self.area.scale_factor();
            if !see_through && self.uncut.replace(false) {
                // This desktop would show a black box around the picture, so cut it off. A faded
                // cat would look black too, so all of it goes away until it is back.
                let alpha = self.last_alpha.get();
                let region = if alpha < 128 {
                    cairo::Region::create()
                } else {
                    let threshold = (128_u32 * 255).div_ceil(u32::from(alpha)).min(255) as u8;
                    let mut bars = self.scratch_bars.borrow_mut();
                    fill_covered(pixmap, scale, threshold, &mut bars);
                    cairo::Region::create_rectangles(&bars)
                };
                gtk_win.shape_combine_region(Some(&region));
            } else if see_through && changed {
                gtk_win.shape_combine_region(Some(&nearly_everything(pixmap, scale)));
            }

            let is_old = |at: Instant| at.elapsed() >= SHAPE_EVERY;
            let is_due = self.shaped.get().is_none_or(is_old);
            if self.outdated.get() && !self.click_through.get() && (is_due || !see_through) {
                self.shaped.set(Some(Instant::now()));
                let mut bars = self.scratch_bars.borrow_mut();
                fill_covered(pixmap, scale, 1, &mut bars);
                let mut last = self.last_input_bars.borrow_mut();
                if *last != *bars {
                    gtk_win
                        .input_shape_combine_region(Some(&cairo::Region::create_rectangles(&bars)));
                    last.clear();
                    last.extend_from_slice(&bars);
                }
                self.outdated.set(false);
            }
        }

        /// Gives the keyboard to the window each time it is shown. Window managers ignore this
        /// before the window is on the screen.
        pub fn focus_when_shown(window: &Window) {
            window.gtk_window().connect_map_event(|gtk_win, _| {
                take_focus(gtk_win);
                glib::Propagation::Proceed
            });
        }

        pub fn focus(window: &Window) {
            take_focus(window.gtk_window());
        }

        /// Lets every click go to what is behind the window.
        pub fn set_click_through(&self, window: &Window, on: bool) {
            self.click_through.set(on);
            // The next picture brings the shape back.
            self.shaped.set(None);
            self.outdated.set(true);
            self.last_input_bars.borrow_mut().clear();
            let shape = on.then(cairo::Region::create);
            window
                .gtk_window()
                .input_shape_combine_region(shape.as_ref());
        }
    }

    /// Window managers may refuse this without the current time.
    fn take_focus(gtk_win: &gtk::ApplicationWindow) {
        let is_x11 = |w: &gdk::Window| w.type_().name() == "GdkX11Window";
        if let Some(w) = gtk_win.window().filter(is_x11) {
            // SAFETY: the window is alive, and it is one of X11.
            let now = unsafe { gdk_x11_sys::gdk_x11_get_server_time(w.as_ptr().cast()) };
            gtk_win.present_with_time(now);
        }
    }

    /// The whole window without its first pixel, which is empty in the pictures. When the shape
    /// of a window without a frame is taken away, Muffin and Mutter keep the mask they made from
    /// it (`update_shape_region` in `meta-window-actor-x11.c`), and would go on cutting the cat
    /// to an old picture. Only another shape replaces the mask, and GDK takes the shape away
    /// when it covers everything (`apply_clip_as_shape` in `gdkwindow.c`).
    fn nearly_everything(pixmap: &Pixmap, scale: i32) -> cairo::Region {
        let (w, h) = (
            pixmap.width() as i32 / scale,
            pixmap.height() as i32 / scale,
        );
        cairo::Region::create_rectangles(&[
            cairo::RectangleInt::new(1, 0, w - 1, 1),
            cairo::RectangleInt::new(0, 1, w, h - 1),
        ])
    }

    fn write_surface(surface: &mut cairo::ImageSurface, pixmap: &Pixmap, alpha: u8) -> bool {
        let stride = surface.stride() as usize;
        let Ok(mut data) = surface.data() else {
            return false;
        };
        let row_bytes = (pixmap.width() as usize) * 4;
        let src_bytes = pixmap.data();
        if stride == row_bytes {
            blit_rgba_to_bgra(src_bytes, &mut data[..src_bytes.len()], alpha);
        } else {
            for (y, src_row) in src_bytes.chunks_exact(row_bytes).enumerate() {
                let dst_row = &mut data[y * stride..y * stride + row_bytes];
                blit_rgba_to_bgra(src_row, dst_row, alpha);
            }
        }
        true
    }

    /// Converts premultiplied RGBA pixels into Cairo's native ARGB32 (BGRA on little-endian),
    /// optionally scaling every channel by `alpha` without cloning the source pixmap.
    fn blit_rgba_to_bgra(src: &[u8], dst: &mut [u8], alpha: u8) {
        let src_px = src.as_chunks::<4>().0;
        let dst_px = dst.as_chunks_mut::<4>().0;
        if alpha == u8::MAX {
            #[cfg(target_endian = "little")]
            for (to, from) in dst_px.iter_mut().zip(src_px) {
                let px = u32::from_ne_bytes(*from);
                let swizzled =
                    (px & 0xFF00_FF00) | ((px & 0x00FF_0000) >> 16) | ((px & 0x0000_00FF) << 16);
                *to = swizzled.to_ne_bytes();
            }
            #[cfg(target_endian = "big")]
            for (to, from) in dst_px.iter_mut().zip(src_px) {
                *to = [from[3], from[0], from[1], from[2]];
            }
        } else {
            let a = u16::from(alpha);
            for (to, from) in dst_px.iter_mut().zip(src_px) {
                let r = (u16::from(from[0]) * a / 255) as u8;
                let g = (u16::from(from[1]) * a / 255) as u8;
                let b = (u16::from(from[2]) * a / 255) as u8;
                let al = (u16::from(from[3]) * a / 255) as u8;
                #[cfg(target_endian = "little")]
                {
                    *to = [b, g, r, al];
                }
                #[cfg(target_endian = "big")]
                {
                    *to = [al, r, g, b];
                }
            }
        }
    }

    /// Fills `out` with horizontal runs where the picture is at least `alpha` opaque, in logical
    /// pixels, without intermediate per-row heap allocations.
    fn fill_covered(pixmap: &Pixmap, scale: i32, alpha: u8, out: &mut Vec<cairo::RectangleInt>) {
        out.clear();
        let (width, step) = (pixmap.width() as usize, scale.max(1) as usize);
        for (y, rows) in pixmap.pixels().chunks_exact(width * step).enumerate() {
            let mut x = 0_i32;
            let mut run_start: Option<i32> = None;
            for c in rows[..width].iter().step_by(step) {
                if c.alpha() >= alpha {
                    if run_start.is_none() {
                        run_start = Some(x);
                    }
                } else if let Some(start) = run_start.take() {
                    out.push(cairo::RectangleInt::new(start, y as i32, x - start, 1));
                }
                x += 1;
            }
            if let Some(start) = run_start {
                out.push(cairo::RectangleInt::new(start, y as i32, x - start, 1));
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn blit_swizzles_rgba_and_scales_alpha() {
            let src = [10, 20, 30, 255, 100, 150, 200, 200];
            let mut dst = [0_u8; 8];
            blit_rgba_to_bgra(&src, &mut dst, u8::MAX);
            assert_eq!(dst, [30, 20, 10, 255, 200, 150, 100, 200]);

            blit_rgba_to_bgra(&src, &mut dst, 128);
            assert_eq!(
                dst,
                [
                    (30_u16 * 128 / 255) as u8,
                    (20_u16 * 128 / 255) as u8,
                    (10_u16 * 128 / 255) as u8,
                    (255_u16 * 128 / 255) as u8,
                    (200_u16 * 128 / 255) as u8,
                    (150_u16 * 128 / 255) as u8,
                    (100_u16 * 128 / 255) as u8,
                    (200_u16 * 128 / 255) as u8,
                ]
            );
        }

        #[test]
        fn fill_covered_finds_horizontal_runs_at_any_scale() {
            let mut pm = Pixmap::new(4, 2).unwrap();
            let px = pm.data_mut();
            // Row 0: opaque at x=0,1 and x=3
            px[3] = 200;
            px[7] = 200;
            px[15] = 200;
            // Row 1: opaque at x=2
            px[16 + 11] = 200;

            let mut bars = Vec::new();
            fill_covered(&pm, 1, 128, &mut bars);
            assert_eq!(
                bars,
                vec![
                    cairo::RectangleInt::new(0, 0, 2, 1),
                    cairo::RectangleInt::new(3, 0, 1, 1),
                    cairo::RectangleInt::new(2, 1, 1, 1),
                ]
            );

            // At scale 2, samples (0,0) and (2,0) -> only x=0 is opaque.
            fill_covered(&pm, 2, 128, &mut bars);
            assert_eq!(bars, vec![cairo::RectangleInt::new(0, 0, 1, 1)]);
        }
    }
}
