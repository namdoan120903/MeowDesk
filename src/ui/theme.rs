//! Colors and icons of the panel.

pub type Rgb = [u8; 3];

pub const BASE: Rgb = [0x21, 0x1e, 0x2b];
pub const BORDER: Rgb = [0x51, 0x49, 0x60];
pub const TRACK: Rgb = [0x17, 0x15, 0x20];
pub const TILE: Rgb = [0x30, 0x2c, 0x3e];
pub const TILE_HOVER: Rgb = [0x40, 0x39, 0x51];
pub const TILE_ACTIVE: Rgb = [0x44, 0x31, 0x44];
pub const CHIP_ACTIVE: Rgb = [0x49, 0x36, 0x4c];
pub const ROW_HOVER: Rgb = [0x2a, 0x26, 0x36];
pub const PINK: Rgb = [0xff, 0xab, 0xc4];
pub const PINK_INK: Rgb = [0x36, 0x1f, 0x32];
pub const ROSE: Rgb = [0xff, 0x8f, 0xb1];
pub const LILAC: Rgb = [0xc5, 0xb5, 0xff];
pub const LILAC_HOVER: Rgb = [0xdd, 0xd0, 0xff];
pub const MINT: Rgb = [0x88, 0xda, 0xcb];
pub const MINT_DARK: Rgb = [0x2c, 0x3b, 0x3c];
pub const PEACH: Rgb = [0xff, 0xd1, 0x97];
pub const MUTED: Rgb = [0xc3, 0xbb, 0xd3];
pub const RULE: Rgb = [0x44, 0x3e, 0x54];
pub const DIVIDER: Rgb = [0x55, 0x4b, 0x67];
pub const WHITE: Rgb = [0xff, 0xf8, 0xff];
pub const LAVENDER: Rgb = [0xe5, 0xda, 0xfc];
pub const SWITCH_OFF: Rgb = [0x57, 0x50, 0x63];
pub const SWITCH_KNOB_ON: Rgb = [0x38, 0x26, 0x37];
pub const SKY: [Rgb; 2] = [[0x43, 0x37, 0x5e], [0x53, 0x43, 0x73]];
pub const BARS: [Rgb; 4] = [PINK, LILAC, MINT, PEACH];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Paw,
    /// The stars behind the cat. They keep their own colors.
    Sky,
    Stats,
    Cats,
    Hat,
    Sound,
    Settings,
    Keyboard,
    Mouse,
    Heart,
    Moon,
    Hide,
    Fish,
    Dice,
    Undo,
    Drop,
    Clock,
    Close,
    Check,
}

