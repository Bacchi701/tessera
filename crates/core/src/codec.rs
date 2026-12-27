//! De los bytes de un archivo a texto y al revés.
//!
//! Leer un archivo y volver a escribirlo sin haberlo tocado da los mismos bytes, sean los que sean. La
//! única excepción son los UTF-16 estropeados, y de esos se avisa.

use crate::text::Text;
use std::borrow::Cow;
use std::cmp::Ordering;

/// La página de códigos del español, el inglés y casi toda Europa occidental.
pub const WESTERN: u16 = 1252;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Utf8,
    Utf16Le,
    Utf16Be,
    /// De antes de Unicode: un byte por letra, o dos en las lenguas de Asia. Lleva su página de códigos.
    Ansi(u16),
}

/// Cómo está escrito un archivo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Code {
    pub kind: Kind,
    /// Si empieza por la marca que dice cuál es, la «BOM».
    pub mark: bool,
}

/// Quien conoce las demás páginas de códigos, que es Windows.
pub trait Pages {
    /// La del equipo.
    fn own(&self) -> u16;
    /// Nada, si al volver a escribirlo no saldrían los mismos bytes.
    fn read(&self, page: u16, from: &[u8]) -> Option<String>;
    /// Nada, si alguna letra no existe en ella.
    fn write(&self, page: u16, from: &str) -> Option<Vec<u8>>;
}

/// Un archivo ya leído.
#[derive(Debug, PartialEq, Eq)]
pub struct Contents {
    pub text: String,
    pub code: Code,
    /// Tenía partes que no son texto en esa codificación, y se han perdido.
    pub is_damaged: bool,
}

/// Lo que hay entre 0x80 y 0x9F en la nuestra. Donde Windows no pone nada, el carácter de control que
/// tiene ese número, que es lo que él entiende también.
#[rustfmt::skip]
const MIDDLE: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž', '\u{8F}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}', 'ž', 'Ÿ',
];

fn from_western(b: &u8) -> char {
    match b {
        0x80..0xA0 => MIDDLE[*b as usize - 0x80],
        _ => *b as char,
    }
}

fn to_western(c: char) -> Option<u8> {
    match c as u32 {
        n @ (0..0x80 | 0xA0..=0xFF) => Some(n as u8),
        _ => MIDDLE.iter().position(|m| *m == c).map(|i| 0x80 + i as u8),
    }
}

/// Un UTF-16 sin su marca, y si le falta o le sobra algo.
fn utf16(b: &[u8], kind: Kind) -> (String, bool) {
    let (units, rest) = b.as_chunks();
    let unit = if kind == Kind::Utf16Be { u16::from_be_bytes } else { u16::from_le_bytes };
    let mut is_damaged = !rest.is_empty();
    let letters = char::decode_utf16(units.iter().map(|u| unit(*u))).map(|c| {
        is_damaged |= c.is_err();
        c.unwrap_or(char::REPLACEMENT_CHARACTER)
    });
    (letters.collect(), is_damaged)
}

/// Un UTF-16 que no dice que lo es: los ceros están casi todos en el mismo lado de cada pareja, y lo
/// que sale es un texto corriente.
fn unmarked(b: &[u8]) -> Option<(String, Kind)> {
    let zeros = [0, 1].map(|side| b.iter().skip(side).step_by(2).filter(|b| **b == 0).count());
    let kind = match zeros[0].cmp(&zeros[1]) {
        Ordering::Less => Kind::Utf16Le,
        Ordering::Greater => Kind::Utf16Be,
        Ordering::Equal => return None,
    };
    let (text, is_damaged) = utf16(b, kind);
    let is_odd = |c: char| c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\x0C' | '\x1B');
    (!is_damaged && !text.contains(is_odd)).then_some((text, kind))
}

/// Lo que no sea texto se lee igual: se nota en que lleva algún cero.
pub fn read(from: Vec<u8>, pages: &dyn Pages) -> Contents {
    let found = |text, kind, mark| Contents { text, code: Code { kind, mark }, is_damaged: false };
    let kind = match from[..] {
        [0xFF, 0xFE, ..] => Some(Kind::Utf16Le),
        [0xFE, 0xFF, ..] => Some(Kind::Utf16Be),
        _ => None,
    };
    if let Some(kind) = kind {
        let (text, is_damaged) = utf16(&from[2..], kind);
        return Contents { is_damaged, ..found(text, kind, true) };
    }
    if let Some((text, kind)) = unmarked(&from) {
        return found(text, kind, false);
    }
    match String::from_utf8(from) {
        Ok(mut text) => {
            let mark = text.starts_with('\u{FEFF}');
            text.drain(..if mark { 3 } else { 0 });
            found(text, Kind::Utf8, mark)
        }
        Err(e) => {
            let (b, own) = (e.as_bytes(), pages.own());
            match (own != WESTERN).then(|| pages.read(own, b)).flatten() {
                Some(text) => found(text, Kind::Ansi(own), false),
                None => found(b.iter().map(from_western).collect(), Kind::Ansi(WESTERN), false),
            }
        }
    }
}

