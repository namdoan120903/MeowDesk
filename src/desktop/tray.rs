//! The tray icon and its menu.
//!
//! On Linux, uses StatusNotifierItem (`ksni`) when the desktop provides a StatusNotifierWatcher
//! over D-Bus, and falls back to an X11 XEmbed `GtkStatusIcon` on desktops that only run a legacy
//! systray (such as Linux Mint Cinnamon without XApp Status Applet).

use std::sync::Arc;

use meodesk::domain::types::UserSettings;
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg::Tree,
};
use tao::event_loop::EventLoopProxy;
use tray_icon::{
    menu::{CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem},
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

use crate::{
    session::SaveHealth,
    tray_menu::{MenuEntry, TrayCommand, MENU, QUIT_LABEL, SAVE_WARNING},
};

const TIP: &str = "MeowDesk · Right-click a cat to open settings";

pub enum TrayEvent {
    Menu(MenuId),
    /// A click on the icon itself.
    Click,
    #[cfg(target_os = "linux")]
    Command(TrayCommand),
    #[cfg(target_os = "linux")]
    Quit,
}

pub enum MenuChoice {
    /// Show the settings, or the cats when they are hidden.
    Open,
    Command(TrayCommand),
    Quit,
}

/// The menu item of a command. Switches have a check mark.
enum Entry {
    Plain(MenuItem),
    Switch(CheckMenuItem),
}

impl Entry {
    fn as_item(&self) -> &dyn IsMenuItem {
        match self {
            Self::Plain(item) => item,
            Self::Switch(item) => item,
        }
    }
}

struct SniTray {
    icon: TrayIcon,
    entries: Vec<(TrayCommand, Entry)>,
    quit: MenuItem,
}

enum TrayBackend {
    Sni(SniTray),
    #[cfg(target_os = "linux")]
    XEmbed(xembed::XEmbedTray),
}

pub struct Tray {
    backend: TrayBackend,
    /// What the menu shows now: whether the cats are hidden, and the check marks.
    shown: Option<(bool, Vec<Option<bool>>)>,
}

fn render_icon_rgba() -> Option<Vec<u8>> {
    let tree = Tree::from_str(include_str!("../../assets/icon.svg"), &Default::default()).ok()?;
    let mut picture = Pixmap::new(64, 64)?;
    resvg::render(&tree, Transform::identity(), &mut picture.as_mut());
    Some(picture.data().to_vec())
}

fn load_icon() -> Option<Icon> {
    Icon::from_rgba(render_icon_rgba()?, 64, 64).ok()
}

impl Tray {
    /// Returns `None` on desktops without a tray.
    pub fn new(proxy: EventLoopProxy<TrayEvent>) -> Option<Self> {
        #[cfg(target_os = "linux")]
        if !xembed::has_sni_watcher() {
            if let Some(tray) = xembed::XEmbedTray::new(proxy.clone()) {
                return Some(Self {
                    backend: TrayBackend::XEmbed(tray),
                    shown: None,
                });
            }
        }
        let sni = SniTray::new(proxy)?;
        Some(Self {
            backend: TrayBackend::Sni(sni),
            shown: None,
        })
    }

    pub fn choice(&self, event: &TrayEvent) -> Option<MenuChoice> {
        match event {
            TrayEvent::Click => Some(MenuChoice::Open),
            #[cfg(target_os = "linux")]
            TrayEvent::Command(command) => Some(MenuChoice::Command(*command)),
            #[cfg(target_os = "linux")]
            TrayEvent::Quit => Some(MenuChoice::Quit),
            TrayEvent::Menu(id) => match &self.backend {
                TrayBackend::Sni(sni) => {
                    if *id == sni.quit.id() {
                        return Some(MenuChoice::Quit);
                    }
                    sni.entries
                        .iter()
                        .find(|(_, entry)| entry.as_item().id() == id)
                        .map(|(command, _)| MenuChoice::Command(*command))
                }
                #[cfg(target_os = "linux")]
                TrayBackend::XEmbed(_) => None,
            },
        }
    }

    /// Makes the menu match the settings. Does nothing when it already does.
    pub fn sync(&mut self, settings: &UserSettings, hidden: bool) {
        let marks: Vec<Option<bool>> = MENU
            .iter()
            .filter_map(|entry| match entry {
                MenuEntry::Command(command) => Some(command.checked(settings)),
                _ => None,
            })
            .collect();
        let now = Some((hidden, marks));
        if self.shown == now {
            return;
        }
        match &mut self.backend {
            TrayBackend::Sni(sni) => {
                for (command, entry) in &sni.entries {
                    match entry {
                        Entry::Plain(item) => item.set_text(command.label(hidden)),
                        Entry::Switch(item) => {
                            item.set_checked(command.checked(settings) == Some(true));
                        }
                    }
                }
            }
            #[cfg(target_os = "linux")]
            TrayBackend::XEmbed(tray) => tray.sync(settings, hidden),
        }
        self.shown = now;
    }

    pub fn show_health(&self, saves: SaveHealth) {
        let tip = match saves {
            SaveHealth::Unchanged => return,
            SaveHealth::Failing => SAVE_WARNING,
            SaveHealth::Recovered => TIP,
        };
        match &self.backend {
            TrayBackend::Sni(sni) => {
                let _ = sni.icon.set_tooltip(Some(tip));
            }
            #[cfg(target_os = "linux")]
            TrayBackend::XEmbed(tray) => tray.set_tooltip(tip),
        }
    }
}

impl SniTray {
    fn new(proxy: EventLoopProxy<TrayEvent>) -> Option<Self> {
        let menu = Menu::new();
        let quit = MenuItem::new(QUIT_LABEL, true, None);
        let settings = UserSettings::default();
        let mut entries = Vec::new();
        for entry in MENU {
            match entry {
                MenuEntry::Command(command) => {
                    let label = command.label(false);
                    let entry = match command.checked(&settings) {
                        Some(on) => Entry::Switch(CheckMenuItem::new(label, true, on, None)),
                        None => Entry::Plain(MenuItem::new(label, true, None)),
                    };
                    menu.append(entry.as_item()).ok()?;
                    entries.push((command, entry));
                }
                MenuEntry::Separator => menu.append(&PredefinedMenuItem::separator()).ok()?,
                MenuEntry::Quit => menu.append(&quit).ok()?,
            }
        }

        let mut builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(TIP);
        if let Some(icon) = load_icon() {
            builder = builder.with_icon(icon);
        }
        let icon = builder.build().ok()?;
        // Sending only fails while the app is closing.
        let clicks = proxy.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let _ = proxy.send_event(TrayEvent::Menu(event.id));
        })));
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            let is_click = matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            );
            if is_click {
                let _ = clicks.send_event(TrayEvent::Click);
            }
        }));
        Some(Self {
            icon,
            entries,
            quit,
        })
    }
}

