//! Las codificaciones de antes de Unicode, que conoce Windows.

use tessera_core::codec::Pages;
use windows::Win32::Foundation::FALSE;
use windows::Win32::Globalization::*;
use windows::core::PCSTR;

pub struct Windows;

/// Pregunta cuánto va a medir, y luego lo pide.
fn twice<T: Clone + Default>(ask: impl Fn(Option<&mut [T]>) -> i32) -> Option<Vec<T>> {
    let long = usize::try_from(ask(None)).ok().filter(|n| *n > 0)?;
    let mut all = vec![T::default(); long];
    (ask(Some(&mut all)) as usize == long).then_some(all)
}

impl Pages for Windows {
    fn own(&self) -> u16 {
        unsafe { GetACP() as u16 }
    }

    fn read(&self, page: u16, from: &[u8]) -> Option<String> {
        if from.is_empty() {
            return Some(String::new());
        }
        let units = twice(|to| unsafe { MultiByteToWideChar(page.into(), MB_ERR_INVALID_CHARS, from, to) })?;
        let text = String::from_utf16(&units).ok()?;
        // Hay bytes que valen por la misma letra que otros.
        (self.write(page, &text)? == from).then_some(text)
    }

    fn write(&self, page: u16, from: &str) -> Option<Vec<u8>> {
        if from.is_empty() {
            return Some(vec![]);
        }
        let units: Vec<u16> = from.encode_utf16().collect();
        let mut lost = FALSE;
        let lost_at = &raw mut lost;
        let (page, how, no) = (page.into(), WC_NO_BEST_FIT_CHARS, PCSTR::null());
        let all = twice(|to| unsafe { WideCharToMultiByte(page, how, &units, to, no, Some(lost_at)) })?;
        (!lost.as_bool()).then_some(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tessera_core::codec::{Code, Kind, read_as, write};
    use tessera_core::text::Text;

    #[test]
    fn traduce_y_vuelve() {
        for (page, bytes, text) in [
            (1251, &b"\xCF\xF0\xE8\xE2\xE5\xF2"[..], "Привет"),
            (932, b"\x93\xFA\x96{ abc \xB1", "日本 abc ｱ"),
            (1252, b"\xA1a\xF1o! \x80", "¡año! €"),
            (437, b"\xA0\xA1", "áí"),
        ] {
            assert_eq!(Windows.read(page, bytes).as_deref(), Some(text), "{page}");
            assert_eq!(Windows.write(page, text).as_deref(), Some(bytes), "{page}");
        }
        assert_eq!(Windows.read(1251, b"").as_deref(), Some(""));
        assert_eq!(Windows.write(1251, "").as_deref(), Some(&b""[..]));
        assert!(Windows.own() > 0);
    }

    /// Antes de perder nada, o de cambiarlo por algo parecido, dice que no.
    #[test]
    fn lo_que_no_existe_no_se_disimula() {
        // «Ā» se parece a la «A», y Windows la cambiaría.
        for text in ["Ā", "añ", "日", "😀"] {
            assert_eq!(Windows.write(1251, text), None, "{text}");
        }
        // Media letra japonesa, y un byte que allí no es nada.
        for bytes in [&b"abc \x93"[..], b"\xFF\xFF\xFF", b"\x81\x20"] {
            assert_eq!(Windows.read(932, bytes), None, "{bytes:x?}");
        }
        // Una página que no existe.
        assert_eq!((Windows.read(4242, b"a"), Windows.write(4242, "a")), (None, None));
    }

    /// Lo que se lee con cualquiera se puede volver a escribir igual: si no, se lee con la de aquí.
    #[test]
    fn cualquier_archivo_vuelve_igual() {
        let mut n = 7u32;
        let mut next = || {
            n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (n >> 24) as u8
        };
        for page in [1250, 1251, 1252, 1253, 1254, 1255, 1256, 1257, 1258, 874, 932, 936, 949, 950, 437, 850, 65001] {
            for long in 0..60 {
                let bytes: Vec<u8> = (0..long).map(|_| next()).collect();
                let c = read_as(bytes.clone(), Kind::Ansi(page), &Windows);
                assert!(!c.is_damaged);
                let text = Text::new(c.text);
                let back: Option<Vec<_>> = write(&text, c.code, &Windows).collect();
                assert_eq!(back.map(|b| b.concat()), Some(bytes), "{page} {:?}", c.code);
            }
        }
        // Y un texto corriente se lee con la suya.
        let c = read_as(b"\x93\xFA\x96{".to_vec(), Kind::Ansi(932), &Windows);
        assert_eq!((c.text.as_str(), c.code), ("日本", Code { kind: Kind::Ansi(932), mark: false }));
    }
}