impl Icon {
    pub fn svg(self, [r, g, b]: Rgb) -> String {
        let body = match self {
            Self::Sky => return SKY_SVG.to_string(),
            Self::Paw => return PAW_SVG.replace("COLOR", &format!("#{r:02x}{g:02x}{b:02x}")),
            Self::Stats => r#"<path d="M5 19v-6m7 6V5m7 14V9" stroke-width="3"/>"#,
            Self::Cats => {
                r#"<path d="M3 13V4l6 4q3-1 6 0l6-4v9q0 8-9 8t-9-8Z"/><path d="M8 13v1m8-1v1m-5 2h2"/>"#
            }
            Self::Hat => r#"<path d="M5 15Q5 4 12 4t7 11M5 11h14M2 16q10-3 20 0v2q-10 3-20 0Z"/>"#,
            Self::Sound => {
                r#"<path d="M4 9.5v5h3.5L13 19V5L7.5 9.5ZM16.5 9.2q2 2.8 0 5.6M19.5 6.5q4 5.5 0 11"/>"#
            }
            Self::Settings => {
                r#"<path d="M3 7h3m6 0h9M3 17h9m6 0h3"/><circle cx="9" cy="7" r="3"/><circle cx="15" cy="17" r="3"/>"#
            }
            Self::Keyboard => {
                r#"<rect x="2" y="5" width="20" height="14" rx="3"/><path d="M6 10h.2m3.8 0h.2m3.8 0h.2m3.8 0h.2M8 15h8"/>"#
            }
            Self::Mouse => {
                r#"<rect x="5" y="2" width="14" height="20" rx="7"/><path d="M12 6v4"/>"#
            }
            Self::Heart => {
                r#"<path d="M12 20C12 20 4 14.8 4 9.5C4 6.5 6.3 4.5 8.8 4.5C10.5 4.5 11.5 5.5 12 6.6C12.5 5.5 13.5 4.5 15.2 4.5C17.7 4.5 20 6.5 20 9.5C20 14.8 12 20 12 20Z"/>"#
            }
            Self::Moon => {
                r#"<path d="M19 14.5C17.8 15.1 16.5 15.4 15.1 15.4C10.8 15.4 7.3 11.9 7.3 7.6C7.3 6.2 7.6 4.9 8.2 3.8C5.2 5 3.2 8 3.2 11.5C3.2 16.1 6.9 19.8 11.5 19.8C15 19.8 18 17.6 19 14.5Z"/>"#
            }
            Self::Hide => {
                r#"<path d="M3 3l18 18M10.5 10.6a2.5 2.5 0 0 0 3 3M9.9 5.2A9.5 9.5 0 0 1 12 5c5 0 8.8 3.5 10 7a11 11 0 0 1-2.6 4M6.6 6.7A11 11 0 0 0 2 12c1.2 3.5 5 7 10 7a9.7 9.7 0 0 0 4-.8"/>"#
            }
            Self::Fish => {
                r#"<path d="M16 12L21 8v8l-5-4ZM3 12c2.2-3.8 6.5-5 10.5-3.4C15.5 9.4 16.5 10.7 16.5 12s-1 2.6-3 3.4C9.5 17 5.2 15.8 3 12Z"/><circle cx="7.5" cy="11.2" r="0.8"/>"#
            }
            Self::Dice => {
                r#"<rect x="4" y="4" width="16" height="16" rx="3"/><circle cx="9" cy="9" r="0.9"/><circle cx="15" cy="9" r="0.9"/><circle cx="12" cy="12" r="0.9"/><circle cx="9" cy="15" r="0.9"/><circle cx="15" cy="15" r="0.9"/>"#
            }
            Self::Undo => r#"<path d="M9 14L4 9l5-5"/><path d="M4 9h10.5a5.5 5.5 0 0 1 0 11H11"/>"#,
            Self::Drop => {
                r#"<path d="M12 3.5C12 3.5 6 10.2 6 14.2C6 17.6 8.7 20.3 12 20.3C15.3 20.3 18 17.6 18 14.2C18 10.2 12 3.5 12 3.5Z"/>"#
            }
            Self::Clock => r#"<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3.5 2"/>"#,
            Self::Close => r#"<path d="m6 6 12 12M6 18 18 6"/>"#,
            Self::Check => r#"<path d="m6 12.5 4 4 8-9" stroke-width="3"/>"#,
        };
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#{r:02x}{g:02x}{b:02x}" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"##
        )
    }
}

const PAW_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="COLOR"><g transform="rotate(-14 12 12)"><ellipse cx="5" cy="10" rx="2" ry="2.7"/><ellipse cx="10" cy="6" rx="2" ry="3"/><ellipse cx="16" cy="6" rx="2" ry="3"/><ellipse cx="20" cy="11" rx="2" ry="2.7"/><path d="M6 18Q12 5 19 18Q20 23 13 21Q5 23 6 18Z"/></g></svg>"#;
const SKY_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 330 100"><path fill="#ffdfa9" d="M155 13a12 12 0 1 0 14 16q-16 1-14-16Z"/><path fill="#ffedcd" d="m187 39 2 6 6 2-6 2-2 6-2-6-6-2 6-2ZM302 12l2 5 5 2-5 2-2 5-2-5-5-2 5-2ZM145 68l1 4 4 1-4 1-1 4-1-4-4-1 4-1Z"/><g fill="#c5b5ff"><circle cx="205" cy="17" r="2"/><circle cx="317" cy="47" r="1.5"/><circle cx="173" cy="78" r="2"/></g></svg>"##;
