//! Lo que hay en una carpeta: qué se enseña de ello, en qué orden y en qué grupos.
//!
//! La lee otro hilo, que la entrega ya ordenada por nombre: así, lo que está antes en la lista va antes por
//! nombre, y volver a ordenarla por otra cosa no necesita comparar letras.

use crate::dates::Date;
use crate::route;
use crate::search::fold;
use crate::template::Time;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Lo que apunta Windows de cada archivo.
pub const HIDDEN: u32 = 0x2;
pub const SYSTEM: u32 = 0x4;
/// Está solo en la nube.
pub const AWAY: u32 = 0x40_0000;
/// Se ha pedido tenerlo siempre en el equipo.
pub const KEPT: u32 = 0x8_0000;

/// Un archivo o una carpeta, tal como lo da Windows.
#[derive(Clone, Copy, Debug, Default)]
pub struct Raw<'a> {
    pub name: &'a str,
    /// Cómo lo llama Windows, si es una de sus carpetas: «Usuarios» en vez de «Users».
    pub given: Option<&'a str>,
    /// Su nombre no se le puede dar a Windows tal cual: se ve, pero no se toca.
    pub odd: bool,
    pub folder: bool,
    pub bits: u32,
    pub size: u64,
    /// Contado como lo hace Windows. Cero si no se sabe.
    pub changed: i64,
    pub made: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct Item {
    /// Dónde empieza su nombre.
    name: u32,
    long: u16,
    /// Cuál de los tipos de [`Listing`]. El primero, las carpetas.
    kind: u32,
    pub odd: bool,
    pub bits: u32,
    pub size: u64,
    pub changed: i64,
    pub made: i64,
}

/// Un tipo de archivo de los que hay.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kind {
    /// Vacía en las carpetas, y en los archivos que no tienen.
    pub ext: String,
    /// Lo que se lee: «Documento de texto».
    pub name: String,
    /// Windows lo conoce, y su extensión se puede esconder.
    pub known: bool,
    /// Qué puesto tiene su nombre entre los demás.
    rank: u32,
}

/// Lo que hay en una carpeta, por orden de nombre.
#[derive(Debug, Default)]
pub struct Listing {
    names: String,
    items: Vec<Item>,
    kinds: Vec<Kind>,
    /// Las que Windows llama de otra manera.
    given: HashMap<u32, String>,
}

/// Una carpeta a medio leer.
pub struct Draft {
    list: Listing,
    exts: HashMap<String, u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum By {
    #[default]
    Name,
    Changed,
    Kind,
    Size,
    Made,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    pub by: By,
    /// De la A a la Z, y de menos a más.
    pub up: bool,
    pub group: Option<By>,
}

impl Default for Order {
    fn default() -> Self {
        Self { by: By::Name, up: true, group: None }
    }
}

/// Lo que se enseña, como en las opciones de carpeta de Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Show {
    pub hidden: bool,
    /// También los que Windows esconde para que no se toquen.
    pub guarded: bool,
    pub exts: bool,
}

/// Qué día es, y cómo se pasa a la hora de aquí la de un archivo.
#[derive(Clone, Copy)]
pub struct Clock<'a> {
    pub today: Date,
    /// El primer día de la semana. Domingo es 0.
    pub monday: u32,
    pub local: &'a dyn Fn(i64) -> Time,
}

/// Un grupo: desde cuál va.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub title: String,
    pub from: usize,
}

/// Lo que se enseña de una carpeta, en orden.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    /// Cuáles, por su puesto en [`Listing`].
    pub all: Vec<u32>,
    /// Ninguno si no van en grupos.
    pub groups: Vec<Group>,
}

/// Extensiones que Windows no enseña nunca. Casi todas son accesos directos.
const NEVER: [&str; 10] = [
    "lnk",
    "url",
    "website",
    "pif",
    "scf",
    "library-ms",
    "appref-ms",
    "search-ms",
    "searchconnector-ms",
    "accountpicture-ms",
];

/// Las de los archivos que hacen algo al abrirlos.
const RUNS: [&str; 22] = [
    "exe",
    "com",
    "scr",
    "pif",
    "bat",
    "cmd",
    "ps1",
    "msi",
    "msp",
    "js",
    "jse",
    "vbs",
    "vbe",
    "wsf",
    "wsh",
    "hta",
    "cpl",
    "msc",
    "reg",
    "jar",
    "chm",
    "application",
];