#[cfg(target_os = "linux")]
mod xembed {
    use std::cell::Cell;
    use std::ffi::{c_char, c_int, c_void, CString};
    use std::rc::Rc;

    use gtk::{gdk_pixbuf, gio, glib, prelude::*};
    use meodesk::domain::types::UserSettings;
    use tao::event_loop::EventLoopProxy;

    use super::{render_icon_rgba, TrayEvent, TIP};
    use crate::tray_menu::{MenuEntry, TrayCommand, MENU, QUIT_LABEL};

    extern "C" {
        fn gtk_status_icon_new_from_pixbuf(pixbuf: *mut c_void) -> *mut c_void;
        fn gtk_status_icon_set_title(status_icon: *mut c_void, title: *const c_char);
        fn gtk_status_icon_set_tooltip_text(status_icon: *mut c_void, text: *const c_char);
        fn gtk_status_icon_set_visible(status_icon: *mut c_void, visible: c_int);
    }

    /// Returns `true` when the desktop session hosts a StatusNotifierWatcher on D-Bus.
    pub fn has_sni_watcher() -> bool {
        let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
            return false;
        };
        for name in [
            "org.kde.StatusNotifierWatcher",
            "org.x.StatusNotifierWatcher",
        ] {
            let reply = bus.call_sync(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "NameHasOwner",
                Some(&(name,).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                300,
                gio::Cancellable::NONE,
            );
            if reply
                .ok()
                .and_then(|v| v.child_value(0).get::<bool>())
                .unwrap_or(false)
            {
                return true;
            }
        }
        false
    }

