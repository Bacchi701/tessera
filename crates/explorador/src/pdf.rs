//! Los documentos PDF, con lo que trae Windows: lo que miden sus páginas y cómo se ve cada una. Se abren para cada cosa
//! y se sueltan enseguida, y ni siquiera entonces se le impide a nadie cambiarlos, moverlos o borrarlos.

use crate::portraits::is_full;
use std::sync::Once;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;
use tessera_app::side;
use tessera_core::paint::Pixels;
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Storage::Streams::{IRandomAccessStream, InMemoryRandomAccessStream};
use windows::Win32::Foundation::{E_UNEXPECTED, ERROR_WRONG_PASSWORD};
use windows::Win32::System::Com::{CoIncrementMTAUsage, IStream, STGM_READ, STGM_SHARE_DENY_NONE, STREAM_SEEK_SET};
use windows::Win32::System::WinRT::{
    BSOS_DEFAULT, CreateRandomAccessStreamOverStream, CreateStreamOverRandomAccessStream,
};
use windows::Win32::UI::Shell::SHCreateStreamOnFileEx;
use windows::core::{Error, GUID, HRESULT, HSTRING, Result};

/// Uno que diga que tiene más páginas no se mira.
pub const MANY: u32 = 100_000;
/// Cada cuánto se mira que Windows no esté llenando la memoria con uno.
const LOOK: Duration = Duration::from_millis(100);
/// Quien las da sin comprimir, que es lo que menos tarda.
const PLAIN: GUID = GUID::from_u128(0x69be8bb4_d66d_47c8_865a_ed1589433782);

/// Hace algo en un hilo que no es de nadie. Windows los lee desde los suyos y, si quien los abre atiende a ventanas,
/// le pide a él cada trozo: como está esperando no contesta, y se quedarían así para siempre.
///
/// Con uno hecho para llenar la memoria se acaba el proceso, y la ventana lo da por imposible: al llegar al tope,
/// Windows a veces ni sigue ni se cae.
fn apart<T: Send>(work: impl FnOnce() -> Result<T> + Send) -> Result<T> {
    static READY: Once = Once::new();
    READY.call_once(|| _ = unsafe { CoIncrementMTAUsage() });
    let (to, from) = channel();
    std::thread::scope(|s| {
        s.spawn(move || to.send(work()));
        loop {
            match from.recv_timeout(LOOK) {
                Err(RecvTimeoutError::Timeout) if is_full() => side::leave(),
                Err(RecvTimeoutError::Timeout) => {}
                got => return got.unwrap_or_else(|_| Err(E_UNEXPECTED.into())),
            }
        }
    })
}

/// Si no se ha abierto porque está protegido: pide una contraseña, o lo está de la manera más nueva, que Windows no
/// entiende aunque no la pida.
pub fn is_locked(e: &Error) -> bool {
    const NEWEST: HRESULT = HRESULT(0x8004_8040_u32 as i32);
    [ERROR_WRONG_PASSWORD.to_hresult(), NEWEST].contains(&e.code())
}

fn open(path: &str) -> Result<PdfDocument> {
    let how = STGM_READ | STGM_SHARE_DENY_NONE;
    let from: IRandomAccessStream = unsafe {
        let file = SHCreateStreamOnFileEx(&HSTRING::from(path), how.0, 0, false, None)?;
        CreateRandomAccessStreamOverStream(&file, BSOS_DEFAULT)?
    };
    PdfDocument::LoadFromStreamAsync(&from)?.join()
}

/// Lo que mide cada página, en puntos.
pub fn pages(path: &str) -> Result<Vec<(f32, f32)>> {
    apart(|| {
        let doc = open(path)?;
        let many = doc.PageCount()?;
        if many > MANY {
            return Err(E_UNEXPECTED.into());
        }
        let one = |n| doc.GetPage(n)?.Size().map(|s| (s.Width, s.Height));
        (0..many).map(one).collect()
    })
}

/// Una de ellas, contando desde cero, de tantos píxeles.
pub fn page(path: &str, n: u32, size: (u32, u32)) -> Result<Pixels> {
    apart(|| draw(path, n, size))
}

fn draw(path: &str, n: u32, (w, h): (u32, u32)) -> Result<Pixels> {
    let (how, to) = (PdfPageRenderOptions::new()?, InMemoryRandomAccessStream::new()?);
    how.SetDestinationWidth(w)?;
    how.SetDestinationHeight(h)?;
    how.SetBitmapEncoderId(PLAIN)?;
    open(path)?.GetPage(n)?.RenderWithOptionsToStreamAsync(&to, &how)?.join()?;
    let from = unsafe { CreateStreamOverRandomAccessStream(&to) }?;
    let mut head = [0; 54];
    take(&from, 0, &mut head)?;
    let [start, wide, high] = [10, 18, 22].map(|at| u32::from_le_bytes(*head[at..].first_chunk().expect("mide más")));
    if (wide, high, head[28]) != (w, h, 32) {
        return Err(E_UNEXPECTED.into());
    }
    let row = w as usize * 4;
    let mut data = vec![0; row * h as usize];
    take(&from, start, &mut data)?;
    // Viene de abajo arriba.
    let (up, down) = data.split_at_mut(row * (h / 2) as usize);
    up.chunks_exact_mut(row).zip(down.chunks_exact_mut(row).rev()).for_each(|(a, b)| a.swap_with_slice(b));
    Ok(Pixels { side: w, data })
}