/// «factura.pdf.exe»: sin su extensión parece un PDF, y al abrirlo es un programa.
fn is_disguised(name: &str, ext: &str) -> bool {
    let front = name[..route::stem(name)].trim_end().rsplit_once('.');
    let is_ext = |e: &str| e.len() <= 5 && e.starts_with(|c: char| c.is_ascii_alphabetic());
    RUNS.contains(&ext) && front.is_some_and(|(_, e)| is_ext(e) && e.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// No se ve y hace que lo que viene detrás se escriba al revés: con uno, «facturafdp.exe» se lee
/// «facturaexe.pdf».
pub(crate) fn turns(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// De dónde saca Windows el otro nombre de una carpeta, según su `desktop.ini`: «Escritorio» para `Desktop`.
/// Ese archivo lo puede escribir cualquiera, y solo vale lo que salga de los de Windows, que está en `windows`.
pub fn other_name(ini: &str, windows: &str) -> Option<String> {
    let mut lines = ini.lines().map(str::trim);
    lines.find(|l| l.eq_ignore_ascii_case("[.ShellClassInfo]"))?;
    let value = lines.take_while(|l| !l.starts_with('[')).find_map(|l| {
        let (key, value) = l.split_once('=')?;
        key.trim().eq_ignore_ascii_case("LocalizedResourceName").then(|| value.trim())
    })?;
    let (path, number) = value.strip_prefix('@')?.split_once(",-")?;
    let path = ["%SystemRoot%", "%windir%", windows].iter().find_map(|root| after(path, root))?;
    let file = after(path, r"\system32\")?;
    let is_one = !file.is_empty() && !file.contains(['\\', '/', ':']);
    let is_number = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
    (is_one && is_number).then(|| format!(r"@{windows}\system32\{file},-{number}"))
}

/// Lo que hay detrás de un principio, sin mirar las mayúsculas.
fn after<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let (own, rest) = text.split_at_checked(start.len())?;
    own.eq_ignore_ascii_case(start).then_some(rest)
}

impl Draft {
    /// `folder`, cómo se llama el tipo de las carpetas.
    pub fn new(folder: &str) -> Self {
        let kinds = vec![Kind { name: folder.into(), ..Kind::default() }];
        Self { list: Listing { kinds, ..Listing::default() }, exts: HashMap::new() }
    }

    pub fn add(&mut self, r: Raw) {
        let l = &mut self.list;
        let kind = if r.folder {
            0
        } else {
            *self.exts.entry(route::ext(r.name)).or_insert_with_key(|ext| {
                l.kinds.push(Kind { ext: ext.clone(), ..Kind::default() });
                l.kinds.len() as u32 - 1
            })
        };
        let title = r.given.unwrap_or(r.name);
        if r.given.is_some() || title.contains(turns) {
            l.given.insert(l.items.len() as u32, title.replace(turns, ""));
        }
        let (name, long) = (l.names.len() as u32, r.name.len() as u16);
        l.names.push_str(r.name);
        let Raw { odd, bits, size, changed, made, .. } = r;
        l.items.push(Item { name, long, kind, odd, bits, size, changed, made });
    }

    /// Las extensiones que hay. De cada una hay que decir cómo se llama su tipo y si Windows la conoce.
    pub fn exts(&self) -> impl Iterator<Item = &str> {
        self.list.kinds[1..].iter().map(|k| k.ext.as_str())
    }

    /// En el orden en que se ha ido poniendo, para [`Listing::parted`].
    pub fn as_is(self, named: impl Fn(&str) -> (String, bool)) -> Listing {
        let mut l = self.list;
        l.kinds[1..].iter_mut().for_each(|k| (k.name, k.known) = named(&k.ext));
        l
    }

    /// `key` pone detrás de lo que haya los bytes por los que se ordena un nombre.
    pub fn finish(self, named: impl Fn(&str) -> (String, bool), key: impl Fn(&str, &mut Vec<u8>)) -> Listing {
        let mut l = self.as_is(named);
        let kinds = sorted(l.kinds.len(), |i| &l.kinds[i].name, &key);
        for (n, i) in kinds.iter().enumerate() {
            // Dos extensiones pueden ser del mismo tipo.
            let last = n.checked_sub(1).map(|n| &l.kinds[kinds[n] as usize]);
            let rank = last.map_or(0, |last| last.rank + u32::from(last.name != l.kinds[*i as usize].name));
            l.kinds[*i as usize].rank = rank;
        }
        let order = sorted(l.items.len(), |i| l.title(i as u32), &key);
        l.items = order.iter().map(|i| l.items[*i as usize]).collect();
        let mut given = std::mem::take(&mut l.given);
        if !given.is_empty() {
            l.given = (0..).zip(&order).filter_map(|(n, i)| Some((n, given.remove(i)?))).collect();
        }
        l
    }
}

/// En qué orden van tantos nombres.
fn sorted<'a>(n: usize, name: impl Fn(usize) -> &'a str, key: impl Fn(&str, &mut Vec<u8>)) -> Vec<u32> {
    // Las claves, todas seguidas: comparar bytes es mucho más rápido que comparar letras.
    let (mut keys, mut ends) = (vec![], vec![0]);
    for i in 0..n {
        key(name(i), &mut keys);
        ends.push(keys.len());
    }
    let key = |i: u32| &keys[ends[i as usize]..ends[i as usize + 1]];
    let mut order: Vec<u32> = (0..n as u32).collect();
    order.sort_unstable_by(|a, b| {
        let same = || name(*a as usize).cmp(name(*b as usize)).then(a.cmp(b));
        key(*a).cmp(key(*b)).then_with(same)
    });
    order
}

impl Listing {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn at(&self, i: u32) -> &Item {
        &self.items[i as usize]
    }

    /// El de verdad.
    pub fn name(&self, i: u32) -> &str {
        let item = self.at(i);
        &self.names[item.name as usize..][..item.long as usize]
    }

    /// Entero, y como lo llama Windows.
    fn title(&self, i: u32) -> &str {
        self.given.get(&i).map_or_else(|| self.name(i), String::as_str)
    }

    /// No se le ve la extensión.
    pub fn hides(&self, i: u32, show: Show) -> bool {
        let kind = self.kind(i);
        (NEVER.contains(&kind.ext.as_str()) || kind.known && !show.exts) && !is_disguised(self.title(i), &kind.ext)
    }

    /// El que se lee.
    pub fn label(&self, i: u32, show: Show) -> &str {
        let title = self.title(i);
        if self.hides(i, show) { &title[..route::stem(title)] } else { title }
    }

    pub fn kind(&self, i: u32) -> &Kind {
        &self.kinds[self.at(i).kind as usize]
    }

    pub fn is_folder(&self, i: u32) -> bool {
        self.at(i).kind == 0
    }

    /// Se ve más apagado.
    pub fn is_hidden(&self, i: u32) -> bool {
        self.at(i).bits & HIDDEN != 0
    }

    pub fn find(&self, name: &str) -> Option<u32> {
        let all = || 0..self.items.len() as u32;
        all().find(|i| self.name(*i) == name).or_else(|| all().find(|i| route::is_same(self.name(*i), name)))
    }

    /// Lo que se enseña. Con `filter`, solo lo que lo lleve en el nombre.
    pub fn shown(&self, order: Order, show: Show, filter: &str, clock: &Clock, spanish: bool) -> Shown {
        let wanted = Wanted::new(filter);
        let sees = |i: &u32| {
            let bits = self.at(*i).bits;
            let hidden = bits & HIDDEN != 0 && !(show.hidden && (bits & SYSTEM == 0 || show.guarded));
            !hidden && (wanted.fits(self.name(*i)) || self.given.get(i).is_some_and(|g| wanted.fits(g)))
        };
        let value = |i: u32| {
            let item = self.at(i);
            let value = match order.by {
                By::Name => i.into(),
                // Windows no cuenta nada de antes de 1601: nunca son negativos.
                By::Changed => item.changed.cast_unsigned(),
                By::Made => item.made.cast_unsigned(),
                By::Kind => self.kinds[item.kind as usize].rank.into(),
                By::Size if item.kind == 0 => 0,
                By::Size => item.size,
            };
            if order.up { value } else { !value }
        };
        // De los grupos de fechas, primero los de ahora.
        let back = order.group == Some(order.by) && order.up == matches!(order.by, By::Changed | By::Made);
        let group = |i: u32| {
            let group = order.group.map_or(0, |by| self.group(i, by, clock));
            if back { !group } else { group }
        };
        let mut all: Vec<(u32, bool, u64, u32)> =
            (0..self.items.len() as u32).filter(sees).map(|i| (group(i), !self.is_folder(i), value(i), i)).collect();
        all.sort_unstable();
        let mut groups = vec![];
        if let Some(by) = order.group {
            let starts = (0..all.len()).filter(|n| *n == 0 || all[*n].0 != all[n - 1].0);
            groups.extend(starts.map(|from| Group { title: self.group_title(all[from].3, by, clock, spanish), from }));
        }
        Shown { all: all.into_iter().map(|a| a.3).collect(), groups }
    }

    /// Lo mismo de lo que ya viene en su orden y en sus grupos, como el inicio.
    pub fn parted(&self, parts: &[Group], filter: &str) -> Shown {
        let (wanted, mut shown) = (Wanted::new(filter), Shown::default());
        for (n, part) in parts.iter().enumerate() {
            let (from, end) = (shown.all.len(), parts.get(n + 1).map_or(self.len(), |next| next.from));
            shown.all.extend((part.from as u32..end as u32).filter(|i| wanted.fits(self.title(*i))));
            if shown.all.len() > from {
                shown.groups.push(Group { from, ..part.clone() });
            }
        }
        shown
    }

    /// En qué grupo va: qué puesto tiene entre los demás.
    fn group(&self, i: u32, by: By, clock: &Clock) -> u32 {
        let item = self.at(i);
        let date = |at: i64| {
            let day = (at != 0)
                .then(|| (clock.local)(at))
                .and_then(|t| Date::new(t.year.into(), t.month.into(), t.day.into()));
            day.map_or(9, |day| age(day, clock))
        };
        match by {
            By::Name => match fold(self.title(i)).chars().next() {
                Some('0'..='9') => 0,
                Some('a'..='h') => 1,
                Some('i'..='p') => 2,
                Some('q'..='z') => 3,
                _ => 4,
            },
            By::Changed => date(item.changed),
            By::Made => date(item.made),
            By::Kind => self.kinds[item.kind as usize].rank,
            By::Size if item.kind == 0 => 0,
            By::Size => 1 + SIZES.iter().filter(|most| item.size > **most).count() as u32,
        }
    }

    fn group_title(&self, i: u32, by: By, clock: &Clock, spanish: bool) -> String {
        let (es, en) = match (by, self.group(i, by, clock)) {
            (By::Kind, _) => return self.kind(i).name.clone(),
            (By::Name, g) => NAME_GROUPS[g as usize],
            (By::Size, g) => SIZE_GROUPS[g as usize],
            (By::Changed | By::Made, g) => DATE_GROUPS[g as usize],
        };
        if spanish { es } else { en }.into()
    }
}

/// Lo que ocupa como mucho lo de cada grupo.
const SIZES: [u64; 6] = [0, 16 << 10, 1 << 20, 128 << 20, 1 << 30, 4 << 30];

type Both = (&'static str, &'static str);

const NAME_GROUPS: [Both; 5] =
    [("0 - 9", "0 - 9"), ("A - H", "A - H"), ("I - P", "I - P"), ("Q - Z", "Q - Z"), ("Otros", "Other")];
const SIZE_GROUPS: [Both; 8] = [
    ("Sin tamaño", "No size"),
    ("Vacío", "Empty"),
    ("Muy pequeño (hasta 16 KB)", "Tiny (up to 16 KB)"),
    ("Pequeño (hasta 1 MB)", "Small (up to 1 MB)"),
    ("Mediano (hasta 128 MB)", "Medium (up to 128 MB)"),
    ("Grande (hasta 1 GB)", "Large (up to 1 GB)"),
    ("Enorme (hasta 4 GB)", "Huge (up to 4 GB)"),
    ("Gigantesco (más de 4 GB)", "Gigantic (over 4 GB)"),
];
const DATE_GROUPS: [Both; 10] = [
    ("Más adelante", "Later"),
    ("Hoy", "Today"),
    ("Ayer", "Yesterday"),
    ("A principios de esta semana", "Earlier this week"),
    ("La semana pasada", "Last week"),
    ("A principios de este mes", "Earlier this month"),
    ("El mes pasado", "Last month"),
    ("A principios de este año", "Earlier this year"),
    ("Hace mucho tiempo", "A long time ago"),
    ("Sin fecha", "No date"),
];

/// Cuál de [`DATE_GROUPS`] es el de un día.
fn age(day: Date, clock: &Clock) -> u32 {
    let (today, now) = (clock.today, clock.today.number());
    let week = now - i64::from((today.weekday() + 7 - clock.monday) % 7);
    let month = |d: Date| d.year * 12 + d.month as i32;
    let ways = [
        day.number() > now,
        day.number() == now,
        day.number() == now - 1,
        day.number() >= week,
        day.number() >= week - 7,
        month(day) == month(today),
        month(day) == month(today) - 1,
        day.year == today.year,
    ];
    ways.iter().position(|w| *w).unwrap_or(ways.len()) as u32
}

/// Lo que se busca en los nombres: palabras sueltas, y `*` y `?` como en Windows.
pub struct Wanted(Vec<String>);

impl Wanted {
    pub fn new(text: &str) -> Self {
        Self(fold(text).split_whitespace().map(String::from).collect())
    }

    pub fn fits(&self, name: &str) -> bool {
        let name = if self.0.is_empty() { String::new() } else { fold(name) };
        self.0.iter().all(|w| if w.contains(['*', '?']) { like(w, &name) } else { name.contains(w) })
    }
}

/// El nombre entero es así: `*` son las letras que sean, y `?`, una cualquiera.
fn like(want: &str, name: &str) -> bool {
    let (want, name): (Vec<char>, Vec<char>) = (want.chars().collect(), name.chars().collect());
    // Por dónde se sigue si no sale: con el último `*` llevándose una letra más.
    let (mut w, mut n, mut again) = (0, 0, None);
    while n < name.len() {
        match want.get(w) {
            Some('*') => {
                again = Some((w, n));
                w += 1;
            }
            Some(c) if *c == '?' || *c == name[n] => (w, n) = (w + 1, n + 1),
            _ => {
                let Some((star, from)) = again else { return false };
                again = Some((star, from + 1));
                (w, n) = (star + 1, from + 1);
            }
        }
    }
    want[w..].iter().all(|c| *c == '*')
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::text::tests::Dice;

    /// Un orden parecido al de Windows: las letras sin mirar las mayúsculas, y las cifras por su valor.
    pub fn key(name: &str, out: &mut Vec<u8>) {
        let (mut rest, name) = (0u64, name.to_lowercase());
        let mut figures = false;
        for c in name.chars() {
            if let Some(d) = c.to_digit(10) {
                (rest, figures) = (rest * 10 + u64::from(d), true);
                continue;
            }
            if std::mem::take(&mut figures) {
                out.push(1);
                out.extend(std::mem::take(&mut rest).to_be_bytes());
            }
            out.push(2);
            out.extend(c.to_string().as_bytes());
        }
        if figures {
            out.push(1);
            out.extend(rest.to_be_bytes());
        }
    }

    pub fn named(ext: &str) -> (String, bool) {
        match ext {
            "txt" => ("Documento de texto".into(), true),
            "jpg" => ("Archivo JPG".into(), true),
            "lnk" => ("Acceso directo".into(), true),
            "" => ("Archivo".into(), false),
            e => (format!("Archivo {}", e.to_uppercase()), false),
        }
    }

    pub fn listing(all: &[Raw]) -> Listing {
        let mut d = Draft::new("Carpeta de archivos");
        all.iter().for_each(|r| d.add(*r));
        d.finish(named, key)
    }

    pub fn file(name: &str) -> Raw<'_> {
        Raw { name, ..Raw::default() }
    }

    pub fn folder(name: &str) -> Raw<'_> {
        Raw { name, folder: true, ..Raw::default() }
    }

    pub const ALL: Show = Show { hidden: true, guarded: true, exts: true };
    pub const UP: Order = Order { by: By::Name, up: true, group: None };

    const DAY: i64 = 864_000_000_000;

    /// En las pruebas la hora de aquí es la que cuenta Windows, y los días se cuentan desde el primero.
    fn local(at: i64) -> Time {
        let d = Date::from_number(at / DAY).unwrap();
        let hour = (at % DAY / (DAY / 24)) as u16;
        Time { year: d.year as u16, month: d.month as u16, day: d.day as u16, hour, ..Time::default() }
    }

    fn on(year: i32, month: u32, day: u32) -> i64 {
        Date::new(year, month, day).unwrap().number() * DAY + DAY / 2
    }

    /// Es lunes.
    pub fn clock() -> Clock<'static> {
        Clock { today: Date::new(2026, 12, 28).unwrap(), monday: 1, local: &local }
    }

    fn names<'a>(l: &'a Listing, s: &Shown) -> Vec<&'a str> {
        s.all.iter().map(|i| l.name(*i)).collect()
    }

    fn shown(l: &Listing, order: Order) -> Vec<&str> {
        names(l, &l.shown(order, ALL, "", &clock(), true))
    }

    /// Los grupos, con los que lleva cada uno.
    fn grouped(l: &Listing, order: Order) -> Vec<(String, Vec<&str>)> {
        let s = l.shown(order, ALL, "", &clock(), true);
        let (all, ends) = (names(l, &s), s.groups.iter().skip(1).map(|g| g.from).chain([s.all.len()]));
        s.groups.iter().zip(ends).map(|(g, end)| (g.title.clone(), all[g.from..end].to_vec())).collect()
    }

    #[test]
    fn por_nombre_y_las_carpetas_delante() {
        let l = listing(&[file("b.txt"), file("A10.txt"), folder("zeta"), file("a2.txt"), folder("Alfa"), file("ñu")]);
        assert_eq!((l.len(), l.is_empty(), Listing::default().is_empty()), (6, false, true));
        assert_eq!(shown(&l, UP), ["Alfa", "zeta", "a2.txt", "A10.txt", "b.txt", "ñu"]);
        assert_eq!(shown(&l, Order { up: false, ..UP }), ["zeta", "Alfa", "ñu", "b.txt", "A10.txt", "a2.txt"]);
        assert_eq!(l.find("a2.txt").map(|i| (l.name(i), l.is_folder(i))), Some(("a2.txt", false)));
        assert_eq!(l.find("ALFA").map(|i| (l.name(i), l.is_folder(i))), Some(("Alfa", true)));
        assert_eq!(l.find("no"), None);
        let l = listing(&[Raw { odd: true, bits: KEPT, size: 3, changed: 4, made: 5, ..file("raro.") }]);
        let i = l.at(0);
        assert_eq!((i.odd, i.bits, i.size, i.changed, i.made), (true, KEPT, 3, 4, 5));
        // Dos que solo se distinguen por las mayúsculas, que Windows también puede tener.
        let l = listing(&[file("x"), file("X")]);
        assert_eq!((l.find("x").map(|i| l.name(i)), l.find("X").map(|i| l.name(i))), (Some("x"), Some("X")));
    }

    #[test]
    fn por_lo_demas_y_a_igualdad_por_nombre() {
        let at = |name, size, changed, made| Raw { name, size, changed, made, ..Raw::default() };
        let l = listing(&[
            at("c.txt", 5, 30, 1),
            at("a.jpg", 5, 10, 3),
            at("b.txt", 1, 20, 2),
            at("d", 9, 10, 1),
            folder("z"),
            Raw { changed: 99, ..folder("y") },
        ]);
        let by = |by, up| shown(&l, Order { by, up, group: None });
        assert_eq!(by(By::Size, true), ["y", "z", "b.txt", "a.jpg", "c.txt", "d"]);
        assert_eq!(by(By::Size, false), ["y", "z", "d", "a.jpg", "c.txt", "b.txt"]);
        assert_eq!(by(By::Changed, true), ["z", "y", "a.jpg", "d", "b.txt", "c.txt"]);
        assert_eq!(by(By::Changed, false), ["y", "z", "c.txt", "b.txt", "a.jpg", "d"]);
        assert_eq!(by(By::Made, true), ["y", "z", "c.txt", "d", "b.txt", "a.jpg"]);
        // «Archivo», «Archivo JPG», «Documento de texto».
        assert_eq!(by(By::Kind, true), ["y", "z", "d", "a.jpg", "b.txt", "c.txt"]);
        assert_eq!(by(By::Kind, false), ["y", "z", "b.txt", "c.txt", "a.jpg", "d"]);
    }

    #[test]
    fn lo_escondido_y_las_extensiones() {
        let bits = |name, bits| Raw { bits, ..file(name) };
        let l = listing(&[
            bits("a.txt", 0),
            bits("b.txt", HIDDEN),
            bits("c.sys", HIDDEN | SYSTEM),
            bits("d.txt", SYSTEM),
            bits("e.rara", 0),
            bits("f.LNK", 0),
            Raw { given: Some("Usuarios"), ..folder("Users") },
        ]);
        let with = |hidden, guarded| names(&l, &l.shown(UP, Show { hidden, guarded, exts: true }, "", &clock(), true));
        assert_eq!(with(false, false), ["Users", "a.txt", "d.txt", "e.rara", "f.LNK"]);
        assert_eq!(with(true, false), ["Users", "a.txt", "b.txt", "d.txt", "e.rara", "f.LNK"]);
        assert_eq!(with(true, true).len(), 7);
        assert_eq!(with(false, true), with(false, false));
        let hidden: Vec<bool> = (0..7).map(|i| l.is_hidden(i)).collect();
        assert_eq!(hidden, [false, true, true, false, false, false, false]);
        let labels = |exts| (0..7).map(|i| l.label(i, Show { exts, ..ALL })).collect::<Vec<_>>();
        // La de un acceso directo no se enseña nunca, y la que Windows no conoce, siempre.
        assert_eq!(labels(true), ["a.txt", "b.txt", "c.sys", "d.txt", "e.rara", "f", "Usuarios"]);
        assert_eq!(labels(false), ["a", "b", "c.sys", "d", "e.rara", "f", "Usuarios"]);
        for ext in ["lnk", "url", "website", "pif", "scf", "library-ms", "appref-ms", "search-ms", "accountpicture-ms"]
        {
            let l = listing(&[file(&format!("a.{ext}"))]);
            assert_eq!(l.label(0, Show { exts: true, ..ALL }), "a", "{ext}");
        }
        // Se ordenan por lo que se lee.
        let l = listing(&[folder("Windows"), Raw { given: Some("Archivos de programa"), ..folder("Program Files") }]);
        assert_eq!(shown(&l, UP), ["Program Files", "Windows"]);
    }

    /// «factura.pdf.exe» sin su extensión parece un PDF, y al abrirlo es un programa.
    #[test]
    fn a_un_programa_disfrazado_se_le_ve_la_extension() {
        let known = |all: &[Raw]| {
            let mut d = Draft::new("");
            all.iter().for_each(|r| d.add(*r));
            d.finish(|ext| (ext.into(), true), key)
        };
        let label = |name: &str, exts| known(&[file(name)]).label(0, Show { exts, ..ALL }).to_string();
        let all = [
            "factura.pdf.exe",
            "foto.JPG.scr",
            "a.b.txt.js",
            "x.docx.PIF",
            "v.mp4 .exe",
            "hoja.xls    .com",
            ".pdf.exe",
        ];
        for name in all {
            assert_eq!((label(name, false), label(name, true)), (name.into(), name.into()));
            let l = known(&[file(name)]);
            assert!(!l.hides(0, Show { exts: false, ..ALL }));
        }
        for (name, seen) in [
            ("factura.exe", "factura"),
            ("tessera-0.13.0.exe", "tessera-0.13.0"),
            ("v1.2.exe", "v1.2"),
            ("Actualizar el equipo. Ahora.exe", "Actualizar el equipo. Ahora"),
            ("copia.seguridad.bat", "copia.seguridad"),
            ("a..exe", "a."),
            // Lo que no hace nada al abrirse puede llamarse como quiera.
            ("notas.pdf.txt", "notas.pdf"),
            ("factura.pdf.lnk", "factura.pdf"),
        ] {
            assert_eq!(label(name, false), seen, "{name}");
        }
    }

    /// Hay signos que no se ven y hacen que lo que viene detrás se escriba al revés: con ellos, «facturafdp.exe»
    /// se lee «facturaexe.pdf».
    #[test]
    fn los_nombres_se_leen_en_su_orden() {
        let l = listing(&[file("factura\u{202E}fdp.exe"), file("\u{2067}a\u{2069}.txt"), file("עברית.txt")]);
        let label = |name| l.label(l.find(name).unwrap(), ALL);
        assert_eq!(label("factura\u{202E}fdp.exe"), "facturafdp.exe");
        assert_eq!((label("\u{2067}a\u{2069}.txt"), label("עברית.txt")), ("a.txt", "עברית.txt"));
        // El de verdad sigue siendo el suyo.
        assert!(l.find("facturafdp.exe").is_none());
        let l = listing(&[Raw { given: Some("Mis\u{202E}cosas"), ..folder("x") }]);
        assert_eq!(l.label(0, ALL), "Miscosas");
    }

    #[test]
    fn los_tipos() {
        let l = listing(&[file("a.TXT"), file("b.txt"), file("LEEME"), folder("c.txt"), file(".env")]);
        let kind =
            |name: &str| (l.kind(l.find(name).unwrap()).ext.as_str(), l.kind(l.find(name).unwrap()).name.as_str());
        assert_eq!((kind("a.TXT"), kind("b.txt")), (("txt", "Documento de texto"), ("txt", "Documento de texto")));
        assert_eq!((kind("LEEME"), kind("c.txt")), (("", "Archivo"), ("", "Carpeta de archivos")));
        assert_eq!(kind(".env"), ("env", "Archivo ENV"));
        let mut d = Draft::new("");
        ["a.TXT", "b.txt", "c"].iter().for_each(|n| d.add(file(n)));
        d.add(folder("d.jpg"));
        assert!(d.exts().eq(["txt", ""]));
    }

    #[test]
    fn en_grupos_por_nombre_por_tipo_y_por_tamaño() {
        let at = |name, size| Raw { name, size, ..Raw::default() };
        let l = listing(&[
            folder("Hojas"),
            at("07 cosas", 0),
            at("álbum.txt", 16 << 10),
            at("Hola.txt", (16 << 10) + 1),
            at("ñandú.jpg", 1 << 20),
            at("q.txt", 200 << 20),
            at("Íñigo", 3 << 30),
            at("_x", 5 << 30),
        ]);
        let by = |by, up, group| grouped(&l, Order { by, up, group: Some(group) });
        let own = |all: &[(&str, &[&'static str])]| {
            all.iter().map(|(t, v)| (t.to_string(), v.to_vec())).collect::<Vec<(String, Vec<&str>)>>()
        };
        let name = own(&[
            ("0 - 9", &["07 cosas"]),
            ("A - H", &["Hojas", "álbum.txt", "Hola.txt"]),
            ("I - P", &["Íñigo", "ñandú.jpg"]),
            ("Q - Z", &["q.txt"]),
            ("Otros", &["_x"]),
        ]);
        let got = by(By::Name, true, By::Name);
        assert_eq!(got.iter().map(|g| g.0.as_str()).collect::<Vec<_>>(), ["0 - 9", "A - H", "I - P", "Q - Z", "Otros"]);
        for ((title, all), (same, want)) in got.iter().zip(&name) {
            let sorted = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<std::collections::BTreeSet<_>>();
            assert_eq!((title, sorted(all)), (same, sorted(want)));
        }
        // Si se ordena por lo mismo que se agrupa, los grupos van en ese sentido.
        let back: Vec<String> = by(By::Name, false, By::Name).into_iter().map(|g| g.0).collect();
        assert_eq!(back, ["Otros", "Q - Z", "I - P", "A - H", "0 - 9"]);
        assert_eq!(
            by(By::Name, true, By::Kind),
            own(&[
                ("Archivo", &["07 cosas", "_x", "Íñigo"]),
                ("Archivo JPG", &["ñandú.jpg"]),
                ("Carpeta de archivos", &["Hojas"]),
                ("Documento de texto", &["Hola.txt", "q.txt", "álbum.txt"]),
            ])
        );
        assert_eq!(
            by(By::Name, false, By::Size),
            own(&[
                ("Sin tamaño", &["Hojas"]),
                ("Vacío", &["07 cosas"]),
                ("Muy pequeño (hasta 16 KB)", &["álbum.txt"]),
                ("Pequeño (hasta 1 MB)", &["ñandú.jpg", "Hola.txt"]),
                ("Grande (hasta 1 GB)", &["q.txt"]),
                ("Enorme (hasta 4 GB)", &["Íñigo"]),
                ("Gigantesco (más de 4 GB)", &["_x"]),
            ])
        );
        let small: Vec<String> = by(By::Size, false, By::Size).into_iter().map(|g| g.0).collect();
        assert_eq!((small[0].as_str(), small.len()), ("Gigantesco (más de 4 GB)", 7));
    }

    #[test]
    fn en_grupos_por_fecha() {
        let at = |name, changed| Raw { name, changed, ..Raw::default() };
        // El 28 de diciembre de 2026 es lunes: ayer es ya de la semana pasada.
        let l = listing(&[
            at("hoy", on(2026, 12, 28)),
            at("ayer", on(2026, 12, 27)),
            at("sábado", on(2026, 12, 26)),
            at("lunes", on(2026, 12, 21)),
            at("domingo", on(2026, 12, 20)),
            at("uno", on(2026, 12, 1)),
            at("noviembre", on(2026, 11, 30)),
            at("octubre", on(2026, 10, 31)),
            at("enero", on(2026, 1, 1)),
            at("viejo", on(2025, 12, 31)),
            at("nunca", 0),
            at("mañana", on(2026, 12, 29)),
        ]);
        let of = |all: Vec<(String, Vec<&str>)>| -> Vec<String> {
            all.into_iter().map(|(t, v)| format!("{t}: {}", v.join(" "))).collect()
        };
        let newest = Order { by: By::Changed, up: false, group: Some(By::Changed) };
        let want = [
            "Más adelante: mañana",
            "Hoy: hoy",
            "Ayer: ayer",
            "La semana pasada: sábado lunes",
            "A principios de este mes: domingo uno",
            "El mes pasado: noviembre",
            "A principios de este año: octubre enero",
            "Hace mucho tiempo: viejo",
            "Sin fecha: nunca",
        ];
        assert_eq!(of(grouped(&l, newest)), want);
        let mut old = of(grouped(&l, Order { up: true, ..newest }));
        assert_eq!((old.first().unwrap().as_str(), old.len()), ("Sin fecha: nunca", 9));
        old.reverse();
        assert_eq!(old[1..3], want[1..3]);
        // Un jueves hay días de esta semana antes de ayer, y en enero el mes pasado es de otro año.
        let clock = |y, m, d, monday| Clock { today: Date::new(y, m, d).unwrap(), monday, local: &local };
        let titles = |c: Clock, all: &[i64]| -> Vec<String> {
            let raws: Vec<Raw> = all.iter().map(|at| Raw { changed: *at, ..file("x") }).collect();
            let l = listing(&raws);
            l.shown(newest, ALL, "", &c, false).groups.into_iter().map(|g| g.title).collect()
        };
        let days = [on(2026, 12, 29), on(2026, 12, 28), on(2026, 12, 27)];
        assert_eq!(titles(clock(2026, 12, 31, 1), &days), ["Earlier this week", "Last week"]);
        assert_eq!(titles(clock(2026, 12, 31, 0), &days), ["Earlier this week"]);
        assert_eq!(titles(clock(2027, 1, 20, 1), &[on(2026, 12, 3)]), ["Last month"]);
        assert_eq!(titles(clock(2027, 2, 20, 1), &[on(2026, 12, 3)]), ["A long time ago"]);
    }

    #[test]
    fn lo_que_se_busca_en_los_nombres() {
        for (text, name, fits) in [
            ("", "lo que sea", true),
            ("  ", "lo que sea", true),
            ("año", "Informe AÑO 2026.txt", true),
            ("ano 2026", "informe-año-2026", true),
            ("2026 informe", "Informe 2026", true),
            ("2026 marzo", "Informe 2026", false),
            ("*.txt", "nota.TXT", true),
            ("*.txt", "nota.txt.bak", false),
            ("n?ta*", "nota.txt", true),
            ("n?ta", "nota.txt", false),
            ("*a*b*c", "aabbcc", true),
            ("*a*b*c", "aabbc.", false),
            ("*", "", true),
            ("*a", "a", true),
            ("?", "", false),
            ("2026 *.txt", "Informe 2026.txt", true),
            ("2026 *.txt", "Informe 2025.txt", false),
        ] {
            assert_eq!(Wanted::new(text).fits(name), fits, "«{text}» en «{name}»");
        }
        let l = listing(&[file("uno.txt"), file("dos.txt"), folder("Uno y dos")]);
        assert_eq!(names(&l, &l.shown(UP, ALL, "UNO", &clock(), true)), ["Uno y dos", "uno.txt"]);
        // Las extensiones se buscan aunque no se vean, y también el nombre que les da Windows.
        let l = listing(&[file("uno.txt"), Raw { given: Some("Usuarios"), ..folder("Users") }]);
        let hidden = Show { exts: false, ..ALL };
        assert_eq!(names(&l, &l.shown(UP, hidden, ".txt", &clock(), true)), ["uno.txt"]);
        assert_eq!(names(&l, &l.shown(UP, hidden, "usua", &clock(), true)), ["Users"]);
        assert_eq!(names(&l, &l.shown(UP, hidden, "users", &clock(), true)), ["Users"]);
    }

    /// Al azar, al lado de hacerlo de la manera más tonta.
    #[test]
    fn el_orden_al_azar() {
        for seed in 0..200 {
            let mut dice = Dice::new(seed);
            let pool = ["a", "B", "b2", "b10", "ñ", "a.txt", "A.jpg", "c.txt", "x.rara", "10", "9", "z.lnk", "É"];
            let raws: Vec<Raw> = (0..dice.below(30))
                .map(|_| Raw {
                    name: pool[dice.below(pool.len())],
                    folder: dice.below(4) == 0,
                    bits: [0, 0, 0, HIDDEN, SYSTEM, HIDDEN | SYSTEM][dice.below(6)],
                    size: [0, 1, 20_000, 2 << 20][dice.below(4)],
                    changed: on(2026, 12, 1 + dice.below(28) as u32),
                    made: on(2020 + dice.below(6) as i32, 5, 5),
                    ..Raw::default()
                })
                .collect();
            let l = listing(&raws);
            assert_eq!(l.len(), raws.len());
            let any = [By::Name, By::Changed, By::Kind, By::Size, By::Made];
            let group = [None, Some(any[dice.below(5)])][dice.below(2)];
            let order = Order { by: any[dice.below(5)], up: dice.below(2) == 0, group };
            let show = Show { hidden: dice.below(2) == 0, guarded: dice.below(2) == 0, exts: true };
            let s = l.shown(order, show, "", &clock(), true);
            let seen = |i: &u32| {
                let bits = l.items[*i as usize].bits;
                bits & HIDDEN == 0 || show.hidden && (bits & SYSTEM == 0 || show.guarded)
            };
            let mut same = s.all.clone();
            same.sort_unstable();
            assert_eq!(same, (0..l.len() as u32).filter(seen).collect::<Vec<_>>(), "{order:?} {show:?}");
            // Los grupos empiezan donde dicen, y ninguno se queda vacío.
            assert_eq!(s.groups.is_empty(), group.is_none() || s.all.is_empty());
            if let Some(first) = s.groups.first() {
                assert_eq!(first.from, 0);
            }
            assert!(s.groups.windows(2).all(|g| g[0].from < g[1].from && g[0].title != g[1].title));
            let group_of = |n: usize| s.groups.iter().rposition(|g| g.from <= n);
            for n in 1..s.all.len() {
                if group_of(n) != group_of(n - 1) {
                    continue;
                }
                let [a, b] = [s.all[n - 1], s.all[n]].map(|i| (l.items[i as usize], i));
                let folders = [a.0, b.0].map(|i| i.kind == 0);
                assert!(folders[0] >= folders[1], "las carpetas delante");
                if folders[0] == folders[1] {
                    let of = |(i, at): (Item, u32)| match order.by {
                        By::Name => i64::from(at),
                        By::Changed => i.changed,
                        By::Kind => i64::from(l.kinds[i.kind as usize].rank),
                        By::Size => {
                            if i.kind == 0 {
                                0
                            } else {
                                i.size as i64
                            }
                        }
                        By::Made => i.made,
                    };
                    let (x, y) = if order.up { (of(a), of(b)) } else { (of(b), of(a)) };
                    assert!(x < y || x == y && a.1 < b.1, "{order:?}");
                }
            }
        }
    }

    #[test]
    fn el_otro_nombre_lo_dice_windows_y_nadie_mas() {
        let of = |ini: &str| other_name(ini, r"C:\Windows");
        let ini = |value: &str| format!("[.ShellClassInfo]\r\nLocalizedResourceName={value}\r\n");
        let real = Some(r"@C:\Windows\system32\shell32.dll,-21769".to_string());
        assert_eq!(of(&ini(r"@%SystemRoot%\system32\shell32.dll,-21769")), real);
        // Como los escriben los demás programas: con otras cosas, sin cuidar las mayúsculas y con la ruta entera.
        let long = "\n; Es de Windows\n[ViewState]\nLocalizedResourceName=@%SystemRoot%\\system32\\a.dll,-1\n\
                    [.shellclassinfo]\nIconResource=x.ico,0\nLOCALIZEDRESOURCENAME = \
                    @%windir%\\System32\\shell32.dll,-21769 \n[Otra]\n";
        assert_eq!(of(long).map(|n| n.to_lowercase()), real.as_ref().map(|n| n.to_lowercase()));
        assert_eq!(of(&ini(r"@c:\windows\system32\shell32.dll,-21769")), real);
        // Un nombre puesto a mano engañaría: podría decir que es otra carpeta.
        for value in [
            "Documentos",
            "",
            "@",
            r"%SystemRoot%\system32\shell32.dll,-21769",
            r"@%SystemRoot%\system32\shell32.dll",
            r"@%SystemRoot%\system32\shell32.dll,21769",
            r"@%SystemRoot%\system32\shell32.dll,-",
            r"@%SystemRoot%\system32\shell32.dll,-21769;v2",
            r"@%SystemRoot%\system32\..\Temp\a.dll,-1",
            r"@%SystemRoot%\system32\sub\a.dll,-1",
            r"@%SystemRoot%\system32\sub/a.dll,-1",
            r"@%SystemRoot%\system32\a.dll:b,-1",
            r"@%SystemRoot%\Temp\a.dll,-1",
            r"@%SystemRoot%\system32,-1",
            r"@%SystemRoot%\system32\,-1",
            r"@%SystemRoot%otra\system32\a.dll,-1",
            r"@C:\Windows.old\system32\a.dll,-1",
            r"@\\equipo\c\Windows\system32\a.dll,-1",
            r"@D:\a.dll,-1",
            "@{Un.Paquete?ms-resource://Un.Paquete/nombre}",
        ] {
            assert_eq!(of(&ini(value)), None, "{value}");
        }
        // Ni si no está donde toca.
        assert_eq!(of(r"LocalizedResourceName=@%SystemRoot%\system32\shell32.dll,-21769"), None);
        assert_eq!(of("[.ShellClassInfo]\nLocalizedResourceName"), None);
        assert_eq!(of(""), None);
    }

    #[test]
    fn lo_que_ya_viene_en_su_orden() {
        let mut d = Draft::new("Carpeta de archivos");
        let given = |name, given| Raw { given: Some(given), ..folder(name) };
        [
            given(r"C:\z", "z"),
            given(r"C:\a", "a"),
            given(r"D:\", "Datos (D:)"),
            file(r"C:\z\b.txt"),
            file(r"C:\z\a.txt"),
        ]
        .iter()
        .for_each(|r| d.add(*r));
        let l = d.as_is(named);
        assert_eq!(
            (0..5).map(|i| l.label(i, ALL)).collect::<Vec<_>>(),
            ["z", "a", "Datos (D:)", r"C:\z\b.txt", r"C:\z\a.txt"]
        );
        assert_eq!((l.kind(0).name.as_str(), l.kind(3).name.as_str()), ("Carpeta de archivos", "Documento de texto"));
        let part = |title: &str, from| Group { title: title.into(), from };
        let parts = [part("Ancladas", 0), part("Unidades", 2), part("Recientes", 3)];
        let all = l.parted(&parts, "");
        assert_eq!((all.all, all.groups), (vec![0, 1, 2, 3, 4], parts.to_vec()));
        // Los grupos que se quedan sin nada no salen.
        let some = l.parted(&parts, "A");
        assert_eq!(
            (some.all, some.groups),
            (vec![1, 2, 4], vec![part("Ancladas", 0), part("Unidades", 1), part("Recientes", 2)])
        );
        let some = l.parted(&parts, "txt");
        assert_eq!((some.all, some.groups), (vec![3, 4], vec![part("Recientes", 0)]));
        assert_eq!(l.parted(&parts, "nada"), Shown::default());
        assert_eq!(l.parted(&[], ""), Shown { all: vec![], groups: vec![] });
    }
}
