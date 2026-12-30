//! Unos textos que un programa de Tessera le pasa a la ventana de otro, con el mensaje que tiene Windows para eso.

use crate::win::{self, wide};
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Lo que pueden medir entre todos, en letras.
const MOST: usize = 1 << 20;

/// Se los pasa a esa ventana, que puede ponerse delante. `mark` va con ellos. Devuelve si los ha cogido, y no
/// espera más de `patience` milisegundos.
pub fn over(h: HWND, mark: usize, texts: &[String], patience: u32) -> bool {
    let all: Vec<u16> = texts.iter().flat_map(|t| wide(t)).collect();
    if all.len() > MOST {
        return false;
    }
    let data = COPYDATASTRUCT { dwData: mark, cbData: (all.len() * 2) as u32, lpData: all.as_ptr() as _ };
    let mut answer = 0;
    unsafe {
        let _ = AllowSetForegroundWindow(win::pid(h));
        let data = LPARAM(&raw const data as isize);
        SendMessageTimeoutW(h, WM_COPYDATA, WPARAM(0), data, SMTO_ABORTIFHUNG, patience, Some(&mut answer));
    }
    answer == 1
}

/// Lo que llega con ese mensaje, y su marca. Windows ya lo ha copiado en la memoria de este proceso.
pub fn taken(lp: LPARAM) -> Option<(usize, Vec<String>)> {
    let data = unsafe { (lp.0 as *const COPYDATASTRUCT).as_ref() }?;
    let long = data.cbData as usize / 2;
    if long > MOST || data.lpData.is_null() && long > 0 {
        return None;
    }
    let mut all = vec![0u16; long];
    if long > 0 {
        // Puede no estar alineado.
        unsafe { std::ptr::copy_nonoverlapping(data.lpData as *const u8, all.as_mut_ptr() as *mut u8, long * 2) };
    }
    let texts = all.split(|c| *c == 0).filter(|t| !t.is_empty());
    Some((data.dwData, texts.map(String::from_utf16_lossy).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use windows::core::w;

    thread_local! {
        static GOT: RefCell<Vec<(usize, Vec<String>)>> = const { RefCell::new(vec![]) };
    }

    #[test]
    fn llega_lo_que_se_manda() {
        unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            if msg != WM_COPYDATA {
                return unsafe { DefWindowProcW(h, msg, wp, lp) };
            }
            let got = taken(lp).unwrap();
            let yes = got.0 != 0;
            GOT.with_borrow_mut(|all| all.push(got));
            LRESULT(yes as isize)
        }
        let h = unsafe {
            let (class, me) = (w!("TesseraPruebaTextos"), win::instance());
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: me,
                lpszClassName: class,
                ..Default::default()
            });
            let (ex, style, parent) = (WINDOW_EX_STYLE(0), WINDOW_STYLE(0), Some(HWND_MESSAGE));
            CreateWindowExW(ex, class, None, style, 0, 0, 0, 0, parent, None, Some(me), None).unwrap()
        };
        let texts = |all: &[&str]| all.iter().map(|t| t.to_string()).collect::<Vec<_>>();
        let some = texts(&["--elegir", r"C:\ñandú\日本 𝄞.txt", "uno dos"]);
        assert!(over(h, 7, &some, 1000));
        // Dice que no, y se nota.
        assert!(!over(h, 0, &some, 1000));
        assert!(over(h, 8, &[], 1000));
        assert_eq!(GOT.take(), [(7, some.clone()), (0, some), (8, vec![])]);
        // Lo que no cabe ni sale de aquí, y a quien no está no le llega.
        assert!(!over(h, 7, &["a".repeat(MOST)], 1000));
        let _ = unsafe { DestroyWindow(h) };
        assert!(!over(h, 7, &[], 1000));
        assert!(GOT.take().is_empty());
    }

    #[test]
    fn no_se_fia_de_lo_que_dice_quien_lo_manda() {
        let read = |data: COPYDATASTRUCT| taken(LPARAM(&raw const data as isize));
        // Descolocado, sin acabar y con un trozo de letra de sobra.
        let mut raw: Vec<u8> = vec![0xFF];
        raw.extend("uno\0dos".encode_utf16().flat_map(u16::to_le_bytes));
        raw.push(0x41);
        let at = |n: usize| COPYDATASTRUCT { dwData: 3, cbData: n as u32, lpData: raw[1..].as_ptr() as _ };
        assert_eq!(read(at(raw.len() - 1)), Some((3, vec!["uno".into(), "dos".into()])));
        assert_eq!(read(at(5)), Some((3, vec!["un".into()])));
        assert_eq!(read(at(0)), Some((3, vec![])));
        assert_eq!(read(COPYDATASTRUCT { dwData: 3, cbData: 8, lpData: std::ptr::null_mut() }), None);
        assert_eq!(read(COPYDATASTRUCT { cbData: MOST as u32 * 2 + 2, ..at(0) }), None);
        assert_eq!(taken(LPARAM(0)), None);
    }
}
