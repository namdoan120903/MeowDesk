//! Shows a picture in a transparent window.

pub use native::NativeSurface;

#[cfg(target_os = "macos")]
mod native {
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
            // SAFETY: the view belongs to a live window, and this is the main thread.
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
            for (dst, c) in f
                .bgra
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(pixmap.pixels())
            {
                *dst = [c.blue(), c.green(), c.red(), c.alpha()];
            }
            drop(f);
            self.area.queue_draw();
        }
    }
}
