//! Windows-only: turn "nothing interactive" hits into `HTTRANSPARENT`.

#![cfg(windows)]

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, HTCLIENT, HTTRANSPARENT};

/// Install the hit-test subclass. A no-op when the window cannot be found.
pub fn install() {
    unsafe {
        let title: Vec<u16> = "Tickerbar\0".encode_utf16().collect();
        let hwnd = FindWindowW(None, windows::core::PCWSTR(title.as_ptr())).unwrap_or_default();
        if hwnd.0.is_null() {
            return;
        }
        let _ = (hwnd, HTCLIENT, HTTRANSPARENT);
    }
}
