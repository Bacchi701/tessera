//! La ventana del mapa: une lo que se va leyendo, el mapa que dibuja otro hilo y la lista, y
//! atiende a quien la usa.
//!
//! Todo lo que se ve de una carpeta cambia a la vez, cuando llega su mapa: hasta entonces se sigue
//! viendo la anterior.

use crate::act::{self, Target};
use crate::drives;
use crate::map::{Ask, Made, Painter};
use crate::walk::Walk;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use tessera_app::board::{self, Place};
use tessera_app::frame::{Input, Mods, Program, Waker, Window};
use tessera_app::programs::{self, How};
use tessera_app::surface::{self, Renderer};
use tessera_app::trash::{self, End};
use tessera_app::{clipboard, log};
use tessera_core::anim::Track;
use tessera_core::command::Command;
use tessera_core::disk::{Guard, Id, Kind, Large, ROOT};
use tessera_core::disk_view::{self, Act, Disk, Row, Shown, Stage, Tab, Way, spots};
use tessera_core::panels::Look;
use tessera_core::treemap::{self, Cell, Item, What};
use tessera_core::ui::{RectF, Scene};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::core::{HSTRING, Result};

/// Lo que duran los pasos de un mapa a otro, en segundos: por una caja, o en el sitio.
const PASS: f32 = 0.28;
const FADE: f32 = 0.16;
/// Lo que dura un aviso.
const NOTE: f64 = 6.0;
/// Lo que se espera a una carpeta antes de decir que tarda.
const SLOW: f64 = 0.4;
/// Lo que se lee antes del primer mapa: si no, saldría vacío.
const SOON: f64 = 0.15;
/// Mientras se lee, cada cuánto se cuenta lo leído y cada cuánto se rehace el mapa.
const COUNT: f64 = 0.2;
const RENEW: f64 = 0.5;
/// Lo más que se deja de rehacer porque se está usando el ratón: que nada cambie de sitio justo
/// cuando se va a pulsar.
const CALM: f64 = 3.0;
/// Lo que se espera a los discos, para que la ventana salga ya con ellos.
const FIRST: Duration = Duration::from_millis(150);
/// Lo que Windows no deja ver solo se enseña si pasa de esta parte de lo ocupado: siempre hay algo
/// que el disco usa para sí.
const SOME: u64 = 200;
const LAYER: u8 = 100;

/// Un mapa puesto en el tablero.
struct Sheet {
    page: board::Id,
    ask: Ask,
    chain: Vec<Id>,
    cells: Vec<Cell>,
    /// En píxeles.
    size: (i32, i32),
}

/// De un mapa a otro.
struct Pass {
    old: Option<Sheet>,
    way: Way,
    t: Track,
}

/// Una lista. Con el puntero encima no cambia de orden, aunque se siga leyendo: se pulsa lo que se ve.
#[derive(Default)]
struct Rows {
    seen: Vec<Row>,
    /// En su orden, si se ven en otro.
    sorted: Option<Vec<Row>>,
}

impl Rows {
    fn set(&mut self, rows: Vec<Row>, steady: bool) {
        self.sorted = steady.then(|| rows.clone());
        self.seen = if steady { disk_view::in_place(&self.seen, rows) } else { rows };
    }

    /// Las pone en su orden. Devuelve si no lo estaban.
    fn sort(&mut self) -> bool {
        self.sorted.take().map(|rows| self.seen = rows).is_some()
    }
}

/// Lo que cuentan los que trabajan para la ventana.
enum News {
    Disks(Vec<Disk>),
    Deleted(Target, End),
}

/// Algo que se ha mandado borrar.
struct Doing {
    turn: u32,
    row: Row,
    path: PathBuf,
}

/// Lo que se elegirá en una carpeta cuando llegue: cómo se llama y si es otra carpeta.
type Then = (Box<[u8]>, bool);

pub struct Browser {
    waker: Waker,
    post: Sender<News>,
    mail: Receiver<News>,
    painter: Painter,
    disks: Vec<Disk>,
    /// Ya se está preguntando por ellos.
    asking: bool,

    walk: Arc<Walk>,
    /// Cuántos recorridos se han empezado. Los números de las carpetas son de uno solo.
    turn: u32,
    /// Si se mira un disco entero, cuál.
    letter: Option<char>,
    born: f64,
    stage: Stage,
    /// Aún no se sabe cuál de las carpetas de este recorrido es la que se estaba viendo.
    lost: bool,
    /// Las carpetas leídas, lo que ocupa todo y las que no se dejan leer.
    counts: (u32, u64, u32),
    count_at: f64,
    /// Han avisado de algo.
    woken: bool,
    /// Lo que Windows no deja ver.
    hidden: u64,

    /// La carpeta que se ve, y de qué recorrido es.
    at: Id,
    live: u32,
    chain: Vec<(Id, String)>,
    head: (u64, u32),
    here: Rows,
    largest: Rows,
    /// Cuándo volver a mirar cuáles son los más grandes.
    largest_at: Option<f64>,
    /// La que se quiere ver, y desde cuándo.
    to: Id,
    since: f64,
    slow: bool,
    then: Option<Then>,

