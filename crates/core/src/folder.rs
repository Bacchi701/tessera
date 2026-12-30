//! Lo que hay en una carpeta: qué se enseña de ello, en qué orden y en qué grupos.
//!
//! La lee otro hilo, que la entrega ya ordenada por nombre: así, lo que está antes en la lista va antes por
//! nombre, y volver a ordenarla por otra cosa no necesita comparar letras.

use crate::dates::Date;
use crate::route::{self, last};
use crate::search::fold;
use crate::template::Time;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// Lo que apunta Windows de cada archivo.
pub const HIDDEN: u32 = 0x2;
pub const SYSTEM: u32 = 0x4;
/// Está solo en la nube: lo que lleva dentro un archivo, y lo que hay en una carpeta.
pub const AWAY: u32 = 0x40_0000 | 0x4_0000;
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

impl Raw<'_> {
    /// Lo que se busca está en su nombre, o en cómo se lee.
    pub fn fits(&self, wanted: &Wanted) -> bool {
        let title = self.given.unwrap_or(self.name);
        let is_other = self.given.is_some() || title.contains(turns);
        wanted.fits(self.name) || is_other && wanted.fits(&title.replace(turns, ""))
    }
}

/// Se enseña, según lo que apunta Windows de él. `hidden`, si también lo escondido, y `guarded`, si también lo que esconde
/// para que no se toque.
pub fn is_seen(bits: u32, hidden: bool, guarded: bool) -> bool {
    bits & HIDDEN == 0 || hidden && (bits & SYSTEM == 0 || guarded)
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
    /// Por lo que se ordena su nombre, y qué puesto tiene entre los demás.
    key: Vec<u8>,
    rank: u32,
}

impl Kind {
    /// El de una extensión, sin que haya ningún archivo con ella.
    pub fn of(ext: &str, name: &str) -> Self {
        Self { ext: ext.into(), name: name.into(), ..Self::default() }
    }
}

