//! Copiar una foto: el archivo, para pegarlo en una carpeta o en un mensaje, y también la imagen,
//! para los programas que solo admiten eso. La imagen puede ocupar cien megas y casi nadie la usa,
//! así que se hace solo si la piden. Cerrado el visor ya no hay quien la haga, y queda el archivo.

use crate::decode::{Codecs, sheer};
use std::cell::RefCell;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tessera_app::board::Picture;
use tessera_app::{log, win};
use tessera_core::photo::{Pose, Want};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFOHEADER};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP};
use windows::Win32::UI::Shell::DROPFILES;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Error, Result, w};

/// Los puntos que puede tener la imagen: con más, tres por punto pasarían de 300 megas.
const MOST: i64 = 100_000_000;
/// Las veces que se intenta: otro programa puede tener abierto el portapapeles un momento.
const TRIES: u32 = 25;

thread_local! {
    /// La que hay que descodificar si alguien pide la imagen, y cómo está puesta.
    static WHAT: RefCell<Option<(PathBuf, Pose)>> = const { RefCell::new(None) };
}

/// Copia una foto. Con `pose`, también la imagen, puesta así. Dice si ha podido.
pub fn copy(path: PathBuf, pose: Option<Pose>, done: impl FnOnce(bool) + Send + 'static) {
    let body = move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let offered = offer(&path, pose);
        if let Err(e) = &offered {
            log::line(&format!("copiar: {}", e.message()));
        }
        done(offered.is_ok());
        // Este hilo dura lo que lo copiado: hasta que se copie otra cosa.
        let mut m = MSG::default();
        while offered.is_ok() && unsafe { GetMessageW(&mut m, None, 0, 0) }.0 > 0 {
            unsafe { DispatchMessageW(&m) };
        }
    };
    let _ = std::thread::Builder::new().name("copiar".into()).spawn(body);
}

fn offer(path: &Path, pose: Option<Pose>) -> Result<()> {
    unsafe {
        let class = w!("TesseraCopia");
        // Falla sin consecuencias si ya estaba registrada.
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: win::instance(),
            lpszClassName: class,
            ..Default::default()
        });
        let (ex, style, me) = (WINDOW_EX_STYLE(0), WINDOW_STYLE(0), Some(win::instance()));
        let h = CreateWindowExW(ex, class, w!(""), style, 0, 0, 0, 0, Some(HWND_MESSAGE), None, me, None)?;
        for left in (0..TRIES).rev() {
            match OpenClipboard(Some(h)) {
                Ok(()) => break,
                Err(e) if left == 0 => return Err(e),
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        // Cerrarlo es también lo que hace que se vea lo copiado.
        let filled = EmptyClipboard().and_then(|_| {
            give(CF_HDROP.0, &files(path))?;
            if let Some(pose) = pose {
                WHAT.set(Some((path.into(), pose)));
                // Se promete y se hace cuando la pidan. Aquí Windows no devuelve nada, y no es
                // un fallo.
                let _ = SetClipboardData(CF_DIB.0 as u32, None);
            }
            Ok(())
        });
        let _ = CloseClipboard();
        filled
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_RENDERFORMAT if wp.0 == CF_DIB.0 as usize => {
            if let Some((path, pose)) = WHAT.take() {
                match image(&path, pose) {
                    Ok(dib) => drop(give(CF_DIB.0, &dib)),
                    Err(e) => log::line(&format!("copiar la imagen: {e}")),
                }
            }
            LRESULT(0)
        }
        WM_DESTROYCLIPBOARD => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

/// Se la da al portapapeles, que ya está abierto.
fn give(kind: u16, data: &[u8]) -> Result<()> {
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, data.len())?;
        let to = GlobalLock(block);
        if to.is_null() {
            return Err(Error::from_thread());
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), to.cast(), data.len());
        let _ = GlobalUnlock(block);
        if let Err(e) = SetClipboardData(kind as u32, Some(HANDLE(block.0))) {
            let _ = GlobalFree(Some(block));
            return Err(e);
        }
    }
    Ok(())
}

/// Una lista de archivos con uno solo, como la que deja el Explorador.
fn files(path: &Path) -> Vec<u8> {
    let head = size_of::<DROPFILES>();
    let mut out = vec![0; head];
    out[..4].copy_from_slice(&(head as u32).to_le_bytes());
    // `fWide`: los nombres van en UTF-16.
    out[head - 4..].copy_from_slice(&1u32.to_le_bytes());
    out.extend(path.as_os_str().encode_wide().chain([0, 0]).flat_map(u16::to_le_bytes));
    out
}

fn image(path: &Path, pose: Pose) -> std::result::Result<Vec<u8>, String> {
    let codecs = Codecs::new().map_err(|e| e.message())?;
    let source = codecs.open(path).map_err(|t| format!("{t:?}"))?;
    if source.raw.0 as i64 * source.raw.1 as i64 > MOST {
        return Err("es demasiado grande".into());
    }
    let mut picture = source.read(Want::whole(source.raw)).map_err(|t| format!("{t:?}"))?;
    Ok(dib(&mut picture, pose))
}

