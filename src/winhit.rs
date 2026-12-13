//! Windows-only: clip the window to its interactive rectangles.

#![cfg(windows)]

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgn, DeleteObject, HGDIOBJ, HRGN, RGN_OR, SetWindowRgn};

/// Build one region from the given rectangles and apply it to the window.
/// Windows owns the region after the call.
pub fn set_clip(hwnd: HWND, rects: &[(i32, i32, i32, i32)]) {
    unsafe {
        if hwnd.0.is_null() {
            return;
        }
        let mut rgn: HRGN = HRGN(std::ptr::null_mut());
        let mut first = true;
        for (x1, y1, x2, y2) in rects {
            if *x2 <= *x1 || *y2 <= *y1 {
                continue;
            }
            let part = CreateRectRgn(*x1, *y1, *x2, *y2);
            if first {
                rgn = part;
                first = false;
            } else {
                CombineRgn(rgn, rgn, part, RGN_OR);
                let _ = DeleteObject(HGDIOBJ(part.0));
            }
        }
        if first {
            // No rects: clip to nothing.
            let empty = CreateRectRgn(0, 0, 0, 0);
            let _ = SetWindowRgn(hwnd, empty, true);
            return;
        }
        let _ = SetWindowRgn(hwnd, rgn, true);
    }
}