/// Lo que hay en una carpeta, por orden de nombre. Detrás puede llevar lo que se ha encontrado en las de dentro, en el
/// orden en que se ha encontrado: el nombre de cada uno de esos es su ruta desde ella.
#[derive(Debug, Default)]
pub struct Listing {
    names: String,
    items: Vec<Item>,
    kinds: Vec<Kind>,
    /// Las que Windows llama de otra manera.
    given: HashMap<u32, String>,
    /// Cuántos son de la propia carpeta.
    own: u32,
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

/// Lo que mide como mucho un nombre. Windows no deja que ninguno llegue, ni casi ninguna ruta.
const MOST: usize = u16::MAX as usize;

/// Puede que con ese nombre Windows no lo encuentre.
fn is_odd(name: &str) -> bool {
    route::wrong(name).is_some() || name.ends_with(['.', ' ']) || name.contains('\u{FFFD}')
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
        if r.name.len() > MOST {
            return;
        }
        let kind = if r.folder {
            0
        } else {
            *self.exts.entry(route::ext(last(r.name))).or_insert_with_key(|ext| {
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
        l.own = l.items.len() as u32;
        l
    }

    /// Lo encontrado en las carpetas de dentro, para [`Listing::append`]: cada nombre es una ruta desde la carpeta en la
    /// que se busca. `key`, como en [`Draft::finish`].
    pub fn found(self, named: impl Fn(&str) -> (String, bool), key: impl Fn(&str, &mut Vec<u8>)) -> Listing {
        let mut l = self.as_is(named);
        l.kinds.iter_mut().for_each(|k| key(&k.name, &mut k.key));
        l.own = 0;
        l
    }

    /// `key` pone detrás de lo que haya los bytes por los que se ordena un nombre.
    pub fn finish(self, named: impl Fn(&str) -> (String, bool), key: impl Fn(&str, &mut Vec<u8>)) -> Listing {
        let mut l = self.as_is(named);
        l.kinds.iter_mut().for_each(|k| key(&k.name, &mut k.key));
        l.rank();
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

    /// El de verdad. De uno de las carpetas de dentro, su ruta desde esta.
    pub fn name(&self, i: u32) -> &str {
        let item = self.at(i);
        &self.names[item.name as usize..][..item.long as usize]
    }

    /// Entero, y como lo llama Windows.
    fn title(&self, i: u32) -> &str {
        self.own_name(i, self.given.get(&i).map_or_else(|| self.name(i), String::as_str))
    }

    /// Sin la carpeta en la que está, si es de las de dentro.
    fn own_name<'a>(&self, i: u32, name: &'a str) -> &'a str {
        if self.is_deep(i) { last(name) } else { name }
    }

    /// Cuántos son de la propia carpeta. Van delante.
    pub fn own(&self) -> u32 {
        self.own
    }

    /// Lleva algo de las carpetas de dentro.
    pub fn has_deep(&self) -> bool {
        self.items.len() > self.own as usize
    }

    /// Es de una de las carpetas de dentro.
    pub fn is_deep(&self, i: u32) -> bool {
        i >= self.own
    }

    /// De cuál.
    pub fn folder(&self, i: u32) -> Option<String> {
        let folder = || self.name(i).rsplit_once('\\').map_or("", |(folder, _)| folder);
        self.is_deep(i).then(|| folder().replace(turns, ""))
    }

    /// Los de las carpetas de dentro, y qué puesto tiene cada uno entre ellos.
    pub fn deep(&self) -> HashMap<String, u32> {
        (self.own..self.items.len() as u32).zip(0..).map(|(i, n)| (self.name(i).into(), n)).collect()
    }

    /// Pone detrás lo que lleva otra de las carpetas de dentro. Los que estén en `old`, que es lo que da
    /// [`Listing::deep`], se quedan en su puesto con lo que traigan ahora, y salen de él.
    pub fn append(&mut self, other: &Self, old: &mut HashMap<String, u32>) {
        if self.kinds.is_empty() {
            self.kinds.extend(other.kinds.first().cloned());
        }
        let mut kinds = vec![None; other.kinds.len()];
        for i in other.own..other.items.len() as u32 {
            let (name, item) = (other.name(i), other.at(i));
            let kind = if other.is_folder(i) {
                0
            } else {
                *kinds[item.kind as usize].get_or_insert_with(|| self.kind_of(other.kind(i)))
            };
            let known = old.remove(name).map(|n| self.own + n);
            let at = known.unwrap_or(self.items.len() as u32);
            match other.given.get(&i) {
                Some(title) => self.given.insert(at, title.clone()),
                None => self.given.remove(&at),
            };
            match known {
                Some(at) => {
                    let own = &mut self.items[at as usize];
                    *own = Item { name: own.name, kind, ..*item };
                }
                None => {
                    let name = self.keep(name);
                    self.items.push(Item { name, kind, ..*item });
                }
            }
        }
        self.rank();
    }

    /// Guarda un nombre, y dice dónde empieza.
    fn keep(&mut self, name: &str) -> u32 {
        self.names.push_str(name);
        (self.names.len() - name.len()) as u32
    }

    /// Cuál de los suyos es un tipo de otra. Si no lo tenía, o no sabía cómo se llama, lo apunta.
    fn kind_of(&mut self, kind: &Kind) -> u32 {
        let i = 1 + self.kinds[1..].iter().take_while(|k| k.ext != kind.ext).count();
        if i == self.kinds.len() {
            self.kinds.push(kind.clone());
        } else if !kind.name.is_empty() {
            self.kinds[i] = kind.clone();
        }
        i as u32
    }

    /// Deja solo lo de la propia carpeta. Da lo demás.
    pub fn surface(&mut self) -> Self {
        let (own, end) = (self.own, self.end());
        let names = self.names.split_off(end);
        let mut items = self.items.split_off(own as usize);
        items.iter_mut().for_each(|i| i.name -= end as u32);
        let given = self.given.extract_if(|i, _| *i >= own).map(|(i, g)| (i - own, g)).collect();
        Self { names, items, kinds: self.kinds.clone(), given, own: 0 }
    }

    /// `how` dice cómo se llama ahora cada uno de las carpetas de dentro, si sigue ahí. Da dónde ha quedado cada uno
    /// de todos.
    pub fn follow(&mut self, how: impl Fn(&str) -> Option<Cow<'_, str>>) -> Vec<Option<u32>> {
        let mut old = self.surface();
        let mut given = std::mem::take(&mut old.given);
        let names: Vec<_> = (0..old.items.len() as u32).map(|i| how(old.name(i))).collect();
        let moved = |i: u32| names[i as usize].as_deref().filter(|name| *name != old.name(i));
        // Donde se pone uno ya no está el que hubiera.
        let taken: HashSet<_> = (0..names.len() as u32).filter_map(|i| moved(i).map(route::key)).collect();
        let mut to: Vec<_> = (0..self.own).map(Some).collect();
        for (i, name) in (0..).zip(&names) {
            let is_gone = moved(i).is_none() && !taken.is_empty() && taken.contains(&route::key(old.name(i)));
            let Some(name) = name.as_deref().filter(|name| !is_gone && name.len() <= MOST) else {
                to.push(None);
                continue;
            };
            let (at, mut item) = (self.items.len() as u32, *old.at(i));
            if moved(i).is_some() {
                item.long = name.len() as u16;
                item.odd &= name.split('\\').any(is_odd);
                if item.kind != 0 {
                    item.kind = self.kind_of(&Kind { ext: route::ext(last(name)), ..Kind::default() });
                }
            }
            let title = given.remove(&i).filter(|_| last(name) == last(old.name(i)));
            if let Some(title) = title.or_else(|| name.contains(turns).then(|| name.replace(turns, ""))) {
                self.given.insert(at, title);
            }
            item.name = self.keep(name);
            self.items.push(item);
            to.push(Some(at));
        }
        self.rank();
        to
    }

    /// Dónde acaban los nombres de los de la propia carpeta: los otros van detrás.
    fn end(&self) -> usize {
        self.items[..self.own as usize].iter().map(|i| i.name as usize + usize::from(i.long)).max().unwrap_or(0)
    }

    /// Le da su puesto a cada tipo.
    fn rank(&mut self) {
        let mut order: Vec<_> = (0..self.kinds.len()).collect();
        let by = |i: &usize| (&self.kinds[*i].key, &self.kinds[*i].name);
        order.sort_unstable_by(|a, b| by(a).cmp(&by(b)));
        let mut last: Option<usize> = None;
        for i in order {
            // Dos extensiones pueden ser del mismo tipo.
            let next = |l: usize| self.kinds[l].rank + u32::from(self.kinds[l].name != self.kinds[i].name);
            self.kinds[i].rank = last.map_or(0, next);
            last = Some(i);
        }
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

    /// Lo que se enseña. Con `filter`, solo lo que lo lleve en el nombre, y también lo de las carpetas de dentro: en un
    /// grupo aparte, al final, para que lo que va llegando no mueva lo que ya se ve.
    pub fn shown(&self, order: Order, show: Show, filter: &str, clock: &Clock, spanish: bool) -> Shown {
        let wanted = Wanted::new(filter);
        let sees = |i: &u32| {
            let fits = || wanted.fits(self.own_name(*i, self.name(*i))) || wanted.fits(self.title(*i));
            is_seen(self.at(*i).bits, show.hidden, show.guarded)
                && if wanted.is_nothing() { !self.is_deep(*i) } else { fits() }
        };
        let value = |i: u32| {
            let item = self.at(i);
            let value = match order.by {
                // Por nombre, según se han ido encontrando.
                By::Name if self.is_deep(i) => return i.into(),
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
            if self.is_deep(i) { u64::MAX } else { if back { !group } else { group }.into() }
        };
        // Por nombre no van las carpetas delante: es el orden en que se han ido encontrando.
        let is_file = |i: u32| !self.is_folder(i) && !(order.by == By::Name && self.is_deep(i));
        let mut all: Vec<(u64, bool, u64, u32)> =
            (0..self.items.len() as u32).filter(sees).map(|i| (group(i), is_file(i), value(i), i)).collect();
        all.sort_unstable();
        let title = |i: u32| match order.group {
            _ if self.is_deep(i) => if spanish { "En las carpetas de dentro" } else { "In subfolders" }.into(),
            Some(by) => self.group_title(i, by, clock, spanish),
            None => if spanish { "En esta carpeta" } else { "In this folder" }.into(),
        };
        let mut groups = vec![];
        if order.group.is_some() || !wanted.is_nothing() {
            let starts = (0..all.len()).filter(|n| *n == 0 || all[*n].0 != all[n - 1].0);
            groups.extend(starts.map(|from| Group { title: title(all[from].3), from }));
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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wanted(Vec<String>);

impl Wanted {
    pub fn new(text: &str) -> Self {
        Self(fold(text).split_whitespace().map(String::from).collect())
    }

    /// No se busca nada, y vale cualquiera.
    pub fn is_nothing(&self) -> bool {
        self.0.is_empty()
    }

    /// Todos los nombres que valen valen también para `other`.
    pub fn narrows(&self, other: &Self) -> bool {
        let is_plain = |w: &str| !w.contains(['*', '?']);
        let has = |own: &str| self.0.iter().any(|w| w == own || is_plain(w) && is_plain(own) && w.contains(own));
        other.0.iter().all(|w| has(w))
    }

    pub fn fits(&self, name: &str) -> bool {
        let name = if self.is_nothing() { String::new() } else { fold(name) };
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

    /// Lo encontrado en las carpetas de dentro.
    pub fn found(all: &[Raw]) -> Listing {
        let mut d = Draft::new("Carpeta de archivos");
        all.iter().for_each(|r| d.add(*r));
        d.found(named, key)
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
        sought(l, order, "")
    }

    fn sought<'a>(l: &'a Listing, order: Order, filter: &str) -> Vec<(String, Vec<&'a str>)> {
        let s = l.shown(order, ALL, filter, &clock(), true);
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
        // Lo que lleve uno lleva también el otro.
        for (new, old, is) in [
            ("nota", "nota", true),
            ("notas", "not", true),
            ("ño 2026", "año no", false),
            ("2026 AÑOS", "año 26", true),
            ("nota", "", true),
            ("", "nota", false),
            ("no", "nota", false),
            ("notas", "n?ta", false),
            ("*notas*", "nota", false),
            ("*.txt a", "*.txt", true),
            ("a*.txt", "*.txt", false),
        ] {
            assert_eq!(Wanted::new(new).narrows(&Wanted::new(old)), is, "«{new}» y «{old}»");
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

    /// Lo de la propia carpeta, y detrás lo de las de dentro.
    #[test]
    fn lo_que_se_busca_va_en_dos_grupos() {
        let at = |name, size| Raw { name, size, ..Raw::default() };
        let mut l = listing(&[at("nota.txt", 5), folder("notas"), at("nota 2.txt", 3), file("otra.jpg")]);
        let here = |all: &[&'static str]| ("En esta carpeta".to_string(), all.to_vec());
        let deep = |all: &[&'static str]| ("En las carpetas de dentro".to_string(), all.to_vec());
        // El de la propia carpeta lleva título desde el principio: así nada se mueve cuando llega algo de las otras.
        assert_eq!(sought(&l, UP, "nota"), [here(&["notas", "nota 2.txt", "nota.txt"])]);
        assert_eq!((sought(&l, UP, " "), sought(&l, UP, "no está"), l.has_deep()), (vec![], vec![], false));
        l.append(
            &found(&[at(r"notas\z nota.txt", 9), folder(r"notas\notas más"), at(r"notas\a nota.rara", 1)]),
            &mut HashMap::new(),
        );
        assert!(l.has_deep());
        l.append(
            &found(&[at(r"notas\notas más\Nota.JPG", 7), file(r"notas\notas más\b"), folder(r"n\nota")]),
            &mut HashMap::new(),
        );
        assert_eq!((l.len(), (0..4).any(|i| l.is_deep(i)), (4..10).all(|i| l.is_deep(i))), (10, false, true));
        let by = |by, up, group| sought(&l, Order { by, up, group }, "nota");
        // Por nombre, en el orden en que se encuentran: lo que va llegando no cambia de sitio lo que ya hay.
        let all =
            [r"notas\z nota.txt", r"notas\notas más", r"notas\a nota.rara", r"notas\notas más\Nota.JPG", r"n\nota"];
        assert_eq!(by(By::Name, true, None), [here(&["notas", "nota 2.txt", "nota.txt"]), deep(&all)]);
        assert_eq!(by(By::Name, false, None), [here(&["notas", "nota.txt", "nota 2.txt"]), deep(&all)]);
        // Por lo demás, como en la propia.
        let sizes = [all[1], all[4], all[2], all[3], all[0]];
        assert_eq!(by(By::Size, true, None), [here(&["notas", "nota 2.txt", "nota.txt"]), deep(&sizes)]);
        // «Archivo JPG», «Archivo RARA», «Documento de texto», aunque lleguen después.
        let kinds = [all[1], all[4], all[3], all[2], all[0]];
        assert_eq!(by(By::Kind, true, None)[1], deep(&kinds));
        // Si la propia ya va en grupos, se quedan. Lo de las otras va siempre al final.
        for (by, up, first) in [(By::Kind, true, "Carpeta de archivos"), (By::Kind, false, "Documento de texto")] {
            let got = sought(&l, Order { by, up, group: Some(by) }, "nota");
            assert_eq!((got.len(), got[0].0.as_str(), got[2].0.as_str()), (3, first, "En las carpetas de dentro"));
        }
        for up in [true, false] {
            let last = |by, group| sought(&l, Order { by, up, group: Some(group) }, "nota").pop().unwrap().0;
            assert_eq!(last(By::Name, By::Name), "En las carpetas de dentro");
            assert_eq!(last(By::Changed, By::Changed), "En las carpetas de dentro");
        }
        // Si en la propia no hay nada, solo las otras.
        assert_eq!(sought(&l, UP, "rara"), [deep(&[all[2]])]);
        let title = |s: Shown| s.groups.into_iter().map(|g| g.title).collect::<Vec<_>>();
        assert_eq!(title(l.shown(UP, ALL, "nota", &clock(), false)), ["In this folder", "In subfolders"]);
        // Sin buscar nada no se ven.
        assert_eq!(shown(&l, UP), ["notas", "nota 2.txt", "nota.txt", "otra.jpg"]);
        assert_eq!(grouped(&l, UP), []);
    }

    /// De lo de dentro se lee su nombre, y aparte la carpeta en la que está.
    #[test]
    fn como_se_lee_lo_de_las_carpetas_de_dentro() {
        let mut l = listing(&[file("a.txt")]);
        l.append(
            &found(&[
                file(r"a.b\sin"),
                file(r"d\e"),
                file(r"d\foto.JPG"),
                Raw { given: Some("Usuarios"), ..folder(r"x\Users") },
                file("y\u{202E}z\\factura\u{202E}fdp.exe"),
                Raw { bits: HIDDEN, size: 3, ..file(r"a.b\c.d\nota.txt") },
            ]),
            &mut HashMap::new(),
        );
        let is = |i: u32, exts| (l.label(i, Show { exts, ..ALL }), l.folder(i));
        assert_eq!((is(0, true), is(0, false)), (("a.txt", None), ("a", None)));
        assert_eq!((is(1, true), l.kind(1).ext.as_str()), (("sin", Some("a.b".into())), ""));
        assert_eq!((is(2, true), l.kind(2).ext.as_str()), (("e", Some("d".into())), ""));
        assert_eq!((is(3, false), l.kind(3).name.as_str()), (("foto", Some("d".into())), "Archivo JPG"));
        assert_eq!((is(4, true), l.is_folder(4)), (("Usuarios", Some("x".into())), true));
        assert_eq!(is(5, true), ("facturafdp.exe", Some("yz".into())));
        assert_eq!((is(6, true), is(6, false).0), (("nota.txt", Some(r"a.b\c.d".into())), "nota"));
        assert_eq!((l.name(6), l.at(6).size, l.is_hidden(6)), (r"a.b\c.d\nota.txt", 3, true));
        assert_eq!(l.find(r"D\E"), Some(2));
        // Se busca en el nombre, y no en el de sus carpetas.
        let fits = |text| names(&l, &l.shown(UP, ALL, text, &clock(), true));
        assert_eq!((fits("d"), fits("a.b")), (vec!["y\u{202E}z\\factura\u{202E}fdp.exe"], vec![]));
        assert_eq!((fits("usuarios"), fits("users")), (vec![r"x\Users"], vec![r"x\Users"]));
        let hidden = Show { hidden: false, ..ALL };
        assert_eq!(l.shown(UP, hidden, "nota", &clock(), true), Shown::default());
        // Al volver a leer la carpeta se quedan, y al dejar de buscar se van.
        let mut again = listing(&[file("b.txt"), file("nuevo.pdf")]);
        again.append(&l, &mut HashMap::new());
        let all = |l: &Listing| (0..l.len() as u32).map(|i| l.name(i).to_string()).collect::<Vec<_>>();
        assert_eq!(
            (all(&again)[..2].join(" "), all(&again)[2..].to_vec()),
            ("b.txt nuevo.pdf".into(), all(&l)[1..].to_vec())
        );
        assert_eq!((again.label(5, ALL), again.kind(4).name.as_str()), ("Usuarios", "Archivo JPG"));
        let deep = again.surface();
        assert_eq!((all(&deep), deep.is_deep(0)), (all(&l)[1..].to_vec(), true));
        assert_eq!((deep.label(3, ALL), deep.kind(2).name.as_str()), ("Usuarios", "Archivo JPG"));
        assert_eq!(
            (all(&again), again.names.as_str(), again.given.len()),
            (vec!["b.txt".into(), "nuevo.pdf".into()], "b.txtnuevo.pdf", 0)
        );
        // A una lista de la que aún no se sabe nada también se le pueden añadir.
        let mut l = Listing::default();
        l.append(&Listing::default(), &mut HashMap::new());
        assert!(l.is_empty());
        l.append(&found(&[folder(r"a\b"), file(r"a\c")]), &mut HashMap::new());
        assert_eq!([l.is_folder(0), l.is_folder(1)], [true, false]);
        assert_eq!(l.follow(|name| (name != r"a\b").then(|| name.into())), [None, Some(0)]);
        assert_eq!((all(&l.surface()), l.is_empty(), l.names.as_str()), (vec![r"a\c".into()], true, ""));
    }

    /// Al buscar otra vez, los que ya estaban se quedan donde estaban, con lo que se sepa ahora de ellos.
    #[test]
    fn lo_que_se_encuentra_otra_vez() {
        let mut l = listing(&[file("a.txt")]);
        let at = |name, size| Raw { name, size, ..Raw::default() };
        l.append(&found(&[at(r"d\uno", 1), at(r"d\dos.txt", 2), at(r"d\tres", 3)]), &mut HashMap::new());
        let mut old = l.deep();
        let is = |name: &str, n| (name.to_string(), n);
        assert_eq!(old, HashMap::from([is(r"d\uno", 0), is(r"d\dos.txt", 1), is(r"d\tres", 2)]));
        let again =
            [at(r"d\cuatro", 4), at(r"d\tres", 33), Raw { given: Some("Dos"), folder: true, ..file(r"d\dos.txt") }];
        l.append(&found(&again), &mut old);
        assert_eq!(old, HashMap::from([is(r"d\uno", 0)]));
        let all =
            |l: &Listing| (0..l.len() as u32).map(|i| format!("{} {}", l.name(i), l.at(i).size)).collect::<Vec<_>>();
        assert_eq!(all(&l), ["a.txt 0", r"d\uno 1", r"d\dos.txt 0", r"d\tres 33", r"d\cuatro 4"]);
        assert_eq!((l.is_folder(2), l.label(2, ALL), l.kind(1).name.as_str()), (true, "Dos", "Archivo"));
        l.append(&found(&[at(r"d\dos.txt", 5)]), &mut l.deep());
        assert_eq!((l.len(), l.is_folder(2), l.label(2, ALL), l.kind(2).ext.as_str()), (5, false, "dos.txt", "txt"));
    }

    /// Lo que se borra o cambia de nombre estando a la vista.
    #[test]
    fn lo_que_cambia_en_las_de_dentro() {
        let start = || {
            let mut l = listing(&[file("a.txt"), file(r"b.jpg")]);
            let other = Raw { given: Some("Usuarios"), odd: true, ..folder(r"x\Users") };
            l.append(&found(&[file(r"d\uno.txt"), other, file(r"d\s\foto.jpg")]), &mut HashMap::new());
            l
        };
        let all = |l: &Listing| (0..l.len() as u32).map(|i| l.name(i).to_string()).collect::<Vec<_>>().join(" ");
        let label = |l: &Listing, i| l.label(i, Show { exts: false, ..ALL }).to_string();
        let mut l = start();
        assert_eq!(l.follow(|name| Some(name.into())), [Some(0), Some(1), Some(2), Some(3), Some(4)]);
        assert_eq!((all(&l), label(&l, 3)), (all(&start()), "Usuarios".into()));
        // Uno que ya no está. Lo de los demás va con ellos.
        assert_eq!(
            l.follow(|name| (name != r"d\uno.txt").then(|| name.into())),
            [Some(0), Some(1), None, Some(2), Some(3)]
        );
        assert_eq!(
            (all(&l), label(&l, 2), label(&l, 3)),
            (r"a.txt b.jpg x\Users d\s\foto.jpg".into(), "Usuarios".into(), "foto".into())
        );
        assert_eq!((l.is_folder(2), l.at(2).odd, l.given.len()), (true, true, 1));
        assert_eq!((label(&l.surface(), 0), l.given.len()), ("Usuarios".into(), 0));
        // Con otro nombre, los tipos que ya hay se saben. De los demás no se sabe cómo se llaman, y se les ve la
        // extensión.
        let mut l = start();
        let to = |name: &str| match name {
            r"d\uno.txt" => Some("d\\u\u{202E}no.pdf.exe".to_string()),
            r"x\Users" => Some(r"x\Otros".into()),
            _ => Some(r"d\s\foto.txt".into()),
        };
        assert_eq!(l.follow(|name| to(name).map(Into::into)).iter().flatten().count(), 5);
        assert_eq!([2, 3, 4].map(|i| label(&l, i)), ["uno.pdf.exe", "Otros", "foto"]);
        assert_eq!([2, 3, 4].map(|i| l.kind(i).name.as_str()), ["", "Carpeta de archivos", "Documento de texto"]);
        assert_eq!((l.name(2), l.kind(2).ext.as_str()), ("d\\u\u{202E}no.pdf.exe", "exe"));
        assert_eq!((l.find(r"d\s\foto.txt"), l.len()), (Some(4), 5));
        // En cuanto se sabe, también.
        l.append(&found(&[file(r"d\otro.exe")]), &mut HashMap::new());
        assert_eq!((l.kind(2).name.as_str(), l.kinds.len()), ("Archivo EXE", 4));
        assert_eq!(sought(&l, Order { by: By::Kind, ..UP }, "o")[0].1[1..], [l.name(2), l.name(5), l.name(4)]);
        // Los que no se sabe cómo se llaman van delante, aunque sean los últimos.
        let mut l = start();
        l.follow(|name| Some(name.replace(".jpg", ".exe").replace(".txt", ".jpg").into()));
        assert_eq!(sought(&l, Order { by: By::Kind, ..UP }, "o")[0].1[1..], [r"d\s\foto.exe", r"d\uno.jpg"]);
        // Si cambia el nombre de su carpeta, se sigue llamando como lo llama Windows.
        assert_eq!(start().follow(|name| Some(name.replace(r"x\", r"y\").into())).len(), 5);
        let mut l = start();
        l.follow(|name| Some(name.replace(r"x\", r"y\").into()));
        assert_eq!((l.name(3), label(&l, 3)), (r"y\Users", "Usuarios".into()));
        // Uno raro deja de serlo si ahora ni él ni su carpeta lo son.
        for (now, odd) in
            [(r"x\Otros", false), (r"x.\Otros", true), (r"x\CON", true), ("x \\a", true), ("x\\\u{FFFD}", true)]
        {
            let mut l = start();
            l.follow(|name| Some(if name == r"x\Users" { now.into() } else { name.into() }));
            assert_eq!((l.name(3), l.at(3).odd, l.at(2).odd), (now, odd, false));
        }
        // Lo que no cabe no se pone.
        let long = |n: usize| "x".repeat(n);
        assert_eq!([(1 << 16) - 1, 1 << 16].map(|n| found(&[file(&long(n)), file("a")]).len()), [2, 1]);
        assert_eq!(start().follow(|_| Some(long((1 << 16) - 1).into()))[2..], [Some(2), Some(3), Some(4)]);
        let mut l = start();
        assert_eq!(l.follow(|_| Some(long(1 << 16).into()))[1..], [Some(1), None, None, None]);
        assert_eq!((l.follow(|_| None), l.names.as_str()), (vec![Some(0), Some(1)], "a.txtb.jpg"));
        // El que se pone en el sitio de otro se queda en el suyo, y el otro se va.
        let mut l = start();
        let to = l.follow(|name| Some(if name == r"d\uno.txt" { r"D\S\FOTO.jpg".into() } else { name.into() }));
        assert_eq!(
            (to, all(&l)),
            (vec![Some(0), Some(1), Some(2), Some(3), None], r"a.txt b.jpg D\S\FOTO.jpg x\Users".into())
        );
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

    /// Lo de dentro no cambia nada de lo propio, y va detrás, según llega o por lo que se ordene.
    #[test]
    fn lo_de_dentro_al_azar() {
        for seed in 0..200 {
            let mut dice = Dice::new(seed);
            let pool = ["a", "B", "a.txt", "A.jpg", "c.txt", "x.rara", "10", "z.lnk", "n.pdf", "o.txt.exe"];
            let mut raw = |path| Raw {
                name: path,
                folder: dice.below(4) == 0,
                bits: [0, 0, HIDDEN, SYSTEM][dice.below(4)],
                size: [0, 1, 20_000, 2 << 20][dice.below(4)],
                changed: on(2026, 12, 1 + dice.below(28) as u32),
                given: [None, None, None, Some("Otro nombre")][dice.below(4)],
                ..Raw::default()
            };
            let own: Vec<Raw> = pool.into_iter().step_by(1 + seed as usize % 3).map(&mut raw).collect();
            let paths: Vec<String> =
                ["n", r"n\m", r"o.x\a"].iter().flat_map(|f| pool.map(|n| format!(r"{f}\{n}"))).collect();
            let deep: Vec<Raw> =
                paths.iter().skip(seed as usize % 7).step_by(1 + seed as usize % 5).map(|p| raw(p)).collect();
            let mut dice = Dice::new(seed + 1000);
            let mut l = listing(&own);
            deep.chunks(1 + dice.below(6)).for_each(|some| l.append(&found(some), &mut HashMap::new()));
            let any = [By::Name, By::Changed, By::Kind, By::Size, By::Made];
            let group = [None, Some(any[dice.below(5)])][dice.below(2)];
            let order = Order { by: any[dice.below(5)], up: dice.below(2) == 0, group };
            let show = Show { hidden: dice.below(2) == 0, guarded: true, exts: true };
            let filter = ["", "  ", "a", "*.txt", "txt", "otro", "n", "nada"][dice.below(8)];
            let (alone, s) = (listing(&own), l.shown(order, show, filter, &clock(), true));
            let same = alone.shown(order, show, filter, &clock(), true);
            let many = same.all.len();
            assert_eq!(names(&l, &s)[..many], names(&alone, &same), "{order:?} «{filter}»");
            let is_far = |g: &Group| g.from >= many;
            assert_eq!(s.groups.iter().filter(|g| !is_far(g)).cloned().collect::<Vec<_>>(), same.groups);

            // Y ahora los de dentro, uno a uno.
            let words = Wanted::new(filter);
            let title = |r: &Raw| r.given.unwrap_or(last(r.name)).to_string();
            let is_seen = |r: &&Raw| {
                let fits = words.fits(last(r.name)) || words.fits(&title(r));
                !filter.trim().is_empty() && fits && (r.bits & HIDDEN == 0 || show.hidden)
            };
            let mut want: Vec<&Raw> = deep.iter().filter(is_seen).collect();
            let kind = |r: &Raw| {
                let (mut out, folder) = (vec![], "Carpeta de archivos".to_string());
                key(&if r.folder { folder } else { named(&route::ext(last(r.name))).0 }, &mut out);
                out
            };
            want.sort_by(|a, b| {
                let size = |r: &Raw| if r.folder { 0 } else { r.size };
                let way = match order.by {
                    By::Name => return std::cmp::Ordering::Equal,
                    By::Changed => a.changed.cmp(&b.changed),
                    By::Kind => kind(a).cmp(&kind(b)),
                    By::Size => size(a).cmp(&size(b)),
                    By::Made => a.made.cmp(&b.made),
                };
                b.folder.cmp(&a.folder).then(if order.up { way } else { way.reverse() })
            });
            assert_eq!(names(&l, &s)[many..], want.iter().map(|r| r.name).collect::<Vec<_>>(), "{order:?} «{filter}»");
            assert_eq!(s.groups.iter().filter(|g| is_far(g)).count(), usize::from(!want.is_empty()));
            for (i, r) in (many..).zip(want) {
                let i = s.all[i];
                assert_eq!(
                    (l.label(i, Show { exts: true, ..ALL }).trim_end_matches(".lnk"), l.is_folder(i)),
                    (title(r).trim_end_matches(".lnk"), r.folder)
                );
                assert_eq!((l.at(i).size, l.at(i).changed), (r.size, r.changed));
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