    /// Lo último que se ha mandado dibujar, y si falta que llegue.
    asked: Option<Ask>,
    awaited: bool,
    made: Option<Made>,
    made_at: f64,
    /// Cuándo hay que volver a hacer el mapa, porque lo que hay ha cambiado.
    again: Option<f64>,
    seen: Option<Sheet>,
    pass: Option<Pass>,

    tab: Tab,
    chosen: Option<Row>,
    pointer: Option<(i32, i32)>,
    /// La caja que hay bajo el puntero.
    under: Option<usize>,
    /// Lo que había debajo al pulsar un botón, y qué caja si era el mapa.
    pressed: (Option<Act>, Option<Row>),
    held: bool,
    /// Acaba de haber un doble clic: lo que falta por soltar no es otro.
    twice: bool,
    /// Para qué es el menú abierto.
    target: Option<Row>,
    menu: Vec<Act>,
    acts: Vec<Act>,
    note: Option<(String, f64)>,
    doing: Vec<Doing>,
    guard: Option<Guard>,
    spanish: bool,
    pace: f32,
    first: bool,
    /// Ya se ha apuntado que el tablero falla.
    told: bool,
}

fn folder_of(row: &Row) -> Option<Id> {
    if let What::Folder(id) = row.item.what { Some(id) } else { None }
}

/// La raíz, como se enseña.
fn crumb(root: &Path) -> String {
    let path = root.display().to_string();
    if drives::letter(root).is_some() { path.trim_end_matches('\\').into() } else { path }
}

/// De puntos de la ventana a píxeles.
fn px(r: RectF, scale: f32) -> RectF {
    RectF::new(r.x * scale, r.y * scale, r.w * scale, r.h * scale)
}

fn start(root: &Path, toward: Vec<Box<[u8]>>, waker: Waker) -> Arc<Walk> {
    Arc::new(Walk::new(root, toward, move || waker.wake()))
}

impl Browser {
    /// Empieza a recorrer `root` antes de que se vea la ventana. `own` es lo que recuerda de la otra
    /// vez.
    pub fn new(root: PathBuf, own: &Value, waker: Waker) -> Self {
        let (post, mail) = channel();
        let mut b = Self {
            waker,
            post,
            mail,
            painter: Painter::new(move || waker.wake()),
            disks: vec![],
            asking: false,
            walk: start(&root, vec![], waker),
            turn: 1,
            letter: drives::letter(&root),
            born: 0.0,
            stage: Stage::Reading,
            lost: false,
            counts: (1, 0, 0),
            count_at: 0.0,
            woken: false,
            hidden: 0,
            at: ROOT,
            live: 1,
            chain: vec![(ROOT, crumb(&root))],
            head: (0, 0),
            here: Rows::default(),
            largest: Rows::default(),
            largest_at: None,
            to: ROOT,
            since: 0.0,
            slow: false,
            then: None,
            asked: None,
            awaited: false,
            made: None,
            made_at: 0.0,
            again: None,
            seen: None,
            pass: None,
            tab: if own["tab"] == "largest" { Tab::Largest } else { Tab::Here },
            chosen: None,
            pointer: None,
            under: None,
            pressed: (None, None),
            held: false,
            twice: false,
            target: None,
            menu: vec![],
            acts: vec![],
            note: None,
            doing: vec![],
            guard: None,
            spanish: false,
            pace: 1.0,
            first: true,
            told: false,
        };
        b.ask_disks();
        b
    }

    fn ask_disks(&mut self) {
        if !std::mem::replace(&mut self.asking, true) {
            let post = self.post();
            let _ = std::thread::Builder::new().name("discos".into()).spawn(move || post(News::Disks(drives::all())));
        }
    }