/// Lee desde ahí hasta llenarlo.
fn take(from: &IStream, at: u32, mut to: &mut [u8]) -> Result<()> {
    unsafe { from.Seek(at.into(), STREAM_SEEK_SET, None) }?;
    while !to.is_empty() {
        let mut got = 0;
        unsafe { from.Read(to.as_mut_ptr().cast(), to.len() as u32, Some(&mut got)) }.ok()?;
        if got == 0 {
            return Err(E_UNEXPECTED.into());
        }
        to = &mut to[got as usize..];
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documentos::{BOX, DRAWN, locked, pdf, repeated, sealed};
    use crate::place::{Com, Place};
    use std::fs::File;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn lo_que_miden_sus_paginas() {
        let (_com, p) = (Com::new(), Place::new("pdf medidas"));
        let all = [
            (BOX, (400.0, 266.67)),
            ("/MediaBox[0 0 300 200]/Rotate 90", (266.67, 400.0)),
            ("/MediaBox[0 0 300 200]/CropBox[50 0 250 100]", (266.67, 133.33)),
            // Si no lo dice, como una hoja de papel.
            ("", (816.0, 1056.0)),
        ];
        let got = pages(&p.file("ñandú 日本.pdf", pdf(&all.map(|(says, _)| (says, DRAWN))))).unwrap();
        assert_eq!(got.len(), all.len());
        for ((w, h), (says, want)) in got.into_iter().zip(all) {
            assert!((w - want.0).abs() < 0.01 && (h - want.1).abs() < 0.01, "{says}: {w}×{h}");
        }
    }

    /// Cada cosa en su sitio y con su color, y justo del tamaño que se pide.
    #[test]
    fn como_se_ve_una() {
        let (_com, p) = (Com::new(), Place::new("pdf páginas"));
        let path = p.file("a.pdf", pdf(&[("", ""), (BOX, DRAWN), ("/MediaBox[0 0 300 200]/Rotate 90", DRAWN)]));
        let ([red, blue], white) = ([[0, 0, 255, 255], [255, 0, 0, 255]], [255; 4]);
        let flat =
            [((0.0, 0.0), blue), ((0.99, 0.2), blue), ((0.5, 0.3), white), ((0.0, 0.99), red), ((0.4, 0.99), white)];
        let turned =
            [((0.0, 0.0), red), ((0.2, 0.3), red), ((0.3, 0.0), white), ((0.8, 0.0), blue), ((0.99, 0.99), blue)];
        for (n, size, dots) in
            [(1, (400, 267), flat), (1, (401, 266), flat), (1, (31, 21), flat), (2, (267, 400), turned)]
        {
            let got = page(&path, n, size).unwrap();
            assert_eq!((got.side, got.high()), size);
            for ((x, y), want) in dots {
                let (x, y) = ((x * size.0 as f32) as usize, (y * size.1 as f32) as usize);
                let dot = &got.data[(y * size.0 as usize + x) * 4..][..4];
                assert_eq!(dot, want, "{n} a {size:?}, en {x},{y}");
            }
        }
        assert!(page(&path, 0, (1, 1)).is_ok_and(|p| p.data == white));
        assert!(page(&path, 3, (10, 10)).is_err());
    }

    #[test]
    fn los_que_no_se_pueden() {
        let (_com, p) = (Com::new(), Place::new("pdf malos"));
        let whole = pdf(&[(BOX, DRAWN)]);
        let all = [("texto", &b"hola"[..]), ("roto", b"%PDF-1.4\nnada"), ("vacío", b""), ("cortado", &whole[..300])];
        for (name, data) in all.into_iter().chain([("ninguna", &pdf(&[])[..])]) {
            let e = pages(&p.file(&format!("{name}.pdf"), data)).unwrap_err();
            assert!(!is_locked(&e), "{name}: {e:?}");
        }
        assert!(pages(&p.at("no está.pdf")).is_err());
        for data in [locked(), sealed()] {
            let e = pages(&p.file("clave.pdf", data)).unwrap_err();
            assert!(is_locked(&e), "{e:?}");
        }
    }

    #[test]
    fn las_que_puede_tener() {
        let (_com, p) = (Com::new(), Place::new("pdf largos"));
        let path = p.file("largo.pdf", repeated(2, 100));
        assert_eq!(pages(&path).unwrap().len(), 10_000);
        assert_eq!(page(&path, 9_999, (30, 20)).unwrap().high(), 20);
        let e = pages(&p.file("sin fin.pdf", repeated(3, 50))).unwrap_err();
        assert!(!is_locked(&e), "{e:?}");
    }

    #[test]
    fn no_estorba() {
        let (_com, p) = (Com::new(), Place::new("pdf en uso"));
        let (all, to) = (pdf(&[(BOX, DRAWN)]), p.at("b.pdf"));
        let path = p.file("a.pdf", &all);
        apart(|| {
            let _doc = open(&path)?;
            std::fs::write(&path, &all)?;
            std::fs::rename(&path, &to)?;
            Ok(std::fs::remove_file(&to)?)
        })
        .unwrap();
        // Al acabar no queda abierto.
        p.file("a.pdf", &all);
        assert!(pages(&path).is_ok() && page(&path, 0, (10, 10)).is_ok());
        File::options().read(true).share_mode(0).open(&path).unwrap();
    }
}
