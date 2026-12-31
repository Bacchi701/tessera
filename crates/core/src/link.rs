//! Los accesos directos de Windows: a dónde llevan los `.lnk` y qué icono dicen que les pongan, ellos y los `.url`.
//! Como están hechos los primeros lo cuenta Microsoft en MS-SHLLINK.
//!
//! Aquí solo se lee lo que dicen, y puede haberlo escrito cualquiera: quien vaya a abrir uno de esos sitios tiene que
//! mirar antes si es de este equipo.

/// Lo que mide la cabecera, y cómo empieza.
const LONG: usize = 0x4C;
const HEAD: [u8; 20] = [0x4C, 0, 0, 0, 1, 0x14, 2, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
/// Lo que trae detrás: por dónde se llega en el Explorador y la ruta, que puede venir con la orden de no usarla.
const HAS_ITEMS: u32 = 1;
const HAS_PLACE: u32 = 1 << 1;
const IGNORES_PLACE: u32 = 1 << 8;
/// Cinco textos, cada uno si está: cómo se llama, por dónde se llega, su carpeta, lo que se le dice y su icono.
const TEXTS: [u32; 5] = [1 << 2, 1 << 3, 1 << 4, 1 << 5, HAS_ICON];
const HAS_ICON: u32 = 1 << 6;
/// Van en las letras de ahora.
const IS_NEW: u32 = 1 << 7;
/// La ruta y el icono, escritos con variables, que van al final.
const PATH_WITH_VARS: u32 = 0xA000_0001;
const ICON_WITH_VARS: u32 = 0xA000_0007;
/// Lleva a una carpeta.
const FOLDER: u32 = 0x10;
/// Es de este equipo y no de otro.
const IS_HERE: u32 = 1;
/// Lo que mide el principio de la ruta cuando la trae también en las letras de ahora.
const WITH_NEW: usize = 0x24;
/// Dónde empieza lo que se sabe de un programa de la tienda, y cuál de esas cosas es cómo lo llama Windows.
const APP: [u8; 20] = [
    0x31, 0x53, 0x50, 0x53, 0x55, 0x28, 0x4C, 0x9F, 0x79, 0x9F, 0x39, 0x4B, 0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5,
    0xF3,
];
const APP_NAME: u32 = 5;
const IS_TEXT: u32 = 31;

/// Lo que dice un acceso directo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lead {
    /// A dónde lleva en este equipo. Puede llevar variables.
    pub path: Option<String>,
    pub is_folder: bool,
    /// El archivo del que sale su icono, que también puede llevarlas, y cuál de los suyos es.
    pub icon: Option<(String, i32)>,
    /// El programa de la tienda al que lleva.
    pub app: Option<String>,
}

/// Lo que dice uno. `old` lee las letras que no son de las de ahora, que dependen de la lengua de Windows. Lo que no se
/// entienda se deja.
pub fn read(link: &[u8], old: impl Fn(&[u8]) -> Option<String>) -> Option<Lead> {
    if !link.starts_with(&HEAD) {
        return None;
    }
    let mut lead = Lead { is_folder: number(link, 24)? & FOLDER != 0, app: app(link), ..Lead::default() };
    fill(&mut lead, link, &old);
    Some(lead)
}

