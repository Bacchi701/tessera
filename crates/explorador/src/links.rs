//! Los accesos directos: a qué carpeta llevan, que se siguen sin salir de la ventana, y lo que dicen.

use std::fs::File;
use std::io::Read;
use tessera_core::link;
use tessera_core::route::{self, Typed};
use windows::Win32::Globalization::{CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};

/// Lo más que se lee de uno. Los que hace Windows ocupan unos pocos miles de bytes.
const MOST: u64 = 256 * 1024;

/// La carpeta a la que lleva un archivo, si es uno de esos y la carpeta está.
pub fn folder(path: &str) -> Option<String> {
    if route::ext(route::name(path)) != "lnk" {
        return None;
    }
    let to = match route::typed(&link::folder(&read(path)?, old)?, None, |_| None)? {
        Typed::Path(to) => to,
        _ => return None,
    };
    std::fs::metadata(route::long(&to)).ok()?.is_dir().then_some(to)
}

/// Lo que hay en uno.
pub fn read(path: &str) -> Option<Vec<u8>> {
    let mut all = vec![];
    File::open(route::long(path)).ok()?.take(MOST).read_to_end(&mut all).ok()?;
    Some(all)
}

/// Las letras de los programas de antes, que dependen de la lengua de Windows.
pub fn old(text: &[u8]) -> Option<String> {
    let mut to = vec![0; text.len()];
    let n = unsafe { MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), text, Some(&mut to)) } as usize;
    String::from_utf16(&to[..n]).ok().filter(|t| text.is_empty() == t.is_empty())
}

#[cfg(test)]
mod tests {
    use super::folder as leads;
    use crate::place::{Com, Place};
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};

    /// Uno hecho por Windows.
    fn link(at: &str, to: &str) {
        unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            l.SetPath(&HSTRING::from(to)).unwrap();
            l.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(at), true).unwrap();
        }
    }

    #[test]
    fn llevan_a_donde_dice_windows() {
        let _com = Com::new();
        let p = Place::new("accesos");
        for name in ["una", "Ñandú y café", "日本", "🙂 dos"] {
            let (folder, at) = (p.folder(name), p.at(&format!("{name}.lnk")));
            link(&at, &folder);
            assert_eq!(leads(&at), Some(folder.clone()));
            // La carpeta ya no está.
            std::fs::remove_dir(folder).unwrap();
            assert_eq!(leads(&at), None);
        }
        // A una unidad, y a un archivo.
        link(&p.at("disco.lnk"), r"C:\");
        assert_eq!(leads(&p.at("disco.lnk")).as_deref(), Some(r"C:\"));
        link(&p.at("archivo.lnk"), &p.file("a.txt", "x"));
        assert_eq!(leads(&p.at("archivo.lnk")), None);
        // Con otro nombre no es uno, y uno puede no serlo.
        std::fs::copy(p.at("disco.lnk"), p.at("disco.txt")).unwrap();
        assert_eq!(leads(&p.at("disco.txt")), None);
        assert_eq!(leads(&p.file("falso.lnk", "x")), None);
        assert_eq!(leads(&p.at("no está.lnk")), None);
    }
}
