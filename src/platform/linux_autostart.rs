//! Linux desktop autostart entry (`~/.config/autostart/meodesk.desktop`).

use std::{io, path::PathBuf};

/// Escapes a value of type `string` per the Freedesktop Desktop Entry Specification.
fn escape_desktop_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out
}

/// Escapes a path for a double-quoted `Exec` entry in a Freedesktop `.desktop` file.
/// Desktop Entry parsers apply general string unescaping before `Exec` unescaping.
fn escape_desktop_exec(path: &str) -> String {
    let mut quoted = String::with_capacity(path.len());
    for ch in path.chars() {
        match ch {
            '"' | '`' | '$' | '\\' => {
                quoted.push('\\');
                quoted.push(ch);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(ch),
        }
    }
    escape_desktop_string(&quoted)
}

/// Chooses whether the desktop starts the app when the user signs in.
pub fn set_auto_start(enabled: bool) -> io::Result<()> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .ok_or(io::ErrorKind::NotFound)?;
    let dir = config.join("autostart");
    let entry = dir.join("meodesk.desktop");
    if !enabled {
        return super::remove_if_present(&entry);
    }
    let exe = std::env::current_exe()?;
    std::fs::create_dir_all(&dir)?;
    let raw = exe.to_string_lossy();
    let try_exec = escape_desktop_string(&raw);
    let exec = escape_desktop_exec(&raw);
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=MeowDesk\nTryExec={try_exec}\nExec=\"{exec}\"\nX-GNOME-Autostart-enabled=true\n"
    );
    std::fs::write(entry, text)
}