/// Lo que va después de la cabecera, hasta donde se entienda.
fn fill(lead: &mut Lead, link: &[u8], old: &dyn Fn(&[u8]) -> Option<String>) -> Option<()> {
    let (flags, which) = (number(link, 20)?, number(link, 0x38)? as i32);
    let mut rest = link.get(LONG..)?;
    if flags & HAS_ITEMS != 0 {
        let long = u16::from_le_bytes(*rest.first_chunk()?);
        rest = rest.get(2 + usize::from(long)..)?;
    }
    if flags & HAS_PLACE != 0 {
        let place = rest.get(..number(rest, 0)? as usize)?;
        if flags & IGNORES_PLACE == 0 {
            lead.path = path(place, old).filter(|p| is_here(p));
        }
        rest = &rest[place.len()..];
    }
    for mark in TEXTS.into_iter().filter(|mark| flags & mark != 0) {
        let many = usize::from(u16::from_le_bytes(*rest.first_chunk()?));
        let long = if flags & IS_NEW != 0 { 2 * many } else { many };
        let own = rest.get(2..2 + long)?;
        if mark == HAS_ICON {
            let text = if flags & IS_NEW != 0 { now(own) } else { old(own) };
            lead.icon = text.filter(|t| !t.is_empty()).map(|t| (t, which));
        }
        rest = &rest[2 + long..];
    }
    while let Some(long) = number(rest, 0).filter(|n| *n >= 8) {
        let block = rest.get(..long as usize)?;
        // Primero en las letras de antes, y detrás en las de ahora.
        let text = || now(block.get(268..)?).filter(|t| !t.is_empty());
        match number(block, 4)? {
            ICON_WITH_VARS => lead.icon = text().map(|t| (t, which)).or(lead.icon.take()),
            PATH_WITH_VARS if lead.path.is_none() => lead.path = text(),
            _ => {}
        }
        rest = &rest[block.len()..];
    }
    Some(())
}

/// La ruta de uno de este equipo. Va en dos trozos, y antes dónde está cada uno.
fn path(place: &[u8], old: &dyn Fn(&[u8]) -> Option<String>) -> Option<String> {
    if number(place, 8)? & IS_HERE == 0 {
        return None;
    }
    let parts = |at: [usize; 2], read: &dyn Fn(&[u8]) -> Option<String>| {
        let [a, b] = at.map(|at| read(place.get(number(place, at)? as usize..)?));
        Some(a? + &b?)
    };
    if number(place, 4)? as usize >= WITH_NEW {
        // Cada uno acaba en un cero. Sin él, está a medias.
        parts([28, 32], &|all| now(all).filter(|_| all.as_chunks().0.contains(&[0, 0])))
    } else {
        parts([16, 24], &|all| old(&all[..all.iter().position(|b| *b == 0)?]))
    }
}

/// Un texto en las letras de ahora, hasta donde acabe.
fn now(all: &[u8]) -> Option<String> {
    let units = all.as_chunks().0.iter().map(|u| u16::from_le_bytes(*u)).take_while(|u| *u != 0);
    String::from_utf16(&units.collect::<Vec<_>>()).ok()
}

/// El programa de la tienda al que lleva, si es a uno.
fn app(link: &[u8]) -> Option<String> {
    let all = link.windows(APP.len()).enumerate().filter(|(_, own)| *own == APP);
    let name = |mut rest: &[u8]| loop {
        // De cada cosa, lo que mide, cuál es y de qué clase.
        let own = rest.get(..number(rest, 0)? as usize).filter(|own| own.len() > 8)?;
        if number(own, 4)? == APP_NAME && number(own, 9)? == IS_TEXT {
            return now(own.get(17..)?);
        }
        rest = &rest[own.len()..];
    };
    let is_good = |name: &String| {
        let is_sign = |c: char| c.is_ascii_alphanumeric() || "._-!".contains(c);
        name.contains('!') && name.contains('_') && name.chars().all(is_sign)
    };
    all.take(8).find_map(|(i, _)| name(&link[i + APP.len()..])).filter(is_good)
}

/// La carpeta de este equipo a la que lleva uno, si es a una y lo dice.
pub fn folder(link: &[u8], old: impl Fn(&[u8]) -> Option<String>) -> Option<String> {
    let lead = read(link, old)?;
    lead.path.filter(|p| lead.is_folder && is_here(p))
}

