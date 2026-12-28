//! Las imágenes del explorador: cuál toca en cada sitio, cuáles faltan y cuáles se pueden olvidar.
//!
//! Las hace otro proceso, y tarda. Mientras tanto se enseña otra que se parezca: la misma de otro tamaño o la de
//! su tipo. Solo se pide lo que se está viendo.

use crate::browse::{Picture, Piece};
use crate::browse_prefs::Known;
use crate::folder::AWAY;
use crate::route;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Las que se piden a la vez. Lo que deja de verse antes de pedirlo ya no hace falta.
const MANY: usize = 8;
/// Lo que pueden ocupar las que no se están viendo, y cuántas se recuerdan.
const MOST: usize = 8 << 20;
const COUNT: usize = 2000;
/// Desde qué tamaño se enseña lo que hay dentro de un archivo, en puntos.
const INSIDE: f32 = 48.0;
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
}

impl What {
    /// Vale para muchos archivos.
    fn is_general(self) -> bool {
        !matches!(self, What::Own | What::Inside)
    }
}

/// Una imagen que hay que hacer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Want {
    pub id: u64,
    pub what: What,
    /// La extensión de un tipo, o la ruta de un archivo.
    pub of: String,
    /// Lo que mide de lado, en píxeles.
    pub side: u32,
}

/// Lo que contesta quien las hace.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Got {
    /// Aquí está. De una foto, también lo que ocupa a lo ancho y a lo alto, de 0 a 1.
    Picture(Option<(f32, f32)>),
    /// Este no tiene, o no se puede.
    Nothing,
    /// Ninguno de su tipo tiene.
    Never,
}

/// Las que se guardaron de otra vez, que están en un archivo hecho con [`pack`].
pub trait Shelf {
    /// Pone una con las demás, y dice cuándo se hizo.
    fn take(&mut self, id: u64) -> Option<u64>;
}

/// De cuándo es un archivo y lo que mide.
type Stamp = (i64, u64);

struct One {
    side: u32,
    is_here: bool,
    photo: Option<(f32, f32)>,
    stamp: Stamp,
    /// Cuándo se hizo, en segundos desde 1970.
    made: u64,
    /// Hay que volver a pedirla.
    is_old: bool,
    /// En qué dibujo se usó por última vez.
    used: u32,
    is_general: bool,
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
    /// Los tipos que no tienen miniaturas.
    plain: HashSet<String>,
    /// Lo que se estaba haciendo cuando se cayó.
    doubts: HashSet<u64>,
    falls: u32,
    turn: u32,
    clock: u64,
    heard: f64,
    /// Hay alguna que se puede guardar para otra vez.
    pub is_unsaved: bool,
}

/// Una imagen, mida lo que mida: de qué es y, de un tipo, su extensión y su nombre; de un archivo, su carpeta y
/// cómo se llama.
#[derive(Hash)]
struct Key<'a>(What, &'a str, &'a str);

impl Key<'_> {
    fn id(&self, side: u32) -> u64 {
        let mut h = DefaultHasher::new();
        (self, side).hash(&mut h);
        h.finish()
    }

    fn of(&self) -> String {
        match *self {
            Self(What::Kind, ext, _) => ext.into(),
            Self(What::Own | What::Inside, "", path) => path.into(),
            Self(What::Own | What::Inside, folder, name) => route::join(folder, name),
            _ => String::new(),
        }
    }
}

