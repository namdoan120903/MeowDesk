use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
};

use crate::domain::types::{SmartFocusConsent, WorkCategory};
use crate::platform::focus_rules::{
    classify_process_and_title, friendly_app_name, is_browser_app as is_browser_exe,
};
use crate::platform::FocusSensor;

pub fn sample_foreground_app(
    consent: SmartFocusConsent,
    browser_keyword_nudge: bool,
) -> Option<(WorkCategory, Option<String>)> {
    // Hard privacy gate: ZERO Win32 process/window calls unless user explicitly opted in!
    if consent != SmartFocusConsent::Granted {
        return None;
    }

    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return Some((WorkCategory::Neutral, None));
        }

        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return Some((WorkCategory::Neutral, None));
        }

        let proc_handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if proc_handle.is_null() {
            return Some((WorkCategory::Neutral, None));
        }

        let mut path_buf = [0_u16; 512];
        let mut len = path_buf.len() as u32;
        let ok = QueryFullProcessImageNameW(proc_handle, 0, path_buf.as_mut_ptr(), &mut len);
        CloseHandle(proc_handle);

        if ok == 0 || len == 0 {
            return Some((WorkCategory::Neutral, None));
        }

        let slice = &path_buf[..(len as usize)];
        // Extract ONLY executable basename in-memory; discard full directory path immediately
        let last_sep = slice
            .iter()
            .rposition(|&ch| ch == (b'\\' as u16) || ch == (b'/' as u16))
            .map(|idx| idx + 1)
            .unwrap_or(0);
        let exe_lower = String::from_utf16_lossy(&slice[last_sep..]).to_ascii_lowercase();
        let app_name = friendly_app_name(&exe_lower);

        if is_browser_exe(&exe_lower) && browser_keyword_nudge {
            let mut title_buf = [0_u16; 256];
            let tlen = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
            if tlen > 0 {
                let title = String::from_utf16_lossy(&title_buf[..(tlen as usize)]);
                return Some((
                    classify_process_and_title(&exe_lower, Some(&title), true),
                    app_name,
                ));
            }
        }

        Some((
            classify_process_and_title(&exe_lower, None, false),
            app_name,
        ))
    }
}

pub fn sample_foreground_category(
    consent: SmartFocusConsent,
    browser_keyword_nudge: bool,
) -> Option<WorkCategory> {
    sample_foreground_app(consent, browser_keyword_nudge).map(|(cat, _)| cat)
}

pub struct Win32FocusSensor;

impl FocusSensor for Win32FocusSensor {
    fn sample_category(
        &self,
        consent: SmartFocusConsent,
        browser_keyword_nudge: bool,
    ) -> Option<WorkCategory> {
        sample_foreground_category(consent, browser_keyword_nudge)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_ide_office_and_browser_privacy_modes_correctly() {
        assert_eq!(
            classify_process_and_title("code.exe", None, false),
            WorkCategory::VibeCode
        );
        assert_eq!(
            classify_process_and_title("cursor.exe", None, false),
            WorkCategory::VibeCode
        );
        assert_eq!(
            classify_process_and_title("antigravity.exe", None, false),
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
            classify_process_and_title("chrome.exe", Some("YouTube - Funny Cats"), true),
            WorkCategory::Distraction
        );
    }

    #[test]
    fn consent_gate_blocks_win32_sampling_when_not_granted() {
        assert_eq!(
            sample_foreground_category(SmartFocusConsent::Unset, true),
            None
        );
        assert_eq!(
            sample_foreground_category(SmartFocusConsent::Denied, true),
            None
        );
    }
}
