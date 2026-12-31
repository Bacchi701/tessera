//! De los bytes de un archivo a texto y al revés.
//!
//! Leer un archivo y volver a escribirlo sin haberlo tocado da los mismos bytes, sean los que sean. La
//! única excepción son los UTF-16 estropeados, y de esos se avisa.

use crate::text::Text;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::cmp::Ordering;

/// La página de códigos del español, el inglés y casi toda Europa occidental.
pub const WESTERN: u16 = 1252;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Utf8,
    Utf16Le,
    Utf16Be,
    /// De antes de Unicode: un byte por letra, o dos en las lenguas de Asia. Lleva su página de códigos.
    Ansi(u16),
}

/// Cómo está escrito un archivo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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
    (!is_damaged && !text.contains(is_odd)).then_some((text, kind))
}

/// Un signo que no sale en ningún texto corriente.
fn is_odd(c: char) -> bool {
    c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\x0C' | '\x1B')
}

/// La marca que dice que un archivo está escrito así.
fn mark(kind: Kind) -> &'static [u8] {
    match kind {
        Kind::Utf8 => &[0xEF, 0xBB, 0xBF],
        Kind::Utf16Le => &[0xFF, 0xFE],
        Kind::Utf16Be => &[0xFE, 0xFF],
        Kind::Ansi(_) => &[],
    }
}

fn utf8(mut text: String, is_damaged: bool) -> Contents {
    let mark = text.starts_with('\u{FEFF}');
    text.drain(..if mark { 3 } else { 0 });
    Contents { text, code: Code { kind: Kind::Utf8, mark }, is_damaged }
}

/// Lo que no sea texto se lee igual: se nota en que lleva algún cero.
pub fn read(from: Vec<u8>, pages: &dyn Pages) -> Contents {
    match from[..] {
        [0xFF, 0xFE, ..] => return read_as(from, Kind::Utf16Le, pages),
        [0xFE, 0xFF, ..] => return read_as(from, Kind::Utf16Be, pages),
        _ => {}
    }
    if let Some((text, kind)) = unmarked(&from) {
        return Contents { text, code: Code { kind, mark: false }, is_damaged: false };
    }
    match String::from_utf8(from) {
        Ok(text) => utf8(text, false),
        Err(e) => read_as(e.into_bytes(), Kind::Ansi(pages.own()), pages),
    }
}

/// El principio de un archivo, si es un texto: no lleva ningún cero, y casi todo se puede leer. Si está cortado se queda
/// sin su última letra, si es que está a medias.
pub fn start(mut from: Vec<u8>, is_cut: bool, pages: &dyn Pages) -> Option<String> {
    if is_cut && !from.contains(&0) {
        let page = pages.own();
        from.truncate(match std::str::from_utf8(&from) {
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            // En las lenguas de Asia una letra puede ser de dos bytes.
            Err(_) if page != WESTERN && pages.read(page, &from).is_none() => from.len() - 1,
            _ => from.len(),
        });
    }
    let text = read(from, pages).text;
    let odd = text.chars().filter(|c| is_odd(*c) || *c == char::REPLACEMENT_CHARACTER).count();
    (!text.contains('\0') && odd * 100 <= text.chars().count()).then_some(text)
}

/// Lo mismo que [`read`], diciendo cómo está escrito.
pub fn read_as(from: Vec<u8>, kind: Kind, pages: &dyn Pages) -> Contents {
    match kind {
        Kind::Utf8 => match String::from_utf8(from) {
            Ok(text) => utf8(text, false),
            Err(e) => utf8(String::from_utf8_lossy(e.as_bytes()).into_owned(), true),
        },
        Kind::Utf16Le | Kind::Utf16Be => {
            let mark = from.starts_with(mark(kind));
            let (text, is_damaged) = utf16(&from[if mark { 2 } else { 0 }..], kind);
            Contents { text, code: Code { kind, mark }, is_damaged }
        }
        Kind::Ansi(page) => {
            let own = (page != WESTERN).then(|| pages.read(page, &from)).flatten();
            let page = if own.is_some() { page } else { WESTERN };
            let text = own.unwrap_or_else(|| from.iter().map(from_western).collect());
            Contents { text, code: Code { kind: Kind::Ansi(page), mark: false }, is_damaged: false }
        }
    }
}

