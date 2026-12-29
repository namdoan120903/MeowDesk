use std::{io, mem::size_of_val, os::windows::ffi::OsStrExt};

use windows_sys::{
    core::w,
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::{RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ},
    },
};

/// Chooses whether Windows starts the app when the user signs in.
pub fn set_auto_start(enabled: bool) -> io::Result<()> {
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
    // Older versions already use this name.
    let name = w!("MeoDeskNative");
    let result = if enabled {
        let exe = std::env::current_exe()?;
        let quote = u16::from(b'"');
        let command: Vec<u16> = std::iter::once(quote)
            .chain(exe.as_os_str().encode_wide())
            .chain([quote, 0])
            .collect();
        let size = size_of_val(command.as_slice()) as u32;
        // SAFETY: all strings end with a null, and `size` is the length of the data in bytes.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key,
                name,
                REG_SZ,
                command.as_ptr().cast(),
                size,
            )
        }
    } else {
        // SAFETY: both strings end with a null.
        match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name) } {
            ERROR_FILE_NOT_FOUND => ERROR_SUCCESS,
            other => other,
        }
    };
    if result == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(result as i32))
    }
}
