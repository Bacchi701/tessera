//! Las imágenes del explorador: cuál toca en cada sitio, cuáles faltan y cuáles se pueden olvidar.
//!
//! Las hace otro proceso, y tarda. Mientras tanto se enseña otra que se parezca: la misma de otro tamaño o la de
//! su tipo. Solo se pide lo que se está viendo.

use crate::browse::{Large, Pages, Picture, Piece};
use crate::browse_facts::Fact;
use crate::browse_prefs::Known;
use crate::folder::{AWAY, Item};
use crate::paint::Pixels;
use crate::route;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{Read, Seek, SeekFrom};
use std::rc::Rc;

/// Las que se piden a la vez. Lo que deja de verse antes de pedirlo ya no hace falta.
const MANY: usize = 8;
/// Las grandes que se piden a la vez, aparte de las demás.
const HANDS: usize = 2;
/// Lo que pueden ocupar las que no se están viendo, y cuántas se recuerdan.
const MOST: usize = 8 << 20;
const COUNT: usize = 2000;
/// Un archivo con menos bytes que uno por cada tantos píxeles del hueco puede ser una imagen más pequeña que él.
const LIGHT: u64 = 4;
/// Desde qué tamaño se enseña lo que hay dentro de un archivo, en puntos.
const INSIDE: f32 = 48.0;
/// Lo más que puede medir una página de lado, en puntos: algo más de cinco metros.
const PAGE: f32 = 20_000.0;
/// Las veces que puede caerse quien las hace antes de dejar de pedirle nada.
const FALLS: u32 = 5;
/// Lo que se espera a que conteste, y lo que se queda por si hace falta otra, en segundos.
const STUCK: f64 = 15.0;
const REST: f64 = 5.0;
/// Lo que vale una guardada, en segundos. Después se enseña igual, pero se vuelve a pedir.
const DAY: u64 = 86_400;

/// Los que llevan su icono dentro. Los dos últimos llevan a otro sitio.
const OWN: [&str; 9] = ["exe", "scr", "ico", "cur", "ani", "msc", "cpl", "lnk", "url"];
const LEADS: [&str; 2] = ["lnk", "url"];

/// Una unidad, según de qué sea.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Disk {
    /// En la que está Windows.
    Windows,
    #[default]
    Fixed,
    Removable,
    Net,
    Disc,
    Memory,
}

/// De qué es una imagen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum What {
    Folder,
    Known(Known),
    Disk(Disk),
    /// La flecha de los accesos directos.
    Arrow,
    /// Un tipo de archivo, por su extensión.
    Kind,
    /// El icono que lleva dentro un archivo, y una miniatura de lo que hay en él.
    Own,
    Inside,
    /// Un programa, por dónde está su icono.
    App,
    /// Lo que hay en un archivo, para verlo en grande sin salirse de un hueco de tantos píxeles.
    Look(u32, u32),
    /// Lo que miden las páginas de un documento.
    Pages,
    /// Una de ellas, contando desde cero, de tantos píxeles.
    Page(u32, u32, u32),
    /// Lo que sabe Windows de un archivo.
    Facts,
}

impl What {
    /// Vale para muchos archivos.
    fn is_general(self) -> bool {
        !matches!(self, What::Own | What::Inside) && !self.is_large()
    }

    /// Es de un archivo que se está mirando: cómo es en grande, o lo que se sabe de él.
    pub fn is_large(self) -> bool {
        matches!(self, What::Look(..) | What::Pages | What::Page(..) | What::Facts)
    }
}

/// Una imagen que hay que hacer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Want {
    pub id: u64,
    pub what: What,
    /// La extensión de un tipo, la ruta de un archivo o dónde está el icono de un programa.
    pub of: String,
    /// Lo que mide de lado, en píxeles.
    pub side: u32,
}

/// Lo que contesta quien las hace.
#[derive(Clone, Debug, PartialEq)]
pub enum Got {
    /// Aquí está. De una foto, también lo que ocupa a lo ancho y a lo alto, de 0 a 1.
    Picture(Option<(f32, f32)>),
    /// Una de las grandes, que mide eso.
    Large(u32, u32),
    /// Lo que mide cada página, en puntos.
    Pages(Vec<(f32, f32)>),
    /// Está protegido, y Windows no lo puede abrir.
    Locked,
    /// Lo que sabe Windows de un archivo.
    Facts(Vec<Fact>),
    /// No tiene, o no se puede.
    Nothing,
}

/// Lo que se puede saber de ellas sin quien las hace.
pub trait Shelf {
    /// Pone con las demás, con ese número, una de las que se guardaron de otra vez. Dice cuándo se hizo.
    fn take(&mut self, id: u64, image: u64) -> Option<u64>;
    /// De los archivos con esa extensión se puede ver lo que hay dentro.
    fn has_inside(&mut self, ext: &str) -> bool;
}

/// De cuándo es un archivo y lo que mide.
type Stamp = (i64, u64);

struct One {
    /// El número con que se dibuja. Cada una que llega lleva el suyo, también si es más nueva que otra: con el
    /// mismo no se sabría que hay que volver a pintarla.
    image: u64,
    what: What,
    /// De qué archivo es, si es de las grandes.
    file: u64,
    /// Lo que mide, en píxeles.
    size: (u32, u32),
    is_here: bool,
    photo: Option<(f32, f32)>,
    /// Lo que se sabe de las de un documento, si se ha preguntado eso.
    pages: Pages,
    /// Y lo que sabe Windows de él, si es eso lo que se ha preguntado.
    facts: Rc<[Fact]>,
    stamp: Stamp,
    /// Cuándo se hizo, en segundos desde 1970.
    made: u64,
    /// Hay que volver a pedirla.
    is_old: bool,
    /// En qué dibujo se usó por última vez.
    used: u32,
}

/// Una de las grandes que hace falta: cuál es, de qué archivo, de cuándo es él ahora, y si la que hay ya es esa.
struct Sought {
    id: u64,
    file: u64,
    stamp: Stamp,
    is_right: bool,
}

pub struct Album {
    /// Se enseña lo que hay dentro de los archivos.
    pub photos: bool,
    all: HashMap<u64, One>,
    /// Los tamaños que se han usado.
    sides: Vec<u32>,
    /// Lo que falta de lo que se ve, en el orden en que se ve.
    wanted: Vec<(Want, Stamp)>,
    marked: HashSet<u64>,
    /// Lo que se ha pedido y no ha llegado.
    asked: HashMap<u64, (Want, Stamp)>,
    /// Los tipos por los que ya se ha preguntado si tienen miniaturas.
    kinds: HashMap<String, bool>,
    /// Lo que se estaba haciendo cuando se cayó.
    doubts: HashSet<u64>,
    falls: u32,
    turn: u32,
    clock: u64,
    heard: f64,
    /// El último número que se ha dado a una.
    last: u64,
    /// Está abierta la vista rápida: lo que se ha visto en ella se guarda, por si se vuelve atrás.
    pub is_open: bool,
    /// Lo que se ha buscado en este dibujo de un archivo que se está mirando.
    seen: Vec<What>,
    /// Sobra alguna, porque ha llegado otra más nueva.
    is_spare: bool,
    /// Hay alguna que se puede guardar para otra vez.
    pub is_unsaved: bool,
}

/// Una imagen, mida lo que mida: de qué es y, de un tipo, su extensión y su nombre; de un archivo, su carpeta y
/// cómo se llama; de un programa, dónde está su icono.
#[derive(Hash)]
struct Key<'a>(What, &'a str, &'a str);

fn hash(of: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    of.hash(&mut h);
    h.finish()
}

impl Key<'_> {
    fn id(&self, side: u32) -> u64 {
        hash((self, side))
    }

    fn of(&self) -> String {
        match *self {
            Self(What::Kind, ext, _) => ext.into(),
            Self(What::App, _, icon) => icon.into(),
            Self(what, ..) if what.is_general() => String::new(),
            Self(_, "", path) => path.into(),
            Self(_, folder, name) => route::join(folder, name),
        }
    }
}

impl One {
    fn bytes(&self) -> usize {
        let dots = if self.is_here { self.size.0 as usize * self.size.1 as usize * 4 } else { 0 };
        self.facts.iter().fold(dots, |all, own| all + own.key.len() + own.name.len() + own.text.len())
    }
}

/// De lo que se ve, el archivo, si se puede abrir. Lo que está solo en la nube no: habría que bajarlo.
fn opens<'a>(p: &Piece<'a>) -> Option<&'a Item> {
    p.item.filter(|i| p.what == What::Kind && !i.odd && i.bits & AWAY == 0)
}

/// Lo que mide algo en un hueco, con su forma: solo se encoge lo que haga falta o, si crece, llega a sus orillas.
fn fit((w, h): (f32, f32), room: (u32, u32), grows: bool) -> (f32, f32) {
    let by = (room.0 as f32 / w).min(room.1 as f32 / h);
    let by = if grows { by } else { by.min(1.0) };
    ((w * by).round().max(1.0), (h * by).round().max(1.0))
}

impl Album {
    pub fn new(photos: bool) -> Self {
        Self {
            photos,
            all: HashMap::new(),
            sides: vec![],
            wanted: vec![],
            marked: HashSet::new(),
            asked: HashMap::new(),
            kinds: HashMap::new(),
            doubts: HashSet::new(),
            falls: 0,
            turn: 0,
            clock: 0,
            heard: 0.0,
            last: 0,
            is_open: false,
            seen: vec![],
            is_spare: false,
            is_unsaved: false,
        }
    }

    /// Se va a volver a dibujar todo lo que se ve. `clock`, los segundos desde 1970.
    pub fn begin(&mut self, clock: u64) {
        (self.turn, self.clock) = (self.turn.wrapping_add(1), clock);
        self.wanted.clear();
        self.marked.clear();
        self.seen.clear();
    }

    /// Busca algo de un archivo que se está mirando. Si falta o es de antes y se dice que se pida, lo apunta. Nada, si
    /// ese no se puede ver.
    fn seek(&mut self, what: What, p: &Piece, side: u32, asks: bool) -> Option<Sought> {
        let item = opens(p)?;
        if !self.seen.contains(&what) {
            self.seen.push(what);
        }
        let (key, stamp) = (Key(what, p.folder.unwrap_or_default(), p.name), (item.changed, item.size));
        let (id, turn) = (key.id(side), self.turn);
        let is_right = self.all.get_mut(&id).is_some_and(|o| {
            o.used = turn;
            o.stamp == stamp && !o.is_old
        });
        if asks && !is_right {
            self.want(id, &key, side, stamp);
        }
        Some(Sought { id, file: hash(key.of()), stamp, is_right })
    }

    /// La que se ve mientras llega una: la más grande de ese archivo que sea de ahora y de esas.
    fn like(&mut self, own: &Sought, is_such: impl Fn(What) -> bool) -> Option<&One> {
        let is_like = |o: &&mut One| o.is_here && o.stamp == own.stamp && o.file == own.file && is_such(o.what);
        let o = self.all.values_mut().filter(is_like).max_by_key(|o| o.size)?;
        o.used = self.turn;
        Some(o)
    }

