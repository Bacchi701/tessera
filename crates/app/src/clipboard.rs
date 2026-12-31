//! El portapapeles de Windows, solo con texto.

use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;

/// Lo más que se pega en un sitio en el que cabe un renglón, en letras.
pub const LINE: usize = 4096;

/// Las veces que se intenta abrir, y lo que se espera entre una y otra.
const TRIES: u32 = 20;
const PAUSE: Duration = Duration::from_millis(10);

/// El portapapeles, mientras está abierto.
struct Open;

impl Open {
    /// Solo puede tenerlo abierto uno cada vez, y hay programas que lo miran en cuanto cambia: se espera
    /// un poco a que lo suelten.
    fn new(owner: HWND) -> Option<Self> {
        for n in 0..TRIES {
            if n > 0 {
                std::thread::sleep(PAUSE);
            }
            if unsafe { OpenClipboard(Some(owner)) }.is_ok() {
                return Some(Self);
            }
        }
        None
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

/// Devuelve si se ha podido. Si no, lo que hubiera sigue ahí.
pub fn copy(owner: HWND, text: &str) -> bool {
    let long = text.encode_utf16().count() + 1;
    unsafe {
        let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, long * 2) else { return false };
        let at = GlobalLock(m) as *mut u16;
        if !at.is_null() {
            text.encode_utf16().chain([0]).enumerate().for_each(|(i, unit)| at.add(i).write(unit));
            let _ = GlobalUnlock(m);
        }
        let open = if at.is_null() { None } else { Open::new(owner) };
        let all = CF_UNICODETEXT.0 as u32;
        // Desde que lo tiene Windows, la memoria es suya.
        let done = open.is_some() && EmptyClipboard().is_ok() && SetClipboardData(all, Some(HANDLE(m.0))).is_ok();
        if !done {
            let _ = GlobalFree(Some(m));
        }
        done
    }
}

/// Lo que haya copiado, hasta `most` letras.
pub fn paste(owner: HWND, most: usize) -> String {
    let mut out = String::new();
    let Some(_open) = Open::new(owner) else { return out };
    unsafe {
        let Ok(h) = GetClipboardData(CF_UNICODETEXT.0 as u32) else { return out };
        let m = HGLOBAL(h.0);
        let at = GlobalLock(m) as *const u16;
        if !at.is_null() {
            let units = std::slice::from_raw_parts(at, GlobalSize(m) / 2);
            let units = units.split(|u| *u == 0).next().unwrap_or_default();
            let units = &units[..units.len().min(most)];
            // La mitad de una letra de las que van en dos partes no es nada.
            let half = units.len() == most && units.last().is_some_and(|u| (0xD800..0xDC00).contains(u));
            out = String::from_utf16_lossy(&units[..units.len() - half as usize]);
            let _ = GlobalUnlock(m);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win;
    use std::sync::mpsc;
    use std::time::Duration;

    /// En una sola prueba: solo hay un portapapeles.
    #[test]
    fn se_copia_entero_y_se_sabe_si_no_se_ha_podido() {
        let own = HWND::default();
        for text in ["", "añ😀\r\n", &"añ😀\r\n".repeat(100_000)] {
            assert!(copy(own, text));
            assert!(paste(own, usize::MAX) == text, "{} letras", text.len());
        }
        // Lo que se corta no deja media letra al final.
        assert_eq!([0, 1, 2, 3, 4, 5].map(|n| paste(own, n)), ["", "a", "añ", "añ", "añ😀", "añ😀\r"]);

        // Otro lo tiene cogido un momento, y luego no lo suelta.
        let hold = |long: u64| {
            let (tell, told) = mpsc::channel();
            let body = move || unsafe {
                let h = win::hwnd(crate::programs::owner().unwrap().0 as isize);
                OpenClipboard(Some(h)).unwrap();
                tell.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(long));
                CloseClipboard().unwrap();
            };
            let other = std::thread::spawn(body);
            told.recv().unwrap();
            other
        };
        let other = hold(30);
        assert!(copy(own, "uno"));
        other.join().unwrap();
        let other = hold(30);
        assert_eq!(paste(own, LINE), "uno");
        other.join().unwrap();
        let other = hold(1500);
        assert!(!copy(own, "dos"));
        assert_eq!(paste(own, LINE), "");
        other.join().unwrap();
        assert_eq!(paste(own, LINE), "uno");
    }
}
