//! El portapapeles de Windows, con texto y con archivos.

use crate::drag;
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::time::Duration;
use tessera_core::deeds::is_binned;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::UI::Shell::*;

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

/// Algo que se le va a dar al portapapeles, o a otro programa.
pub struct Block(HGLOBAL);

impl Block {
    /// Con las `many` primeras cosas de `all`, que tiene que tenerlas.
    pub fn new<T: Copy>(many: usize, all: impl Iterator<Item = T>) -> Option<Self> {
        unsafe {
            let own = Self(GlobalAlloc(GMEM_MOVEABLE, many * size_of::<T>()).ok()?);
            let at = GlobalLock(own.0) as *mut T;
            if at.is_null() {
                return None;
            }
            all.take(many).enumerate().for_each(|(i, one)| at.add(i).write(one));
            let _ = GlobalUnlock(own.0);
            Some(own)
        }
    }

    /// Se lo da, si está abierto. Desde entonces la memoria es suya.
    pub fn give(self, kind: u32) -> bool {
        self.pass(|m| unsafe { SetClipboardData(kind, Some(HANDLE(m.0))) }.is_ok())
    }

    /// Se lo da a quien sea, que dice si se queda con la memoria.
    pub fn pass(self, take: impl FnOnce(HGLOBAL) -> bool) -> bool {
        let done = take(self.0);
        if done {
            std::mem::forget(self);
        }
        done
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        let _ = unsafe { GlobalFree(Some(self.0)) };
    }
}

/// Cambia lo que haya por esto. Devuelve si se ha podido.
fn fill(owner: HWND, all: Vec<(u32, Block)>) -> bool {
    let Some(_open) = Open::new(owner) else { return false };
    unsafe { EmptyClipboard() }.is_ok() && all.into_iter().all(|(kind, block)| block.give(kind))
}

/// Devuelve si se ha podido. Si no, lo que hubiera sigue ahí.
pub fn copy(owner: HWND, text: &str) -> bool {
    let block = Block::new(text.encode_utf16().count() + 1, text.encode_utf16().chain([0]));
    block.is_some_and(|b| fill(owner, vec![(CF_UNICODETEXT.0.into(), b)]))
}

/// Unos archivos, para pegarlos en otra carpeta. Los que se cortan son para llevárselos. Devuelve si se ha podido.
pub fn copy_files(owner: HWND, paths: &[String], cut: bool) -> bool {
    let how = if cut { DROPEFFECT_MOVE.0 } else { DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0 };
    let list = files_as(paths);
    let blocks = Block::new(list.len(), list.into_iter()).zip(Block::new(1, [how].into_iter()));
    blocks.is_some_and(|(list, how)| fill(owner, vec![(CF_HDROP.0.into(), list), (preferred(), how)]))
}

/// Una lista de archivos, como las del Explorador de Windows.
pub fn files_as(paths: &[impl AsRef<OsStr>]) -> Vec<u8> {
    let head = size_of::<DROPFILES>();
    let mut out = vec![0; head];
    out[..4].copy_from_slice(&(head as u32).to_le_bytes());
    // `fWide`: los nombres van en UTF-16.
    out[head - 4..].copy_from_slice(&1u32.to_le_bytes());
    let names = paths.iter().flat_map(|p| p.as_ref().encode_wide().chain([0]));
    out.extend(names.chain([0]).flat_map(u16::to_le_bytes));
    out
}

/// Los de una de esas listas.
pub fn files_of(all: HDROP) -> Vec<PathBuf> {
    let file = |i: u32| unsafe {
        let mut name = vec![0; DragQueryFileW(all, i, None) as usize + 1];
        let n = DragQueryFileW(all, i, Some(&mut name)) as usize;
        OsString::from_wide(&name[..n]).into()
    };
    (0..unsafe { DragQueryFileW(all, u32::MAX, None) }).map(file).collect()
}

/// Lo que dice si son para copiarlos o para llevárselos.
fn preferred() -> u32 {
    unsafe { RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT) }
}

/// Lo que hay en un trozo de memoria de los que se pasan los programas.
pub fn bytes_in(m: HGLOBAL) -> Vec<u8> {
    unsafe {
        let at = GlobalLock(m) as *const u8;
        let all = if at.is_null() { vec![] } else { std::slice::from_raw_parts(at, GlobalSize(m)).to_vec() };
        let _ = GlobalUnlock(m);
        all
    }
}

/// El número que haya en uno.
fn number_in(m: HGLOBAL) -> Option<u32> {
    bytes_in(m).first_chunk().map(|n| u32::from_le_bytes(*n))
}

fn has(kind: u32) -> bool {
    unsafe { IsClipboardFormatAvailable(kind) }.is_ok()
}

/// Es algo que Windows sabe sacar de donde está.
fn has_items() -> bool {
    has(unsafe { RegisterClipboardFormatW(CFSTR_SHELLIDLIST) })
}