    /// Lo que hay en un archivo, para verlo en grande en un hueco de tantos píxeles. Si falta y se dice que se pida, lo
    /// apunta.
    pub fn large(&mut self, p: &Piece, room: (u32, u32), asks: bool) -> Large {
        let what = What::Look(room.0, room.1);
        let Some(own) = self.seek(what, p, room.0.max(room.1), asks) else { return Large::Never };
        let part = (1.0, 1.0);
        match self.all.get(&own.id) {
            Some(o) if o.is_here => {
                let size = (o.size.0 as f32, o.size.1 as f32);
                return Large::Here { image: o.image, size, part, is_own: own.is_right };
            }
            Some(_) if own.is_right => return Large::Never,
            _ => {}
        }
        // La que se hizo para otro hueco. Si allí le sobraba sitio, es que no es más grande.
        if let Some(o) = self.like(&own, |what| matches!(what, What::Look(..)))
            && let What::Look(wide, high) = o.what
        {
            let (w, h) = o.size;
            let size = fit((w as f32, h as f32), room, w == wide || h == high);
            return Large::Here { image: o.image, size, part, is_own: false };
        }
        // O la pequeña, si se ve que lo es.
        let small = Key(What::Inside, p.folder.unwrap_or_default(), p.name);
        let ids: Vec<_> = self.sides.iter().map(|side| small.id(*side)).collect();
        let is_like = |id: &&u64| self.all.get(id).is_some_and(|o| o.is_here && o.stamp == own.stamp);
        let Some(id) = ids.iter().filter(is_like).max_by_key(|id| self.all[id].size) else { return Large::Soon };
        let o = self.all.get_mut(id).expect("se acaba de mirar");
        let part = o.photo.unwrap_or(part);
        let (is_whole, is_heavy) = (part.0 < 1.0 && part.1 < 1.0, own.stamp.1 >= u64::from(room.0 * room.1) / LIGHT);
        if !is_whole && !is_heavy {
            return Large::Soon;
        }
        o.used = self.turn;
        let size = fit((o.size.0 as f32 * part.0, o.size.1 as f32 * part.1), room, !is_whole);
        Large::Here { image: o.image, size, part, is_own: false }
    }

    /// Lo que miden las páginas de un documento. Si no se sabe, apunta que hay que preguntarlo.
    pub fn pages(&mut self, p: &Piece) -> Pages {
        let Some(own) = self.seek(What::Pages, p, 0, true) else { return Pages::Never };
        let known = self.all.get(&own.id).filter(|o| own.is_right || matches!(o.pages, Pages::Here(_)));
        known.map_or(Pages::Soon, |o| o.pages.clone())
    }

    /// Una de sus páginas, de tantos píxeles. Mientras llega, la que haya de otro tamaño.
    pub fn page(&mut self, p: &Piece, n: u32, (w, h): (u32, u32), asks: bool) -> Option<u64> {
        let own = self.seek(What::Page(n, w, h), p, w.max(h), asks)?;
        let is_this = |what| matches!(what, What::Page(own, ..) if own == n);
        self.image(own.id).or_else(|| self.like(&own, is_this).map(|o| o.image))
    }

    /// Lo que sabe Windows de un archivo. Nada, si aún no se sabe.
    pub fn facts(&mut self, p: &Piece, asks: bool) -> Option<Rc<[Fact]>> {
        let own = p.item.filter(|i| i.size > 0).and_then(|_| self.seek(What::Facts, p, 0, asks));
        own.map_or_else(|| Some(Rc::default()), |own| self.all.get(&own.id).map(|o| o.facts.clone()))
    }

    /// Windows hace una miniatura de lo que hay en ese archivo, y se enseña.
    pub fn shows(&mut self, p: &Piece, shelf: &mut dyn Shelf) -> bool {
        self.photos && opens(p).is_some_and(|i| i.size > 0) && self.has_inside(&p.kind.ext, shelf)
    }

    /// La que le toca ahora mismo a algo. Si falta la suya, apunta que hay que pedirla.
    pub fn of(&mut self, p: &Piece, scale: f32, shelf: &mut dyn Shelf) -> Option<Picture> {
        let side = ((p.side * scale).round() as u32).max(1);
        if !self.sides.contains(&side) {
            self.sides.push(side);
        }
        let ext = p.kind.ext.as_str();
        let own = if OWN.contains(&ext) {
            opens(p).map(|_| What::Own)
        } else {
            (p.side >= INSIDE && self.shows(p, shelf)).then_some(What::Inside)
        };
        let stamp = p.item.map_or(Stamp::default(), |i| (i.changed, i.size));
        let own = own.map(|what| Key(what, p.folder.unwrap_or_default(), p.name));
        let mut found = own.and_then(|key| self.one(&key, side, stamp, shelf));
        let general = match p.what {
            What::Kind => Key(What::Kind, ext, &p.kind.name),
            What::App => Key(What::App, "", p.name),
            what => Key(what, "", ""),
        };
        found = found.or_else(|| self.one(&general, side, Stamp::default(), shelf));
        if matches!(p.what, What::Known(_) | What::Disk(_)) {
            found = found.or_else(|| self.one(&Key(What::Folder, "", ""), side, Stamp::default(), shelf));
        }
        let is_lead = p.what == What::Kind && LEADS.contains(&ext);
        let arrow = if is_lead { self.one(&Key(What::Arrow, "", ""), side, Stamp::default(), shelf) } else { None };
        found.map(|(image, photo)| Picture { image, photo, over: arrow.map(|a| a.0) })
    }

    fn has_inside(&mut self, ext: &str, shelf: &mut dyn Shelf) -> bool {
        if let Some(has) = self.kinds.get(ext) {
            return *has;
        }
        let has = shelf.has_inside(ext);
        self.kinds.insert(ext.into(), has);
        has
    }

    fn one(&mut self, key: &Key, side: u32, stamp: Stamp, shelf: &mut dyn Shelf) -> Option<(u64, Option<(f32, f32)>)> {
        let (id, used) = (key.id(side), self.turn);
        if key.0.is_general()
            && !self.all.contains_key(&id)
            && let Some(made) = shelf.take(id, self.last + 1)
        {
            self.last += 1;
            let (image, is_old) = (self.last, made > self.clock || self.clock - made > DAY);
            let (what, size) = (key.0, (side, side));
            let (file, is_here, photo, pages, facts) = (0, true, None, Pages::Never, Rc::default());
            let one = One { image, what, file, size, is_here, photo, pages, facts, stamp, made, is_old, used };
            self.all.insert(id, one);
        }
        let known = self.all.get_mut(&id);
        let is_right = known.as_ref().is_some_and(|o| o.stamp == stamp && !o.is_old);
        if let Some(o) = known {
            o.used = used;
            if o.is_here {
                let found = (o.image, o.photo);
                if !is_right {
                    self.want(id, key, side, stamp);
                }
                return Some(found);
            }
        }
        if is_right {
            return None;
        }
        self.want(id, key, side, stamp);
        // La misma de otro tamaño, si no hay que agrandarla mucho: la que más se parezca.
        let others = self.sides.iter().filter(|s| side <= **s * 2).map(|s| (s.abs_diff(side), key.id(*s)));
        let (_, id) = others.filter(|(_, id)| self.image(*id).is_some()).min()?;
        let o = self.all.get_mut(&id)?;
        o.used = used;
        Some((o.image, o.photo))
    }

    fn want(&mut self, id: u64, key: &Key, side: u32, stamp: Stamp) {
        if !self.asked.contains_key(&id) && self.marked.insert(id) {
            self.wanted.push((Want { id, what: key.0, of: key.of(), side }, stamp));
        }
    }

    /// Lo que hay que pedir ya de lo que falta. Primero las grandes y después las que valen para muchos.
    pub fn asks(&mut self, now: f64) -> Vec<Want> {
        let mut wanted = std::mem::take(&mut self.wanted);
        if self.falls >= FALLS {
            return vec![];
        }
        wanted.sort_by_key(|w| (!w.0.what.is_large(), !w.0.what.is_general()));
        let mut out = vec![];
        for w in wanted {
            let is_large = w.0.what.is_large();
            let many = self.asked.values().filter(|a| a.0.what.is_large() == is_large).count();
            // Aquello por lo que se ha podido caer se pide solo, para saber si es por eso.
            let is_free = if self.doubts.contains(&w.0.id) {
                self.asked.is_empty()
            } else {
                many < if is_large { HANDS } else { MANY } && !self.asked.keys().any(|id| self.doubts.contains(id))
            };
            if is_free {
                self.heard = now;
                out.push(w.0.clone());
                self.asked.insert(w.0.id, w);
            } else {
                self.wanted.push(w);
            }
        }
        out
    }

    /// Lo que han contestado. Dice si hay que volver a dibujar; si no era de lo pedido, no.
    pub fn answer(&mut self, id: u64, got: Got, now: f64) -> bool {
        let Some((w, stamp)) = self.asked.remove(&id) else { return false };
        self.heard = now;
        self.doubts.remove(&id);
        let is_here = matches!(got, Got::Picture(_) | Got::Large(..));
        let (mut photo, mut size, mut pages, mut facts) = (None, (w.side, w.side), Pages::Never, Rc::default());
        match got {
            Got::Picture(part) => photo = part,
            Got::Large(wide, high) => size = (wide, high),
            Got::Pages(all) if !all.is_empty() => {
                // También si no es ni un número.
                let real = |v: f32| if v >= 1.0 { v.min(PAGE) } else { 1.0 };
                pages = Pages::Here(all.into_iter().map(|(w, h)| (real(w), real(h))).collect());
            }
            Got::Locked => pages = Pages::Locked,
            Got::Facts(all) => facts = all.into(),
            Got::Pages(_) | Got::Nothing => {}
        }
        let was = self.image(id).is_some();
        self.is_unsaved |= w.what.is_general() && is_here;
        self.is_spare |= was;
        self.last += 1;
        let (image, what, made, used) = (self.last, w.what, self.clock, self.turn);
        let file = if what.is_large() { hash(w.of) } else { 0 };
        let one = One { image, what, file, size, is_here, photo, pages, facts, stamp, made, is_old: false, used };
        self.all.insert(id, one);
        is_here || was || what.is_large()
    }

    /// El número con que se dibuja una, si se tiene.
    pub fn image(&self, id: u64) -> Option<u64> {
        self.all.get(&id).filter(|o| o.is_here).map(|o| o.image)
    }

    /// Los de todas las que se tienen.
    pub fn images(&self) -> HashSet<u64> {
        self.all.values().filter(|o| o.is_here).map(|o| o.image).collect()
    }