/// La imagen como la espera el portapapeles: tres bytes por punto, con la última fila primero y
/// lo transparente sobre blanco.
fn dib(picture: &mut Picture, pose: Pose) -> Vec<u8> {
    let sheer = sheer(picture);
    let (raw, stride) = (picture.size, picture.stride() as isize);
    let (w, h) = if pose.turns % 2 == 1 { (raw.1, raw.0) } else { raw };
    let head = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        biHeight: h,
        biPlanes: 1,
        biBitCount: 24,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    let row = (w as usize * 3).next_multiple_of(4);
    // SAFETY: son números uno detrás de otro, sin huecos entre ellos.
    let head = unsafe { std::slice::from_raw_parts((&raw const head).cast::<u8>(), size_of_val(&head)) };
    let mut out = Vec::with_capacity(head.len() + row * h as usize);
    out.extend_from_slice(head);
    let (from, right, down) = pose.steps(raw);
    let at = |(x, y): (i32, i32)| y as isize * stride + x as isize * 4;
    let (first, right, down) = (at(from), at(right), at(down));
    let points = picture.pixels();
    for y in (0..h as isize).rev() {
        let start = first + y * down;
        for x in 0..w as isize {
            let i = (start + x * right) as usize;
            let [b, g, r, a] = points[i..i + 4] else { unreachable!() };
            let white = if sheer { 255 - a } else { 0 };
            out.extend([b + white, g + white, r + white]);
        }
        out.resize(out.len().next_multiple_of(4), 0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::muestras::*;
    use std::sync::mpsc::channel;
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

    /// Lo que pegaría otro programa.
    fn paste(kind: u16) -> Option<Vec<u8>> {
        unsafe {
            (0..TRIES)
                .any(|_| {
                    OpenClipboard(None).is_ok() || {
                        std::thread::sleep(Duration::from_millis(20));
                        false
                    }
                })
                .then_some(())
                .expect("el portapapeles no se abre");
            let got = GetClipboardData(kind as u32).ok().map(|h| {
                if kind == CF_HDROP.0 {
                    let mut name = [0u16; 300];
                    let n = DragQueryFileW(HDROP(h.0), 0, Some(&mut name)) as usize;
                    return String::from_utf16_lossy(&name[..n]).into_bytes();
                }
                let block = HGLOBAL(h.0);
                let all = std::slice::from_raw_parts(GlobalLock(block).cast::<u8>(), GlobalSize(block)).to_vec();
                let _ = GlobalUnlock(block);
                all
            });
            let _ = CloseClipboard();
            got
        }
    }
    /// El color de un punto de la imagen pegada, contando las filas desde arriba.
    fn point(dib: &[u8], x: i32, y: i32) -> ((i32, i32), [u8; 3]) {
        let long = |at: usize| i32::from_le_bytes(dib[at..at + 4].try_into().unwrap());
        let (w, h) = (long(4), long(8));
        let at = 40 + (h - 1 - y) as usize * (w as usize * 3).next_multiple_of(4) + x as usize * 3;
        ((w, h), [dib[at + 2], dib[at + 1], dib[at]])
    }

    #[test]
    fn se_copia_el_archivo_y_la_imagen() {
        let dir = Place::new("copiar ñ");
        let path = dir.put("foto uno.png", &png(30, 20, 8, 2, &quarters(30, 20), &[]));
        let now = |path: &Path, pose| {
            let (tx, rx) = channel();
            copy(path.into(), pose, move |ok| tx.send(ok).unwrap());
            assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap());
        };
        let name = |path: &Path| Some(path.display().to_string().into_bytes());
        now(&path, Some(Pose::default()));
        assert_eq!(paste(CF_HDROP.0), name(&path));
        let dib = paste(CF_DIB.0).unwrap();
        let spots = |d: &[u8], w: i32, h: i32| {
            [(w / 4, h / 4), (3 * w / 4, h / 4), (w / 4, 3 * h / 4), (3 * w / 4, 3 * h / 4)]
                .map(|(x, y)| point(d, x, y))
        };
        assert_eq!(spots(&dib, 30, 20), COLORS.map(|c| ((30, 20), c)));
        // La segunda vez ya está hecha.
        assert_eq!(paste(CF_DIB.0), Some(dib));
        // Girada a la derecha, lo de abajo a la izquierda sale arriba a la izquierda.
        now(&path, Some(Pose::default().turned(true)));
        let dib = paste(CF_DIB.0).unwrap();
        assert_eq!(spots(&dib, 20, 30), [BLUE, RED, SAND, GREEN].map(|c| ((20, 30), c)));
        // Lo que no se ve, medio transparente o del todo, sobre blanco.
        let shades = points(4, 4, |x, _| vec![200, 100, 0, [0, 255, 51, 0][x]]);
        let clear = dir.put("clara.png", &png(4, 4, 8, 6, &shades, &[]));
        now(&clear, Some(Pose::default()));
        let dib = paste(CF_DIB.0).unwrap();
        assert_eq!([0, 1].map(|x| point(&dib, x, 1).1), [[255, 255, 255], [200, 100, 0]]);
        let faint = point(&dib, 2, 1).1;
        assert!(faint.iter().zip([244, 224, 204]).all(|(a, b)| a.abs_diff(b) <= 1), "{faint:?}");
        // De una que no se ha podido abrir, solo el archivo.
        let text = dir.put("rota.jpg", b"nada");
        now(&text, None);
        assert_eq!((paste(CF_HDROP.0), paste(CF_DIB.0)), (name(&text), None));
    }
}