/// Hay algo que aún no es ningún archivo.
fn has_loose() -> bool {
    has_items() || has(unsafe { RegisterClipboardFormatW(CFSTR_FILEDESCRIPTORW) })
}

/// Hay archivos, o algo que lo será al pegarlo.
pub fn has_files() -> bool {
    has(CF_HDROP.0.into()) || has_loose()
}

/// Los archivos que haya, y si son para llevárselos. Si aún no lo son, no hay ninguna ruta.
pub fn paste_files(owner: HWND) -> Option<(Vec<PathBuf>, bool)> {
    let open = Open::new(owner)?;
    let how = unsafe { GetClipboardData(preferred()) }.ok().and_then(|h| number_in(HGLOBAL(h.0)));
    let paths = unsafe { GetClipboardData(CF_HDROP.0.into()) }.map(|h| files_of(HDROP(h.0))).unwrap_or_default();
    // En la duda se copian, que no quita nada de donde está.
    let is_cut = |how: Option<u32>| how.is_some_and(|n| n & (DROPEFFECT_MOVE | DROPEFFECT_COPY).0 == DROPEFFECT_MOVE.0);
    // En la Papelera cada cosa está con otro nombre, y solo Windows sabe devolverle el suyo.
    let is_loose = paths.is_empty() || has_items() && paths.iter().any(|p| is_binned(&p.to_string_lossy()));
    if !is_loose || !has_loose() {
        return (!paths.is_empty()).then(|| (paths, is_cut(how)));
    }
    // Con el portapapeles abierto, Windows no deja preguntar a quien lo ha llenado. El Explorador solo le dice a quien se
    // lo pregunta que algo de un archivo comprimido está cortado.
    drop(open);
    let asked = || drag::number(&unsafe { OleGetClipboard() }.ok()?, preferred() as u16);
    // Lo que no sabe sacar Windows no se puede quitar de donde está.
    Some((vec![], has_items() && is_cut(how.or_else(asked))))
}

pub fn empty(owner: HWND) {
    fill(owner, vec![]);
}

/// Cambia cada vez que se pone algo.
pub fn number() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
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

        // Los archivos.
        assert!(!has_files() && paste_files(own).is_none());
        let files = [r"C:\uno\añ😀 dos.txt", r"\\equipo\cosas\x", r"D:\"].map(String::from);
        for cut in [false, true] {
            let was = number();
            assert!(copy_files(own, &files, cut));
            assert!(has_files() && number() != was);
            assert_eq!(paste_files(own), Some((files.iter().map(PathBuf::from).collect(), cut)));
            assert_eq!(paste(own, LINE), "");
        }
        let was = number();
        assert!(paste_files(own).is_some() && number() == was, "mirar no es cambiar");
        // Si no dice para qué son, o que da igual, se copian.
        let list = files_as(&files);
        for how in [None, Some(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0), Some(DROPEFFECT_MOVE.0)] {
            let mut all = vec![(CF_HDROP.0.into(), Block::new(list.len(), list.iter().copied()).unwrap())];
            all.extend(how.map(|how| (preferred(), Block::new(1, [how].into_iter()).unwrap())));
            assert!(fill(own, all));
            assert_eq!(paste_files(own).unwrap().1, how == Some(DROPEFFECT_MOVE.0), "{how:?}");
        }

        // Lo que aún no es ningún archivo no tiene ruta, y solo se puede cortar lo que sabe sacar Windows.
        let bytes = |b: &[u8]| Block::new(b.len(), b.iter().copied()).unwrap();
        let named = |name| (unsafe { RegisterClipboardFormatW(name) }, bytes(&[0; 4]));
        let (item, loose) = (|| named(CFSTR_SHELLIDLIST), || named(CFSTR_FILEDESCRIPTORW));
        let cut = || (preferred(), bytes(&DROPEFFECT_MOVE.0.to_le_bytes()));
        let binned = || (CF_HDROP.0.into(), bytes(&files_as(&[r"C:\$Recycle.Bin\S-1-5-21\$RABCDEF.txt"])));
        for (all, is_cut) in [
            (vec![loose()], false),
            (vec![loose(), cut()], false),
            (vec![loose(), item(), cut()], true),
            (vec![item()], false),
            (vec![binned(), item(), cut()], true),
        ] {
            assert!(fill(own, all) && has_files());
            assert_eq!(paste_files(own), Some((vec![], is_cut)));
        }
        // Con las rutas basta, y con la de algo de la Papelera, si no hay nada mejor.
        assert!(fill(own, vec![(CF_HDROP.0.into(), bytes(&list)), item(), loose()]));
        assert_eq!(paste_files(own).unwrap().0.len(), files.len());
        assert!(fill(own, vec![binned()]));
        assert_eq!(paste_files(own).unwrap().0.len(), 1);
        empty(own);
        assert!(!has_files() && number() != was);
    }
}