    /// Olvida las que hace más que no se ven, si son muchas. Con la vista rápida cerrada, de las grandes solo se quedan
    /// las que se ven y las que son como ellas. Dice si ha olvidado alguna.
    pub fn trim(&mut self) -> bool {
        let was = self.all.len();
        self.all
            .retain(|_, o| self.is_open || !o.what.is_large() || o.used == self.turn || self.seen.contains(&o.what));
        let old = self.all.iter().filter(|(_, o)| o.used != self.turn);
        let mut old: Vec<_> = old.map(|(id, o)| (self.turn.wrapping_sub(o.used), *id, o.bytes())).collect();
        old.sort_unstable();
        let (mut many, mut bytes) = (COUNT.saturating_sub(self.all.len() - old.len()), MOST);
        for (_, id, own) in old {
            if many == 0 || own > bytes {
                self.all.remove(&id);
            } else {
                (many, bytes) = (many - 1, bytes - own);
            }
        }
        std::mem::take(&mut self.is_spare) || self.all.len() != was
    }

    /// Quien las hace se ha caído, o no contesta. Lo que tenía a medias se vuelve a pedir de una en una, y con la
    /// que se caiga otra vez se queda sin ella.
    pub fn lost(&mut self, now: f64) {
        if self.asked.is_empty() {
            return;
        }
        (self.falls, self.heard) = (self.falls + 1, now);
        if let [id] = self.asked.keys().copied().collect::<Vec<_>>()[..]
            && self.doubts.contains(&id)
        {
            self.answer(id, Got::Nothing, now);
        }
        self.doubts.extend(self.asked.drain().map(|(id, _)| id));
    }

    /// Hay que volver a mirarlo todo. Lo que se tiene se sigue enseñando mientras tanto.
    pub fn renew(&mut self) {
        self.all.retain(|_, o| o.is_here || o.what == What::Facts || matches!(o.pages, Pages::Here(_)));
        self.all.values_mut().for_each(|o| o.is_old = true);
        self.kinds.clear();
        self.doubts.clear();
        self.falls = 0;
    }

    /// Falta que contesten a algo.
    pub fn is_waiting(&self) -> bool {
        !self.asked.is_empty()
    }

    /// Hasta cuándo hay que esperar a quien las hace. Después, si tiene algo a medias no va a contestar; si no, ya
    /// no hace falta.
    pub fn until(&self) -> f64 {
        self.heard + if self.is_waiting() { STUCK } else { REST }
    }

    /// Para las pruebas: cuántas hay en el último dibujo, cuántas de ellas son fotos y cuántas faltan.
    pub fn tally(&self) -> [usize; 3] {
        let used: Vec<_> = self.all.values().filter(|o| o.is_here && o.used == self.turn).collect();
        [used.len(), used.iter().filter(|o| o.photo.is_some()).count(), self.wanted.len() + self.asked.len()]
    }

    /// Las que valen para otra vez: cuál es, el número con que se dibuja y cuándo se hizo.
    pub fn general(&self) -> impl Iterator<Item = (u64, u64, u64)> {
        self.all.iter().filter(|(_, o)| o.what.is_general() && o.is_here).map(|(id, o)| (*id, o.image, o.made))
    }
}

// ------------------------------------------------------------------ guardarlas

/// Cómo empieza el archivo. Detrás van cuántas hay, dónde está cada una y, seguidas, todas. Si cambia lo que
/// distingue a una de otra, tiene que cambiar.
const MARK: [u8; 8] = *b"TESICON1";
const START: usize = MARK.len() + 4;
const SLOT: usize = 32;
/// Cuántas se guardan como mucho, lo que ocupan y lo que duran sin que se vuelvan a hacer.
const KEPT: usize = 1000;
const KEPT_BYTES: usize = 4 << 20;
const KEPT_LONG: u64 = 30 * DAY;
/// Lo que hay que leer del archivo para saber cuáles tiene.
const HEAD: usize = START + KEPT * SLOT;
/// Lo más que mide una de lado.
const LARGEST: u32 = 1024;

/// Una guardada: cuándo se hizo, lo que mide de lado, en qué byte del archivo empieza y la cuenta de cómo era.
struct Slot {
    made: u64,
    sum: u64,
    side: u32,
    at: u32,
}

fn sum(id: u64, made: u64, side: u32, dots: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    (id, made, side, dots).hash(&mut h);
    h.finish()
}

fn long(side: u32) -> usize {
    side as usize * side as usize * 4
}

/// Un archivo hecho con [`pack`]. Se lee de una en una, según hacen falta.
pub struct Kept<F> {
    file: F,
    slots: HashMap<u64, Slot>,
}

impl<F: Read + Seek> Kept<F> {
    /// Si no es de los de aquí, o está estropeado, no hay ninguna.
    pub fn new(mut file: F) -> Self {
        let mut head = vec![];
        let _ = (&mut file).take(HEAD as u64).read_to_end(&mut head);
        let number = |at: usize| Some(u64::from_le_bytes(*head.get(at..)?.first_chunk()?));
        let small = |at: usize| Some(u32::from_le_bytes(*head.get(at..)?.first_chunk()?));
        let many = small(MARK.len()).filter(|n| head.starts_with(&MARK) && *n as usize <= KEPT);
        let slot = |i: usize| {
            let at = START + i * SLOT;
            let [made, sum] = [number(at + 8)?, number(at + 16)?];
            Some((number(at)?, Slot { made, sum, side: small(at + 24)?, at: small(at + 28)? }))
        };
        let slots = (0..many.unwrap_or(0) as usize).filter_map(slot).collect();
        Self { file, slots }
    }

    /// Una y cuándo se hizo, si está y sigue como se guardó.
    pub fn read(&mut self, id: u64) -> Option<(u64, Pixels)> {
        let s = self.slots.get(&id).filter(|s| (1..=LARGEST).contains(&s.side))?;
        let mut data = vec![0; long(s.side)];
        self.file.seek(SeekFrom::Start(s.at.into())).ok()?;
        self.file.read_exact(&mut data).ok()?;
        (sum(id, s.made, s.side, &data) == s.sum).then_some((s.made, Pixels { side: s.side, data }))
    }

    pub fn all(&mut self) -> Vec<(u64, u64, Rc<Pixels>)> {
        let ids: Vec<_> = self.slots.keys().copied().collect();
        let one = |id| self.read(id).map(|(made, p)| (id, made, Rc::new(p)));
        ids.into_iter().filter_map(one).collect()
    }
}