/// El icono que dice un `.url`.
pub fn page(file: &[u8], old: impl Fn(&[u8]) -> Option<String>) -> Option<(String, i32)> {
    let text = match file {
        [0xFF, 0xFE, rest @ ..] => now(rest)?,
        _ => str::from_utf8(file).map(String::from).ok().or_else(|| old(file))?,
    };
    let lines = text.lines().map(|l| l.trim_start_matches('\u{FEFF}').trim());
    let own = lines.skip_while(|l| !l.eq_ignore_ascii_case("[InternetShortcut]")).skip(1);
    let own: Vec<_> = own.take_while(|l| !l.starts_with('[')).filter_map(|l| l.split_once('=')).collect();
    let find = |key: &str| {
        let one = own.iter().find(|(own, _)| own.trim().eq_ignore_ascii_case(key));
        one.map(|(_, value)| value.trim().trim_matches('"'))
    };
    let path = find("IconFile").filter(|p| !p.is_empty())?;
    Some((path.into(), find("IconIndex").and_then(|n| n.parse().ok()).unwrap_or(0)))
}

/// Una ruta entera de este equipo.
pub fn is_here(path: &str) -> bool {
    matches!(path.as_bytes(), [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic())
}

fn number(all: &[u8], at: usize) -> Option<u32> {
    all.get(at..)?.first_chunk().map(|n| u32::from_le_bytes(*n))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::tests::Dice;

    const HERE: u32 = 1;

    fn put(to: &mut Vec<u8>, all: &[u32]) {
        to.extend(all.iter().flat_map(|n| n.to_le_bytes()));
    }

    /// Uno con esos atributos, que dice a dónde lleva en las letras de antes y, si se da, también en las de ahora.
    fn link(bits: u32, how: u32, old: (&str, &str), new: Option<(&str, &str)>) -> Vec<u8> {
        let mut all = vec![];
        put(&mut all, &[0x4C, 0x0002_1401, 0, 0x0000_00C0, 0x4600_0000, 0b11, bits]);
        all.resize(0x4C, 0);
        // Por dónde se llega en el Explorador, que aquí da igual.
        all.extend([5, 0, 1, 2, 3, 0, 0]);
        let old = [old.0, old.1].map(|t| [t.as_bytes(), &[0]].concat());
        let new =
            new.map(|n| [n.0, n.1].map(|t| t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<_>>()));
        let head: u32 = if new.is_some() { 0x24 } else { 0x1C };
        let texts: Vec<_> = old.into_iter().chain(new.into_iter().flatten()).collect();
        let mut at = vec![head];
        texts.iter().for_each(|t| at.push(at[at.len() - 1] + t.len() as u32));
        put(&mut all, &[at[at.len() - 1], head, how, 0, at[0], 0, at[1]]);
        put(&mut all, &at[2..at.len() - 1]);
        all.extend(texts.concat());
        all
    }

    fn units(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    /// Le añade esos textos, cada uno con su marca, en las letras de ahora o en las de antes.
    fn say(mut link: Vec<u8>, texts: &[(u32, &str)], is_new: bool) -> Vec<u8> {
        let mut flags = number(&link, 20).unwrap() | if is_new { 1 << 7 } else { 0 };
        for (mark, text) in texts {
            flags |= mark;
            let long = if is_new { text.encode_utf16().count() } else { text.len() };
            link.extend((long as u16).to_le_bytes());
            link.extend(if is_new { units(text) } else { text.as_bytes().to_vec() });
        }
        link[20..24].copy_from_slice(&flags.to_le_bytes());
        link
    }

    /// Le pone al final una ruta con variables.
    fn with_vars(mut link: Vec<u8>, mark: u32, text: &str) -> Vec<u8> {
        put(&mut link, &[0x314, mark]);
        link.extend(text.replace(|c: char| !c.is_ascii(), "?").bytes().chain([0; 260]).take(260));
        link.extend(units(text).into_iter().chain([0; 520]).take(520));
        link
    }

    fn of(link: &[u8]) -> Option<String> {
        folder(link, |old| Some(String::from_utf8_lossy(old).to_uppercase()))
    }

    fn lead(link: &[u8]) -> Lead {
        read(link, |old| Some(String::from_utf8_lossy(old).to_uppercase())).unwrap()
    }

    #[test]
    fn a_que_carpeta_lleva() {
        let old = link(FOLDER, HERE, (r"C:\uno", ""), None);
        assert_eq!(of(&old).as_deref(), Some(r"C:\UNO"));
        // La ruta puede venir en dos trozos, y si está en las letras de ahora vale más.
        assert_eq!(of(&link(FOLDER, HERE, (r"C:\", "uno"), None)).as_deref(), Some(r"C:\UNO"));
        let new = link(FOLDER, HERE, (r"C:\??", ""), Some((r"C:\ñandú\", "日本")));
        assert_eq!(of(&new).as_deref(), Some(r"C:\ñandú\日本"));
        // A un archivo, a otro equipo, o si no lo dice.
        assert_eq!(of(&link(0x20, HERE, (r"C:\uno.txt", ""), None)), None);
        assert_eq!(of(&link(FOLDER, 2, (r"C:\uno", ""), None)), None);
        for odd in ["", r"uno\dos", r"\\equipo\uno", r"::{20D04FE0}", "C:uno"] {
            assert_eq!(of(&link(FOLDER, HERE, (odd, ""), Some((odd, "")))), None, "{odd}");
        }
        for flags in [0b01, 0b01_0000_0011] {
            let mut none = old.clone();
            none[20..24].copy_from_slice(&u32::to_le_bytes(flags));
            assert_eq!(of(&none), None, "{flags:b}");
        }
        // Sin la primera parte, que puede no estar.
        let mut short = old.clone();
        short.drain(0x4C..0x53);
        short[20] = 0b10;
        assert_eq!(of(&short).as_deref(), Some(r"C:\UNO"));
    }

    #[test]
    fn que_icono_dice() {
        let plain = link(0x20, HERE, (r"C:\uno.exe", ""), None);
        let want = Lead { path: Some(r"C:\UNO.EXE".into()), ..Lead::default() };
        assert_eq!(lead(&plain), want);
        // Detrás de los demás textos, con cuál es de los que tiene ese archivo.
        let texts = [(1 << 2, "Uno"), (1 << 3, r".\uno.exe"), (1 << 5, "-x"), (1 << 6, r"%SystemRoot%\íconos.dll")];
        let mut own = say(plain.clone(), &texts, true);
        own[0x38..0x3C].copy_from_slice(&(-183i32).to_le_bytes());
        let icon = |path: &str, n| Lead { icon: Some((path.into(), n)), ..want.clone() };
        assert_eq!(lead(&own), icon(r"%SystemRoot%\íconos.dll", -183));
        assert_eq!(lead(&say(plain.clone(), &[(1 << 6, r"c:\a.ico")], false)), icon(r"C:\A.ICO", 0));
        assert_eq!(lead(&say(plain.clone(), &texts[..3], true)), want);
        // El que lleva al final con variables vale más.
        assert_eq!(lead(&with_vars(own.clone(), ICON_WITH_VARS, r"%windir%\ñ.ico")), icon(r"%windir%\ñ.ico", -183));
        // Aunque la ruta no se deba usar, lo de detrás está donde siempre.
        own[21] |= 1;
        assert_eq!(lead(&own), Lead { path: None, ..icon(r"%SystemRoot%\íconos.dll", -183) });
        assert_eq!(lead(&with_vars(own, PATH_WITH_VARS, r"%windir%\ñ.exe")).path.as_deref(), Some(r"%windir%\ñ.exe"));
        // La ruta con variables solo hace falta si no se sabe la otra.
        assert_eq!(lead(&with_vars(plain, PATH_WITH_VARS, r"%windir%\ñ.exe")), want);
    }

    /// Los programas de la tienda no tienen ruta: van por su nombre.
    #[test]
    fn a_que_programa_lleva() {
        let mut head = vec![];
        put(&mut head, &[0x4C, 0x0002_1401, 0, 0x0000_00C0, 0x4600_0000, 1, 0]);
        head.resize(0x4C, 0);
        let one = |id: u32, kind: u32, text: &str| {
            let mut out = vec![];
            let text: Vec<u8> = [units(text), vec![0, 0]].concat();
            put(&mut out, &[17 + text.len() as u32, id]);
            out.push(0);
            put(&mut out, &[kind, text.len() as u32 / 2]);
            [out, text].concat()
        };
        let app = |values: &[Vec<u8>]| {
            let values = [&APP[..], &values.concat(), &[0; 4]].concat();
            let items = [&[9, 0, 1, 2, 3], &(values.len() as u32 + 4).to_le_bytes()[..], &values, &[0, 0]].concat();
            [&head[..], &(items.len() as u16).to_le_bytes(), &items].concat()
        };
        let name = "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App";
        let both = app(&[one(21, 31, "otra"), one(5, 31, name)]);
        assert_eq!(lead(&both), Lead { app: Some(name.into()), ..Lead::default() });
        assert_eq!(lead(&app(&[one(21, 31, "otra")])), Lead::default());
        assert_eq!(lead(&app(&[one(5, 8, name)])), Lead::default());
        // Solo los de la tienda, y con las letras que llevan sus nombres.
        for odd in ["Chrome", r"..\..\a_b!c", r"\\equipo\a_b!c", "a_b!c d", "a!b", "a_b", ""] {
            assert_eq!(lead(&app(&[one(5, 31, odd)])).app, None, "{odd}");
        }
        for long in 0..both.len() - 8 {
            let own = read(&both[..long], |_| None).unwrap_or_default();
            assert_eq!(own.app, None, "{long}");
        }
    }

    #[test]
    fn el_icono_de_una_pagina() {
        let steam = "[{000214A0}]\r\nProp3=19,0\r\n[InternetShortcut]\r\nIDList=\r\nIconIndex=2\r\n\
            URL=steam://rungameid/440\r\nIconFile=C:\\Steam\\440.ico\r\n";
        let of = |file: &[u8]| page(file, |old| Some(old.iter().map(|b| *b as char).collect()));
        assert_eq!(of(steam.as_bytes()), Some((r"C:\Steam\440.ico".into(), 2)));
        assert_eq!(of(&steam.replace("IconIndex=2", "x=y").into_bytes()), Some((r"C:\Steam\440.ico".into(), 0)));
        // En las letras de antes, o en las de ahora con su marca.
        assert_eq!(of(b"[internetshortcut]\niconfile = c:\\\xF1.ico "), Some(("c:\\ñ.ico".into(), 0)));
        let new = [&[0xFF, 0xFE][..], &units("[InternetShortcut]\r\nIconFile=\"C:\\日本.ico\"\r\n")].concat();
        assert_eq!(of(&new), Some((r"C:\日本.ico".into(), 0)));
        // Lo de otra parte no es suyo.
        for odd in ["", "IconFile=C:\\a.ico", "[Otra]\nIconFile=C:\\a.ico", "[InternetShortcut]\nIconFile=\n"] {
            assert_eq!(of(odd.as_bytes()), None, "{odd}");
        }
    }

    /// Un archivo puede venir de cualquiera.
    #[test]
    fn uno_mal_hecho_no_lleva_a_ninguna_parte() {
        let good = link(FOLDER, HERE, (r"C:\uno", "dos"), Some((r"C:\uno\", "dos")));
        assert_eq!(of(&good).as_deref(), Some(r"C:\uno\dos"));
        for long in 0..good.len() {
            assert_eq!(of(&good[..long]), None, "{long}");
        }
        let mut other = good.clone();
        other[4] = 9;
        assert_eq!(of(&other), None);
        let good = with_vars(say(good, &TEXTS.map(|t| (t, "C:\\a.ico")), true), ICON_WITH_VARS, "C:\\b.ico");
        assert_eq!(lead(&good).icon, Some((r"C:\b.ico".into(), 0)));
        let mut dice = Dice::new(7);
        for _ in 0..50_000 {
            let mut bad = good.clone();
            for _ in 0..=dice.below(4) {
                let i = dice.below(bad.len());
                bad[i] = [0, 0xFF, 0x7F, dice.below(256) as u8][dice.below(4)];
            }
            bad.truncate(bad.len() - [0, dice.below(900)][dice.below(2)]);
            read(&bad, |old| Some(String::from_utf8_lossy(old).into_owned()));
        }
    }
}
