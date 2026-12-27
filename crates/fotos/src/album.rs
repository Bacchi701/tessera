//! Las fotos de una carpeta, en el orden en el que las enseña el Explorador.

use std::os::windows::fs::MetadataExt;
use std::path::Path;
use tessera_app::win::wide;
use windows::Win32::Foundation::LPARAM;
use windows::Win32::Globalization::*;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM};
use windows::core::PCWSTR;

/// Los nombres de las que tienen una de esas extensiones, sin las ocultas, y además `also`. Nada si
/// la carpeta no se deja leer.
pub fn photos(dir: &Path, known: &[String], also: Option<&str>) -> Vec<String> {
    let Ok(all) = std::fs::read_dir(dir) else { return vec![] };
    let hidden = (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM).0;
    let mut files: Vec<String> = all
        .flatten()
        .filter(|e| e.metadata().is_ok_and(|m| !m.is_dir() && m.file_attributes() & hidden == 0))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.rsplit_once('.').is_some_and(|(_, kind)| known.contains(&kind.to_lowercase())))
        .collect();
    if let Some(also) = also
        && !files.iter().any(|f| f.to_lowercase() == also.to_lowercase())
    {
        files.push(also.into());
    }
    files.sort_by_cached_key(|name| key(name));
    files
}

/// Con esto se ordenan los nombres como en el Explorador: sin distinguir mayúsculas y los números
/// por lo que valen. `StrCmpLogicalW` compara de dos en dos y no promete un orden coherente, y
/// ordenar con ella podría cerrar el programa.
fn key(name: &str) -> Vec<u8> {
    let how = LCMAP_SORTKEY | (LINGUISTIC_IGNORECASE | SORT_DIGITSASNUMBERS).0;
    let from = wide(name);
    let from = &from[..from.len() - 1];
    // Con esta orden Windows cuenta y escribe bytes, aunque diga que son letras.
    let map = |to: Option<&mut [u16]>| unsafe {
        LCMapStringEx(PCWSTR::null(), how, from, to, None, None, LPARAM(0)).max(0) as usize
    };
    let long = map(None);
    let mut units = vec![0u16; long];
    let long = map(Some(&mut units)).min(2 * long);
    units.iter().flat_map(|u| u.to_le_bytes()).take(long).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::muestras::Place;
    use windows::Win32::UI::Shell::StrCmpLogicalW;

    /// El orden del Explorador, preguntado a Windows de dos en dos.
    #[test]
    fn en_el_orden_del_explorador() {
        let names = [
            "1.jpg",
            "2.jpg",
            "10.jpg",
            "010.jpg",
            "IMG_9.jpg",
            "img_10.jpg",
            "IMG_0011.jpg",
            "IMG_2.JPG",
            "a.jpg",
            "A b.jpg",
            "a-b.jpg",
            "a_b.jpg",
            "ab.jpg",
            "á.jpg",
            "árbol.jpg",
            "arbol.jpg",
            "Ñandú.jpg",
            "nube.jpg",
            "ola.jpg",
            "foto.jpg",
            "foto (2).jpg",
            "foto (10).jpg",
            "foto 1.jpg",
            "foto1.jpg",
            "foto - copia.jpg",
            "20261224_201500.jpg",
            "20261224_201500(0).jpg",
            "WhatsApp Image 2026-12-24 at 9.05.01.jpeg",
            "WhatsApp Image 2026-12-24 at 10.15.40.jpeg",
            "zorro.png",
            "Zorro.jpg",
            "_x.jpg",
            "'q.jpg",
            "#1.jpg",
        ];
        let theirs = |a: &str, b: &str| {
            let (a, b) = (wide(a), wide(b));
            unsafe { StrCmpLogicalW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr())) }.signum()
        };
        let mut other = vec![];
        for a in names {
            for b in names {
                let ours = key(a).cmp(&key(b)) as i32;
                if ours != theirs(a, b) {
                    other.push(format!("{a} y {b}: {ours} y no {}", theirs(a, b)));
                }
            }
        }
        assert!(other.is_empty(), "{other:#?}");
    }

    #[test]
    fn solo_las_fotos_que_se_ven() {
        let dir = Place::new("carpeta");
        for name in ["b10.JPG", "b9.png", "carta.txt", "sin apellido", "a.jpg", ".jpg"] {
            dir.put(name, b"");
        }
        std::fs::create_dir(dir.at("carpeta.jpg")).unwrap();
        let hidden = dir.put("oculta.jpg", b"");
        let name = wide(&hidden.display().to_string());
        unsafe {
            windows::Win32::Storage::FileSystem::SetFileAttributesW(PCWSTR(name.as_ptr()), FILE_ATTRIBUTE_HIDDEN)
                .unwrap()
        };
        let known = ["jpg", "png"].map(String::from);
        assert_eq!(photos(&dir.0, &known, None), [".jpg", "a.jpg", "b9.png", "b10.JPG"]);
        // La que se ve cuenta siempre, se llame como se llame.
        assert_eq!(photos(&dir.0, &known, Some("B9.PNG")), [".jpg", "a.jpg", "b9.png", "b10.JPG"]);
        assert_eq!(photos(&dir.0, &known, Some("b9.sin")), [".jpg", "a.jpg", "b9.png", "b9.sin", "b10.JPG"]);
        assert!(photos(&dir.at("no está"), &known, None).is_empty());
    }
}