/// Lo que se guarda de todas estas: el número de cada una, cuándo se hizo y ella. Las más nuevas, y sin repetir.
pub fn pack(mut all: Vec<(u64, u64, Rc<Pixels>)>, clock: u64) -> Vec<u8> {
    let (mut seen, mut bytes) = (HashSet::new(), 0);
    all.sort_by_key(|(_, made, _)| std::cmp::Reverse(*made));
    all.retain(|(id, made, p)| {
        let is_good = p.side > 0 && p.data.len() == long(p.side) && clock.saturating_sub(*made) <= KEPT_LONG;
        let is_new = is_good && seen.insert(*id);
        bytes += if is_new { p.data.len() } else { 0 };
        is_new && bytes <= KEPT_BYTES
    });
    all.truncate(KEPT);
    let mut out = [&MARK[..], &(all.len() as u32).to_le_bytes()].concat();
    let mut at = START + all.len() * SLOT;
    for (id, made, p) in &all {
        out.extend([*id, *made, sum(*id, *made, p.side, &p.data)].iter().flat_map(|n| n.to_le_bytes()));
        out.extend([p.side, at as u32].iter().flat_map(|n| n.to_le_bytes()));
        at += p.data.len();
    }
    all.iter().for_each(|(.., p)| out.extend(&p.data));
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::folder::tests::{file, folder, listing};
    use crate::folder::{Kind, Listing, Raw};
    use crate::text::tests::Dice;
    use std::cell::RefCell;
    use std::io::Cursor;

    /// Nada guardado de otra vez.
    struct Empty;

    impl Shelf for Empty {
        fn take(&mut self, _: u64, _: u64) -> Option<u64> {
            None
        }
        fn has_inside(&mut self, ext: &str) -> bool {
            ext != "txt"
        }
    }

    const NOW: u64 = 1_800_000_000;
    const HERE: &str = r"C:\uno";

    /// Una carpeta que se ve entera.
    struct Desk {
        a: Album,
        list: Listing,
        folder: &'static str,
        side: f32,
        scale: f32,
        now: f64,
        shelf: Box<dyn Shelf>,
        /// Lo pedido y sin contestar.
        asked: Vec<Want>,
        /// Los números con que se ha dibujado alguna vez.
        images: HashSet<u64>,
    }

    /// Cuál es la que se dibuja con un número.
    fn which(a: &Album, image: u64) -> u64 {
        *a.all.iter().find(|(_, o)| o.is_here && o.image == image).unwrap().0
    }

    fn piece<'a>(l: &'a Listing, folder: &'a str, i: u32, side: f32) -> Piece<'a> {
        let what = if l.is_folder(i) { What::Folder } else { What::Kind };
        Piece { folder: Some(folder), name: l.name(i), what, item: Some(l.at(i)), kind: l.kind(i), side }
    }

    impl Desk {
        fn new(all: &[Raw], side: f32) -> Self {
            Self {
                a: Album::new(true),
                list: listing(all),
                folder: HERE,
                side,
                scale: 1.0,
                now: 0.0,
                shelf: Box::new(Empty),
                asked: vec![],
                images: HashSet::new(),
            }
        }

        /// Lo que se ve de cada uno, con cuál es cada imagen y no su número.
        fn draw(&mut self) -> Vec<Option<Picture>> {
            self.draw_some(0..self.list.len() as u32)
        }

        fn draw_some(&mut self, some: std::ops::Range<u32>) -> Vec<Option<Picture>> {
            let (all, of) = (self.paint(some), |image| which(&self.a, image));
            let one = |p: Picture| Picture { image: of(p.image), over: p.over.map(of), ..p };
            all.into_iter().map(|p| p.map(one)).collect()
        }

        /// Lo mismo, con los números.
        fn paint(&mut self, some: std::ops::Range<u32>) -> Vec<Option<Picture>> {
            self.a.is_open = false;
            self.a.begin(NOW);
            let of = |i| {
                let p = piece(&self.list, self.folder, i, self.side);
                self.a.of(&p, self.scale, &mut *self.shelf)
            };
            let all = some.map(of).collect();
            self.ask();
            all
        }

        /// Un dibujo en el que se ve uno, con la vista rápida abierta o cerrada.
        fn turn<T>(&mut self, is_open: bool, i: u32, see: impl FnOnce(&mut Album, &Piece) -> T) -> T {
            self.a.is_open = is_open;
            self.a.begin(NOW);
            let got = see(&mut self.a, &piece(&self.list, self.folder, i, self.side));
            self.ask();
            got
        }

        /// Uno en grande, en un hueco de esos píxeles.
        fn large(&mut self, i: u32, room: (u32, u32), asks: bool) -> Large {
            self.turn(true, i, |a, p| a.large(p, room, asks))
        }

        /// Lo que miden las páginas de uno.
        fn pages(&mut self, i: u32) -> Pages {
            self.turn(true, i, |a, p| a.pages(p))
        }

        /// Una de sus páginas, de esos píxeles.
        fn page(&mut self, i: u32, n: u32, size: (u32, u32), asks: bool) -> Option<u64> {
            self.turn(true, i, |a, p| a.page(p, n, size, asks))
        }

        /// Lo que sabe Windows de uno.
        fn facts(&mut self, i: u32, asks: bool) -> Option<Rc<[Fact]>> {
            self.turn(false, i, |a, p| a.facts(p, asks))
        }

        fn ask(&mut self) {
            self.asked.extend(self.a.asks(self.now));
            let many = |is_large| self.asked.iter().filter(|w| w.what.is_large() == is_large).count();
            assert!(many(false) <= MANY && many(true) <= HANDS);
        }

        /// Lo pedido, como se lee.
        fn says(&self) -> Vec<String> {
            let of = |w: &Want| match w.what {
                What::Kind => format!(".{} {}", w.of, w.side),
                What::Own | What::Inside => format!("{:?} {} {}", w.what, route::name(&w.of), w.side),
                What::Look(wide, high) => format!("{} {wide}×{high} {}", route::name(&w.of), w.side),
                What::Pages => format!("{} páginas", route::name(&w.of)),
                What::Facts => format!("{} datos", route::name(&w.of)),
                What::Page(n, wide, high) => format!("{} {n} {wide}×{high} {}", route::name(&w.of), w.side),
                what => format!("{what:?} {}", w.side),
            };
            self.asked.iter().map(of).collect()
        }

        /// Contesta a lo primero que se pidió. Dice si hay que volver a dibujar.
        fn answer(&mut self, got: Got) -> bool {
            let id = self.asked.remove(0).id;
            let again = self.a.answer(id, got, self.now);
            if let Some(image) = self.a.image(id) {
                assert!(self.images.insert(image), "con ese ya se ha dibujado otra");
            }
            self.ask();
            again
        }

        /// Contesta a todo que aquí está hasta que no se pide nada más.
        fn finish(&mut self) -> Vec<Option<Picture>> {
            loop {
                let all = self.draw();
                if self.asked.is_empty() {
                    return all;
                }
                while !self.asked.is_empty() {
                    self.answer(Got::Picture(None));
                }
            }
        }
    }

    fn sized(name: &str, changed: i64) -> Raw<'_> {
        Raw { size: 5, changed, ..file(name) }
    }

    /// Una foto de cuatro megas.
    fn photo(name: &str) -> Raw<'_> {
        Raw { size: 4 << 20, changed: 1, ..file(name) }
    }

    const ROOM: (u32, u32) = (900, 500);

    /// La suya, que mide eso.
    fn own(image: u64, w: f32, h: f32) -> Large {
        Large::Here { image, size: (w, h), part: (1.0, 1.0), is_own: true }
    }

    /// Otra que se parece, mientras llega la suya.
    fn other(image: u64, w: f32, h: f32) -> Large {
        Large::Here { image, size: (w, h), part: (1.0, 1.0), is_own: false }
    }

    #[test]
    fn verla_en_grande() {
        let mut d = Desk::new(&[photo("a.jpg"), photo("b.jpg"), folder("c")], 16.0);
        // Aunque en la lista solo se vean los iconos.
        d.a = Album::new(false);
        assert_eq!((d.large(0, ROOM, false), d.says()), (Large::Soon, vec![]));
        assert_eq!((d.large(0, ROOM, true), d.says()), (Large::Soon, vec!["a.jpg 900×500 900".into()]));
        assert_eq!(d.asked[0].of, r"C:\uno\a.jpg");
        assert_eq!((d.large(0, ROOM, true), d.asked.len()), (Large::Soon, 1));
        assert!(d.answer(Got::Large(750, 500)));
        assert_eq!(d.large(0, ROOM, true), own(1, 750.0, 500.0));
        assert_eq!((d.large(0, ROOM, false), d.asked.len()), (own(1, 750.0, 500.0), 0));
        // La de una que no se puede ver no se vuelve a pedir. Hay que dibujar otra cosa en su lugar.
        d.large(1, ROOM, true);
        assert!(d.answer(Got::Nothing));
        assert_eq!([true, false].map(|asks| d.large(1, ROOM, asks)), [Large::Never; 2]);
        assert_eq!((d.large(2, ROOM, true), d.says()), (Large::Never, vec![]));
        // Lo que solo está en la nube y lo de nombre raro, tampoco.
        let mut d = Desk::new(&[Raw { bits: AWAY, ..photo("a.jpg") }, Raw { odd: true, ..photo("b.jpg ") }], 16.0);
        assert_eq!([0, 1].map(|i| d.large(i, ROOM, true)), [Large::Never; 2]);
        assert_eq!(d.says(), Vec::<String>::new());
    }

    /// Si cambia mientras se ve, se sigue viendo como estaba hasta que llega la nueva.
    #[test]
    fn una_grande_que_cambia() {
        let mut d = Desk::new(&[photo("a.jpg")], 16.0);
        d.large(0, ROOM, true);
        d.answer(Got::Large(750, 500));
        d.list = listing(&[Raw { changed: 2, ..photo("a.jpg") }]);
        assert_eq!((d.large(0, ROOM, true), d.says()), (other(1, 750.0, 500.0), vec!["a.jpg 900×500 900".into()]));
        d.answer(Got::Large(300, 500));
        assert_eq!((d.large(0, ROOM, true), d.asked.len()), (own(2, 300.0, 500.0), 0));
        // Ahora está rota, y luego se arregla.
        for (changed, got, want) in [(3, Got::Nothing, Large::Never), (4, Got::Large(900, 100), own(4, 900.0, 100.0))] {
            d.list = listing(&[Raw { changed, ..photo("a.jpg") }]);
            d.large(0, ROOM, true);
            d.answer(got);
            assert_eq!(d.large(0, ROOM, true), want);
        }
    }

    /// Mientras llega la suya, la de otro hueco o la pequeña, estiradas.
    #[test]
    fn una_grande_antes_de_que_llegue() {
        let mut d = Desk::new(&[photo("a.jpg"), photo("b.jpg"), Raw { size: 9000, ..photo("c.jpg") }], 96.0);
        d.large(0, ROOM, true);
        d.answer(Got::Large(750, 500));
        // Al hacer la ventana más grande o más pequeña.
        for (room, w, h) in [((1200, 1000), 1200.0, 800.0), ((300, 500), 300.0, 200.0), ((751, 501), 751.0, 501.0)] {
            assert_eq!(d.large(0, room, false), other(1, w, h), "{room:?}");
        }
        assert_eq!(d.says(), Vec::<String>::new());
        // La que en su hueco no llegaba a ninguna orilla es que no es más grande.
        d.large(1, ROOM, true);
        d.answer(Got::Large(300, 200));
        assert_eq!(d.large(1, (1200, 1000), false), other(2, 300.0, 200.0));
        assert_eq!(d.large(1, (150, 1000), false), other(2, 150.0, 100.0));

        // La de los iconos: la más grande que haya.
        let mut d = Desk::new(&[photo("a.jpg"), Raw { size: 9000, ..photo("b.jpg") }], 96.0);
        for (side, part) in [(96.0, (1.0, 0.5)), (128.0, (1.0, 0.75)), (48.0, (1.0, 0.5))] {
            d.side = side;
            d.draw();
            while !d.asked.is_empty() {
                let is_inside = d.asked[0].what == What::Inside;
                d.answer(Got::Picture(is_inside.then_some(part)));
            }
        }
        let small = |d: &Desk, i: u32| {
            let id = Key(What::Inside, HERE, d.list.name(i)).id(128);
            d.a.image(id).unwrap()
        };
        let (a, b) = (small(&d, 0), small(&d, 1));
        let small_one = |size, part| Large::Here { image: a, size, part, is_own: false };
        assert_eq!(d.large(0, ROOM, false), small_one((667.0, 500.0), (1.0, 0.75)));
        // La de un archivo que ocupa poco también será pequeña: estirarla y encogerla al llegar se vería mal.
        assert_eq!((d.large(1, ROOM, false), d.a.images().contains(&b)), (Large::Soon, true));
        // Si no llenaba el suyo, es así de grande.
        let mut d = Desk::new(&[Raw { size: 900, ..photo("a.jpg") }], 128.0);
        d.draw();
        d.answer(Got::Picture(None));
        d.answer(Got::Picture(Some((0.5, 0.25))));
        let a = small(&d, 0);
        let small_one = |size, part| Large::Here { image: a, size, part, is_own: false };
        assert_eq!(d.large(0, ROOM, false), small_one((64.0, 32.0), (0.5, 0.25)));
        // Y si ha cambiado, ya no es esa.
        d.list = listing(&[Raw { size: 901, ..photo("a.jpg") }]);
        assert_eq!(d.large(0, ROOM, false), Large::Soon);
    }

    fn measure(all: &[(f32, f32)]) -> Pages {
        Pages::Here(all.into())
    }

    #[test]
    fn lo_que_miden_las_paginas() {
        let away = Raw { bits: AWAY, ..photo("e.pdf") };
        let mut d = Desk::new(&[photo("a.pdf"), photo("b.pdf"), photo("c.pdf"), photo("d.pdf"), away], 16.0);
        assert_eq!((d.pages(0), d.says()), (Pages::Soon, vec!["a.pdf páginas".into()]));
        assert_eq!((d.pages(0), d.asked.len(), d.asked[0].of.as_str()), (Pages::Soon, 1, r"C:\uno\a.pdf"));
        // Lo que no puede ser se deja en lo que más se parezca.
        assert!(d.answer(Got::Pages(vec![(800.0, 1100.0), (f32::NAN, -3.0), (0.0, 1e9)])));
        assert_eq!((d.pages(0), d.asked.len()), (measure(&[(800.0, 1100.0), (1.0, 1.0), (1.0, 20_000.0)]), 0));
        for (i, got, want) in
            [(1, Got::Nothing, Pages::Never), (2, Got::Locked, Pages::Locked), (3, Got::Pages(vec![]), Pages::Never)]
        {
            d.pages(i);
            assert!(d.answer(got));
            assert_eq!((d.pages(i), d.asked.len()), (want, 0));
        }
        assert_eq!((d.pages(4), d.asked.len()), (Pages::Never, 0));
        // Al mirarlo todo otra vez se siguen sabiendo mientras tanto.
        d.a.renew();
        assert_eq!((d.pages(0) == Pages::Soon, d.says()), (false, vec!["a.pdf páginas".into()]));
        assert_eq!(d.pages(2), Pages::Soon);
    }

    #[test]
    fn las_paginas_que_se_ven() {
        let mut d = Desk::new(&[photo("a.pdf"), photo("b.pdf")], 16.0);
        assert_eq!((d.page(0, 0, (800, 1100), false), d.says()), (None, vec![]));
        assert_eq!((d.page(0, 0, (800, 1100), true), d.says()), (None, vec!["a.pdf 0 800×1100 1100".into()]));
        assert_eq!((d.page(0, 0, (800, 1100), true), d.asked[0].of.as_str()), (None, r"C:\uno\a.pdf"));
        assert!(d.answer(Got::Large(800, 1100)));
        assert_eq!((d.page(0, 0, (800, 1100), true), d.asked.len()), (Some(1), 0));
        // Mientras llega la de otro tamaño, esa. La de otra página o la de otro documento no valen.
        assert_eq!((d.page(0, 0, (400, 550), true), d.says()), (Some(1), vec!["a.pdf 0 400×550 550".into()]));
        assert_eq!([d.page(0, 1, (800, 1100), false), d.page(1, 0, (800, 1100), false)], [None; 2]);
        d.answer(Got::Large(400, 550));
        assert_eq!((d.page(0, 0, (400, 550), true), d.asked.len()), (Some(2), 0));
        // De varias, la más grande: se ve mejor.
        assert_eq!(d.page(0, 0, (500, 700), false), Some(1));
        // Ni una página se enseña como si fuera una foto, ni al revés.
        assert_eq!(d.large(0, ROOM, false), Large::Soon);
        d.large(1, ROOM, true);
        d.answer(Got::Large(900, 500));
        assert_eq!(d.page(1, 0, (800, 1100), false), None);
        // La que no se puede pintar no se vuelve a pedir.
        d.page(0, 1, (800, 1100), true);
        assert!(d.answer(Got::Nothing));
        assert_eq!((d.page(0, 1, (800, 1100), true), d.asked.len()), (None, 0));
    }

    /// Si cambia mientras se ve, se sigue viendo como estaba hasta que se sabe cómo es ahora.
    #[test]
    fn un_documento_que_cambia() {
        let mut d = Desk::new(&[photo("a.pdf")], 16.0);
        d.pages(0);
        d.answer(Got::Pages(vec![(800.0, 1100.0)]));
        d.page(0, 0, (800, 1100), true);
        d.answer(Got::Large(800, 1100));
        d.list = listing(&[Raw { changed: 2, ..photo("a.pdf") }]);
        assert_eq!((d.pages(0), d.says()), (measure(&[(800.0, 1100.0)]), vec!["a.pdf páginas".into()]));
        d.answer(Got::Pages(vec![(500.0, 300.0)]));
        assert_eq!((d.pages(0), d.asked.len()), (measure(&[(500.0, 300.0)]), 0));
        assert_eq!((d.page(0, 0, (800, 1100), true), d.says()), (Some(2), vec!["a.pdf 0 800×1100 1100".into()]));
        d.answer(Got::Large(800, 1100));
        assert_eq!((d.page(0, 0, (800, 1100), true), d.asked.len()), (Some(4), 0));
        // La de otro tamaño, si es de antes, ya no vale.
        d.list = listing(&[Raw { changed: 3, ..photo("a.pdf") }]);
        assert_eq!(d.page(0, 0, (400, 550), false), None);
        // A medio escribir no se puede abrir, y cuando está entero, sí.
        d.pages(0);
        d.answer(Got::Nothing);
        assert_eq!(d.pages(0), Pages::Never);
        d.list = listing(&[Raw { changed: 4, ..photo("a.pdf") }]);
        assert_eq!(d.pages(0), Pages::Soon);
    }

    /// Las que se ven se quedan todas, y al dejar de verse el documento no queda nada de él.
    #[test]
    fn las_paginas_se_sueltan() {
        let mut d = Desk::new(&[photo("a.pdf"), photo("b.jpg")], 16.0);
        d.pages(0);
        d.answer(Got::Pages(vec![(1000.0, 1000.0); 9]));
        let see = |d: &mut Desk, all: std::ops::Range<u32>| {
            d.turn(true, 0, |a, p| {
                a.pages(p);
                all.for_each(|n| _ = a.page(p, n, (1000, 1000), true));
            });
            while !d.asked.is_empty() {
                d.answer(Got::Large(1000, 1000));
            }
            d.a.trim();
            d.a.images().len()
        };
        // Cuatro que se ven ocupan más de lo que se guarda de las que no.
        assert_eq!([see(&mut d, 0..4), see(&mut d, 0..4)], [4, 4]);
        // Y de las de antes, dos.
        assert_eq!([see(&mut d, 5..6), see(&mut d, 5..6)], [3, 3]);
        assert!(matches!(d.pages(0), Pages::Here(_)));
        d.draw();
        assert!(d.a.trim());
        assert_eq!((d.a.images().len(), d.pages(0)), (0, Pages::Soon));
    }

    fn fact(key: &str, text: &str) -> Fact {
        Fact { key: key.into(), name: key.into(), text: text.into() }
    }

    #[test]
    fn lo_que_sabe_windows_de_un_archivo() {
        let (away, odd) = (Raw { bits: AWAY, ..photo("d.jpg") }, Raw { odd: true, ..photo("e.jpg ") });
        let mut d = Desk::new(&[photo("a.jpg"), photo("b.jpg"), folder("c"), away, odd, file("f.jpg")], 16.0);
        assert_eq!((d.facts(0, false), d.says()), (None, vec![]));
        assert_eq!((d.facts(0, true), d.says()), (None, vec!["a.jpg datos".into()]));
        assert_eq!((d.facts(0, true), d.asked.len(), d.asked[0].of.as_str()), (None, 1, r"C:\uno\a.jpg"));
        let all: Rc<[_]> = [fact("Title", "Mar"), fact("Author", "Ana")].into();
        assert!(d.answer(Got::Facts(all.to_vec())));
        assert_eq!((d.facts(0, true), d.asked.len()), (Some(all.clone()), 0));
        // Del que no se sabe nada no se vuelve a preguntar. De los que no se pueden abrir y del que está vacío, nunca.
        let none: Option<Rc<[Fact]>> = Some(Rc::default());
        d.facts(1, true);
        assert!(d.answer(Got::Nothing));
        for i in 1..6 {
            assert_eq!((d.facts(i, true), d.asked.len()), (none.clone(), 0), "{i}");
        }
        // Si cambia, se lee lo de antes hasta que llega lo de ahora.
        d.list = listing(&[Raw { changed: 2, ..photo("a.jpg") }]);
        assert_eq!((d.facts(0, true), d.says()), (Some(all), vec!["a.jpg datos".into()]));
        d.answer(Got::Facts(vec![fact("Title", "Luna")]));
        let all = Some(Rc::from([fact("Title", "Luna")]));
        assert_eq!((d.facts(0, true), d.asked.len()), (all.clone(), 0));
        // Y al mirarlo todo otra vez.
        d.a.renew();
        assert_eq!((d.facts(0, true), d.says()), (all, vec!["a.jpg datos".into()]));
        d.answer(Got::Facts(vec![]));
        assert_eq!((d.facts(0, true), d.asked.len()), (none, 0));
    }

    /// Las del panel de detalles se guardan mientras él siga igual. Las de la vista rápida, mientras está abierta.
    #[test]
    fn lo_del_panel_y_lo_de_la_vista_rapida() {
        const HALL: (u32, u32) = (300, 200);
        let names: Vec<_> = (0..4).map(|i| format!("{i}.jpg")).collect();
        let all: Vec<_> = names.iter().map(|n| photo(n)).collect();
        let mut d = Desk::new(&all, 16.0);
        // Lo que se tiene después de ver uno en el panel, y en la vista rápida si se dice en qué hueco.
        let see = |d: &mut Desk, i: u32, hall: (u32, u32), room: Option<(u32, u32)>| {
            for _ in 0..2 {
                d.turn(room.is_some(), i, |a, p| {
                    a.facts(p, true);
                    a.large(p, hall, true);
                    if let Some(room) = room {
                        a.large(p, room, true);
                    }
                });
                while let Some(w) = d.asked.first() {
                    let got = match w.what {
                        What::Look(w, h) => Got::Large(w, h),
                        _ => Got::Facts(vec![fact("Title", "Mar")]),
                    };
                    d.answer(got);
                }
                d.a.trim();
            }
            let mut all: Vec<_> = d.a.all.values().map(|o| o.what).collect();
            all.sort_by_key(|what| format!("{what:?}"));
            all
        };
        let (facts, hall, room) = (What::Facts, What::Look(300, 200), What::Look(900, 500));
        assert_eq!(see(&mut d, 0, HALL, None), [facts, hall]);
        assert_eq!(see(&mut d, 1, HALL, None), [facts, facts, hall, hall]);
        assert_eq!(see(&mut d, 1, HALL, Some(ROOM)), [facts, facts, hall, hall, room]);
        let both = [facts, facts, facts, hall, hall, hall, room, room];
        assert_eq!(see(&mut d, 2, HALL, Some(ROOM)), both);
        // Con la vista rápida abierta en algo que no se ve en grande, las suyas siguen ahí.
        d.turn(true, 2, |a, p| _ = a.facts(p, true));
        assert!(!d.a.trim());
        // Al cerrarla se sueltan, y al cambiar el panel de ancho las de antes.
        assert_eq!(see(&mut d, 2, HALL, None), both[..6]);
        assert_eq!(see(&mut d, 2, (200, 200), None), [facts, facts, facts, What::Look(200, 200)]);
        // Y sin panel, todo.
        let many = |d: &Desk| d.a.all.values().filter(|o| o.what.is_large()).count();
        d.finish();
        assert!(d.a.trim());
        assert_eq!(many(&d), 0);
        // Lo que se sabe de muchos también ocupa.
        let names: Vec<_> = (0..100).map(|i| format!("{i}.mp3")).collect();
        d.list = listing(&names.iter().map(|n| photo(n)).collect::<Vec<_>>());
        for i in 0..100 {
            d.facts(i, true);
            d.answer(Got::Facts(vec![fact("Comment", &"a".repeat(1 << 20))]));
            d.a.trim();
        }
        assert_eq!(many(&d), 8);
    }

    /// De los que hay miniatura, aunque en la lista solo se vean los iconos.
    #[test]
    fn de_cuales_se_puede_ver_lo_que_hay_dentro() {
        let away = Raw { bits: AWAY, ..photo("c.jpg") };
        let all = [photo("a.jpg"), photo("b.txt"), away, file("d.jpg"), Raw { odd: true, ..photo("e.jpg ") }];
        let mut d = Desk::new(&[&all[..], &[folder("f.jpg"), photo("g.jpg")]].concat(), 16.0);
        let mut shows = |photos: bool| -> Vec<bool> {
            d.a.photos = photos;
            (0..7).map(|i| d.a.shows(&piece(&d.list, HERE, i, 16.0), &mut Empty)).collect()
        };
        assert_eq!(shows(true), [true, false, false, false, false, false, true]);
        assert_eq!(shows(false), [false; 7]);
    }

    /// Van antes que las pequeñas, y no esperan a que se acaben.
    #[test]
    fn las_grandes_primero() {
        let names: Vec<_> = (0..20).map(|i| format!("{i}.jpg")).collect();
        let all: Vec<_> = names.iter().map(|n| photo(n)).collect();
        let mut d = Desk::new(&all, 96.0);
        d.draw();
        assert_eq!(d.asked.len(), MANY);
        d.large(3, ROOM, true);
        assert_eq!((d.asked.len(), d.says().pop().unwrap()), (MANY + 1, "3.jpg 900×500 900".into()));
        // De una vez, las que se hacen a la vez.
        d.asked.clear();
        d.a = Album::new(true);
        d.a.begin(NOW);
        for i in 0..4 {
            d.a.of(&piece(&d.list, HERE, i, 96.0), 1.0, &mut Empty);
            d.a.large(&piece(&d.list, HERE, i, 96.0), ROOM, true);
        }
        d.ask();
        let of = |i: u32| format!("{i}.jpg 900×500 900");
        assert_eq!(d.says()[..3], [of(0), of(1), ".jpg 96".into()]);
        assert_eq!(d.asked.len(), HANDS + 5);
        d.answer(Got::Large(900, 500));
        assert_eq!(d.says().pop().unwrap(), of(2));
    }

    /// La que se ve mientras llega la suya no se suelta, por grande que sea.
    #[test]
    fn la_que_hace_de_otra_se_queda() {
        let mut d = Desk::new(&[photo("a.jpg")], 16.0);
        d.large(0, (3000, 2000), true);
        d.answer(Got::Large(3000, 2000));
        for _ in 0..3 {
            assert_eq!(d.large(0, (300, 200), false), other(1, 300.0, 200.0));
            d.a.trim();
        }
    }

    /// Ocupan mucho: se sueltan en cuanto no se ve ninguna.
    #[test]
    fn las_grandes_se_sueltan() {
        let names: Vec<_> = (0..9).map(|i| format!("{i}.jpg")).collect();
        let all: Vec<_> = names.iter().map(|n| photo(n)).collect();
        let mut d = Desk::new(&all, 16.0);
        d.draw();
        d.answer(Got::Picture(None));
        for i in 0..9 {
            d.large(i, (2000, 1000), true);
            d.answer(Got::Large(1000, 1000));
            assert!(matches!(d.large(i, (2000, 1000), true), Large::Here { .. }));
            d.a.trim();
            // La que se ve, las dos de antes y el icono.
            assert_eq!(d.a.images().len(), 2 + (i as usize).min(2), "{i}");
        }
        d.draw();
        assert!(d.a.trim());
        assert_eq!(d.a.images().len(), 1);
        // La que llega tarde, también.
        d.large(0, ROOM, true);
        d.draw();
        d.answer(Got::Large(900, 500));
        d.draw();
        assert!(d.a.trim());
        assert_eq!((d.a.images().len(), d.a.general().count()), (1, 1));
    }

    #[test]
    fn lo_que_falta_se_pide_una_vez() {
        let mut d = Desk::new(&[file("a.txt"), file("b.txt"), folder("c")], 16.0);
        assert_eq!(d.draw(), [None; 3]);
        assert_eq!(d.says(), [".txt 16", "Folder 16"]);
        // Volver a dibujar no lo pide otra vez.
        assert_eq!(d.draw(), [None; 3]);
        assert_eq!(d.asked.len(), 2);
        let ids = [d.asked[0].id, d.asked[1].id];
        assert!(d.answer(Got::Picture(None)));
        let has = |i: usize| Some(Picture { image: ids[i], photo: None, over: None });
        assert_eq!(d.draw(), [has(0), has(0), None]);
        assert!(d.answer(Got::Picture(None)));
        assert_eq!(d.draw(), [has(0), has(0), has(1)]);
        assert_eq!(d.says(), Vec::<String>::new());
        assert_eq!([ids[0], ids[1], 7].map(|id| d.a.image(id)), [Some(1), Some(2), None]);
        assert_eq!(d.a.images(), HashSet::from([1, 2]));
    }

    /// En filas, de cada archivo el icono de su tipo, y el suyo si lo lleva dentro. En iconos, lo que hay en él.
    #[test]
    fn que_se_pide_de_cada_uno() {
        let away = Raw { bits: AWAY, ..sized("nube.jpg", 1) };
        let odd = Raw { odd: true, ..sized("raro .exe", 1) };
        let all =
            [sized("a.exe", 1), sized("b.jpg", 1), sized("c.lnk", 1), sized("d.png", 1), away, odd, file("vacío.jpg")];
        let mut d = Desk::new(&all, 16.0);
        d.draw();
        assert_eq!(d.says(), [".exe 16", ".jpg 16", ".lnk 16", "Arrow 16", ".png 16", "Own a.exe 16", "Own c.lnk 16"]);
        d.asked.clear();
        d.a = Album::new(true);
        (d.side, d.scale) = (48.0, 1.5);
        d.draw();
        let kinds = [".exe 72", ".jpg 72", ".lnk 72", "Arrow 72", ".png 72"];
        assert_eq!(d.says(), [&kinds[..], &["Own a.exe 72", "Inside b.jpg 72", "Own c.lnk 72"]].concat());
        assert_eq!(d.asked[5].of, r"C:\uno\a.exe");
        // «d.png» no ha cabido: se pide al contestar a algo.
        d.answer(Got::Picture(None));
        assert_eq!(d.says().last().unwrap(), "Inside d.png 72");
        // Con los iconos siempre, como se le puede decir a Windows.
        d.asked.clear();
        d.a = Album::new(false);
        d.draw();
        assert_eq!(d.says(), [&kinds[..], &["Own a.exe 72", "Own c.lnk 72"]].concat());
    }

    #[test]
    fn carpetas_y_unidades() {
        let l = listing(&[folder("a")]);
        let mut a = Album::new(true);
        let mut see = |what, name, side| {
            a.begin(NOW);
            let p = Piece { folder: None, name, what, item: Some(l.at(0)), kind: l.kind(0), side };
            (a.of(&p, 1.0, &mut Empty), a.asks(0.0))
        };
        let disk = What::Disk(Disk::Removable);
        let (_, first) = see(disk, r"E:\", 40.0);
        // Si no la hay para esa, la de una carpeta cualquiera.
        assert_eq!(first.iter().map(|w| (w.what, w.side)).collect::<Vec<_>>(), [(disk, 40), (What::Folder, 40)]);
        // Otra unidad de lo mismo lleva la misma.
        assert_eq!(see(disk, r"F:\", 40.0).1, []);
        let known = What::Known(Known::Music);
        assert_eq!(see(known, r"C:\Música", 40.0).1.iter().map(|w| w.what).collect::<Vec<_>>(), [known]);
        a.answer(first[1].id, Got::Picture(None), 0.0);
        let mut see = |what| {
            a.begin(NOW);
            let p = Piece { folder: None, name: "", what, item: Some(l.at(0)), kind: l.kind(0), side: 40.0 };
            a.of(&p, 1.0, &mut Empty).map(|p| which(&a, p.image))
        };
        assert_eq!([see(disk), see(known)], [Some(first[1].id); 2]);
        a.answer(first[0].id, Got::Picture(None), 0.0);
        assert_eq!(a_id(&mut a, &l, disk), Some(first[0].id));
    }

    /// Sin ningún archivo de por medio, como en el menú de lo que se puede crear.
    #[test]
    fn la_de_un_tipo() {
        let mut a = Album::new(true);
        let mut see = |ext| {
            a.begin(NOW);
            let kind = &Kind::of(ext, "Un tipo");
            let p = Piece { folder: None, name: "", what: What::Kind, item: None, kind, side: 48.0 };
            a.of(&p, 1.0, &mut Empty);
            a.asks(0.0).into_iter().map(|w| (w.what, w.of)).collect::<Vec<_>>()
        };
        for ext in ["exe", "jpg", "txt"] {
            assert_eq!(see(ext), [(What::Kind, ext.to_string())]);
        }
    }

    /// La de cada programa se pide por dónde está su icono, y vale para todos los archivos que abra.
    #[test]
    fn la_de_un_programa() {
        let mut a = Album::new(true);
        let mut see = |name| {
            a.begin(NOW);
            let p = Piece { folder: None, name, what: What::App, item: None, kind: &Kind::default(), side: 16.0 };
            (a.of(&p, 1.5, &mut Empty), a.asks(0.0))
        };
        let [one, two] = [r"C:\Notas\notas.exe,0", r"C:\Notas\notas.exe,3"];
        let [(None, first), (None, second)] = [see(one), see(two)] else { panic!("nadie las ha hecho") };
        let of = |all: &[Want]| all.iter().map(|w| (w.what, w.of.clone(), w.side)).collect::<Vec<_>>();
        assert_eq!([of(&first), of(&second)], [one, two].map(|own| vec![(What::App, own.to_string(), 24)]));
        assert_ne!(first[0].id, second[0].id);
        first.iter().chain(&second).for_each(|w| assert!(a.answer(w.id, Got::Picture(None), 0.0)));
        assert_eq!(a.general().count(), 2);
    }

    fn a_id(a: &mut Album, l: &Listing, what: What) -> Option<u64> {
        a.begin(NOW);
        let p = Piece { folder: None, name: "", what, item: Some(l.at(0)), kind: l.kind(0), side: 40.0 };
        a.of(&p, 1.0, &mut Empty).map(|p| which(a, p.image))
    }

    #[test]
    fn los_de_tipo_primero_y_pocos_a_la_vez() {
        let names: Vec<_> = (0..20).map(|i| format!("{i}.jpg")).collect();
        let all: Vec<_> = names.iter().map(|n| sized(n, 1)).collect();
        let mut d = Desk::new(&all, 96.0);
        d.draw();
        let of = |r: std::ops::Range<usize>| r.map(|i| format!("Inside {i}.jpg 96")).collect::<Vec<_>>();
        assert_eq!(d.says(), [&[".jpg 96".to_string()][..], &of(0..7)].concat());
        d.answer(Got::Picture(None));
        assert_eq!(d.says(), of(0..8));
        // Lo que deja de verse antes de pedirlo ya no se pide.
        d.draw_some(15..20);
        d.answer(Got::Picture(None));
        assert_eq!(d.says(), [of(1..8), of(15..16)].concat());
        while !d.asked.is_empty() {
            d.answer(Got::Picture(None));
        }
        assert!(d.a.all.len() == 14, "{}", d.a.all.len());
    }

    #[test]
    fn mientras_llega_la_suya_se_ve_otra() {
        let mut d = Desk::new(&[sized("a.jpg", 1)], 96.0);
        d.draw();
        let (kind, own) = (d.asked[0].id, d.asked[1].id);
        d.answer(Got::Picture(None));
        assert_eq!(d.draw()[0].unwrap().image, kind);
        d.answer(Got::Picture(Some((1.0, 0.5))));
        assert_eq!(d.draw()[0], Some(Picture { image: own, photo: Some((1.0, 0.5)), over: None }));
        // Más grande: la misma, que no hay que agrandar más del doble.
        d.side = 192.0;
        assert_eq!(d.draw()[0], Some(Picture { image: own, photo: Some((1.0, 0.5)), over: None }));
        assert_eq!(d.says(), ["Inside a.jpg 192"]);
        d.asked.clear();
        d.a.asked.clear();
        d.side = 193.0;
        assert_eq!(d.draw()[0], None);
        assert_eq!(d.says(), [".jpg 193", "Inside a.jpg 193"]);
        let mid = d.asked[1].id;
        d.answer(Got::Picture(None));
        d.answer(Got::Picture(None));
        // Más pequeña: la que menos haya que encoger.
        d.side = 128.0;
        assert_eq!(d.draw()[0].unwrap().image, own);
        d.side = 160.0;
        assert_eq!(d.draw()[0].unwrap().image, mid);
    }

    #[test]
    fn si_un_archivo_cambia_se_vuelve_a_pedir() {
        let mut d = Desk::new(&[sized("a.exe", 1), sized("b.txt", 1)], 16.0);
        let first = d.finish();
        // Entretanto se sigue viendo la de antes.
        d.list = listing(&[sized("a.exe", 2), sized("b.txt", 2)]);
        assert_eq!(d.draw(), first);
        assert_eq!(d.says(), ["Own a.exe 16"]);
        // Cambia otra vez antes de que llegue: la que llega es de antes.
        d.list = listing(&[sized("a.exe", 3), sized("b.txt", 2)]);
        assert_eq!(d.draw(), first);
        assert_eq!(d.says(), ["Own a.exe 16"]);
        d.answer(Got::Picture(None));
        assert_eq!(d.draw(), first);
        assert_eq!(d.says(), ["Own a.exe 16"]);
        d.answer(Got::Picture(None));
        assert_eq!(d.draw(), first);
        assert_eq!(d.says(), Vec::<String>::new());
        // Ya no tiene: queda la de su tipo.
        d.list = listing(&[Raw { size: 6, ..sized("a.exe", 3) }, sized("b.txt", 2)]);
        d.draw();
        assert!(d.answer(Got::Nothing));
        let last = d.draw();
        assert!(last[0].is_some() && last[0] != first[0] && last[1] == first[1]);
        assert_eq!(d.says(), Vec::<String>::new());
    }

    /// Si se dibujara con el mismo número, la ventana no sabría que hay que volver a pintar ahí.
    #[test]
    fn la_nueva_lleva_otro_numero() {
        let mut d = Desk::new(&[sized("a.exe", 1), file("b.txt")], 16.0);
        d.finish();
        let images = |d: &mut Desk| d.paint(0..2).into_iter().map(|p| p.unwrap().image).collect::<Vec<_>>();
        let first = images(&mut d);
        assert!(!d.a.trim() && images(&mut d) == first);
        d.list = listing(&[sized("a.exe", 2), file("b.txt")]);
        assert_eq!(images(&mut d), first);
        assert!(!d.a.trim(), "la de antes se sigue viendo");
        d.answer(Got::Picture(None));
        let new = images(&mut d);
        assert!(new[0] != first[0] && new[1] == first[1]);
        // La de antes sobra, y se dice una vez.
        let has = |d: &Desk, all: &[u64]| all.iter().map(|i| d.a.images().contains(i)).collect::<Vec<_>>();
        assert_eq!((has(&d, &first), has(&d, &new)), (vec![false, true], vec![true, true]));
        assert_eq!([d.a.trim(), d.a.trim()], [true, false]);
        // Si deja de tenerla, también.
        d.list = listing(&[sized("a.exe", 3), file("b.txt")]);
        images(&mut d);
        d.answer(Got::Nothing);
        let last = images(&mut d);
        assert_eq!((has(&d, &new), has(&d, &last)), (vec![false, true], vec![true, true]));
        assert_eq!([d.a.trim(), d.a.trim()], [true, false]);
    }

    #[test]
    fn los_que_no_tienen_no_se_vuelven_a_pedir() {
        /// Qué tipos tienen miniaturas, y por cuáles se ha preguntado.
        struct Types(Rc<RefCell<Vec<String>>>);
        impl Shelf for Types {
            fn take(&mut self, _: u64, _: u64) -> Option<u64> {
                None
            }
            fn has_inside(&mut self, ext: &str) -> bool {
                self.0.borrow_mut().push(ext.into());
                ext == "jpg"
            }
        }
        let types = Rc::new(RefCell::new(vec![]));
        let mut d = Desk::new(&[sized("a.jpg", 1), sized("b.jpg", 1), sized("c.txt", 1), sized("d.txt", 1)], 96.0);
        d.shelf = Box::new(Types(types.clone()));
        d.draw();
        let kinds = [d.asked[0].id, d.asked[1].id];
        (0..2).for_each(|_| _ = d.answer(Got::Picture(None)));
        d.draw();
        assert_eq!(d.says(), ["Inside a.jpg 96", "Inside b.jpg 96"]);
        let b = d.asked[1].id;
        // No cambia nada de lo que se ve.
        assert!(!d.answer(Got::Nothing));
        assert!(d.answer(Got::Picture(None)));
        let images = |d: &mut Desk| d.draw().into_iter().map(|p| p.unwrap().image).collect::<Vec<_>>();
        assert_eq!(images(&mut d), [kinds[0], b, kinds[1], kinds[1]]);
        assert_eq!(d.says(), Vec::<String>::new());
        assert_eq!(*types.borrow(), ["jpg", "txt"]);
        d.list = listing(&[sized("e.txt", 1), sized("f.jpg", 1)]);
        d.draw();
        assert_eq!(d.says(), ["Inside f.jpg 96"]);
        d.answer(Got::Nothing);
        // Al volver a leerlo todo se pregunta otra vez, que puede haber un programa nuevo que sepa hacerlas.
        d.a.renew();
        d.draw();
        assert_eq!(d.says(), [".txt 96", ".jpg 96", "Inside f.jpg 96"]);
        assert_eq!(*types.borrow(), ["jpg", "txt", "txt", "jpg"]);
        // Y lo que ya se tenía se sigue viendo.
        assert_eq!(images(&mut d), [kinds[1], kinds[0]]);
    }

    /// Uno por el que se cae quien las hace no deja sin la suya a los demás.
    #[test]
    fn si_se_cae_se_encuentra_por_cual() {
        for bad in [&[3][..], &[0], &[2, 9], &[]] {
            let names: Vec<_> = (0..12).map(|i| format!("{i:02}.jpg")).collect();
            let all: Vec<_> = names.iter().map(|n| sized(n, 1)).collect();
            let mut d = Desk::new(&all, 96.0);
            let is_bad =
                |w: &Want| w.what == What::Inside && bad.iter().any(|b| w.of.ends_with(&format!("{b:02}.jpg")));
            let mut falls = 0;
            for _ in 0..200 {
                d.draw();
                match d.asked.first() {
                    None => break,
                    // Se cae al llegar a uno malo, y se pierde todo lo que iba detrás.
                    Some(w) if is_bad(w) => {
                        falls += 1;
                        d.asked.clear();
                        d.a.lost(d.now);
                    }
                    Some(_) => _ = d.answer(Got::Picture(None)),
                }
            }
            let seen = d.draw();
            assert!(d.asked.is_empty());
            let kind = seen[bad.first().copied().unwrap_or(0)].unwrap().image;
            for (i, own) in seen.iter().enumerate() {
                assert_eq!(own.unwrap().image == kind && !bad.is_empty(), bad.contains(&i), "{bad:?} {i}");
            }
            assert!(falls <= 2 * bad.len(), "{bad:?}: {falls}");
        }
    }

    /// Que se caiga una vez puede no ser por lo que estaba haciendo. Si vuelve a caerse con lo mismo, sí.
    #[test]
    fn una_sola_se_intenta_dos_veces() {
        let mut d = Desk::new(&[file("a.txt")], 16.0);
        for time in 0..2 {
            d.draw();
            assert_eq!(d.says(), [".txt 16"], "{time}");
            d.asked.clear();
            d.a.lost(d.now);
        }
        assert_eq!(d.draw(), [None]);
        assert!(d.asked.is_empty());
    }

    #[test]
    fn si_se_cae_siempre_se_deja_de_pedir() {
        let mut d = Desk::new(&[file("a.txt"), file("b.rs"), folder("c")], 16.0);
        let mut falls = 0;
        loop {
            d.draw();
            if d.asked.is_empty() {
                break;
            }
            d.asked.clear();
            d.a.lost(d.now);
            falls += 1;
        }
        assert!(falls <= FALLS, "{falls}");
        d.a.renew();
        d.draw();
        assert_eq!(d.says(), [".txt 16", ".rs 16", "Folder 16"]);
    }

    #[test]
    fn cuanto_se_espera() {
        let mut d = Desk::new(&[file("a.txt"), file("b.rs")], 16.0);
        d.now = 100.0;
        d.draw();
        assert_eq!((d.a.is_waiting(), d.a.until()), (true, 100.0 + STUCK));
        // Cada vez que contesta algo se vuelve a contar.
        d.now = 110.0;
        d.answer(Got::Picture(None));
        assert_eq!((d.a.is_waiting(), d.a.until()), (true, 110.0 + STUCK));
        d.now = 111.0;
        d.answer(Got::Picture(None));
        assert_eq!((d.a.is_waiting(), d.a.until()), (false, 111.0 + REST));
        d.draw();
        assert_eq!((d.a.is_waiting(), d.a.until()), (false, 111.0 + REST));
        // Lo que no se ha pedido no cuenta.
        assert!(!d.a.answer(77, Got::Picture(None), 200.0));
        assert_eq!(d.a.until(), 111.0 + REST);
    }

    #[test]
    fn las_que_no_se_usan_se_olvidan() {
        let names: Vec<_> = (0..200).map(|i| format!("{i:03}.jpg")).collect();
        let all: Vec<_> = names.iter().map(|n| sized(n, 1)).collect();
        // De 256 KB cada una.
        let mut d = Desk::new(&all, 256.0);
        let mut at = 0;
        while at < 200 {
            d.draw_some(at..at + 10);
            while !d.asked.is_empty() {
                d.answer(Got::Picture(None));
            }
            d.draw_some(at..at + 10);
            assert!(d.asked.is_empty());
            d.a.trim();
            let bytes: usize = d.a.all.values().map(One::bytes).sum();
            assert!(bytes <= MOST + 11 * 256 * 1024, "{at}: {bytes}");
            at += 10;
        }
        // Las últimas siguen, y las primeras ya no.
        assert!(!d.a.trim());
        d.draw_some(170..200);
        assert!(d.asked.is_empty());
        d.draw_some(0..3);
        assert_eq!(d.asked.len(), 3);
    }

    /// Las de los tipos valen de una vez para otra.
    #[test]
    fn las_guardadas() {
        struct Kept(Vec<(u64, u64)>, Rc<RefCell<Vec<(u64, u64)>>>);
        impl Shelf for Kept {
            fn take(&mut self, id: u64, image: u64) -> Option<u64> {
                self.1.borrow_mut().push((id, image));
                self.0.iter().find(|k| k.0 == id).map(|k| k.1)
            }
            fn has_inside(&mut self, _: &str) -> bool {
                false
            }
        }
        let all = [file("a.txt"), file("b.rs"), sized("c.exe", 1)];
        let mut d = Desk::new(&all, 16.0);
        assert!(!d.a.is_unsaved);
        let first = d.finish();
        assert!(std::mem::take(&mut d.a.is_unsaved));
        // El del programa es solo suyo, y no se guarda.
        let kept: Vec<_> = d.a.general().collect();
        let is_kept = |p: Option<Picture>| {
            let id = p.unwrap().image;
            d.a.image(id).is_some_and(|image| kept.contains(&(id, image, NOW)))
        };
        assert_eq!((kept.len(), first.iter().map(|p| is_kept(*p)).collect::<Vec<_>>()), (3, vec![true, true, false]));

        let takes = Rc::new(RefCell::new(vec![]));
        let mut d = Desk::new(&all, 16.0);
        let ids = [first[0], first[1]].map(|p| p.unwrap().image);
        d.shelf = Box::new(Kept(vec![(ids[0], NOW - DAY), (ids[1], NOW - DAY - 1)], takes.clone()));
        assert_eq!(d.draw(), [first[0], first[1], None]);
        // Se dibujan con el número con que se han puesto con las demás.
        assert!(ids.iter().all(|id| takes.borrow().contains(&(*id, d.a.image(*id).unwrap()))));
        // Una es de hace más de un día: se ve, y se vuelve a pedir.
        assert_eq!(d.says(), [".rs 16", ".exe 16", "Own c.exe 16"]);
        let many = takes.borrow().len();
        assert_eq!(d.draw(), [first[0], first[1], None]);
        assert_eq!(takes.borrow().len(), many + 1, "solo se vuelve a buscar la que no estaba");
        assert!(!d.a.is_unsaved);
        d.answer(Got::Picture(None));
        assert!(d.a.is_unsaved);
        assert_eq!(d.draw()[1], first[1]);
        assert_eq!(d.a.general().find(|k| k.0 == ids[1]).unwrap().2, NOW);
    }

    /// Un programa nuevo que se queda con un tipo le cambia el nombre, y con él la imagen.
    #[test]
    fn el_mismo_tipo_con_otro_nombre_es_otro() {
        let ids = |d: &Desk| d.asked.iter().map(|w| w.id).collect::<Vec<_>>();
        let mut one = Desk::new(&[file("a.txt")], 16.0);
        one.draw();
        let mut same = Desk::new(&[file("b.txt")], 16.0);
        same.draw();
        assert_eq!(ids(&one), ids(&same));
        let mut d = crate::folder::Draft::new("");
        d.add(file("a.txt"));
        same.list = d.as_is(|_| ("Texto de otro programa".into(), true));
        same.asked.clear();
        same.draw();
        assert_eq!(same.says(), [".txt 16"]);
        assert_ne!(ids(&one), ids(&same));
    }

    fn dots(n: u8, side: u32) -> Rc<Pixels> {
        Rc::new(Pixels { side, data: vec![n; (side * side * 4) as usize] })
    }

    /// Las que hay en un archivo.
    fn opened(file: &[u8]) -> Kept<Cursor<&[u8]>> {
        Kept::new(Cursor::new(file))
    }

    fn ids(file: &[u8]) -> Vec<u64> {
        let mut all: Vec<_> = opened(file).all().iter().map(|(id, ..)| *id).collect();
        all.sort_unstable();
        all
    }

    #[test]
    fn guardar_y_leer() {
        let own = [(7, NOW, dots(1, 16)), (u64::MAX, NOW - 5, dots(2, 48)), (0, NOW - 9, dots(3, 1))];
        let file = pack(own.to_vec(), NOW);
        let mut kept = opened(&file);
        // En cualquier orden, y las veces que haga falta.
        for (id, made, image) in own.iter().rev().chain(&own) {
            let (when, got) = kept.read(*id).unwrap();
            assert_eq!((when, got.side, &got.data), (*made, image.side, &image.data));
        }
        assert!(kept.read(8).is_none());
        assert_eq!(ids(&file), [0, 7, u64::MAX]);
        assert_eq!(ids(&pack(vec![], NOW)), []);
        // Las que hace mucho que no se vuelven a hacer sobran, y lo que no es una imagen también.
        let short = Rc::new(Pixels { side: 2, data: vec![0; 4] });
        let odd = vec![
            (1, NOW - KEPT_LONG - 1, dots(3, 1)),
            (2, NOW, short),
            (3, NOW, dots(3, 0)),
            (4, NOW - KEPT_LONG, dots(3, 1)),
        ];
        assert_eq!(ids(&pack(odd, NOW)), [4]);
    }

    /// Lo que guarda una ventana se junta con lo que guardó otra: de la misma imagen, la más nueva.
    #[test]
    fn guardar_con_las_que_hay() {
        let first = pack(vec![(1, NOW - 9, dots(1, 4)), (2, NOW, dots(2, 4)), (3, NOW, dots(3, 4))], NOW);
        let own = vec![(1, NOW, dots(10, 4)), (2, NOW - 9, dots(20, 4)), (4, NOW, dots(40, 4))];
        let file = pack([own, opened(&first).all()].concat(), NOW);
        let mut kept = opened(&file);
        assert_eq!([1, 2, 3, 4].map(|id| kept.read(id).unwrap().1.data[0]), [10, 2, 3, 40]);
        assert_eq!(ids(&file), [1, 2, 3, 4]);
    }

    /// Si no caben todas, las más nuevas.
    #[test]
    fn guardar_las_que_quepan() {
        let file = pack((0..1500).map(|i| (i, NOW - i, dots(0, 1))).collect(), NOW);
        assert_eq!(ids(&file), (0..KEPT as u64).collect::<Vec<_>>());
        let large = dots(0, 256);
        let file = pack((0..40).map(|i| (i, NOW - 40 + i, large.clone())).collect(), NOW);
        assert_eq!(ids(&file), (24..40).collect::<Vec<_>>());
        assert!(file.len() < KEPT_BYTES + HEAD);
    }

    /// El archivo puede estar a medias, estropeado o ser otra cosa: lo que se lea de él es lo que se guardó o nada.
    #[test]
    fn un_archivo_estropeado_no_hace_dano() {
        let good = pack((0..5).map(|i| (i, NOW, dots(i as u8 + 1, 16))).collect(), NOW);
        let is_right = |file: &[u8]| {
            let all = opened(file).all();
            all.iter().all(|(id, _, p)| *id < 5 && p.side == 16 && p.data == dots(*id as u8 + 1, 16).data)
        };
        let mut dice = Dice::new(3);
        assert!(is_right(&good) && ids(&good).len() == 5);
        assert!((0..good.len()).all(|long| is_right(&good[..long])));
        for i in 0..20_000 {
            let mut bad = good.clone();
            let most = if i % 2 == 0 { 200 } else { bad.len() };
            for _ in 0..=dice.below(4) {
                bad[dice.below(most)] = [0, 0xFF, 0x7F, dice.below(256) as u8][dice.below(4)];
            }
            assert!(is_right(&bad));
        }
        // Tras un corte de luz puede quedar con lo que mide y sin lo que llevaba.
        let mut gone = good.clone();
        gone[good.len() - 100..].fill(0);
        assert_eq!(ids(&gone).len(), 4);
        assert_eq!(ids(b"otra cosa que mide bastante mas de lo que mide el principio"), []);
        assert_eq!(ids(b""), []);
    }

    /// Con cualquier cosa que pase, al final cada uno tiene la suya, y nunca se pide lo mismo dos veces a la vez.
    #[test]
    fn al_azar() {
        for seed in 0..100 {
            let mut dice = Dice::new(seed);
            let exts = ["jpg", "txt", "exe", "lnk", ""];
            let names: Vec<_> = (0..30).map(|i| format!("{i}.{}", exts[i % 5])).collect();
            let mut dates = vec![1; 30];
            let make = |dates: &[i64]| {
                let all: Vec<_> = names.iter().zip(dates).map(|(n, t)| sized(n, *t)).collect();
                listing(&all)
            };
            let mut d = Desk::new(&[], 96.0);
            d.list = make(&dates);
            let bad = dice.below(30);
            let is_bad = |w: &Want| w.of.ends_with(&format!(r"\{}", names[bad]));
            let has = |w: &Want| w.what != What::Inside || w.of.ends_with("jpg");
            let mut falls = 0;
            for _ in 0..200 {
                match dice.below(12) {
                    0 => d.side = [16.0, 48.0, 96.0, 256.0][dice.below(4)],
                    1 => {
                        dates[dice.below(30)] += 1;
                        d.list = make(&dates);
                    }
                    // Con la misma sola dos veces, no: se da por hecho que es por ella.
                    2 if falls < 3 && !matches!(&d.asked[..], [w] if d.a.doubts.contains(&w.id)) => {
                        falls += 1;
                        d.asked.clear();
                        d.a.lost(d.now);
                    }
                    3 => _ = d.a.trim(),
                    4 => _ = d.draw(),
                    5 | 6 => {
                        let from = dice.below(25) as u32;
                        d.draw_some(from..from + 5);
                    }
                    _ if !d.asked.is_empty() => {
                        let i = dice.below(d.asked.len());
                        d.asked.swap(0, i);
                        let got =
                            if has(&d.asked[0]) && !is_bad(&d.asked[0]) { Got::Picture(None) } else { Got::Nothing };
                        d.answer(got);
                    }
                    _ => {}
                }
                let mut ids: Vec<_> = d.asked.iter().map(|w| w.id).collect();
                ids.sort_unstable();
                ids.dedup();
                assert_eq!(ids.len(), d.asked.len());
            }
            for _ in 0..100 {
                d.draw();
                while !d.asked.is_empty() {
                    let got = if has(&d.asked[0]) && !is_bad(&d.asked[0]) { Got::Picture(None) } else { Got::Nothing };
                    d.answer(got);
                }
            }
            let seen = d.draw();
            assert!(d.asked.is_empty() && seen.iter().all(Option::is_some));
            let mut own = Desk::new(&[], d.side);
            own.list = make(&dates);
            let want = (0..100).fold(vec![], |_, _| {
                while !own.asked.is_empty() {
                    let got =
                        if has(&own.asked[0]) && !is_bad(&own.asked[0]) { Got::Picture(None) } else { Got::Nothing };
                    own.answer(got);
                }
                own.draw()
            });
            assert_eq!(seen, want, "{seed}");
        }
    }
}
