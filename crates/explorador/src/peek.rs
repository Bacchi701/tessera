//! Mirar dentro de algo para la vista rápida: lo que dice un texto, lo que lleva una carpeta y si algo se ve como una
//! imagen. Solo lee: no cambia nada, no baja nada de la nube y no apunta en ningún sitio lo que ve.

use crate::portraits::has_inside;
use crate::reader::{PART, each, is_near, within};
use crate::search::is_shut;
use std::fs::OpenOptions;
use std::io::{self, Read};
use std::os::windows::fs::OpenOptionsExt;
use std::time::{Duration, Instant};
use tessera_app::pages::Windows;
use tessera_core::browse_peek::{Glance, Inside, PAPER};
use tessera_core::codec;
use tessera_core::route;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::UI::Shell::AssocGetPerceivedType;
use windows::Win32::UI::Shell::Common::{PERCEIVED, PERCEIVED_TYPE_IMAGE};
use windows::core::HSTRING;

/// Lo que se lee para saber si es un texto, y lo más que se enseña de él si está en este equipo.
const START: usize = 1 << 16;
const MOST: usize = 1 << 20;
/// Son textos por dentro, y nadie los lee así.
const CODED: &str = "rtf";
/// Como empiezan los PDF, que pueden tener otro nombre: los de Illustrator, por ejemplo.
const SHEETS: &[u8] = b"%PDF-";
/// Cada cuánto se cuenta por dónde se va.
const TICK: Duration = Duration::from_millis(100);

/// Cuenta con `say` lo que hay, y mientras tanto lo que lleva visto. Si `stop` dice que se deje, no cuenta nada más.
pub fn run(what: &Glance, stop: impl Fn() -> bool, say: impl Fn(Inside)) {
    if !what.is_folder {
        return say(inside(&what.path).unwrap_or(Inside::Nothing));
    }
    let (mut folders, mut files, mut bytes, mut n) = (0, 0, 0, 0);
    let (mut told, mut left) = (Instant::now(), vec![what.path.clone()]);
    while let Some(path) = left.pop() {
        let all = each(&within(&path, "*"), FindExSearchNameMatch, |f, name| {
            if f.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 == 0 {
                files += 1;
                bytes += (u64::from(f.nFileSizeHigh) << 32) | u64::from(f.nFileSizeLow);
            } else {
                folders += 1;
                if !is_shut(f) {
                    left.push(route::join(&path, &String::from_utf16_lossy(name)));
                }
            }
            n += 1;
            if n % PART != 0 {
                return true;
            }
            if told.elapsed() > TICK {
                told = Instant::now();
                say(Inside::Folder { folders, files, bytes, is_over: false });
            }
            !stop()
        });
        if stop() {
            return;
        }
        // Las de dentro que no dejan mirar se saltan.
        if all.is_err() && path == what.path {
            return say(Inside::Nothing);
        }
    }
    say(Inside::Folder { folders, files, bytes, is_over: true });
}

/// Lo que hay dentro de un archivo, si se puede leer.
fn inside(path: &str) -> io::Result<Inside> {
    let how = FILE_FLAG_SEQUENTIAL_SCAN | FILE_FLAG_OPEN_NO_RECALL;
    let file = OpenOptions::new().read(true).custom_flags(how.0).open(route::long(path))?;
    let (size, ext, mut all) = (file.metadata()?.len(), route::ext(route::name(path)), vec![]);
    if size > 0 && ext == PAPER {
        return Ok(Inside::Pages);
    }
    let has_photo = size > 0 && has_inside(&ext);
    if has_photo && is_image(&ext) {
        return Ok(Inside::Picture);
    }
    let read = |all: &mut Vec<u8>, most: usize| -> io::Result<bool> {
        Read::by_ref(&mut &file).take((most - all.len()) as u64).read_to_end(all)?;
        Ok(all.len() < size as usize)
    };
    let goes_on = read(&mut all, START)?;
    if all.starts_with(SHEETS) {
        return Ok(Inside::Pages);
    }
    // Antes que una imagen de él, lo que dice: un `.ts` es un vídeo o un programa.
    let start = codec::start(all.clone(), goes_on, &Windows).filter(|_| ext != CODED);
    let Some(start) = start else { return Ok(if has_photo { Inside::Picture } else { Inside::Nothing }) };
    if goes_on && is_near(path) {
        let goes_on = read(&mut all, MOST)?;
        // Si más adelante ya no es un texto, se enseña el principio.
        if let Some(start) = codec::start(all, goes_on, &Windows) {
            return Ok(Inside::Text { start, goes_on });
        }
    }
    Ok(Inside::Text { start, goes_on })
}

