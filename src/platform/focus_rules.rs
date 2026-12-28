use crate::domain::types::WorkCategory;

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

const BROWSER_APPS: &[&str] = &[
    "chrome",
    "google chrome",
    "google-chrome",
    "chromium",
    "chromium-browser",
    "msedge",
    "microsoft edge",
    "safari",
    "firefox",
    "firefox-esr",
    "brave",
    "brave browser",
    "brave-browser",
    "arc",
    "opera",
    "vivaldi",
    "coccoc",
    "zen",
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

const BROWSER_DISTRACTION_KEYWORDS: &[&str] = &[
    "youtube",
    "tiktok",
    "facebook",
    "instagram",
    "netflix",
    "twitch",
    "reddit",
    "9gag",
];

/// Normalizes a process/application name across Windows (`.exe`), macOS (`.app`), and Linux.
pub fn normalize_app_key(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    let stripped = lower
        .strip_suffix(".exe")
        .or_else(|| lower.strip_suffix(".app"))
        .unwrap_or(&lower);
    stripped.to_string()
}

pub fn is_browser_app(name_lower: &str) -> bool {
    let key = normalize_app_key(name_lower);
    BROWSER_APPS.contains(&key.as_str())
}

pub fn classify_process_and_title(
    app_name_lower: &str,
    window_title_opt: Option<&str>,
    browser_keyword_nudge: bool,
) -> WorkCategory {
    let key = normalize_app_key(app_name_lower);
    if VIBE_CODE_APPS.contains(&key.as_str()) {
        return WorkCategory::VibeCode;
    }
    if OFFICE_APPS.contains(&key.as_str()) {
        return WorkCategory::OfficeDocs;
    }
    if DISTRACTION_APPS.contains(&key.as_str()) {
        return WorkCategory::Distraction;
    }
    if BROWSER_APPS.contains(&key.as_str()) && browser_keyword_nudge {
        if let Some(title) = window_title_opt {
            let lower = title.to_lowercase();
            if BROWSER_DISTRACTION_KEYWORDS
                .iter()
                .any(|kw| lower.contains(kw))
            {
                return WorkCategory::Distraction;
            }
        }
    }
    WorkCategory::Neutral
}

pub fn friendly_app_name(raw_lower: &str) -> Option<String> {
    let key = normalize_app_key(raw_lower);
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
    fn classifies_cross_platform_apps_and_browser_privacy_modes() {
        assert_eq!(
            classify_process_and_title("code.exe", None, false),
            WorkCategory::VibeCode
        );
        assert_eq!(
            classify_process_and_title("Xcode.app", None, false),
            WorkCategory::VibeCode
        );
        assert_eq!(
            classify_process_and_title("gnome-terminal-server", None, false),
            WorkCategory::VibeCode
        );
        assert_eq!(
            classify_process_and_title("excel.exe", None, false),
            WorkCategory::OfficeDocs
        );
        assert_eq!(
            classify_process_and_title("chrome.exe", Some("YouTube - Funny Cats"), false),
            WorkCategory::Neutral
        );
        assert_eq!(
            classify_process_and_title("google-chrome", Some("YouTube - Funny Cats"), true),
            WorkCategory::Distraction
        );
        assert_eq!(
            classify_process_and_title("Safari", Some("YouTube - Lo-Fi"), true),
            WorkCategory::Distraction
        );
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
