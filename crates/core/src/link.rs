//! Los accesos directos de Windows, los `.lnk`: a qué carpeta llevan. Como están hechos lo cuenta Microsoft en
//! MS-SHLLINK.

/// Lo que mide la cabecera, y cómo empieza.
const LONG: usize = 0x4C;
const HEAD: [u8; 20] = [0x4C, 0, 0, 0, 1, 0x14, 2, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
/// Lo que trae detrás: por dónde se llega en el Explorador y la ruta, que puede venir con la orden de no usarla.
const HAS_ITEMS: u32 = 1;
const HAS_PLACE: u32 = 1 << 1;
const IGNORES_PLACE: u32 = 1 << 8;
/// Lleva a una carpeta.
const FOLDER: u32 = 0x10;
/// Es de este equipo y no de otro.
const IS_HERE: u32 = 1;
/// Lo que mide el principio de la ruta cuando la trae también en las letras de ahora.
const WITH_NEW: usize = 0x24;

/// La carpeta de este equipo a la que lleva uno, si es a una y lo dice. `old` lee las letras que no son de las
/// de ahora, que dependen de la lengua de Windows.
pub fn folder(link: &[u8], old: impl Fn(&[u8]) -> Option<String>) -> Option<String> {
    let flags = number(link, 20)?;
    let is_one = link.starts_with(&HEAD) && number(link, 24)? & FOLDER != 0;
    if !is_one || flags & HAS_PLACE == 0 || flags & IGNORES_PLACE != 0 {
        return None;
    }
    let mut rest = link.get(LONG..)?;
    if flags & HAS_ITEMS != 0 {
        let long = u16::from_le_bytes(*rest.first_chunk()?);
        rest = rest.get(2 + usize::from(long)..)?;
    }
    let place = rest.get(..number(rest, 0)? as usize)?;
    if number(place, 8)? & IS_HERE == 0 {
        return None;
    }
    // La ruta va en dos trozos, y dónde está cada uno.
    let parts = |at: [usize; 2], read: &dyn Fn(&[u8]) -> Option<String>| {
        let [a, b] = at.map(|at| read(place.get(number(place, at)? as usize..)?));
        Some(a? + &b?)
    };
    let path = if number(place, 4)? as usize >= WITH_NEW {
        parts([28, 32], &|all| {
            let all = all.as_chunks().0;
            let units: Vec<_> = all.iter().map(|u| u16::from_le_bytes(*u)).take_while(|u| *u != 0).collect();
            String::from_utf16(&units).ok().filter(|_| units.len() < all.len())
        })
    } else {
        parts([16, 24], &|all| old(&all[..all.iter().position(|b| *b == 0)?]))
    };
    path.filter(|p| matches!(p.as_bytes(), [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic()))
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

    fn of(link: &[u8]) -> Option<String> {
        folder(link, |old| Some(String::from_utf8_lossy(old).to_uppercase()))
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
        let mut dice = Dice::new(7);
        for _ in 0..200_000 {
            let mut bad = good.clone();
            for _ in 0..=dice.below(4) {
                let i = dice.below(bad.len());
                bad[i] = [0, 0xFF, 0x7F, dice.below(256) as u8][dice.below(4)];
            }
            of(&bad);
        }
    }
}