impl One {
    fn bytes(&self) -> usize {
        if self.is_here { self.side as usize * self.side as usize * 4 } else { 0 }
    }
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
            plain: HashSet::new(),
            doubts: HashSet::new(),
            falls: 0,
            turn: 0,
            clock: 0,
            heard: 0.0,
            is_unsaved: false,
        }
    }

    /// Se va a volver a dibujar todo lo que se ve. `clock`, los segundos desde 1970.
    pub fn begin(&mut self, clock: u64) {
        (self.turn, self.clock) = (self.turn.wrapping_add(1), clock);
        self.wanted.clear();
        self.marked.clear();
    }

    /// La que le toca ahora mismo a algo. Si falta la suya, apunta que hay que pedirla.
    pub fn of(&mut self, p: &Piece, scale: f32, shelf: &mut dyn Shelf) -> Option<Picture> {
        let side = ((p.side * scale).round() as u32).max(1);
        if !self.sides.contains(&side) {
            self.sides.push(side);
        }
        let ext = p.kind.ext.as_str();
        // Lo que está solo en la nube no se abre: habría que bajarlo.
        let own = if p.what != What::Kind || p.item.odd || p.item.bits & AWAY != 0 {
            None
        } else if OWN.contains(&ext) {
            Some(What::Own)
        } else {
            let is_seen = self.photos && p.side >= INSIDE && p.item.size > 0 && !self.plain.contains(ext);
            is_seen.then_some(What::Inside)
        };
        let stamp = (p.item.changed, p.item.size);
        let own = own.map(|what| Key(what, p.folder.unwrap_or_default(), p.name));
        let mut found = own.and_then(|key| self.one(&key, side, stamp, shelf));
        let general = match p.what {
            What::Kind => Key(What::Kind, ext, &p.kind.name),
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

    fn one(&mut self, key: &Key, side: u32, stamp: Stamp, shelf: &mut dyn Shelf) -> Option<(u64, Option<(f32, f32)>)> {
        let (id, is_general, used) = (key.id(side), key.0.is_general(), self.turn);
        if is_general
            && !self.all.contains_key(&id)
            && let Some(made) = shelf.take(id)
        {
            let is_old = made > self.clock || self.clock - made > DAY;
            self.all.insert(id, One { side, is_here: true, photo: None, stamp, made, is_old, used, is_general });
        }
        let known = self.all.get_mut(&id);
        let is_right = known.as_ref().is_some_and(|o| o.stamp == stamp && !o.is_old);
        if let Some(o) = known {
            o.used = used;
            if o.is_here {
                let photo = o.photo;
                if !is_right {
                    self.want(id, key, side, stamp);
                }
                return Some((id, photo));
            }
        }
        if is_right {
            return None;
        }
        self.want(id, key, side, stamp);
        // La misma de otro tamaño, si no hay que agrandarla mucho: la que más se parezca.
        let others = self.sides.iter().filter(|s| side <= **s * 2).map(|s| (s.abs_diff(side), key.id(*s)));
        let (_, id) = others.filter(|(_, id)| self.has(*id)).min()?;
        let o = self.all.get_mut(&id)?;
        o.used = used;
        Some((id, o.photo))
    }

    fn want(&mut self, id: u64, key: &Key, side: u32, stamp: Stamp) {
        if !self.asked.contains_key(&id) && self.marked.insert(id) {
            self.wanted.push((Want { id, what: key.0, of: key.of(), side }, stamp));
        }
    }

    /// Lo que hay que pedir ya de lo que falta. Primero las que valen para muchos.
    pub fn asks(&mut self, now: f64) -> Vec<Want> {
        let mut wanted = std::mem::take(&mut self.wanted);
        if self.falls >= FALLS {
            return vec![];
        }
        wanted.sort_by_key(|w| !w.0.what.is_general());
        let mut out = vec![];
        for w in wanted {
            // Aquello por lo que se ha podido caer se pide solo, para saber si es por eso.
            let is_free = if self.doubts.contains(&w.0.id) {
                self.asked.is_empty()
            } else {
                self.asked.len() < MANY && !self.asked.keys().any(|id| self.doubts.contains(id))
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
        if got == Got::Never {
            self.plain.insert(route::ext(route::name(&w.of)));
        }
        let (is_here, photo) = if let Got::Picture(photo) = got { (true, photo) } else { (false, None) };
        let (is_general, was) = (w.what.is_general(), self.has(id));
        self.is_unsaved |= is_general && is_here;
        let (made, used) = (self.clock, self.turn);
        self.all.insert(id, One { side: w.side, is_here, photo, stamp, made, is_old: false, used, is_general });
        is_here || was
    }

    /// Se tiene.
    pub fn has(&self, id: u64) -> bool {
        self.all.get(&id).is_some_and(|o| o.is_here)
    }

    /// Olvida las que hace más que no se ven, si son muchas. Dice si ha olvidado alguna.
    pub fn trim(&mut self) -> bool {
        let old = self.all.iter().filter(|(_, o)| o.used != self.turn);
        let mut old: Vec<_> = old.map(|(id, o)| (self.turn.wrapping_sub(o.used), *id, o.bytes())).collect();
        old.sort_unstable();
        let (mut many, mut bytes) = (COUNT.saturating_sub(self.all.len() - old.len()), MOST);
        let was = self.all.len();
        for (_, id, own) in old {
            if many == 0 || own > bytes {
                self.all.remove(&id);
            } else {
                (many, bytes) = (many - 1, bytes - own);
            }
        }
        self.all.len() != was
    }

    /// Quien las hace se ha caído, o no contesta. Lo que tenía a medias se vuelve a pedir, y si era una sola, se
    /// queda sin ella.
    pub fn lost(&mut self, now: f64) {
        if self.asked.is_empty() {
            return;
        }
        (self.falls, self.heard) = (self.falls + 1, now);
        if let [id] = self.asked.keys().copied().collect::<Vec<_>>()[..] {
            self.answer(id, Got::Nothing, now);
        }
        self.doubts.extend(self.asked.drain().map(|(id, _)| id));
    }

    /// Hay que volver a mirarlo todo. Lo que se tiene se sigue enseñando mientras tanto.
    pub fn renew(&mut self) {
        self.all.retain(|_, o| o.is_here);
        self.all.values_mut().for_each(|o| o.is_old = true);
        self.plain.clear();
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

    /// Las que valen para otra vez, con cuándo se hicieron y lo que miden.
    pub fn general(&self) -> impl Iterator<Item = (u64, u64, u32)> {
        self.all.iter().filter(|(_, o)| o.is_general && o.is_here).map(|(id, o)| (*id, o.made, o.side))
    }
}

// ------------------------------------------------------------------ guardarlas

/// Cómo empieza el archivo. Detrás van la marca de cuándo se escribió, cuántas hay, dónde está cada una y, seguidas,
/// todas.
const MARK: [u8; 8] = *b"TESICON1";
const START: usize = MARK.len() + 8 + 4;
const SLOT: usize = 24;
/// Cuántas se guardan como mucho, lo que ocupan y lo que duran sin que se vuelvan a hacer.
const KEPT: usize = 1000;
const KEPT_BYTES: usize = 4 << 20;
const KEPT_LONG: u64 = 30 * DAY;

/// Lo que hay que leer del archivo para saber cuáles tiene.
pub const HEAD: usize = START + KEPT * SLOT;

/// Una guardada, y en qué byte del archivo empieza.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub made: u64,
    pub side: u32,
    pub at: u32,
}

impl Slot {
    pub fn long(&self) -> usize {
        self.side as usize * self.side as usize * 4
    }
}

/// Las que hay en un archivo que mide `long`, según cómo empieza, y la marca que lleva. De uno estropeado, ninguna.
pub fn slots(head: &[u8], long: u64) -> (u64, HashMap<u64, Slot>) {
    let number = |at: usize| head.get(at..)?.first_chunk().map(|n| u64::from_le_bytes(*n));
    let small = |at: usize| head.get(at..)?.first_chunk().map(|n| u32::from_le_bytes(*n));
    let (Some(mark), Some(many)) = (number(MARK.len()), small(MARK.len() + 8)) else { return Default::default() };
    if !head.starts_with(&MARK) || many as usize > KEPT {
        return Default::default();
    }
    let slot = |i: usize| {
        let at = START + i * SLOT;
        let s = Slot { made: number(at + 8)?, side: small(at + 16)?, at: small(at + 20)? };
        let is_there = (1..=1024).contains(&s.side) && u64::from(s.at) + s.long() as u64 <= long;
        is_there.then_some((number(at)?, s))
    };
    (mark, (0..many as usize).filter_map(slot).collect())
}

/// Lo que se guarda de todas estas: su número, cuándo se hizo, lo que mide de lado y sus puntos. Las más nuevas.
pub fn pack(all: &[(u64, u64, u32, &[u8])], clock: u64, mark: u64) -> Vec<u8> {
    let is_good = |own: &&(u64, u64, u32, &[u8])| {
        let (_, made, side, dots) = **own;
        side > 0 && dots.len() == side as usize * side as usize * 4 && clock.saturating_sub(made) <= KEPT_LONG
    };
    let mut own: Vec<_> = all.iter().filter(is_good).collect();
    own.sort_by_key(|(_, made, ..)| std::cmp::Reverse(*made));
    let mut bytes = 0;
    own.retain(|(.., dots)| {
        bytes += dots.len();
        bytes <= KEPT_BYTES
    });
    own.truncate(KEPT);
    let mut out = [&MARK[..], &mark.to_le_bytes(), &(own.len() as u32).to_le_bytes()].concat();
    let mut at = START + own.len() * SLOT;
    for (id, made, side, dots) in &own {
        out.extend([*id, *made].iter().flat_map(|n| n.to_le_bytes()));
        out.extend([*side, at as u32].iter().flat_map(|n| n.to_le_bytes()));
        at += dots.len();
    }
    own.iter().for_each(|(.., dots)| out.extend(*dots));
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::folder::tests::{file, folder, listing};
    use crate::folder::{Listing, Raw};
    use crate::text::tests::Dice;

    /// Nada guardado de otra vez.
    struct Empty;

    impl Shelf for Empty {
        fn take(&mut self, _: u64) -> Option<u64> {
            None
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
            }
        }

        /// Lo que se ve de cada uno.
        fn draw(&mut self) -> Vec<Option<Picture>> {
            self.draw_some(0..self.list.len() as u32)
        }

        fn draw_some(&mut self, some: std::ops::Range<u32>) -> Vec<Option<Picture>> {
            self.a.begin(NOW);
            let l = &self.list;
            let of = |i| {
                let what = if l.is_folder(i) { What::Folder } else { What::Kind };
                let (item, kind) = (l.at(i), l.kind(i));
                let p = Piece { folder: Some(self.folder), name: l.name(i), what, item, kind, side: self.side };
                self.a.of(&p, self.scale, &mut *self.shelf)
            };
            let all = some.map(of).collect();
            self.ask();
            all
        }

        fn ask(&mut self) {
            self.asked.extend(self.a.asks(self.now));
            assert!(self.asked.len() <= MANY);
        }

        /// Lo pedido, como se lee.
        fn says(&self) -> Vec<String> {
            let of = |w: &Want| match w.what {
                What::Kind => format!(".{} {}", w.of, w.side),
                What::Own | What::Inside => format!("{:?} {} {}", w.what, route::name(&w.of), w.side),
                what => format!("{what:?} {}", w.side),
            };
            self.asked.iter().map(of).collect()
        }

        /// Contesta a lo primero que se pidió. Dice si hay que volver a dibujar.
        fn answer(&mut self, got: Got) -> bool {
            let id = self.asked.remove(0).id;
            let again = self.a.answer(id, got, self.now);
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
        assert!(ids.iter().all(|id| d.a.has(*id)) && !d.a.has(7));
    }

    /// En filas, de cada archivo el icono de su tipo, y el suyo si lo lleva dentro. En iconos, lo que hay en él.
    #[test]
    fn que_se_pide_de_cada_uno() {
        let away = Raw { bits: AWAY, ..sized("nube.jpg", 1) };
        let odd = Raw { odd: true, ..sized("raro .exe", 1) };
        let all =
            [sized("a.exe", 1), sized("b.jpg", 1), sized("c.lnk", 1), sized("d", 1), away, odd, file("vacío.jpg")];
        let mut d = Desk::new(&all, 16.0);
        d.draw();
        assert_eq!(d.says(), [".exe 16", ".jpg 16", ".lnk 16", "Arrow 16", ". 16", "Own a.exe 16", "Own c.lnk 16"]);
        d.asked.clear();
        d.a = Album::new(true);
        (d.side, d.scale) = (48.0, 1.5);
        d.draw();
        let kinds = [".exe 72", ".jpg 72", ".lnk 72", "Arrow 72", ". 72"];
        assert_eq!(d.says(), [&kinds[..], &["Own a.exe 72", "Inside b.jpg 72", "Own c.lnk 72"]].concat());
        assert_eq!(d.asked[5].of, r"C:\uno\a.exe");
        // «d» no ha cabido: se pide al contestar a algo.
        d.answer(Got::Picture(None));
        assert_eq!(d.says().last().unwrap(), "Inside d 72");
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
            let p = Piece { folder: None, name, what, item: l.at(0), kind: l.kind(0), side };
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
            let p = Piece { folder: None, name: "", what, item: l.at(0), kind: l.kind(0), side: 40.0 };
            a.of(&p, 1.0, &mut Empty).map(|p| p.image)
        };
        assert_eq!([see(disk), see(known)], [Some(first[1].id); 2]);
        a.answer(first[0].id, Got::Picture(None), 0.0);
        assert_eq!(a_id(&mut a, &l, disk), Some(first[0].id));
    }

    fn a_id(a: &mut Album, l: &Listing, what: What) -> Option<u64> {
        a.begin(NOW);
        let p = Piece { folder: None, name: "", what, item: l.at(0), kind: l.kind(0), side: 40.0 };
        a.of(&p, 1.0, &mut Empty).map(|p| p.image)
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
        d.draw();
        assert_eq!(d.says(), Vec::<String>::new());
        // Ya no tiene: queda la de su tipo.
        d.list = listing(&[Raw { size: 6, ..sized("a.exe", 3) }, sized("b.txt", 2)]);
        d.draw();
        assert!(d.answer(Got::Nothing));
        let last = d.draw();
        assert!(last[0].is_some() && last[0] != first[0] && last[1] == first[1]);
        assert_eq!(d.says(), Vec::<String>::new());
    }

    #[test]
    fn los_que_no_tienen_no_se_vuelven_a_pedir() {
        let mut d = Desk::new(&[sized("a.jpg", 1), sized("b.jpg", 1), sized("c.txt", 1), sized("d.txt", 1)], 96.0);
        d.draw();
        let kinds = [d.asked[0].id, d.asked[1].id];
        (0..2).for_each(|_| _ = d.answer(Got::Picture(None)));
        d.draw();
        assert_eq!(d.says(), ["Inside a.jpg 96", "Inside b.jpg 96", "Inside c.txt 96", "Inside d.txt 96"]);
        let b = d.asked[1].id;
        // No cambia nada de lo que se ve.
        assert!(!d.answer(Got::Nothing));
        assert!(d.answer(Got::Picture(None)));
        assert!(!d.answer(Got::Never));
        assert!(!d.answer(Got::Never));
        let images = |d: &mut Desk| d.draw().into_iter().map(|p| p.unwrap().image).collect::<Vec<_>>();
        assert_eq!(images(&mut d), [kinds[0], b, kinds[1], kinds[1]]);
        assert_eq!(d.says(), Vec::<String>::new());
        // Uno que no había salido tampoco se pide, si es del mismo tipo.
        d.list = listing(&[sized("e.txt", 1), sized("f.jpg", 1)]);
        d.draw();
        assert_eq!(d.says(), ["Inside f.jpg 96"]);
        d.answer(Got::Nothing);
        // Al volver a leerlo todo, sí.
        d.a.renew();
        d.draw();
        assert_eq!(d.says(), [".txt 96", ".jpg 96", "Inside e.txt 96", "Inside f.jpg 96"]);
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
            let bytes: usize = d.a.all.values().map(|o| (o.side * o.side * 4) as usize).sum();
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
        struct Kept(Vec<(u64, u64)>, std::rc::Rc<std::cell::Cell<u32>>);
        impl Shelf for Kept {
            fn take(&mut self, id: u64) -> Option<u64> {
                self.1.set(self.1.get() + 1);
                self.0.iter().find(|k| k.0 == id).map(|k| k.1)
            }
        }
        let all = [file("a.txt"), file("b.rs"), sized("c.exe", 1)];
        let mut d = Desk::new(&all, 16.0);
        assert!(!d.a.is_unsaved);
        let first = d.finish();
        assert!(std::mem::take(&mut d.a.is_unsaved));
        // El del programa es solo suyo, y no se guarda.
        let kept: Vec<_> = d.a.general().collect();
        let is_kept = |p: Option<Picture>| kept.contains(&(p.unwrap().image, NOW, 16));
        assert_eq!((kept.len(), first.iter().map(|p| is_kept(*p)).collect::<Vec<_>>()), (3, vec![true, true, false]));

        let takes = std::rc::Rc::default();
        let mut d = Desk::new(&all, 16.0);
        d.shelf = Box::new(Kept(
            vec![(first[0].unwrap().image, NOW - DAY), (first[1].unwrap().image, NOW - DAY - 1)],
            std::rc::Rc::clone(&takes),
        ));
        assert_eq!(d.draw(), [first[0], first[1], None]);
        // Una es de hace más de un día: se ve, y se vuelve a pedir.
        assert_eq!(d.says(), [".rs 16", ".exe 16", "Own c.exe 16"]);
        let many = takes.get();
        assert_eq!(d.draw(), [first[0], first[1], None]);
        assert_eq!(takes.get(), many + 1, "solo se vuelve a buscar la que no estaba");
        assert!(!d.a.is_unsaved);
        d.answer(Got::Picture(None));
        assert!(d.a.is_unsaved);
        assert_eq!(d.draw()[1], first[1]);
        assert_eq!(d.a.general().find(|k| k.0 == first[1].unwrap().image).unwrap().1, NOW);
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

    #[test]
    fn guardar_y_leer() {
        let dots = |n: u8, side: usize| vec![n; side * side * 4];
        let (a, b, c) = (dots(1, 16), dots(2, 48), dots(3, 1));
        let own = [(7, NOW, 16, &a[..]), (u64::MAX, NOW - 5, 48, &b), (0, NOW - 9, 1, &c)];
        let file = pack(&own, NOW, 1234);
        let (mark, all) = slots(&file[..file.len().min(HEAD)], file.len() as u64);
        assert_eq!((mark, all.len()), (1234, 3));
        for (id, made, side, dots) in own {
            let s = all[&id];
            assert_eq!((s.made, s.side), (made, side));
            assert_eq!(&file[s.at as usize..][..s.long()], dots);
        }
        assert_eq!(slots(&pack(&[], NOW, 5), 20), (5, HashMap::new()));
        // Las que hace mucho que no se vuelven a hacer sobran, y lo que no es una imagen también.
        let odd = [(1, NOW - KEPT_LONG - 1, 1, &c[..]), (2, NOW, 2, &c), (3, NOW, 0, &[]), (4, NOW - KEPT_LONG, 1, &c)];
        let file = pack(&odd, NOW, 1);
        assert_eq!(slots(&file, file.len() as u64).1.into_keys().collect::<Vec<_>>(), [4]);
    }

    /// Si no caben todas, las más nuevas.
    #[test]
    fn guardar_las_que_quepan() {
        let small = [0; 4];
        let many: Vec<_> = (0..1500).map(|i| (i, NOW - i, 1, &small[..])).collect();
        let file = pack(&many, NOW, 1);
        let (_, all) = slots(&file[..HEAD], file.len() as u64);
        assert!(all.len() == KEPT && (0..KEPT as u64).all(|i| all.contains_key(&i)));
        let large = vec![0; 256 * 256 * 4];
        let many: Vec<_> = (0..40).map(|i| (i, NOW - 40 + i, 256, &large[..])).collect();
        let file = pack(&many, NOW, 1);
        let (_, all) = slots(&file[..HEAD], file.len() as u64);
        assert!(all.len() == 16 && (24..40).all(|i| all.contains_key(&i)));
        assert!(file.len() < KEPT_BYTES + HEAD);
    }

    /// El archivo puede estar a medias, o ser otra cosa.
    #[test]
    fn un_archivo_estropeado_no_hace_dano() {
        let dots = vec![9; 16 * 16 * 4];
        let own: Vec<_> = (0..5).map(|i| (i, NOW, 16, &dots[..])).collect();
        let good = pack(&own, NOW, 1);
        let mut dice = Dice::new(3);
        for long in 0..good.len() {
            let (_, all) = slots(&good[..long.min(HEAD)], long as u64);
            assert!(all.values().all(|s| s.at as usize + s.long() <= long), "{long}");
        }
        for _ in 0..50_000 {
            let mut bad = good[..200].to_vec();
            for _ in 0..=dice.below(4) {
                let i = dice.below(bad.len());
                bad[i] = [0, 0xFF, 0x7F, dice.below(256) as u8][dice.below(4)];
            }
            let (_, all) = slots(&bad, good.len() as u64);
            assert!(all.values().all(|s| s.at as usize + s.long() <= good.len() && s.side > 0));
        }
        assert_eq!(slots(b"otra cosa que mide bastante mas de lo que mide el principio", 1 << 40), (0, HashMap::new()));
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
                    2 if falls < 3 && dice.below(5) == 0 => {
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
            let guilty = seen.iter().zip(&want).filter(|(a, b)| a != b).count();
            assert!(guilty <= falls, "{seed}: {guilty} sin la suya, {falls} caídas");
        }
    }
}
