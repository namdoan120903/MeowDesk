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
    use objc2::{msg_send, sel};
    use resvg::tiny_skia::Pixmap;
    use std::cell::Cell;
    use std::sync::Arc;
    use tao::platform::macos::WindowExtMacOS;
    use tao::window::Window;

    #[derive(Default)]
    pub struct NativeSurface {
        click_through: Cell<bool>,
        /// What the window was last told about clicks.
        passes: Cell<Option<bool>>,
    }

    impl NativeSurface {
        pub fn attach(window: &Window, _size: (i32, i32)) -> Self {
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
            Self::default()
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

        pub fn present(&mut self, window: &Window, pixmap: &Pixmap) {
            let w = pixmap.width() as usize;
            let h = pixmap.height() as usize;
            let provider = CGDataProvider::from_buffer(Arc::new(pixmap.data().to_vec()));
            let cs =
                // SAFETY: a constant of the system.
                CGColorSpace::create_with_name(unsafe { kCGColorSpaceSRGB })
                    .unwrap_or_else(CGColorSpace::create_device_rgb);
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
            // SAFETY: as above, and the layer retains the image.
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
mod native {
    use gtk::{cairo, gdk, glib, prelude::*};
    use resvg::tiny_skia::Pixmap;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::time::{Duration, Instant};
    use tao::platform::unix::WindowExtUnix;
    use tao::window::Window;

    /// How often the clickable shape follows the picture. Cats do not change much.
    const SHAPE_EVERY: Duration = Duration::from_millis(250);

    pub struct NativeSurface {
        area: gtk::DrawingArea,
        /// The picture that is shown.
        frame: Rc<RefCell<Option<cairo::ImageSurface>>>,
        /// When the clickable shape was last set.
        shaped: Cell<Option<Instant>>,
        /// Whether the desktop can show windows that are partly transparent.
        see_through: Cell<bool>,
        /// The picture changed after that.
        outdated: Cell<bool>,
        /// The picture changed after the window was last cut to its shape.
        uncut: Cell<bool>,
        click_through: Cell<bool>,
    }

    impl NativeSurface {
        /// `size` is the size of the window in logical pixels.
        pub fn attach(window: &Window, size: (i32, i32)) -> Self {
            let gtk_win = window.gtk_window();
            // Not a normal window, so tiling window managers leave it where it is.
            gtk_win.set_type_hint(gdk::WindowTypeHint::Utility);
            gtk_win.set_skip_pager_hint(true);

            let frame = Rc::new(RefCell::new(None::<cairo::ImageSurface>));
            let area = gtk::DrawingArea::new();
            // A window that cannot be resized gets the size that its content asks for, and not
            // the one that it was created with.
            area.set_size_request(size.0, size.1);
            let shown = frame.clone();
            area.connect_draw(move |widget, cr| {
                cr.set_operator(cairo::Operator::Source);
                cr.set_source_rgba(0., 0., 0., 0.);
                let _ = cr.paint();
                if let Some(picture) = &*shown.borrow() {
                    // One pixel of the picture is one pixel of the screen.
                    let scale = 1. / f64::from(widget.scale_factor());
                    cr.scale(scale, scale);
                    let _ = cr.set_source_surface(picture, 0., 0.);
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
            Self {
                area,
                frame,
                shaped: Cell::new(None),
                see_through: Cell::new(true),
                outdated: Cell::new(true),
                uncut: Cell::new(true),
                click_through: Cell::new(false),
            }
        }

        pub fn present(&mut self, window: &Window, pixmap: &Pixmap) {
            let (w, h) = (pixmap.width() as i32, pixmap.height() as i32);
            let mut bgra = vec![0; pixmap.data().len()];
            let pixels = bgra.as_chunks_mut::<4>().0;
            for (to, c) in pixels.iter_mut().zip(pixmap.pixels()) {
                *to = [c.blue(), c.green(), c.red(), c.alpha()];
            }
            let picture =
                cairo::ImageSurface::create_for_data(bgra, cairo::Format::ARgb32, w, h, w * 4);
            self.frame.replace(picture.ok());
            self.area.queue_draw();

            self.outdated.set(true);
            self.uncut.set(true);
            self.follow(window, pixmap, (0., 0.));
        }

        /// Lets clicks through where the picture is empty.
        pub fn follow(&self, window: &Window, pixmap: &Pixmap, _cursor: (f32, f32)) {
            let gtk_win = window.gtk_window();
            let scale = self.area.scale_factor();
            // Some remote desktops have no pictures with transparency at all.
            let has_alpha = gtk_win.visual().is_none_or(|v| v.depth() == 32);
            let see_through = has_alpha && self.area.screen().is_none_or(|s| s.is_composited());
            let changed = self.see_through.replace(see_through) != see_through;
            if changed {
                self.outdated.set(true);
                self.uncut.set(true);
            }
            if !see_through && self.uncut.replace(false) {
                // This desktop would show a black box around the picture, so cut it off. A faded
                // cat would look black too, so all of it goes away until it is back.
                gtk_win.shape_combine_region(Some(&covered(pixmap, scale, 128)));
            } else if see_through && changed {
                gtk_win.shape_combine_region(Some(&nearly_everything(pixmap, scale)));
            }

            let is_old = |at: Instant| at.elapsed() >= SHAPE_EVERY;
            let is_due = self.shaped.get().is_none_or(is_old);
            if self.outdated.get() && !self.click_through.get() && (is_due || !see_through) {
                self.shaped.set(Some(Instant::now()));
                gtk_win.input_shape_combine_region(Some(&covered(pixmap, scale, 1)));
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

    /// Where the picture is at least this opaque, in logical pixels.
    fn covered(pixmap: &Pixmap, scale: i32, alpha: u8) -> cairo::Region {
        let (width, step) = (pixmap.width() as usize, scale as usize);
        let mut bars = Vec::new();
        for (y, rows) in pixmap.pixels().chunks_exact(width * step).enumerate() {
            let mut x = 0;
            let row = rows[..width].iter().step_by(step);
            for run in row
                .map(|c| c.alpha() >= alpha)
                .collect::<Vec<_>>()
                .chunk_by(|a, b| a == b)
            {
                let length = run.len() as i32;
                if run[0] {
                    bars.push(cairo::RectangleInt::new(x, y as i32, length, 1));
                }
                x += length;
            }
        }
        cairo::Region::create_rectangles(&bars)
    }
}
