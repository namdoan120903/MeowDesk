//! The tray icon and its menu.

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

pub struct Tray {
    icon: TrayIcon,
    entries: Vec<(TrayCommand, Entry)>,
    quit: MenuItem,
    /// What the menu shows now: whether the cats are hidden, and the check marks.
    shown: Option<(bool, Vec<Option<bool>>)>,
}

fn load_icon() -> Option<Icon> {
    let tree = Tree::from_str(include_str!("../../assets/icon.svg"), &Default::default()).ok()?;
    let mut picture = Pixmap::new(64, 64)?;
    resvg::render(&tree, Transform::identity(), &mut picture.as_mut());
    Icon::from_rgba(picture.data().to_vec(), 64, 64).ok()
}

impl Tray {
    /// Returns `None` on desktops without a tray.
    pub fn new(proxy: EventLoopProxy<TrayEvent>) -> Option<Self> {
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
            shown: None,
        })
    }

    pub fn choice(&self, event: &TrayEvent) -> Option<MenuChoice> {
        let TrayEvent::Menu(id) = event else {
            return Some(MenuChoice::Open);
        };
        if id == self.quit.id() {
            return Some(MenuChoice::Quit);
        }
        self.entries
            .iter()
            .find(|(_, entry)| entry.as_item().id() == id)
            .map(|(command, _)| MenuChoice::Command(*command))
    }

    /// Makes the menu match the settings. Does nothing when it already does.
    pub fn sync(&mut self, settings: &UserSettings, hidden: bool) {
        let marks = self
            .entries
            .iter()
            .map(|(command, _)| command.checked(settings))
            .collect();
        let now = Some((hidden, marks));
        if self.shown == now {
            return;
        }
        for (command, entry) in &self.entries {
            match entry {
                Entry::Plain(item) => item.set_text(command.label(hidden)),
                Entry::Switch(item) => item.set_checked(command.checked(settings) == Some(true)),
            }
        }
        self.shown = now;
    }

    pub fn show_health(&self, saves: SaveHealth) {
        let tip = match saves {
            SaveHealth::Unchanged => return,
            SaveHealth::Failing => SAVE_WARNING,
            SaveHealth::Recovered => TIP,
        };
        let _ = self.icon.set_tooltip(Some(tip));
    }
}
