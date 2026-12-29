//! What the tray menu holds on every system.

use meodesk::domain::types::{CornerAnchor, SmartFocusConsent, UserSettings};

/// Shown when saving keeps failing.
pub const SAVE_WARNING: &str = "Progress can't be saved. Check disk space and folder access.";

/// Everything the tray menu can do, except quitting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    ToggleHidden,
    OpenPanel,
    ResetPositions,
    ToggleClickThrough,
    ToggleAppTracking,
    ToggleSound,
    SwitchCorner,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuEntry {
    Command(TrayCommand),
    Separator,
    Quit,
}

pub const MENU: [MenuEntry; 10] = [
    MenuEntry::Command(TrayCommand::ToggleHidden),
    MenuEntry::Command(TrayCommand::OpenPanel),
    MenuEntry::Command(TrayCommand::ResetPositions),
    MenuEntry::Separator,
    MenuEntry::Command(TrayCommand::ToggleClickThrough),
    MenuEntry::Command(TrayCommand::ToggleAppTracking),
    MenuEntry::Command(TrayCommand::ToggleSound),
    MenuEntry::Command(TrayCommand::SwitchCorner),
    MenuEntry::Separator,
    MenuEntry::Quit,
];

pub const QUIT_LABEL: &str = "Quit MeowDesk";

impl TrayCommand {
    pub fn label(self, hidden: bool) -> &'static str {
        match self {
            Self::ToggleHidden if hidden => "Show Cats",
            Self::ToggleHidden => "Hide Cats",
            Self::OpenPanel => "Open MeowDesk Panel",
            Self::ResetPositions => "Reset Cat Position",
            Self::ToggleClickThrough => "Click-Through Mode",
            Self::ToggleAppTracking => "App Usage Tracking",
            Self::ToggleSound => "Sound Effects",
            Self::SwitchCorner => "Switch Corner",
        }
    }

    /// Whether it has a check mark, or `None` for entries that are no switch.
    pub fn checked(self, settings: &UserSettings) -> Option<bool> {
        match self {
            Self::ToggleClickThrough => Some(settings.ghost_lock),
            Self::ToggleAppTracking => {
                Some(settings.smart_focus_consent == SmartFocusConsent::Granted)
            }
            Self::ToggleSound => Some(settings.sound_enabled),
            Self::ToggleHidden | Self::OpenPanel | Self::ResetPositions | Self::SwitchCorner => {
                None
            }
        }
    }

    /// Changes the setting that this entry stands for, if there is one.
    pub fn change(self, settings: &mut UserSettings) {
        match self {
            Self::ToggleClickThrough => settings.ghost_lock = !settings.ghost_lock,
            Self::ToggleAppTracking => {
                settings.smart_focus_consent = match settings.smart_focus_consent {
                    SmartFocusConsent::Granted => SmartFocusConsent::Denied,
                    _ => SmartFocusConsent::Granted,
                };
            }
            Self::ToggleSound => settings.toggle_sound(),
            Self::SwitchCorner => {
                settings.corner = match settings.corner {
                    CornerAnchor::BottomLeft => CornerAnchor::BottomRight,
                    CornerAnchor::BottomRight => CornerAnchor::BottomLeft,
                };
            }
            Self::ToggleHidden | Self::OpenPanel | Self::ResetPositions => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_switch_in_the_menu_flips_its_check_mark() {
        for entry in MENU {
            let MenuEntry::Command(command) = entry else {
                continue;
            };
            let mut settings = UserSettings::default();
            let before = command.checked(&settings);
            command.change(&mut settings);
            assert_eq!(
                command.checked(&settings),
                before.map(|on| !on),
                "{command:?}"
            );
        }
    }
}
