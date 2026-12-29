//! Knows common programs by name, on every system.

use crate::domain::types::{AppUse, WorkCategory};

const VIBE_CODE_APPS: &[&str] = &[
    "code",
    "code-insiders",
    "visual studio code",
    "cursor",
    "windsurf",
    "antigravity",
    "devenv",
    "xcode",
    "idea",
    "idea64",
    "intellij idea",
    "pycharm",
    "pycharm64",
    "webstorm",
    "webstorm64",
    "goland",
    "goland64",
    "clion",
    "clion64",
    "rustrover",
    "rustrover64",
    "zed",
    "sublime_text",
    "sublime text",
    "nvim",
    "vim",
    "windowsterminal",
    "powershell",
    "pwsh",
    "cmd",
    "terminal",
    "iterm2",
    "warp",
    "ghostty",
    "wezterm-gui",
    "wezterm",
    "alacritty",
    "kitty",
    "gnome-terminal",
    "gnome-terminal-server",
    "konsole",
    "tilix",
    "mintty",
    "godot",
];

const OFFICE_APPS: &[&str] = &[
    "excel",
    "microsoft excel",
    "winword",
    "microsoft word",
    "powerpnt",
    "microsoft powerpoint",
    "onenote",
    "microsoft onenote",
    "outlook",
    "microsoft outlook",
    "olk",
    "soffice.bin",
    "libreoffice",
    "notion",
    "obsidian",
    "acrobat",
    "foxitpdfreader",
    "preview",
    "evince",
    "slack",
    "ms-teams",
    "teams",
    "microsoft teams",
    "zalo",
    "figma",
    "notes",
    "pages",
    "numbers",
    "keynote",
];

const DISTRACTION_APPS: &[&str] = &[
    "vlc",
    "netflix",
    "tiktok",
    "steam",
    "steamwebhelper",
    "leagueclientux",
    "valorant",
];

/// Normalizes a process/application name across Windows (`.exe`), macOS (`.app`), and Linux.
fn normalize_app_key(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    let stripped = lower
        .strip_suffix(".exe")
        .or_else(|| lower.strip_suffix(".app"))
        .unwrap_or(&lower);
    stripped.to_string()
}

/// What to count for a program with this name.
pub fn app_use(raw: &str) -> AppUse {
    AppUse {
        category: classify_app(raw),
        name: friendly_app_name(raw),
    }
}

fn classify_app(raw: &str) -> WorkCategory {
    let key = normalize_app_key(raw);
    let known = |apps: &[&str]| apps.contains(&key.as_str());
    if known(VIBE_CODE_APPS) {
        WorkCategory::VibeCode
    } else if known(OFFICE_APPS) {
        WorkCategory::OfficeDocs
    } else if known(DISTRACTION_APPS) {
        WorkCategory::Distraction
    } else {
        WorkCategory::Neutral
    }
}

/// The name to show, or `None` for programs that are not worth listing.
fn friendly_app_name(raw: &str) -> Option<String> {
    let key = normalize_app_key(raw);
    if key.is_empty()
        || matches!(
            key.as_str(),
            "meodesk"
                | "shellexperiencehost"
                | "searchhost"
                | "lockapp"
                | "loginwindow"
                | "gnome-shell"
        )
    {
        return None;
    }
    let mapped = match key.as_str() {
        "code" | "code-insiders" | "visual studio code" => "VS Code",
        "cursor" => "Cursor",
        "windsurf" => "Windsurf",
        "antigravity" => "Antigravity",
        "devenv" => "Visual Studio",
        "xcode" => "Xcode",
        "idea" | "idea64" | "intellij idea" => "IntelliJ IDEA",
        "pycharm" | "pycharm64" => "PyCharm",
        "webstorm" | "webstorm64" => "WebStorm",
        "windowsterminal" | "terminal" | "gnome-terminal" | "gnome-terminal-server" => "Terminal",
        "iterm2" => "iTerm2",
        "powershell" | "pwsh" => "PowerShell",
        "cmd" => "Command Prompt",
        "chrome" | "google chrome" | "google-chrome" => "Google Chrome",
        "chromium" | "chromium-browser" => "Chromium",
        "msedge" | "microsoft edge" => "Microsoft Edge",
        "safari" => "Safari",
        "firefox" | "firefox-esr" => "Firefox",
        "brave" | "brave browser" | "brave-browser" => "Brave",
        "arc" => "Arc",
        "coccoc" => "Cốc Cốc",
        "excel" | "microsoft excel" => "Excel",
        "winword" | "microsoft word" => "Word",
        "powerpnt" | "microsoft powerpoint" => "PowerPoint",
        "outlook" | "microsoft outlook" | "olk" => "Outlook",
        "onenote" | "microsoft onenote" => "OneNote",
        "soffice.bin" | "libreoffice" => "LibreOffice",
        "notion" => "Notion",
        "obsidian" => "Obsidian",
        "figma" => "Figma",
        "slack" => "Slack",
        "ms-teams" | "teams" | "microsoft teams" => "Teams",
        "zalo" => "Zalo",
        "discord" => "Discord",
        "spotify" => "Spotify",
        "telegram" | "telegram-desktop" => "Telegram",
        "explorer" => "File Explorer",
        "finder" => "Finder",
        "nautilus" => "Files",
        "notepad" | "notepad++" => "Notepad",
        _ => "",
    };
    if !mapped.is_empty() {
        return Some(mapped.to_string());
    }
    let mut chars = key.chars();
    let first = chars.next()?.to_ascii_uppercase();
    let mut out = String::with_capacity(key.len());
    out.push(first);
    out.push_str(chars.as_str());
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_apps_from_every_system() {
        for (app, category) in [
            ("code.exe", WorkCategory::VibeCode),
            ("Xcode.app", WorkCategory::VibeCode),
            ("gnome-terminal-server", WorkCategory::VibeCode),
            ("excel.exe", WorkCategory::OfficeDocs),
            ("steam", WorkCategory::Distraction),
            ("chrome.exe", WorkCategory::Neutral),
        ] {
            assert_eq!(classify_app(app), category, "{app}");
        }
    }

    #[test]
    fn normalizes_friendly_app_names_across_platforms() {
        assert_eq!(friendly_app_name("code.exe").as_deref(), Some("VS Code"));
        assert_eq!(
            friendly_app_name("Google Chrome.app").as_deref(),
            Some("Google Chrome")
        );
        assert_eq!(
            friendly_app_name("gnome-terminal-server").as_deref(),
            Some("Terminal")
        );
        assert_eq!(friendly_app_name("meodesk"), None);
    }
}