    /// Por donde cuentan algo los demás hilos.
    fn post(&self) -> impl Fn(News) + Send + 'static {
        let (post, waker) = (self.post.clone(), self.waker);
        move |news| {
            let _ = post.send(news);
            waker.wake();
        }
    }

    fn rows(&self) -> &[Row] {
        if self.tab == Tab::Here { &self.here.seen } else { &self.largest.seen }
    }

    fn chosen_at(&self) -> Option<usize> {
        let c = self.chosen.as_ref()?;
        self.rows().iter().position(|r| r.is(c))
    }

    /// Lo que se ve es de este recorrido. Si no, sus carpetas ya no se pueden pedir.
    fn is_live(&self) -> bool {
        self.live == self.turn
    }

    fn path(&self, row: &Row) -> PathBuf {
        let s = self.walk.state();
        match folder_of(row) {
            Some(id) => s.path(id),
            None => s.file(&Large { size: row.item.size, at: row.at, name: row.item.name.clone() }),
        }
    }

    /// Otro recorrido.
    fn walk(&mut self, root: &Path, toward: Vec<Box<[u8]>>, now: f64) {
        self.lost = !toward.is_empty();
        self.walk = start(root, toward, self.waker);
        self.turn += 1;
        self.letter = drives::letter(root);
        (self.born, self.stage, self.counts, self.count_at, self.hidden) = (now, Stage::Reading, (1, 0, 0), now, 0);
        (self.asked, self.awaited, self.made, self.again) = (None, false, None, None);
        self.ask_disks();
    }

    /// Empieza a mirar otra cosa.
    fn open(&mut self, root: &Path, w: &mut Window, now: f64) {
        self.walk(root, vec![], now);
        (self.at, self.to, self.live, self.since) = (ROOT, ROOT, self.turn, now);
        (self.chain, self.head) = (vec![(ROOT, crumb(root))], (0, 0));
        (self.here, self.largest) = (Rows::default(), Rows::default());
        (self.chosen, self.then) = (None, None);
        // El mapa que había se va.
        self.end_pass(w);
        let mut t = Track::new(0.0);
        t.go(1.0, now, FADE * self.pace);
        self.pass = self.seen.take().map(|old| Pass { old: Some(old), way: Way::Fade, t });
        w.top();
    }

    /// Lo vuelve a leer todo, sin salir de la carpeta en la que se está.
    fn read_again(&mut self, w: &mut Window, now: f64) {
        if self.lost {
            return;
        }
        let (root, toward) = {
            let s = self.walk.state();
            let names = s.tree.chain(self.to).into_iter().skip(1).map(|id| s.tree.name(id).into());
            (s.path(ROOT), names.collect())
        };
        if self.then.is_none() && self.tab == Tab::Here {
            self.then = self.chosen.as_ref().map(|r| (r.item.name.clone(), folder_of(r).is_some()));
        }
        self.walk(&root, toward, now);
        (self.to, self.since) = (ROOT, now);
        w.refresh();
    }

    fn go(&mut self, to: Id, then: Option<Then>, w: &mut Window, now: f64) {
        if !self.is_live() || self.lost {
            return;
        }
        self.then = then;
        if to == self.at && to == self.to {
            return self.arrive(false, w);
        }
        (self.to, self.since, self.slow) = (to, now, false);
        if self.stage == Stage::Reading {
            self.walk.state().hurry(to);
        }
        w.refresh();
    }

    /// A la que contiene la que se está viendo, con ella elegida.
    fn up(&mut self, w: &mut Window, now: f64) {
        if !self.is_live() || self.lost {
            return;
        }
        let parent = {
            let s = self.walk.state();
            let chain = s.tree.chain(self.to);
            chain.len().checked_sub(2).map(|n| (chain[n], s.tree.name(self.to).into()))
        };
        if let Some((id, name)) = parent {
            self.go(id, Some((name, true)), w, now);
        }
    }

    /// A la carpeta en la que está un archivo, con él elegido.
    fn show_file(&mut self, row: &Row, w: &mut Window, now: f64) {
        if self.tab == Tab::Largest {
            self.tab = Tab::Here;
            w.top();
        }
        self.go(row.at, Some((row.item.name.clone(), false)), w, now);
    }

    /// Las filas de la carpeta son otras: se elige lo que se quería, o se conserva lo elegido.
    fn arrive(&mut self, moved: bool, w: &mut Window) {
        if self.tab == Tab::Here && moved {
            self.chosen = None;
            w.top();
        }
        if let Some((name, folder)) = self.then.take() {
            let found = self.here.seen.iter().find(|r| r.item.name == name && folder_of(r).is_some() == folder);
            match found.cloned() {
                Some(row) if self.tab == Tab::Here => self.choose(row, w),
                // Aún puede salir: su carpeta puede estar por leer.
                None if self.stage == Stage::Reading => self.then = Some((name, folder)),
                _ => {}
            }
        }
        if self.chosen_at().is_none() {
            self.chosen = None;
        }
        w.refresh();
    }

    fn choose(&mut self, row: Row, w: &mut Window) {
        (self.chosen, self.then) = (Some(row), None);
        let v = Shown { rows: self.rows(), tab: self.tab, ..Default::default() };
        if let Some(r) = self.chosen_at().and_then(|n| disk_view::place(&v, n, w.room())) {
            w.reveal(r);
        }
        w.refresh();
    }

    fn set_tab(&mut self, tab: Tab, w: &mut Window) {
        if tab != self.tab {
            self.tab = tab;
            if tab == Tab::Largest {
                self.list_largest(w);
            }
            if self.chosen_at().is_none() {
                self.chosen = None;
            }
            w.top();
        }
    }

    fn list_largest(&mut self, w: &mut Window) {
        let s = self.walk.state();
        let row = |l: &Large| Row {
            item: Item { what: What::File(Kind::of(&l.name)), name: l.name.clone(), size: l.size, files: 1 },
            at: l.at,
            note: s.path(l.at).display().to_string(),
        };
        let rows = s.largest.sorted().into_iter().map(row).collect();
        drop(s);
        self.largest.set(rows, self.is_over_rows(w));
        self.largest_at = None;
        w.refresh();
    }

    /// Lo que han contado los demás hilos.
    fn hear(&mut self, w: &mut Window, now: f64) {
        while let Ok(news) = self.mail.try_recv() {
            match news {
                News::Disks(disks) => {
                    (self.disks, self.asking) = (disks, false);
                    w.refresh();
                }
                News::Deleted(target, end) => self.deleted(&target, end, w, now),
            }
        }
    }

    fn deleted(&mut self, target: &Target, end: End, w: &mut Window, now: f64) {
        let Some(n) = self.doing.iter().position(|d| d.path == target.path) else { return };
        let d = self.doing.remove(n);
        let name = String::from_utf8_lossy(&d.row.item.name).into_owned();
        let note = match (end, self.spanish) {
            (End::Kept, _) => return,
            (End::Binned, true) => format!("«{name}» está en la Papelera. El espacio se libera al vaciarla"),
            (End::Binned, false) => format!("“{name}” is in the Recycle Bin. Empty it to free the space"),
            (End::Gone, true) => format!("«{name}» se ha borrado"),
            (End::Gone, false) => format!("“{name}” was deleted"),
        };
        self.note = Some((note, now + NOTE));
        w.refresh();
        if d.turn != self.turn {
            return;
        }
        // Si se estaba dentro, se sale.
        let out = {
            let mut s = self.walk.state();
            let s = &mut *s;
            let mut out = None;
            if let Some(id) = folder_of(&d.row) {
                let tree = &s.tree;
                s.largest.keep(|l| !tree.is_in(l.at, id));
                out = tree.is_in(self.to, id).then_some(d.row.at);
                s.tree.cut(id);
            } else {
                s.largest.keep(|l| (l.at, &l.name) != (d.row.at, &d.row.item.name));
                s.tree.less(d.row.at, 1, d.row.item.size);
            }
            out
        };
        if let Some(to) = out {
            self.go(to, None, w, now);
        }
        self.painter.renew();
        self.again = Some(now);
        self.counts.1 = self.walk.state().tree.size(ROOT);
        self.list_largest(w);
    }

    /// Por dónde va la lectura.
    fn count(&mut self, w: &mut Window, now: f64) {
        if self.stage != Stage::Reading || (now < self.count_at && !self.woken) {
            return;
        }
        let (counts, done, missing, here) = {
            let s = self.walk.state();
            let counts = (s.tree.folders() as u32, s.tree.size(ROOT), s.denied);
            (counts, s.done, s.missing, s.is_settled().then_some(s.here))
        };
        (self.counts, self.count_at) = (counts, now + COUNT);
        if let Some(here) = here.filter(|_| self.lost) {
            (self.lost, self.to) = (false, here);
        }
        if done {
            self.stage = if missing { Stage::Missing } else { Stage::Done };
            if let Some(d) = self.letter.and_then(drives::one) {
                let rest = d.used.saturating_sub(counts.1);
                self.hidden = if rest >= d.used / SOME { rest } else { 0 };
            }
            (self.again, self.largest_at) = (Some(now), Some(now));
            // Lo que hacía falta para no contar dos veces lo mismo ya se ha soltado.
            surface::give_back();
        }
        w.refresh();
    }

    /// Pone los mapas que lleguen, si es buen momento.
    fn take(&mut self, w: &mut Window, now: f64) {
        if let Some(m) = self.painter.take() {
            self.awaited &= self.asked.as_ref() != Some(&m.ask);
            self.made = Some(m);
        }
        let Some(m) = self.made.take().filter(|m| (m.ask.turn, m.ask.id) == (self.turn, self.to)) else { return };
        // Que cambie lo que se está mirando puede esperar; que cambie de sitio lo que se va a pulsar,
        // no.
        let same = self.seen.as_ref().is_some_and(|s| s.ask == m.ask) && self.then.is_none();
        if w.has_menu() || self.held || (same && w.busy() && now < self.made_at + CALM) {
            self.made = Some(m);
            return;
        }
        if let Err(e) = self.put(m, w, now) {
            log::line(&format!("mapa: {}", e.message()));
        }
    }

    fn put(&mut self, m: Made, w: &mut Window, now: f64) -> Result<()> {
        let Made { ask, cells, rows, picture } = m;
        let page = {
            let Some(mut b) = w.board() else { return Ok(()) };
            let page = b.add(LAYER)?;
            if let Err(e) = b.fill(page, &picture, None) {
                b.remove(page);
                return Err(e);
            }
            page
        };
        let (chain, names, head) = {
            let s = self.walk.state();
            let chain = s.tree.chain(ask.id);
            let name = |id: &Id| {
                let name = String::from_utf8_lossy(s.tree.name(*id)).into_owned();
                (*id, if *id == ROOT { crumb(Path::new(&name)) } else { name })
            };
            let names: Vec<_> = chain.iter().map(name).collect();
            (chain, names, (s.tree.size(ask.id) + ask.hidden, s.tree.files(ask.id)))
        };
        self.end_pass(w);
        let old = self.seen.take();
        let near = old.as_ref().filter(|o| (o.ask.turn, o.ask.room) == (ask.turn, ask.room));
        let way = near.map_or(Way::Fade, |o| disk_view::way((&o.chain, &o.cells), (&chain, &cells)));
        let mut t = Track::new(0.0);
        t.go(1.0, now, if way == Way::Fade { FADE } else { PASS } * self.pace);
        self.pass = Some(Pass { old, way, t });
        let moved = !self.is_live() || self.at != ask.id;
        self.here.set(rows, !moved && self.is_over_rows(w));
        (self.at, self.live, self.chain, self.head) = (ask.id, ask.turn, names, head);
        self.seen = Some(Sheet { page, ask, chain, cells, size: picture.size });
        (self.made_at, self.slow) = (now, false);
        if self.stage == Stage::Reading {
            self.again = Some(now + RENEW);
        }
        self.arrive(moved, w);
        Ok(())
    }

    /// Se acaba de golpe el paso que hubiera.
    fn end_pass(&mut self, w: &mut Window) {
        if let (Some(old), Some(mut b)) = (self.pass.take().and_then(|p| p.old), w.board()) {
            b.retire(old.page);
        }
    }

    /// Manda hacer el mapa que toque, si no es el último que se ha pedido.
    fn order(&mut self, w: &Window, now: f64) {
        let early = self.stage == Stage::Reading && now < self.born + SOON;
        let hole = spots(w.room()).map;
        if self.lost || early || hole.w < 1.0 || hole.h < 1.0 {
            return;
        }
        let ask = Ask {
            turn: self.turn,
            id: self.to,
            room: (hole.w, hole.h),
            scale: w.scale(),
            look: w.look().clone(),
            spanish: self.spanish,
            hidden: if self.to == ROOT { self.hidden } else { 0 },
        };
        let late = self.again.is_some_and(|t| now >= t) && !self.awaited;
        if late || self.asked.as_ref() != Some(&ask) {
            self.painter.ask(&self.walk, ask.clone());
            (self.asked, self.awaited, self.again) = (Some(ask), true, None);
        }
    }

    /// Coloca los mapas como van en este instante.
    fn lay(&mut self, w: &mut Window, now: f64) -> Result<()> {
        let (hole, scale) = (spots(w.room()).map, w.scale());
        let room = (hole.w, hole.h);
        // Al cambiar de tamaño, las cajas por las que se pasaba ya no están donde estaban.
        let same = self.seen.as_ref().is_none_or(|s| s.ask.room == room);
        if self.pass.as_ref().is_some_and(|p| !p.t.moves(now) || !same) {
            self.end_pass(w);
            w.refresh();
        }
        let (way, t) = self.pass.as_ref().map_or((Way::Fade, 1.0), |p| (p.way, p.t.at(now)));
        let [old, new] = way.at(room, t);
        let leaving = self.pass.as_ref().and_then(|p| p.old.as_ref());
        let Some(mut b) = w.board() else { return Ok(()) };
        b.crop(LAYER, px(hole, scale))?;
        for (sheet, (r, opacity)) in [(leaving, old), (self.seen.as_ref(), new)] {
            let Some(s) = sheet else { continue };
            let r = px(RectF::new(hole.x + r.x, hole.y + r.y, r.w, r.h), scale);
            let matrix = [r.w / s.size.0 as f32, 0.0, 0.0, r.h / s.size.1 as f32, r.x, r.y];
            b.place(s.page, Place { matrix, opacity, blocky: false })?;
        }
        Ok(())
    }

    /// El mapa, si está quieto y es para este hueco: lo que se ve es lo que se pulsa. Rehacerlo en el
    /// sitio no es moverlo.
    fn map(&self, room: (f32, f32)) -> Option<&Sheet> {
        let hole = spots(room).map;
        let s = self.seen.as_ref().filter(|s| self.is_live() && s.ask.room == (hole.w, hole.h))?;
        let still = |p: &Pass| p.old.as_ref().is_some_and(|o| o.ask == s.ask);
        self.pass.as_ref().is_none_or(still).then_some(s)
    }

    /// El puntero está en la lista.
    fn is_over_rows(&self, w: &Window) -> bool {
        let list = spots(w.room()).list.zip(self.pointer);
        list.is_some_and(|(l, (x, y))| l.contains(x as f32 / w.scale(), y as f32 / w.scale()))
    }

    /// La caja que hay bajo el puntero.
    fn aim(&self, w: &Window) -> Option<usize> {
        let (s, (x, y), hole) = (self.map(w.room())?, self.pointer?, spots(w.room()).map);
        treemap::under(&s.cells, x as f32 / w.scale() - hole.x, y as f32 / w.scale() - hole.y)
    }

    /// Lo mismo, con todo lo que hace falta para hacer algo con ella aunque el mapa cambie.
    fn aimed(&self, w: &Window) -> Option<Row> {
        self.row_of(self.aim(w)?)
    }

    fn row_of(&self, cell: usize) -> Option<Row> {
        self.seen.as_ref().map(|s| disk_view::row(&s.cells, cell, self.at))
    }

    /// Cuándo hace falta despertar, y lo que cambia solo con el tiempo. En reposo, nada.
    fn clock(&mut self, w: &mut Window, now: f64) {
        if self.note.take_if(|n| now >= n.1).is_some() {
            w.refresh();
        }
        let waits = self.to != self.at && !self.lost;
        let slow = waits && now >= self.since + SLOW;
        if std::mem::replace(&mut self.slow, slow) != slow {
            w.refresh();
        }
        if self.largest_at.is_some_and(|t| now >= t) && !w.busy() {
            self.list_largest(w);
        }
        let reading = self.stage == Stage::Reading;
        if reading && self.tab == Tab::Largest && self.largest_at.is_none() {
            self.largest_at = Some(now + RENEW);
        }
        let next = [
            reading.then_some(self.count_at),
            (reading && self.asked.is_none()).then_some(self.born + SOON),
            self.again.filter(|_| !self.awaited),
            (waits && !slow).then_some(self.since + SLOW),
            self.note.as_ref().map(|n| n.1),
            self.largest_at.map(|t| t.max(now + 0.25)),
            self.made.as_ref().map(|_| now + 0.25),
        ];
        if let Some(t) = next.into_iter().flatten().reduce(f64::min) {
            w.wake_in(((t - now).max(0.0) * 1000.0) as u32 + 1);
        }
    }

    fn click(&mut self, act: Act, w: &mut Window, now: f64) {
        match act {
            Act::Disk(letter) if self.letter == Some(letter) && self.is_live() => self.go(ROOT, None, w, now),
            Act::Disk(letter) => self.open(Path::new(&format!(r"{letter}:\")), w, now),
            Act::Again => self.read_again(w, now),
            Act::Go(id) => {
                // De dónde se viene.
                let from = self.chain.iter().skip_while(|(i, _)| *i != id).nth(1).map(|(i, _)| *i);
                let from = from.filter(|_| self.is_live()).map(|i| (self.walk.state().tree.name(i).into(), true));
                self.go(id, from, w, now);
            }
            Act::Map => {
                // Solo si se suelta en la misma en la que se pulsó.
                let same = |r: &Row| self.pressed.1.as_ref().is_some_and(|p| p.is(r));
                if let Some(row) = self.aimed(w).filter(same) {
                    self.touch(row, w, now);
                }
            }
            Act::Tab(tab) => self.set_tab(tab, w),
            Act::Row(n) => {
                let Some(row) = self.rows().get(n).cloned() else { return };
                match folder_of(&row) {
                    Some(id) => self.go(id, None, w, now),
                    None => self.choose(row, w),
                }
            }
            _ => {}
        }
    }

    /// Se pulsa una caja del mapa.
    fn touch(&mut self, row: Row, w: &mut Window, now: f64) {
        let listed = |rows: &[Row]| rows.iter().any(|r| r.is(&row));
        match row.item.what {
            What::Folder(id) => self.go(id, None, w, now),
            What::File(_) if self.tab == Tab::Largest && listed(&self.largest.seen) => self.choose(row, w),
            What::File(_) => self.show_file(&row, w, now),
            What::Rest | What::Hidden => {}
        }
    }

    /// Lo que se hace con una fila o con una caja: lo mismo que ofrece su menú.
    fn act(&mut self, act: Act, row: &Row, w: &mut Window, now: f64) {
        if !self.is_live() || matches!(row.item.what, What::Rest | What::Hidden) {
            return;
        }
        let path = || self.path(row);
        let said = match act {
            Act::Enter => {
                match folder_of(row) {
                    Some(id) => self.go(id, None, w, now),
                    None => self.show_file(row, w, now),
                }
                Ok(())
            }
            Act::Open => programs::open(&path().display().to_string()),
            // La de un archivo se abre con él elegido.
            Act::Folder if folder_of(row).is_some() => programs::open(&path().display().to_string()),
            Act::Folder => programs::open_as(How::Folder, &path().display().to_string()),
            Act::Copy => {
                clipboard::copy(w.hwnd(), &path().display().to_string());
                Ok(())
            }
            Act::Delete => {
                self.delete(row);
                Ok(())
            }
            _ => Ok(()),
        };
        if let Err(e) = said {
            log::line(&e);
        }
    }

    /// Solo con todo leído: antes no se sabría decir cuánto ocupa.
    fn can_delete(&mut self, row: &Row) -> bool {
        if self.stage != Stage::Done || !self.is_live() || matches!(row.item.what, What::Rest | What::Hidden) {
            return false;
        }
        let path = self.path(row);
        let guard = self.guard.get_or_insert_with(act::guard);
        let doing = self.doing.iter().any(|d| d.path == path);
        if doing || !trash::is_exact(&path) || !guard.allows(&path.to_string_lossy()) {
            return false;
        }
        let how = unsafe { GetFileAttributesW(&HSTRING::from(path.as_path())) };
        how != INVALID_FILE_ATTRIBUTES && how & FILE_ATTRIBUTE_SYSTEM.0 == 0
    }

    fn delete(&mut self, row: &Row) {
        if !self.can_delete(row) {
            return;
        }
        let path = self.path(row);
        let files = folder_of(row).map(|_| row.item.files);
        let target = Target { path: path.clone(), size: row.item.size, files };
        self.doing.push(Doing { turn: self.turn, row: row.clone(), path });
        let post = self.post();
        act::start(target, move |target, end| post(News::Deleted(target, end)));
    }

    fn open_menu(&mut self, at: (i32, i32), w: &mut Window) {
        let origin = w.origin();
        let mouse = self.pointer.is_some_and(|(x, y)| (x + origin.0, y + origin.1) == at);
        // Una caja del mapa ya se está viendo donde está.
        let (row, tab) = match &self.pressed {
            (Some(Act::Map), row) if mouse => (row.clone(), Tab::Here),
            // Lo que no es de nada no tiene menú. Una fila ya se ha elegido al pulsarla.
            (on, _) if mouse && !matches!(on, Some(Act::Row(_))) => return,
            _ => (self.chosen.clone(), self.tab),
        };
        let Some(row) = row.filter(|_| self.is_live()) else { return };
        let delete = self.can_delete(&row);
        let (items, acts) = disk_view::menu(row.item.what, tab, delete, self.spanish);
        (self.menu, self.target) = (acts, Some(row));
        w.menu(items, at);
    }

    /// Mueve lo elegido en la lista.
    fn step_to(&mut self, k: VIRTUAL_KEY, w: &mut Window) {
        let Some(last) = self.rows().len().checked_sub(1) else { return };
        let page = || {
            let v = Shown { rows: self.rows(), tab: self.tab, ..Default::default() };
            let (list, row) = (spots(w.room()).list, disk_view::place(&v, 0, w.room()));
            list.zip(row).map_or(10, |(l, r)| ((l.bottom() - r.y) / r.h).max(1.0) as usize)
        };
        let to = match (k, self.chosen_at()) {
            (VK_HOME, _) => 0,
            (VK_END, _) => last,
            (_, None) => 0,
            (VK_DOWN, Some(n)) => n + 1,
            (VK_UP, Some(n)) => n.saturating_sub(1),
            (VK_NEXT, Some(n)) => n + page(),
            (_, Some(n)) => n.saturating_sub(page()),
        };
        let row = self.rows()[to.min(last)].clone();
        self.choose(row, w);
    }

    fn key(&mut self, k: VIRTUAL_KEY, m: Mods, w: &mut Window, now: f64) {
        match k {
            VK_BACK | VK_BROWSER_BACK => self.up(w, now),
            VK_LEFT | VK_UP if m.alt => self.up(w, now),
            VK_DOWN | VK_UP | VK_NEXT | VK_PRIOR | VK_HOME | VK_END => self.step_to(k, w),
            VK_F5 => self.read_again(w, now),
            VK_TAB if m.ctrl => self.set_tab(if self.tab == Tab::Here { Tab::Largest } else { Tab::Here }, w),
            VK_ESCAPE => {
                (self.chosen, self.then) = (None, None);
                w.refresh();
            }
            _ => {
                let act = match k {
                    // Uno de la carpeta que se está viendo ya está donde está.
                    VK_RETURN if self.tab == Tab::Largest || self.chosen.as_ref().and_then(folder_of).is_some() => {
                        Act::Enter
                    }
                    VK_DELETE => Act::Delete,
                    VK_C if m.ctrl => Act::Copy,
                    _ => return,
                };
                if let Some(row) = self.chosen.clone() {
                    self.act(act, &row, w, now);
                }
            }
        }
    }

    fn point(&mut self, w: &mut Window) {
        // Con el menú abierto sigue marcada la caja de la que es.
        let under = if w.has_menu() { self.under } else { self.aim(w) };
        if under != self.under {
            self.under = under;
            w.refresh();
        }
        let is_used = self.held || w.has_menu() || self.is_over_rows(w);
        if !is_used && self.here.sort() | self.largest.sort() {
            w.refresh();
        }
    }

    fn shown(&self, room: (f32, f32)) -> Shown<'_> {
        let (hole, sheet) = (spots(room).map, self.map(room));
        let whole = |r: RectF| RectF::new(hole.x + r.x, hole.y + r.y, r.w, r.h);
        let of = |s: &Sheet, n: usize| s.cells.get(n).map(|c| whole(c.rect));
        let chosen = self.chosen_at();
        let marked = sheet.zip(chosen).and_then(|(s, n)| of(s, disk_view::cell(&s.cells, self.at, &self.rows()[n])?));
        let under = sheet.zip(self.under).and_then(|(s, n)| Some((of(s, n)?, self.row_of(n)?)));
        let slow = if self.spanish { "Leyendo la carpeta…" } else { "Reading the folder…" };
        let used = self.letter.and_then(|l| self.disks.iter().find(|d| d.letter == l)).map(|d| d.used);
        Shown {
            disks: &self.disks,
            letter: self.letter,
            chain: self.chain.clone(),
            size: self.head.0,
            files: self.head.1,
            stage: self.stage,
            folders: self.counts.0,
            read: self.counts.1,
            used,
            denied: self.counts.2,
            tab: self.tab,
            rows: self.rows(),
            chosen,
            under,
            marked,
            note: if self.slow { slow.into() } else { self.note.as_ref().map_or(String::new(), |n| n.0.clone()) },
            spanish: self.spanish,
        }
    }
}

impl Program for Browser {
    fn draw(&mut self, room: (f32, f32), by: f32, look: &Look, r: &Renderer) -> Scene {
        let (scene, acts) = disk_view::draw(&self.shown(room), room, by, look, r);
        self.acts = acts;
        scene
    }

    fn on(&mut self, e: Input, w: &mut Window) {
        let now = w.now();
        let act = |c: &Command| if let Command::Pick(n) = c { self.acts.get(*n).copied() } else { None };
        match e {
            Input::Front(true) => self.ask_disks(),
            Input::Woken => self.woken = true,
            Input::Pointer(at) => self.pointer = at,
            Input::Press { on, right } => {
                let on = on.as_ref().and_then(act);
                (self.held, self.twice, self.pressed) = (true, false, (on, self.aimed(w)));
                if let (true, Some(Act::Row(n))) = (right, on)
                    && let Some(row) = self.rows().get(n).cloned()
                {
                    self.choose(row, w);
                }
            }
            Input::Release => self.held = false,
            Input::Double(on) => {
                self.twice = true;
                // En los más grandes, a donde está. En una carpeta, el primero ya ha entrado.
                if let (Tab::Largest, Some(Act::Row(n))) = (self.tab, on.as_ref().and_then(act))
                    && let Some(row) = self.rows().get(n).cloned()
                {
                    self.act(Act::Enter, &row, w, now);
                }
            }
            Input::Click(c) => {
                if let Some(a) = act(&c).filter(|_| !self.twice) {
                    self.click(a, w, now);
                }
            }
            Input::Menu(at) => self.open_menu(at, w),
            Input::Chosen(n) => {
                if let (Some(a), Some(row)) = (self.menu.get(n).copied(), self.target.take()) {
                    self.act(a, &row, w, now);
                }
            }
            Input::Key(k, m) => self.key(k, m, w, now),
            Input::Wheel { turns, .. } => w.roll(turns),
            Input::Dropped(files) => {
                if let Some(path) = files.into_iter().next().and_then(whole) {
                    self.open(&path, w, now);
                }
            }
            _ => {}
        }
    }

    fn step(&mut self, w: &mut Window, now: f64) -> bool {
        self.pace = if w.settings().animations.enabled { 1.0 } else { 0.0 };
        self.spanish = w.settings().spanish;
        if std::mem::take(&mut self.first)
            && let Ok(News::Disks(disks)) = self.mail.recv_timeout(FIRST)
        {
            (self.disks, self.asking) = (disks, false);
        }
        self.hear(w, now);
        self.count(w, now);
        self.woken = false;
        self.take(w, now);
        self.order(w, now);
        let laid = self.lay(w, now);
        if let Err(e) = laid.as_ref()
            && !self.told
        {
            log::line(&format!("tablero: {}", e.message()));
        }
        self.told = laid.is_err();
        self.point(w);
        self.clock(w, now);
        self.pass.is_some()
    }

    fn keep(&self) -> Value {
        json!({ "tab": if self.tab == Tab::Largest { "largest" } else { "here" } })
    }

    fn describe(&self, w: &Window) -> Value {
        let (origin, scale, v) = (w.origin(), w.scale(), self.shown(w.room()));
        let screen = |r: RectF| {
            let r = px(r, scale);
            let at = |v: f32| v.round() as i32;
            json!({"x": at(r.x) + origin.0, "y": at(r.y) + origin.1, "w": at(r.w), "h": at(r.h)})
        };
        let hole = spots(w.room()).map;
        let title = |i: &Item| disk_view::title(i, self.spanish);
        let place = |a: Act| self.acts.iter().position(|b| *b == a).and_then(|i| w.place_of(&Command::Pick(i)));
        let row = |(n, r): (usize, &Row)| {
            json!({"name": title(&r.item), "size": r.item.size, "files": r.item.files, "note": r.note,
                "rect": place(Act::Row(n))})
        };
        let cell = |c: &Cell| {
            let r = RectF::new(hole.x + c.rect.x, hole.y + c.rect.y, c.rect.w, c.rect.h);
            json!({"name": title(&c.item), "size": c.item.size, "depth": c.depth, "open": c.open, "rect": screen(r)})
        };
        let sheet = self.seen.as_ref();
        json!({
            "disks": v.disks.iter().map(|d| d.letter).collect::<Vec<_>>(), "letter": v.letter,
            "chain": v.chain.iter().map(|c| &c.1).collect::<Vec<_>>(),
            "ids": v.chain.iter().map(|c| c.0).collect::<Vec<_>>(),
            "size": v.size, "files": v.files, "stage": format!("{:?}", v.stage), "folders": v.folders,
            "read": v.read, "used": v.used, "denied": v.denied, "hidden": self.hidden,
            "tab": format!("{:?}", v.tab), "rows": v.rows.iter().enumerate().map(row).collect::<Vec<_>>(),
            "chosen": v.chosen.map(|n| title(&v.rows[n].item)), "under": v.under.as_ref().map(|u| title(&u.1.item)),
            "marked": v.marked.map(screen), "note": v.note, "steady": self.is_over_rows(w),
            "cells": sheet.map_or(vec![], |s| s.cells.iter().map(cell).collect()),
            "map": screen(hole), "moves": self.pass.is_some(),
            "image": sheet.map(|s| {
                let at = screen(hole);
                json!({"x": at["x"], "y": at["y"], "w": s.size.0, "h": s.size.1})
            }),
            "waiting": self.awaited || self.made.is_some() || self.again.is_some() || self.lost || self.to != self.at
                || !self.is_live(),
            "buttons": self.acts.iter().enumerate()
                .map(|(i, a)| json!({"act": format!("{a:?}"), "rect": w.place_of(&Command::Pick(i))}))
                .collect::<Vec<_>>(),
        })
    }
}

/// La ruta entera de lo que se pide mirar. De un archivo, su carpeta.
pub fn whole(path: PathBuf) -> Option<PathBuf> {
    let path = std::path::absolute(path).ok()?;
    if path.is_file() { path.parent().map(PathBuf::from) } else { Some(path) }
}
