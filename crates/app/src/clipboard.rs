//! El portapapeles de Windows, solo con texto.

use crate::win::wide;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;

pub fn copy(owner: HWND, text: &str) {
    let units = wide(text);
    unsafe {
        if OpenClipboard(Some(owner)).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2) {
            let at = GlobalLock(m) as *mut u16;
            if !at.is_null() {
                std::ptr::copy_nonoverlapping(units.as_ptr(), at, units.len());
                let _ = GlobalUnlock(m);
                let _ = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(m.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

pub fn paste(owner: HWND) -> String {
    let mut out = String::new();
    unsafe {
        if OpenClipboard(Some(owner)).is_err() {
            return out;
        }
        if let Ok(h) = GetClipboardData(CF_UNICODETEXT.0 as u32) {
            let m = HGLOBAL(h.0);
            let at = GlobalLock(m) as *const u16;
            if !at.is_null() {
                let max = (GlobalSize(m) / 2).min(4096);
                let units = std::slice::from_raw_parts(at, max);
                let n = units.iter().position(|c| *c == 0).unwrap_or(max);
                out = String::from_utf16_lossy(&units[..n]);
                let _ = GlobalUnlock(m);
            }
        }
        let _ = CloseClipboard();
    }
    out
}