    enum GtkEntry {
        Plain(gtk::MenuItem),
        Switch(gtk::CheckMenuItem),
    }

    pub struct XEmbedTray {
        /// Keeps the `GtkStatusIcon` alive and unrefs it cleanly on drop.
        icon: glib::Object,
        /// Keeps the popup menu alive for the lifetime of the tray icon.
        _menu: gtk::Menu,
        entries: Vec<(TrayCommand, GtkEntry)>,
        syncing: Rc<Cell<bool>>,
    }

    impl XEmbedTray {
        pub fn new(proxy: EventLoopProxy<TrayEvent>) -> Option<Self> {
            let rgba = render_icon_rgba()?;
            let pixbuf = gdk_pixbuf::Pixbuf::from_bytes(
                &glib::Bytes::from_owned(rgba),
                gdk_pixbuf::Colorspace::Rgb,
                true,
                8,
                64,
                64,
                64 * 4,
            );
            // SAFETY: `pixbuf` is a live `GdkPixbuf` on the GTK main thread; the returned
            // `GtkStatusIcon` is a newly created `GObject` owned by `icon`.
            let icon: glib::Object = unsafe {
                let raw = gtk_status_icon_new_from_pixbuf(pixbuf.as_ptr().cast());
                if raw.is_null() {
                    return None;
                }
                gtk_status_icon_set_title(raw, c"MeowDesk".as_ptr());
                gtk_status_icon_set_visible(raw, 1);
                glib::translate::from_glib_full(raw.cast())
            };

            let menu = gtk::Menu::new();
            let settings = UserSettings::default();
            let syncing = Rc::new(Cell::new(false));
            let mut entries = Vec::new();
            for entry in MENU {
                match entry {
                    MenuEntry::Command(command) => {
                        let label = command.label(false);
                        let p = proxy.clone();
                        match command.checked(&settings) {
                            Some(on) => {
                                let item = gtk::CheckMenuItem::with_label(label);
                                item.set_active(on);
                                let s = syncing.clone();
                                item.connect_activate(move |_| {
                                    if !s.get() {
                                        let _ = p.send_event(TrayEvent::Command(command));
                                    }
                                });
                                menu.append(&item);
                                entries.push((command, GtkEntry::Switch(item)));
                            }
                            None => {
                                let item = gtk::MenuItem::with_label(label);
                                item.connect_activate(move |_| {
                                    let _ = p.send_event(TrayEvent::Command(command));
                                });
                                menu.append(&item);
                                entries.push((command, GtkEntry::Plain(item)));
                            }
                        }
                    }
                    MenuEntry::Separator => menu.append(&gtk::SeparatorMenuItem::new()),
                    MenuEntry::Quit => {
                        let item = gtk::MenuItem::with_label(QUIT_LABEL);
                        let p = proxy.clone();
                        item.connect_activate(move |_| {
                            let _ = p.send_event(TrayEvent::Quit);
                        });
                        menu.append(&item);
                    }
                }
            }
            menu.show_all();

            let clicks = proxy;
            icon.connect_local("activate", false, move |_| {
                let _ = clicks.send_event(TrayEvent::Click);
                None
            });
            let popup = menu.clone();
            icon.connect_local("popup-menu", false, move |_| {
                popup.popup_at_pointer(None);
                None
            });

            let tray = Self {
                icon,
                _menu: menu,
                entries,
                syncing,
            };
            tray.set_tooltip(TIP);
            Some(tray)
        }

        pub fn sync(&mut self, settings: &UserSettings, hidden: bool) {
            self.syncing.set(true);
            for (command, entry) in &self.entries {
                match entry {
                    GtkEntry::Plain(item) => item.set_label(command.label(hidden)),
                    GtkEntry::Switch(item) => {
                        item.set_active(command.checked(settings) == Some(true));
                    }
                }
            }
            self.syncing.set(false);
        }

        pub fn set_tooltip(&self, tip: &str) {
            if let Ok(c) = CString::new(tip) {
                // SAFETY: `self.icon` is a live `GtkStatusIcon` on the GTK main thread.
                unsafe {
                    gtk_status_icon_set_tooltip_text(self.icon.as_ptr().cast(), c.as_ptr());
                }
            }
        }
    }
}