/// Lo que hay que escribir, a trozos. Uno es nada si tiene letras que no existen en esa codificación.
pub fn write<'a>(t: &'a Text, code: Code, pages: &'a dyn Pages) -> impl Iterator<Item = Option<Cow<'a, [u8]>>> {
    let mark: &[u8] = match code.kind {
        _ if !code.mark => &[],
        Kind::Utf8 => &[0xEF, 0xBB, 0xBF],
        Kind::Utf16Le => &[0xFF, 0xFE],
        Kind::Utf16Be => &[0xFE, 0xFF],
        Kind::Ansi(_) => &[],
    };
    let part = move |t: &'a str| -> Option<Cow<'a, [u8]>> {
        Some(match code.kind {
            Kind::Utf8 => t.as_bytes().into(),
            Kind::Utf16Le => t.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>().into(),
            Kind::Utf16Be => t.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<_>>().into(),
            Kind::Ansi(WESTERN) => t.chars().map(to_western).collect::<Option<Vec<_>>>()?.into(),
            Kind::Ansi(page) => pages.write(page, t)?.into(),
        })
    };
    std::iter::once(Some(mark.into())).chain(t.pieces(0..t.len()).map(part))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::tests::Dice;

    /// Un equipo con la página de códigos rusa, que tiene un byte sin letra.
    struct Russian;

    impl Pages for Russian {
        fn own(&self) -> u16 {
            1251
        }

        fn read(&self, page: u16, from: &[u8]) -> Option<String> {
            assert_eq!(page, 1251);
            let letter = |b: &u8| match b {
                0..0x80 => Some(*b as char),
                0xC0.. => char::from_u32(0x410 + *b as u32 - 0xC0),
                _ => None,
            };
            from.iter().map(letter).collect()
        }

        fn write(&self, page: u16, from: &str) -> Option<Vec<u8>> {
            assert_eq!(page, 1251);
            let byte = |c: char| match c as u32 {
                n @ 0..0x80 => Some(n as u8),
                n @ 0x410..0x450 => Some((n - 0x410 + 0xC0) as u8),
                _ => None,
            };
            from.chars().map(byte).collect()
        }
    }

    /// Uno con la de aquí, que no hace falta preguntarle a nadie.
    struct Here;

    impl Pages for Here {
        fn own(&self) -> u16 {
            WESTERN
        }

        fn read(&self, _: u16, _: &[u8]) -> Option<String> {
            unreachable!()
        }

        fn write(&self, _: u16, _: &str) -> Option<Vec<u8>> {
            unreachable!()
        }
    }

    fn written(t: &str, code: Code, pages: &dyn Pages) -> Option<Vec<u8>> {
        let t = Text::new(t.into());
        let parts: Option<Vec<_>> = write(&t, code, pages).collect();
        parts.map(|p| p.concat())
    }

    /// Lo lee, comprueba que al escribirlo sale igual y dice qué era.
    fn back(from: &[u8], pages: &dyn Pages) -> (String, Code) {
        let c = read(from.to_vec(), pages);
        assert!(!c.is_damaged, "{from:x?}");
        assert_eq!(written(&c.text, c.code, pages).as_deref(), Some(from), "{:?}", c.code);
        (c.text, c.code)
    }

    fn utf16(t: &str, big: bool) -> Vec<u8> {
        t.encode_utf16().flat_map(|u| if big { u.to_be_bytes() } else { u.to_le_bytes() }).collect()
    }

    #[test]
    fn reconoce_cada_codificacion() {
        let (code, t) = (|kind, mark| Code { kind, mark }, "¿Qué tal, Ñandú? 😀\r\n");
        let is = |from: &[u8], good: Code| assert_eq!(back(from, &Here), (t.to_string(), good));
        is(t.as_bytes(), code(Kind::Utf8, false));
        is(&[&[0xEF, 0xBB, 0xBF], t.as_bytes()].concat(), code(Kind::Utf8, true));
        is(&[&[0xFF, 0xFE][..], &utf16(t, false)].concat(), code(Kind::Utf16Le, true));
        is(&[&[0xFE, 0xFF][..], &utf16(t, true)].concat(), code(Kind::Utf16Be, true));
        is(&utf16(t, false), code(Kind::Utf16Le, false));
        is(&utf16(t, true), code(Kind::Utf16Be, false));
        // Vacío, o solo con letras inglesas, es UTF-8.
        assert_eq!(back(b"", &Here), (String::new(), Code::default()));
        assert_eq!(back(b"Bush hid the facts", &Here).1, Code::default());
        // Solo la marca también cuenta.
        assert_eq!(back(&[0xFF, 0xFE], &Here), (String::new(), code(Kind::Utf16Le, true)));
    }

    #[test]
    fn lo_que_no_es_unicode_es_de_la_pagina_del_equipo() {
        let (text, code) = back(b"A\xF1o 5 \x80 \x93s\xED\x94", &Here);
        assert_eq!((text.as_str(), code.kind), ("Año 5 € “sí”", Kind::Ansi(WESTERN)));
        let (text, code) = back(b"\xCF\xF0\xE8", &Russian);
        assert_eq!((text.as_str(), code.kind), ("При", Kind::Ansi(1251)));
        // Si allí no se puede volver a escribir igual, se lee con la de aquí, que siempre puede.
        let (text, code) = back(b"\xCF\xF0 \xA0", &Russian);
        assert_eq!((text.as_str(), code.kind), ("Ïð \u{a0}", Kind::Ansi(WESTERN)));
        // Todos los bytes tienen su letra, también los que Windows deja sin usar.
        let every: Vec<u8> = (1..=255).collect();
        assert_eq!(back(&every, &Here).0.chars().count(), 255);
    }

    #[test]
    fn cualquier_archivo_vuelve_a_salir_igual() {
        for seed in 1..=2000 {
            let mut d = Dice::new(seed);
            let kinds = [256, 128, 3][d.below(3)];
            let n = d.below(60);
            let flip = if kinds == 3 { 0x7F } else { 0 };
            let mut b: Vec<u8> = (0..n).map(|_| d.below(kinds) as u8 ^ flip).collect();
            // De vez en cuando, con una marca que puede no ser verdad.
            if d.below(4) == 0 {
                b.splice(0..0, [0xEF, 0xBB, 0xBF]);
            }
            back(&b, [&Here as &dyn Pages, &Russian][d.below(2)]);
        }
    }

    #[test]
    fn avisa_de_lo_que_no_se_puede() {
        // Un UTF-16 estropeado: media letra suelta, o un byte de más.
        let half = [&[0xFF, 0xFE][..], &utf16("a", false), &[0, 0xD8], &utf16("b", false)].concat();
        let c = read(half, &Here);
        assert_eq!((c.text.as_str(), c.is_damaged), ("a\u{fffd}b", true));
        let odd = [&[0xFF, 0xFE][..], &utf16("ab", false), b"c"].concat();
        let c = read(odd, &Here);
        assert_eq!((c.text.as_str(), c.is_damaged), ("ab", true));
        // Una letra que no existe en la página de códigos.
        let ansi = |page| Code { kind: Kind::Ansi(page), mark: false };
        assert_eq!(written("año €", ansi(WESTERN), &Here).as_deref(), Some(&b"a\xF1o \x80"[..]));
        assert_eq!(written("año 😀", ansi(WESTERN), &Here), None);
        assert_eq!(written("a\u{80}", ansi(WESTERN), &Here), None);
        assert_eq!(written("año", ansi(1251), &Russian), None);
    }

    #[test]
    fn lo_que_no_es_texto_se_nota() {
        let is_text = |b: &[u8]| !back(b, &Here).0.contains('\0');
        assert!(is_text("hola\n".as_bytes()) && is_text(&utf16("hola\n", false)) && is_text(b"\x1B[1mhola\x0C"));
        assert!(!is_text(b"MZ\x90\0\x03\0\0\0\x04\0\0\0\xFF\xFF\0\0"));
        assert!(!is_text(b"\x89PNG\r\n\x1A\n\0\0\0\rIHDR\0\0\0\x01"));
        // Con los ceros en su sitio, pero con letras que ningún texto tiene.
        assert!(!is_text(b"\x01\0\x02\0\x03\0\x04\0"));
    }
}
