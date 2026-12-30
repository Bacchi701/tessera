//! Las listas en las que Windows apunta los archivos que se han usado hace poco y las carpetas ancladas en su
//! explorador. Cada una va dentro de un archivo de los que llevan otros dentro, como cuenta Microsoft en MS-CFB. De
//! cómo es la lista no cuenta nada: por eso solo vale si cuadra entera, hasta el último byte.

use std::cmp::Reverse;

/// Cómo empieza uno de esos archivos, y cómo se llama la lista dentro de él.
const HEAD: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const LIST: &str = "DestList";
/// Lo que mide cada trozo, y los de los pequeños, como lo dice su cabecera y en bytes.
const PARTS: [u8; 4] = [9, 0, 6, 0];
const PART: usize = 512;
const SMALL: usize = 64;
/// Detrás de este trozo no va ninguno.
const END: u32 = 0xFFFF_FFFE;
/// De qué clase es lo que hay dentro: un archivo, o el que lleva todos los pequeños.
const FILE: u8 = 2;
const ROOT: u8 = 5;

/// Lo que dice de uno.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Jump {
    /// Su ruta. Las carpetas de Windows van como `knownfolder:{…}`, con su número.
    pub path: String,
    /// Cuándo se usó por última vez, como lo cuenta Windows. Cero si solo se ha anclado.
    pub when: u64,
    /// Qué puesto tiene entre los anclados, si lo está.
    pub pin: Option<u32>,
    /// Que la persona lo ha quitado de lo reciente. Windows no lo borra de la lista: solo lo apunta.
    pub gone: bool,
}

/// Lo que hay en una de ellas, si se entiende.
pub fn read(file: &[u8]) -> Option<Vec<Jump>> {
    list(&find(file, LIST)?)
}

/// Las rutas de lo último que se ha usado, con lo más nuevo delante, sin mirar más de `most`. Los anclados cuentan, pero
/// no se dicen: van en su propia lista.
pub fn latest(mut all: Vec<Jump>, most: usize) -> Vec<String> {
    all.retain(|j| j.when > 0 && !j.gone);
    all.sort_by_key(|j| Reverse(j.when));
    all.truncate(most);
    all.into_iter().filter(|j| j.pin.is_none()).map(|j| j.path).collect()
}

/// Las de los anclados, en su orden.
pub fn pinned(mut all: Vec<Jump>) -> Vec<String> {
    all.retain(|j| j.pin.is_some());
    all.sort_by_key(|j| j.pin);
    all.into_iter().map(|j| j.path).collect()
}

/// Lo que hay en la lista.
fn list(all: &[u8]) -> Option<Vec<Jump>> {
    let (many, pins) = (number(all, 4)?, number(all, 8)?);
    let (mut rest, mut out, mut pinned) = (all.get(32..)?, vec![], 0);
    for _ in 0..many {
        let own = rest.get(..130)?;
        let long = 2 * usize::from(u16::from_le_bytes([own[128], own[129]]));
        let path = rest.get(130..130 + long)?;
        rest = rest.get(134 + long..)?;
        let when = u64::from(number(own, 104)?) << 32 | u64::from(number(own, 100)?);
        // Un número negativo es que no lo está.
        let pin = number(own, 108).filter(|n| *n <= i32::MAX as u32);
        pinned += u32::from(pin.is_some());
        let gone = number(own, 120)? & 1 != 0;
        out.extend(text(path).map(|path| Jump { path, when, pin, gone }));
    }
    (rest.is_empty() && pinned == pins).then_some(out)
}

/// Lo que lleva dentro con ese nombre.
fn find(file: &[u8], name: &str) -> Option<Vec<u8>> {
    // Uno que tenga la tabla en más sitios de los que caben en la cabecera pasa de 6 MB.
    if !file.starts_with(&HEAD) || file.get(30..34)? != PARTS || number(file, 72)? != 0 {
        return None;
    }
    let parts = file.get(PART..)?;
    let mut table = vec![];
    for i in 0..number(file, 44)?.min(110) as usize {
        let at = number(file.get(..PART)?, 76 + 4 * i)? as usize * PART;
        table.extend(numbers(parts.get(at..at + PART)?));
    }
    let all = join(parts, PART, &table, number(file, 48)?)?;
    let find = |kind: u8, name: Option<&str>| {
        all.as_chunks::<128>().0.iter().find(|own| {
            let long = usize::from(own[64]).saturating_sub(2);
            own[66] == kind && name.is_none_or(|name| own.get(..long).and_then(text).is_some_and(|own| own == name))
        })
    };
    let own = find(FILE, Some(name))?;
    let (first, long) = (number(own, 116)?, number(own, 120)?);
    let mut out = if long < number(file, 56)? {
        let small = join(parts, PART, &table, number(find(ROOT, None)?, 116)?)?;
        let after: Vec<_> = numbers(&join(parts, PART, &table, number(file, 60)?)?).collect();
        join(&small, SMALL, &after, first)?
    } else {
        join(parts, PART, &table, first)?
    };
    (out.len() >= long as usize).then(|| out.truncate(long as usize))?;
    Some(out)
}

