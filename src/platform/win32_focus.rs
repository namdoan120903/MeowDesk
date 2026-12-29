use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::focus_rules::app_use;
use crate::domain::types::{AppUse, SmartFocusConsent};

/// The app that the user works in. Without consent it asks Windows nothing at all.
pub fn sample_foreground_app(consent: SmartFocusConsent) -> Option<AppUse> {
    (consent == SmartFocusConsent::Granted)
        .then(|| app_use(&foreground_program().unwrap_or_default()))
}

/// The file name of the program in the foreground. Its folder is dropped right away.
fn foreground_program() -> Option<String> {
    let mut path = [0_u16; 512];
    let mut len = path.len() as u32;
    // SAFETY: the buffers are live locals passed with their real length, and the process handle
    // is closed right after its only use.
    let ok = unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        ok
    };
    if ok == 0 {
        return None;
    }
    let path = &path[..len as usize];
    let name = path.rsplit(|&unit| unit == u16::from(b'\\')).next()?;
    Some(String::from_utf16_lossy(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_read_without_consent() {
        assert_eq!(sample_foreground_app(SmartFocusConsent::Unset), None);
        assert_eq!(sample_foreground_app(SmartFocusConsent::Denied), None);
    }
}