/// Windows tiene por imágenes los de ese tipo.
fn is_image(ext: &str) -> bool {
    let mut kind = PERCEIVED::default();
    _ = unsafe { AssocGetPerceivedType(&HSTRING::from(format!(".{ext}")), &mut kind, &mut 0, None) };
    kind == PERCEIVED_TYPE_IMAGE
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::{Place, mark, without_backup};
    use std::cell::{Cell, RefCell};
    use std::fs::File;
    use std::path::Path;
    use std::process::Command;

    /// Todo lo que cuenta de algo.
    fn told(path: &str, stop: impl Fn() -> bool) -> Vec<Inside> {
        let all = RefCell::new(vec![]);
        let what = Glance { turn: 1, path: path.into(), is_folder: Path::new(path).is_dir() };
        run(&what, stop, |got| all.borrow_mut().push(got));
        all.into_inner()
    }

    /// Lo que cuenta de un archivo, que es una sola vez.
    fn see(path: &str) -> Inside {
        let all = told(path, || false);
        let [got] = &all[..] else { panic!("{}", all.len()) };
        got.clone()
    }

    fn text(start: &str, goes_on: bool) -> Inside {
        Inside::Text { start: start.into(), goes_on }
    }

    fn folder(folders: usize, files: usize, bytes: u64) -> Inside {
        Inside::Folder { folders, files, bytes, is_over: true }
    }

    #[test]
    fn lo_que_dice_un_texto() {
        let p = Place::new("mirar textos");
        assert_eq!(see(&p.file("a.txt", "¿Qué tal, Ñandú? 😀\r\n")), text("¿Qué tal, Ñandú? 😀\r\n", false));
        // Da igual cómo se llame.
        assert_eq!(see(&p.file("Makefile", "a:\n\tb")), text("a:\n\tb", false));
        assert_eq!(see(&p.file("vacío.jpg", "")), text("", false));
        let wide: Vec<u8> = "hola, año\r\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(see(&p.file("sin marca.reg", wide)), text("hola, año\r\n", false));
        for (name, all) in
            [("a.bin", &b"MZ\x90\0\x03\0\0\0"[..]), ("a.gz", b"\x1F\x8B\x08\x08\x01\x02"), ("a.rtf", b"{\\rtf1}")]
        {
            assert_eq!(see(&p.file(name, all)), Inside::Nothing, "{name}");
        }
        assert_eq!(see(&p.at("no está")), Inside::Nothing);
        // Con un nombre al que Windows no iría.
        let odd = format!(r"\\?\{}", p.at("punto."));
        std::fs::write(&odd, "sí").unwrap();
        assert_eq!(see(&p.at("punto.")), text("sí", false));
        std::fs::remove_file(odd).unwrap();
    }

    /// De una imagen no se lee nada: hacerla es cosa de otro proceso.
    #[test]
    fn lo_que_se_ve_como_una_imagen() {
        let p = Place::new("mirar imágenes");
        for name in ["a.jpg", "b.PNG", "c.gif", "d.bmp", "e.tif"] {
            assert_eq!(see(&p.file(name, "hola")), Inside::Picture, "{name}");
        }
        // De los demás, lo que digan. Si no son textos, la que sepa hacer Windows.
        let odd = |ext: &str| see(&p.file(&format!("x.{ext}"), "\0\x01\0\x02"));
        assert_eq!(see(&p.file("y.mp3", "hola")), text("hola", false));
        assert_eq!([odd("mp3"), odd("zzqq")], [Inside::Picture, Inside::Nothing]);
    }

    /// Tampoco de un PDF. Los que se llaman de otra manera se conocen por cómo empiezan.
    #[test]
    fn lo_que_se_ve_por_paginas() {
        let p = Place::new("mirar documentos");
        for (name, all) in [("a.pdf", "hola"), ("b.PDF", "hola"), ("c.ai", "%PDF-1.5\r\n"), ("d", "%PDF-1.4\n1 0 obj")]
        {
            assert_eq!(see(&p.file(name, all)), Inside::Pages, "{name}");
        }
        assert_eq!(see(&p.file("vacío.pdf", "")), text("", false));
        assert_eq!(see(&p.file("e.txt", "un %PDF-1.5")), text("un %PDF-1.5", false));
    }

    /// De uno enorme no se lee más que el principio, y acaba en una letra entera.
    #[test]
    fn de_uno_largo_el_principio() {
        let p = Place::new("mirar largos");
        let long = |bytes: usize| "añ".repeat(bytes / 3 + 1);
        let is = |got: Inside, all: &str, about: usize| {
            let Inside::Text { start, goes_on } = got else { panic!("no es un texto") };
            assert!(all.starts_with(&start) && start.len() > about - 3 && start.len() <= about, "{}", start.len());
            assert_eq!(goes_on, start.len() < all.len());
        };
        for (name, bytes, most) in [("medio.txt", 300_000, usize::MAX), ("grande.txt", 3_000_000, MOST)] {
            let all = long(bytes);
            let path = p.file(name, &all);
            is(see(&path), &all, most.min(all.len()));
            // En la red, menos.
            let far = path.replacen("C:", r"\\localhost\C$", 1);
            assert_ne!(far, path);
            is(see(&far), &all, START);
        }
        // Un instalador que empieza como un texto.
        let all = long(START);
        let got = see(&p.file("instalar.run", [all.as_bytes(), &[0; 200_000]].concat()));
        is(got.clone(), &all, START);
        assert!(matches!(got, Inside::Text { goes_on: true, .. }));
    }

    /// Mientras se mira, los demás pueden seguir usándolo. Si alguien no deja leerlo, no se espera.
    #[test]
    fn el_que_tiene_otro() {
        let p = Place::new("mirar en uso");
        let path = p.file("a.log", "uno");
        let held = File::options().write(true).open(&path).unwrap();
        assert_eq!(see(&path), text("uno", false));
        drop(held);
        let held = File::options().read(true).share_mode(0).open(&path).unwrap();
        assert_eq!(see(&path), Inside::Nothing);
        drop(held);
    }

    #[test]
    fn lo_que_lleva_una_carpeta() {
        let p = Place::new("mirar carpetas");
        for (name, bytes) in [("uno", 10), (r"a\dos", 200), (r"a\b\tres", 3000), (r"cerrada\cuatro", 40000)] {
            p.file(name, vec![b'x'; bytes]);
        }
        mark(&p.at(r"a\b"), FILE_ATTRIBUTE_HIDDEN);
        assert_eq!(see(&p.at("")), folder(3, 4, 43210));
        assert_eq!(see(&p.at("a")), folder(1, 2, 3200));
        assert_eq!(see(&p.folder("nada")), folder(0, 0, 0));
        // Una que lleva a la de partida cuenta como una carpeta, y no se entra: no acabaría nunca.
        let out = Command::new("cmd").args(["/c", "mklink", "/J", &p.at(r"nada\vuelta"), &p.at("")]).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(see(&p.at("")), folder(5, 4, 43210));
        // Si se mira esa, sí.
        assert_eq!(see(&p.at(r"nada\vuelta")), folder(5, 4, 43210));
        // Las que no dejan mirar no se saben, y no es lo mismo que estar vacías.
        without_backup();
        let who = std::env::var("USERNAME").unwrap();
        let acl = |how: [&str; 2]| {
            assert!(Command::new("icacls").arg(p.at("cerrada")).args(how).output().unwrap().status.success());
        };
        acl(["/deny", &format!("{who}:(RD)")]);
        let seen = [see(&p.at("")), see(&p.at("cerrada"))];
        acl(["/remove:d", &who]);
        assert_eq!(seen, [folder(5, 3, 3210), Inside::Nothing]);
        assert_eq!(see(&p.at("no está")), Inside::Nothing);
    }

    /// Con muchos archivos se va contando, y se puede dejar.
    #[test]
    fn una_enorme_se_va_contando() {
        let windows = std::env::var("SystemRoot").unwrap();
        let start = Instant::now();
        let all = told(&windows, || false);
        println!("{}: {:?} en {:?}, contado {} veces", windows, all.last(), start.elapsed(), all.len());
        let part = |got: &Inside| match got {
            Inside::Folder { folders, files, bytes, is_over } => (*folders, *files, *bytes, *is_over),
            _ => panic!("{got:?}"),
        };
        let parts: Vec<_> = all.iter().map(part).collect();
        assert!(parts.is_sorted() && parts.iter().rposition(|p| !p.3) == parts.len().checked_sub(2), "{parts:?}");
        assert!(parts.last().unwrap().1 > 50_000);
        let asked = Cell::new(0);
        let all = told(&windows, || {
            asked.set(asked.get() + 1);
            asked.get() >= 20
        });
        assert!(all.iter().all(|got| matches!(got, Inside::Folder { is_over: false, .. })) && asked.get() <= 21);
    }
}