/// Junta los trozos de uno, que miden `long`: `table` dice cuál va detrás de cada uno.
fn join(all: &[u8], long: usize, table: &[u32], first: u32) -> Option<Vec<u8>> {
    let (mut out, mut next) = (vec![], first);
    while next != END {
        // Si pasa dos veces por el mismo, no acabaría nunca.
        if out.len() >= all.len() {
            return None;
        }
        let at = next as usize;
        out.extend(all.get(at * long..(at + 1) * long)?);
        next = *table.get(at)?;
    }
    Some(out)
}

fn numbers(all: &[u8]) -> impl Iterator<Item = u32> {
    all.as_chunks().0.iter().map(|n| u32::from_le_bytes(*n))
}

fn number(all: &[u8], at: usize) -> Option<u32> {
    all.get(at..)?.first_chunk().map(|n| u32::from_le_bytes(*n))
}

fn text(all: &[u8]) -> Option<String> {
    let units: Vec<_> = all.as_chunks().0.iter().map(|u| u16::from_le_bytes(*u)).collect();
    String::from_utf16(&units).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::tests::Dice;

    /// Las de un Windows de verdad: seis archivos, cuatro después de quitar tres, y tres carpetas ancladas además de
    /// las que trae.
    const FILES: &[u8] = include_bytes!("../muestras/recientes.automaticDestinations-ms");
    const GONE: &[u8] = include_bytes!("../muestras/quitados.automaticDestinations-ms");
    const FOLDERS: &[u8] = include_bytes!("../muestras/carpetas.automaticDestinations-ms");
    const FREE: u32 = u32::MAX;

    fn bytes(all: &[u32]) -> Vec<u8> {
        all.iter().flat_map(|n| n.to_le_bytes()).collect()
    }

    /// Una lista con esos.
    fn list(all: &[Jump]) -> Vec<u8> {
        let pins = all.iter().filter(|j| j.pin.is_some()).count();
        let mut out = bytes(&[6, all.len() as u32, pins as u32, 0, 0, 0, 0, 0]);
        for j in all {
            let mut own = [7; 130];
            own[100..108].copy_from_slice(&j.when.to_le_bytes());
            own[108..112].copy_from_slice(&j.pin.map_or(-1, |n| n as i32).to_le_bytes());
            own[120] = 6 | u8::from(j.gone);
            let path: Vec<u8> = j.path.encode_utf16().flat_map(u16::to_le_bytes).collect();
            own[128..].copy_from_slice(&(path.len() as u16 / 2).to_le_bytes());
            out.extend([&own[..], &path, &[0; 4]].concat());
        }
        out
    }

    /// Reparte uno en trozos de `long` por los sitios que quedan, y dice dónde empieza.
    fn spread(own: &[u8], long: usize, free: &mut Vec<usize>, to: &mut [u8], table: &mut [u32]) -> u32 {
        let at: Vec<usize> = own.chunks(long).map(|_| free.pop().unwrap()).collect();
        for (i, part) in own.chunks(long).enumerate() {
            to[at[i] * long..][..part.len()].copy_from_slice(part);
            table[at[i]] = at.get(i + 1).map_or(END, |n| *n as u32);
        }
        at.first().map_or(END, |n| *n as u32)
    }

    /// Un archivo con esos dentro. Los trozos de cada uno van en cualquier orden.
    fn pack(files: &[(&str, Vec<u8>)], dice: &mut Dice) -> Vec<u8> {
        let mut mix = |many: usize| -> Vec<usize> {
            let mut left: Vec<_> = (0..many).collect();
            (0..many).map(|_| left.swap_remove(dice.below(left.len()))).collect()
        };
        let sum = |is_small: bool, long: usize| -> usize {
            files.iter().filter(|f| (f.1.len() < 4096) == is_small).map(|f| f.1.len().div_ceil(long)).sum()
        };
        // Los pequeños van todos juntos en uno.
        let little = sum(true, 64);
        let (mut small, mut after) = (vec![0; little * 64], vec![FREE; little.next_multiple_of(128)]);
        let own = sum(false, 512) + little.div_ceil(8) + after.len() / 128 + (files.len() + 1).div_ceil(4);
        // La tabla que dice cuál va detrás de cada uno también ocupa los suyos.
        let tables = (1..).find(|n| n * 128 >= own + n).unwrap();
        let (mut parts, mut table) = (vec![0; (own + tables) * 512], vec![FREE; tables * 128]);
        let (mut free, mut spots) = (mix(little), mix(own + tables));
        let mut entries = vec![vec![]];
        let entry = |name: &str, kind: u8, first: u32, long: usize| {
            let mut own: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let named = own.len() as u8 + 2;
            own.resize(64, 0);
            own.extend([named, 0, kind, 1]);
            own.resize(116, 0);
            [own, bytes(&[first, long as u32, 0])].concat()
        };
        for (name, own) in files {
            let first = if own.len() < 4096 {
                spread(own, 64, &mut free, &mut small, &mut after)
            } else {
                spread(own, 512, &mut spots, &mut parts, &mut table)
            };
            entries.push(entry(name, FILE, first, own.len()));
        }
        let mut put = |own: &[u8]| spread(own, 512, &mut spots, &mut parts, &mut table);
        entries[0] = entry("Root Entry", ROOT, put(&small), small.len());
        let (mini, folder) = (put(&bytes(&after)), put(&entries.concat()));
        spots.iter().for_each(|at| table[*at] = 0xFFFF_FFFD);
        spots.iter().zip(table.chunks(128)).for_each(|(at, own)| parts[at * 512..][..512].copy_from_slice(&bytes(own)));
        let mut out = [&HEAD[..], &[0; 22], &PARTS, &[0; 10]].concat();
        out.extend(bytes(&[tables as u32, folder, 0, 4096, mini, after.len() as u32 / 128, END, 0]));
        out.extend(spots.iter().flat_map(|at| (*at as u32).to_le_bytes()));
        out.resize(512, 0xFF);
        [out, parts].concat()
    }

    fn jump(path: &str, when: u64, pin: Option<u32>) -> Jump {
        Jump { path: path.into(), when, pin, gone: false }
    }

    #[test]
    fn las_de_windows() {
        let files = [
            r"\\localhost\c$\rec\uno.txt",
            r"C:\rec\foto.png",
            r"C:\rec\foto.jpg",
            r"C:\rec\ñandú 日本\tres é.txt",
            r"C:\rec\carpeta\uno.txt",
            r"C:\rec\uno.txt",
        ];
        let all = read(FILES).unwrap();
        assert_eq!(all[5], jump(files[5], 134_430_661_807_335_032, None));
        assert_eq!((latest(all.clone(), 20), pinned(all)), (files.map(String::from).to_vec(), vec![]));
        // El que además es favorito lo sigue siendo.
        let all = read(GONE).unwrap();
        let own = |name| format!(r"C:\Users\runneradmin\AppData\Local\Temp\sonda olvidar3\{name}.txt");
        let gone: Vec<_> = all.iter().map(|j| (j.path.clone(), j.gone)).collect();
        assert_eq!(gone, [("d", true), ("c", true), ("b", true), ("a", false)].map(|(name, gone)| (own(name), gone)));
        assert_eq!((latest(all.clone(), 20), pinned(all)), (vec![own("a")], vec![own("d")]));
        let known = [
            "754AC886-DF64-4CBA-86B5-F7FBF4FBCEF5",
            "374DE290-123F-4565-9164-39C4925E467B",
            "FDD39AD0-238F-46AF-ADB4-6C85480369C7",
            "33E28130-4E1E-4676-835A-98395C3BC3BB",
            "4BD8D571-6D19-48D3-BE97-422220080E43",
            "18989B1D-99B5-455B-841C-AB7C74E4DDFC",
        ];
        let own = [r"C:\rec\ñandú 日本", r"C:\rec\carpeta", r"C:\rec\otra"].map(String::from);
        let all = read(FOLDERS).unwrap();
        assert_eq!(all[0], jump(&own[2], 0, Some(8)));
        assert_eq!(pinned(all), [&known.map(|id| format!("knownfolder:{{{id}}}"))[..], &own].concat());
    }

    /// Con pocos la lista va entre los pequeños, y con muchos aparte.
    #[test]
    fn cortas_y_largas() {
        let dice = &mut Dice::new(3);
        for many in [0, 1, 2, 5, 20, 21, 22, 23, 24, 25, 60, 400] {
            let own = |i: u32| jump(&format!(r"C:\ñ\{}{i}", "日".repeat(i as usize % 9)), u64::from(i) << 40, None);
            let mut all: Vec<_> = (0..many).map(own).collect();
            all.iter_mut().step_by(7).enumerate().for_each(|(i, j)| j.pin = Some(i as u32));
            all.iter_mut().step_by(3).for_each(|j| j.gone = true);
            let other = |long| vec![1; long];
            let files =
                [("1", other(90)), ("DestList", list(&all)), ("DestListPropertyStore", other(4)), ("a", other(5000))];
            assert_eq!(read(&pack(&files, dice)), Some(all), "{many}");
        }
        // Las que llenan justo sus trozos, y las de justo antes y después de ir aparte.
        for long in [192, 4032, 4094, 4096, 4098, 4608] {
            let all = [jump(&"a".repeat((long - 166) / 2), 1, None)];
            let own = list(&all);
            assert_eq!(own.len(), long);
            assert_eq!(read(&pack(&[("DestList", own)], dice)), Some(all.to_vec()), "{long}");
        }
    }

    #[test]
    fn si_no_cuadra_no_vale() {
        let dice = &mut Dice::new(4);
        let all = [jump(r"C:\a", 1, None), jump(r"C:\b", 2, Some(0))];
        let mut of = |list: Vec<u8>| read(&pack(&[("DestList", list)], dice));
        let good = list(&all);
        assert_eq!(of(good.clone()), Some(all.to_vec()));
        let with = |at: usize, n: u8| {
            let mut own = good.clone();
            own[at] = n;
            own
        };
        // Dicen que hay más o menos de los que hay, o que se han anclado otros.
        for (at, n) in [(4, 1), (4, 3), (4, 0), (7, 0xFF), (8, 0), (8, 2), (160, 5), (160, 3)] {
            assert_eq!(of(with(at, n)), None, "{at} {n}");
        }
        assert_eq!(of([&good[..], &[0]].concat()), None);
        (0..good.len()).for_each(|long| assert_eq!(of(good[..long].to_vec()), None, "{long}"));
        // Si lo que no se entiende es solo una ruta, se deja esa.
        assert_eq!(of(with(163, 0xD8)), Some(all[1..].to_vec()));
    }

    #[test]
    fn si_no_es_uno_de_esos() {
        let dice = &mut Dice::new(5);
        let all = [jump(r"C:\a", 1, None)];
        let good = pack(&[("DestList", list(&all))], dice);
        assert_eq!(read(&good), Some(all.to_vec()));
        for (at, n) in [(0, 0), (7, 0), (30, 12), (32, 9), (72, 1)] {
            let mut own = good.clone();
            own[at] = n;
            assert_eq!(read(&own), None, "{at}");
        }
        (0..good.len()).for_each(|long| assert_eq!(read(&good[..long]), None, "{long}"));
        assert_eq!(read(&pack(&[("Otra", list(&all))], dice)), None);
        assert_eq!(read(&pack(&[], dice)), None);
        // Uno que se sigue a sí mismo no se acaba nunca.
        for n in 0..(good.len() / 512 - 1) as u32 {
            let own = good.as_chunks().0.iter().map(|b| u32::from_le_bytes(*b)).enumerate();
            let own: Vec<_> = own.map(|(i, b)| if i >= 128 && b == END { n } else { b }).collect();
            assert_eq!(read(&bytes(&own)), None, "{n}");
        }
    }

    #[test]
    fn con_cualquier_cosa_no_se_cae() {
        let dice = &mut Dice::new(6);
        for i in 0..4000 {
            let mut own = [FILES, FOLDERS][i % 2].to_vec();
            for _ in 0..1 + dice.below(6) {
                // Casi siempre en la cabecera o en la tabla, que es lo que más daño hace.
                let to = if dice.below(4) > 0 { 1024 } else { own.len() };
                own[dice.below(to)] = [0, 1, 0xFF, dice.below(256) as u8][dice.below(4)];
            }
            _ = read(&own);
        }
    }

    #[test]
    fn en_que_orden() {
        let all = [
            jump("a", 5, Some(2)),
            jump("b", 9, None),
            jump("c", 0, Some(0)),
            jump("d", 9, Some(10)),
            jump("e", 7, None),
            jump("f", 9, None),
            jump("g", 0, None),
            Jump { gone: true, ..jump("h", 8, None) },
            Jump { gone: true, ..jump("i", 10, Some(11)) },
        ];
        // Los anclados van aparte, y uno que nunca se ha usado, o que se ha quitado, no es reciente ni cuenta.
        assert_eq!(latest(all.to_vec(), 9), ["b", "f", "e"]);
        assert_eq!(latest(all.to_vec(), 3), ["b", "f"]);
        assert_eq!(pinned(all.to_vec()), ["c", "a", "d", "i"]);
    }
}