/// Lo que hay que escribir, a trozos. Uno es nada si tiene letras que no existen en esa codificación.
pub fn write<'a>(t: &'a Text, code: Code, pages: &'a dyn Pages) -> impl Iterator<Item = Option<Cow<'a, [u8]>>> {
    let mark = if code.mark { mark(code.kind) } else { &[] };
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
    fn se_puede_leer_de_otra_manera() {
        let read = |b: &[u8], kind, pages| {
            let c = read_as(b.to_vec(), kind, pages);
            (c.text, c.code.kind, c.code.mark, c.is_damaged)
        };
        let is = |t: &str, kind, mark, is_damaged| (t.to_string(), kind, mark, is_damaged);
        let ansi = Kind::Ansi(WESTERN);
        assert_eq!(read("ñ".as_bytes(), ansi, &Here), is("Ã±", ansi, false, false));
        assert_eq!(read(b"\xEF\xBB\xBFa", ansi, &Here), is("ï»¿a", ansi, false, false));
        assert_eq!(read(b"\xCF\xF0", Kind::Ansi(1251), &Russian), is("Пр", Kind::Ansi(1251), false, false));
        assert_eq!(read(b"\xCF\xA0", Kind::Ansi(1251), &Russian), is("Ï\u{a0}", ansi, false, false));
        // La marca se quita solo si es la suya.
        assert_eq!(read(b"\xEF\xBB\xBFa", Kind::Utf8, &Here), is("a", Kind::Utf8, true, false));
        assert_eq!(read(b"\xFF\xFEa\0", Kind::Utf16Le, &Here), is("a", Kind::Utf16Le, true, false));
        assert_eq!(read(b"\0a", Kind::Utf16Be, &Here), is("a", Kind::Utf16Be, false, false));
        assert_eq!(read(b"\xFF\xFE\0a", Kind::Utf16Be, &Here), is("\u{FFFE}a", Kind::Utf16Be, false, false));
        // Y se avisa de lo que no se puede leer así.
        assert_eq!(read(b"a\xF1o", Kind::Utf8, &Here), is("a\u{fffd}o", Kind::Utf8, false, true));
        assert_eq!(read(b"abc", Kind::Utf16Le, &Here), is("\u{6261}", Kind::Utf16Le, false, true));
    }

    /// Un equipo japonés: las letras de allí ocupan dos bytes.
    struct Japanese;

    impl Pages for Japanese {
        fn own(&self) -> u16 {
            932
        }

        fn read(&self, page: u16, from: &[u8]) -> Option<String> {
            assert_eq!(page, 932);
            let (mut all, mut from) = (String::new(), from.iter());
            while let Some(b) = from.next() {
                all.push(match b {
                    0..0x80 => *b as char,
                    _ => char::from_u32(0x3000 + *from.next()? as u32)?,
                });
            }
            Some(all)
        }

        fn write(&self, _: u16, _: &str) -> Option<Vec<u8>> {
            unreachable!()
        }
    }

    /// Lo que se lee del principio de un archivo llega hasta la última letra entera.
    #[test]
    fn el_principio_acaba_en_una_letra_entera() {
        let t = "a ñu € 😀\nfin";
        for n in 0..=t.len() {
            let good = (0..=n).rev().find(|n| t.is_char_boundary(*n)).unwrap();
            assert_eq!(start(t.as_bytes()[..n].to_vec(), true, &Here).as_deref(), Some(&t[..good]), "{n}");
            let marked = [&[0xEF, 0xBB, 0xBF], &t.as_bytes()[..n]].concat();
            assert_eq!(start(marked, true, &Here).as_deref(), Some(&t[..good]), "{n}");
        }
        assert_eq!(start(b"ab\x93\x41c\x93\x42".to_vec(), true, &Japanese).as_deref(), Some("ab\u{3041}c\u{3042}"));
        assert_eq!(start(b"ab\x93\x41c\x93".to_vec(), true, &Japanese).as_deref(), Some("ab\u{3041}c"));
        // De dos en dos bytes, que es como se corta.
        assert_eq!(start(utf16("añada", false)[..8].to_vec(), true, &Here).as_deref(), Some("añad"));
        // Los de antes de Unicode, y el que no está cortado, como siempre.
        assert_eq!(start(b"a\xF1o\xF1".to_vec(), true, &Here).as_deref(), Some("añoñ"));
        assert_eq!(start(b"a\xF1".to_vec(), false, &Here).as_deref(), Some("añ"));
    }

    #[test]
    fn el_principio_de_lo_que_no_es_texto() {
        let is_text = |from: &[u8]| start(from.to_vec(), true, &Here).is_some();
        assert!(is_text(b"") && is_text(b"hola\r\n\tyo") && is_text(b"\x1B[1mhola\x0C"));
        assert!(!is_text(b"MZ\x90\0\x03\0\0\0\x04\0\0\0\xFF\xFF\0\0") && !is_text(b"hola\0"));
        assert!(!is_text(b"\x01\x02\x03"));
        // Algún signo suelto no quita que lo sea.
        let with = |odd: &str, many: usize| [odd, &"a".repeat(many)].concat();
        for odd in ["\x01", "\x7F", "\u{85}", "\u{FFFD}"] {
            assert!(is_text(with(odd, 99).as_bytes()) && !is_text(with(odd, 98).as_bytes()), "{odd:?}");
        }
        // Empieza como un UTF-16 y no lo es.
        let mut d = Dice::new(7);
        let noise: Vec<_> = [0xFF, 0xFE].into_iter().chain((0..4000).map(|_| 1 + d.below(255) as u8)).collect();
        assert!(!is_text(&noise));
        // Lo comprimido puede no llevar ningún cero.
        assert!(!is_text(&noise[2..300]));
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
