//! La ventana de una foto: une lo que se lee, las cuentas y el tablero, y atiende a quien la mira.

use crate::act::{self, Done, Job};
use crate::copy;
use crate::reader::{Folder, Image, Known, Moving, Opened, Reader, Stamp, What};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tessera_app::board::{Board, Id, PLAIN, Picture, Place};
use tessera_app::frame::{Input, Mods, Pointer, Program, Waker, Window};
use tessera_app::log;
use tessera_app::programs::{self, How};
use tessera_app::surface::Renderer;
use tessera_core::anim::Track;
use tessera_core::command::Command;
use tessera_core::panels::Look;
use tessera_core::photo::{Album, Camera, Go, Piece, Pose, Size, View, Want, matrix, need, other, wheel};
use tessera_core::photo_view::{self, Act, Shown, Trouble};
use tessera_core::ui::{Color, RectF, Scene};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::core::Result;

/// Lo que duran los movimientos, en segundos.
const WHEEL: f32 = 0.14;
const MOVE: f32 = 0.24;
const FADE: f32 = 0.16;
/// Lo que se corre una foto al entrar o al irse, en puntos.
const SIDE: f32 = 28.0;
/// Lo que siguen los botones sin mover el ratón, y lo que dura un aviso.
const BAR: f64 = 2.0;
const NOTE: f64 = 2.5;
/// Lo que se espera a una foto antes de decir que tarda.
const SLOW: f64 = 0.45;
/// Sin tocar nada durante este rato, se suelta lo que solo servía para ir más deprisa.
const REST: f64 = 10.0;
/// Lo que se espera a la primera, para que la ventana salga ya con ella.
const FIRST: Duration = Duration::from_millis(150);
/// A partir de este aumento se ven los puntos.
const BLOCKY: f32 = 4.0;
/// Se pide otro trozo cuando al de ahora le queda menos de este margen, en ventanas.
const SOON: f32 = 0.05;
/// Las muescas de la rueda que valen un botón o una tecla.
const STEP: f32 = 2.0;
/// Lo que se ve una foto mientras se borra.
const DIM: f32 = 0.35;
/// Detrás de lo transparente: se distinguen en él tanto lo blanco como lo negro.
const SHEER: Color = Color { r: 0x76, g: 0x76, b: 0x76, a: 255 };
const LAYER: u8 = 100;

/// Una foto puesta en el tablero.
struct Print {
    n: u32,
    path: PathBuf,
    raw: (i32, i32),
    /// Con lo que la haya girado quien la mira.
    pose: Pose,
    turns: Track,
    camera: Camera,
    /// Se ve entera, y así sigue aunque la ventana cambie de tamaño.
    fits: bool,
    back: Option<Id>,
    /// Entera, y a qué tamaño está leída.
    whole: (Id, (i32, i32)),
    /// El trozo que se ve, con más detalle.
    part: Option<(Id, Want)>,
    /// Lo que se ha pedido leer y aún no ha llegado.
    asked: Option<Want>,
    film: Option<Arc<Moving>>,
    light: Track,
    side: Track,
}

impl Print {
    fn stored(&self) -> Size {
        (self.raw.0 as f32, self.raw.1 as f32)
    }
    fn size(&self) -> Size {
        self.pose.size(self.stored())
    }
    fn moves(&self, now: f64) -> bool {
        self.turns.moves(now) || self.camera.moves(now) || self.light.moves(now) || self.side.moves(now)
    }

    fn lay(&self, b: &mut Board, opacity: f32, now: f64) -> Result<()> {
        let (raw, v, turns) = (self.stored(), self.camera.at(now), self.turns.at(now));
        let still = !self.turns.moves(now) && !self.camera.moves(now) && !self.side.moves(now);
        let v = View { x: v.x + self.side.at(now), ..v };
        let all = RectF::new(0.0, 0.0, raw.0, raw.1);
        let place = |piece: Piece, exact: bool| Place {
            matrix: matrix(&piece, raw, self.pose.mirror, turns, &v, still),
            opacity: opacity.clamp(0.0, 1.0),
            blocky: exact && v.zoom >= BLOCKY,
        };
        if let Some(id) = self.back {
            b.place(id, place(Piece { of: all, size: (PLAIN, PLAIN) }, false))?;
        }
        let (id, level) = self.whole;
        b.place(id, place(Piece { of: all, size: level }, level == self.raw))?;
        if let Some((id, want)) = &self.part {
            b.place(*id, place(want.piece(self.raw), want.level == self.raw))?;
        }
        Ok(())
    }

    fn sheets(&self) -> impl Iterator<Item = Id> {
        let part = self.part.as_ref().map(|p| p.0);
        self.back.into_iter().chain([self.whole.0]).chain(part)
    }
}

/// Una hoja nueva con lo que ponga `fill`.
fn sheet(b: &mut Board, fill: impl FnOnce(&mut Board, Id) -> Result<()>) -> Result<Id> {
    let id = b.add(LAYER)?;
    let filled = fill(b, id);
    if filled.is_err() {
        b.remove(id);
    }
    filled.map(|_| id)
}

/// La foto pedida.
#[derive(Default)]
struct Asked {
    n: u32,
    path: PathBuf,
    /// Desde cuándo se espera, si aún no ha contestado nadie.
    since: Option<f64>,
    /// La nombraron al abrirla, y no se ha llegado a ver. Si no está, no se pasa a otra: hay que
    /// decirlo.
    named: bool,
}

struct Drag {
    last: (i32, i32),
    /// Los últimos sitios por los que ha pasado y cuándo, para saber a qué velocidad se suelta.
    trail: VecDeque<(f64, (i32, i32))>,
}

/// Lo que cuentan los que trabajan para la ventana.
enum News {
    Done(Done),
    Copied(bool),
}

pub struct Viewer {
    reader: Reader,
    waker: Waker,
    mail: Arc<Mutex<Vec<News>>>,
    /// Los encargos que están en marcha.
    doing: Vec<(Job, PathBuf)>,

    dir: PathBuf,
    album: Album,
    /// Ya se sabe qué hay en la carpeta, y cómo estaba cuando se miró.
    listed: bool,
    folder: Stamp,
    looking: bool,
    /// Adónde ir en cuanto se sepa.
    going: Option<Go>,
    /// Hacia dónde se van pasando.
    heading: Option<Go>,

    asked: Asked,
    /// Cómo estaba el archivo cuando se abrió.
    file: Stamp,
    seen: Option<Print>,
    leaving: Vec<Print>,
    trouble: Option<Trouble>,
    slow: bool,
    /// Cuándo soltar lo que solo sirve para ir más deprisa.
    rest_at: Option<f64>,

    /// Lo que se ve el dibujo de encima: los botones y los avisos.
    veil: Track,
    bar_until: f64,
    note: Option<(String, f64)>,
    pointer: Option<(i32, i32)>,
    drag: Option<Drag>,
    room: (i32, i32),
    origin: (i32, i32),
    /// Se acaba de pasar a pantalla completa, o de volver.
    jumped: bool,
    pace: f32,
    first: bool,
    /// Ya se ha apuntado que el tablero falla.
    told: bool,
    shown: Shown,
    acts: Vec<Act>,
    menu: Vec<Act>,
}

fn name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

impl Viewer {
    /// `first` es la que `reader` ya está leyendo.
    pub fn new(reader: Reader, first: Option<(u32, PathBuf)>, waker: Waker) -> Self {
        reader.tell(move || waker.wake());
        let mut v = Self {
            reader,
            waker,
            mail: Arc::default(),
            doing: vec![],
            dir: PathBuf::new(),
            album: Album::default(),
            listed: false,
            folder: None,
            looking: false,
            going: None,
            heading: None,
            asked: Asked::default(),
            file: None,
            seen: None,
            leaving: vec![],
            trouble: Some(Trouble::Empty),
            slow: false,
            rest_at: None,
            veil: Track::new(0.0),
            bar_until: BAR,
            note: None,
            pointer: None,
            drag: None,
            room: (0, 0),
            origin: (0, 0),
            jumped: false,
            pace: 1.0,
            first: true,
            told: false,
            shown: Shown::default(),
            acts: vec![],
            menu: vec![],
        };
        if let Some((n, path)) = first {
            v.trouble = None;
            v.named(n, path, 0.0);
        }
        v
    }

    fn space(&self) -> Size {
        (self.room.0 as f32, self.room.1 as f32)
    }

    /// Una que no es de las que se estaban viendo, y ya se está leyendo.
    fn named(&mut self, n: u32, path: PathBuf, now: f64) {
        self.dir = path.parent().map(PathBuf::from).unwrap_or_default();
        self.album = Album::new(vec![], &name(&path));
        (self.listed, self.folder, self.looking) = (false, None, false);
        (self.going, self.heading) = (None, None);
        self.asked(n, path, now);
        self.asked.named = true;
    }

    fn open_other(&mut self, path: PathBuf, now: f64) {
        let n = self.reader.open(path.clone());
        self.named(n, path, now);
        self.look();
    }

    fn asked(&mut self, n: u32, path: PathBuf, now: f64) {
        self.asked = Asked { n, path, since: Some(now), named: false };
        (self.file, self.slow) = (None, false);
        self.touch(now);
    }

    fn open_current(&mut self, now: f64) {
        match self.album.current().map(|name| self.dir.join(name)) {
            Some(path) => {
                let n = self.reader.open(path.clone());
                self.asked(n, path, now);
            }
            None => {
                self.asked = Asked::default();
                self.fail(Trouble::Empty, now);
            }
        }
    }

    fn go(&mut self, to: Go, now: f64) {
        if !self.listed {
            // Todavía no se sabe qué más hay.
            self.going = self.album.current().and(Some(to));
            return;
        }
        let missing = self.album.current().filter(|_| self.trouble == Some(Trouble::Gone)).map(String::from);
        if self.album.go(to) {
            if let Some(name) = missing {
                self.album.lose(&name);
            }
            self.heading = Some(to);
            self.open_current(now);
        }
    }

    /// Lo último que se ha tocado.
    fn touch(&mut self, now: f64) {
        self.rest_at = Some(now + REST);
    }

    fn fail(&mut self, t: Trouble, now: f64) {
        (self.trouble, self.slow, self.asked.since) = (Some(t), false, None);
        self.let_go(0.0, now);
    }

    /// Se va la que se estaba viendo, hacia un lado o en el sitio.
    fn let_go(&mut self, side: f32, now: f64) {
        self.drag = None;
        if let Some(mut p) = self.seen.take() {
            p.light.go(0.0, now, FADE * self.pace);
            p.side.go(side, now, FADE * self.pace);
            self.leaving.push(p);
        }
    }

    /// Lo que han contestado los hilos.
    fn hear(&mut self, w: &mut Window, now: f64) {
        while let Some(r) = self.reader.take_one() {
            let current = r.n == self.asked.n;
            match r.what {
                What::Opened(o) if current => {
                    self.file = o.stamp;
                    if let Err(e) = self.put(o, w, now) {
                        log::line(&format!("foto: {}", e.message()));
                        self.fail(Trouble::Huge, now);
                    }
                }
                What::Failed(t) if current => {
                    self.fail(t, now);
                    if t == Trouble::Gone && !self.asked.named {
                        // La lista se ha quedado vieja.
                        self.folder = None;
                        self.look();
                    }
                }
                What::Read(want, picture) => {
                    if let Err(e) = self.sharpen(r.n, want, &picture, w) {
                        log::line(&format!("detalle: {}", e.message()));
                    }
                }
                What::Changed if current => {
                    let path = self.asked.path.clone();
                    let n = self.reader.open(path.clone());
                    self.asked(n, path, now);
                }
                What::Folder(f) if f.dir == self.dir => self.list(f, now),
                _ => {}
            }
        }
        let mail = std::mem::take(&mut *self.mail.lock().unwrap_or_else(|e| e.into_inner()));
        for news in mail {
            match news {
                News::Done(d) => self.finished(d, now),
                News::Copied(true) => self.say("Copiada", "Copied", now),
                News::Copied(false) => self.say("No se ha podido copiar", "It couldn’t be copied", now),
            }
        }
    }

    /// Mira, sin parar la ventana, si la carpeta y la foto siguen como estaban.
    fn look(&mut self) {
        if !self.looking && !self.asked.path.as_os_str().is_empty() {
            self.looking = true;
            let known = Known { path: self.asked.path.clone(), file: self.file, folder: self.folder };
            self.reader.look(self.asked.n, known);
        }
    }

    fn list(&mut self, f: Folder, now: f64) {
        (self.looking, self.folder) = (false, f.stamp);
        let first = !std::mem::replace(&mut self.listed, true);
        if let Some(files) = f.files {
            let name = name(&self.asked.path);
            if first || self.asked.named {
                self.album = Album::new(files, &name);
            } else {
                self.album.renew(files);
                // Ya no está, o ha vuelto.
                if self.album.current() != Some(&name) || self.trouble == Some(Trouble::Gone) {
                    self.heading = None;
                    self.open_current(now);
                }
            }
        }
        if let Some(to) = self.going.take() {
            self.go(to, now);
        }
    }

    /// Pone en el tablero una foto recién abierta.
    fn put(&mut self, o: Opened, w: &mut Window, now: f64) -> Result<()> {
        // Al pasarlas deprisa no hay transición: se vería sobre todo el fondo.
        let calm = self.leaving.is_empty() && self.seen.as_ref().is_none_or(|p| !p.light.moves(now));
        let pace = if self.first || !calm { 0.0 } else { self.pace };
        let toward = match self.heading {
            Some(Go::Next | Go::Last) => 1.0,
            Some(Go::Previous | Go::First) => -1.0,
            None => 0.0,
        };
        let far = toward * SIDE * w.scale();
        let Some(mut b) = w.board() else { return Ok(()) };
        let back = if o.sheer { Some(sheet(&mut b, |b, id| b.paint(id, SHEER))?) } else { None };
        let mut film = None;
        let whole = sheet(&mut b, |b, id| match o.image {
            Image::Still(p) => b.fill(id, &p, None),
            Image::Moving(m) => {
                let mut filled = Ok(());
                m.show(|p, _| filled = b.fill(id, p, None));
                film = Some(m);
                filled
            }
        });
        let whole = match whole {
            Ok(id) => (id, o.level),
            Err(e) => {
                back.into_iter().for_each(|id| b.remove(id));
                return Err(e);
            }
        };
        if pace > 0.0 {
            self.let_go(-far, now);
        } else {
            self.drag = None;
            self.leaving.drain(..).chain(self.seen.take()).for_each(|p| p.sheets().for_each(|id| b.retire(id)));
        }
        let (mut light, mut side) = (Track::new(0.0), Track::new(far));
        light.go(1.0, now, FADE * pace);
        side.go(0.0, now, FADE * 1.6 * pace);
        let photo = o.pose.size((o.raw.0 as f32, o.raw.1 as f32));
        self.seen = Some(Print {
            n: self.asked.n,
            path: self.asked.path.clone(),
            raw: o.raw,
            pose: o.pose,
            turns: Track::new(o.pose.turns as f32),
            camera: Camera::new(View::fitted(photo, self.space())),
            fits: true,
            back,
            whole,
            part: None,
            asked: None,
            film,
            light,
            side,
        });
        (self.trouble, self.slow) = (None, false);
        (self.asked.since, self.asked.named) = (None, false);
        // La siguiente en esa dirección, por si se sigue.
        let next = self.heading.and_then(|to| match to {
            Go::Next | Go::First => self.album.toward(Go::Next),
            Go::Previous | Go::Last => self.album.toward(Go::Previous),
        });
        if let Some(name) = next {
            self.reader.ahead(self.dir.join(name));
        }
        Ok(())
    }

    /// Llega otra vez entera, o un trozo con más detalle. Cada una en una hoja nueva: si se
    /// cambiara la que hay, durante un cuadro se vería la imagen nueva en el sitio de la anterior.
    fn sharpen(&mut self, n: u32, want: Want, picture: &Picture, w: &mut Window) -> Result<()> {
        let Some(p) = self.seen.as_mut().filter(|p| p.n == n) else { return Ok(()) };
        if p.asked == Some(want) {
            p.asked = None;
        }
        let Some(mut b) = w.board() else { return Ok(()) };
        let id = sheet(&mut b, |b, id| b.fill(id, picture, None))?;
        let part = if want.is_whole() {
            b.retire(std::mem::replace(&mut p.whole, (id, want.level)).0);
            p.part.take()
        } else {
            p.part.replace((id, want))
        };
        if let Some((id, _)) = part {
            b.retire(id);
        }
        Ok(())
    }

    /// Pide lo que falte para verla nítida, aunque todavía se esté moviendo: así llega antes.
    fn ask(&mut self, w: &mut Window, now: f64) {
        let room = self.space();
        let Some(p) = self.seen.as_mut().filter(|p| p.film.is_none()) else { return };
        let v = p.camera.goal();
        let serves = |want: &Want| want.serves(p.raw, p.pose, &v, room, SOON);
        if p.part.as_ref().is_some_and(|(_, want)| serves(want)) {
            return;
        }
        match need(p.raw, p.pose, &v, room, p.whole.1) {
            Some(want) if !p.asked.as_ref().is_some_and(serves) => {
                p.asked = Some(want);
                self.reader.want(p.n, want);
            }
            // Basta con la entera, y el trozo tiene más detalle del que cabe.
            None if !p.camera.moves(now) => {
                if let (Some((id, _)), Some(mut b)) = (p.part.take(), w.board()) {
                    b.retire(id);
                }
            }
            _ => {}
        }
    }

    /// La ventana mide otra cosa.
    fn resized(&mut self, size: (i32, i32), origin: (i32, i32), now: f64) {
        let was = std::mem::replace(&mut self.room, size);
        let by = ((self.origin.0 - origin.0) as f32, (self.origin.1 - origin.1) as f32);
        self.reader.set_room(size);
        let room = self.space();
        // De pantalla completa a ventana, o al revés, sale de donde estaba.
        let pace = if std::mem::take(&mut self.jumped) { self.pace } else { 0.0 };
        for p in self.leaving.iter_mut().chain(&mut self.seen) {
            let (photo, goal) = (p.size(), p.camera.goal());
            if pace > 0.0 {
                let v = p.camera.at(now);
                p.camera = Camera::new(View { x: v.x + by.0, y: v.y + by.1, ..v });
            }
            let to = if p.fits {
                View::fitted(photo, room)
            } else {
                goal.moved(((size.0 - was.0) as f32 / 2.0, (size.1 - was.1) as f32 / 2.0), photo, room)
            };
            p.camera.go(to, now, MOVE * pace);
        }
    }

    fn zoom(&mut self, to: impl Fn(&View, Size, Size) -> f32, at: Option<(i32, i32)>, seconds: f32, now: f64) {
        let room = self.space();
        let Some(p) = &mut self.seen else { return };
        let (photo, from) = (p.size(), p.camera.goal());
        let zoom = to(&from, photo, room);
        let at = at.map_or((room.0 / 2.0, room.1 / 2.0), |(x, y)| (x as f32, y as f32));
        let fitted = View::fitted(photo, room);
        p.fits = zoom <= fitted.zoom * 1.001;
        let to = if p.fits { fitted } else { from.zoomed(zoom, at, photo, room) };
        p.camera.go(to, now, seconds * self.pace);
        self.touch(now);
        self.show_bar(now);
    }

    fn turn_wheel(&mut self, turns: f32, at: Option<(i32, i32)>, seconds: f32, now: f64) {
        let next = |v: &View, photo, room| wheel(v.zoom, turns, View::fitted(photo, room).zoom);
        self.zoom(next, at, seconds, now);
    }

    fn turn(&mut self, right: bool, now: f64) {
        let room = self.space();
        let Some(p) = &mut self.seen else { return };
        p.pose = p.pose.turned(right);
        p.turns.go(p.turns.goal() + if right { 1.0 } else { -1.0 }, now, MOVE * self.pace);
        let (photo, v) = (p.size(), p.camera.goal());
        let to = if p.fits {
            View::fitted(photo, room)
        } else {
            // Alrededor del centro de la ventana.
            let (cx, cy) = (room.0 / 2.0, room.1 / 2.0);
            let (x, y) = (v.x - cx, v.y - cy);
            let (x, y) = if right { (-y, x) } else { (y, -x) };
            View { x: cx + x, y: cy + y, ..v }.held(photo, room)
        };
        p.camera.go(to, now, MOVE * self.pace);
        self.touch(now);
    }

    fn act(&mut self, a: Act, w: &mut Window, now: f64) {
        let path = self.asked.path.clone();
        match a {
            Act::Nothing => {}
            Act::Go(to) => self.go(to, now),
            Act::Larger => self.turn_wheel(STEP, None, MOVE, now),
            Act::Smaller => self.turn_wheel(-STEP, None, MOVE, now),
            Act::Fit => self.zoom(|_, photo, room| View::fitted(photo, room).zoom, None, MOVE, now),
            Act::Actual => self.zoom(|_, _, _| 1.0, None, MOVE, now),
            Act::Other => self.zoom(other, None, MOVE, now),
            Act::Right => self.turn(true, now),
            Act::Left => self.turn(false, now),
            Act::Full => {
                self.jumped = true;
                w.set_full(!w.is_full());
            }
            Act::Menu => {
                let at = self.acts.iter().position(|a| *a == Act::Menu).and_then(|i| w.place_of(&Command::Pick(i)));
                self.open_menu(at.map_or(self.origin, |r| (r.x, r.y)), w);
            }
            Act::Folder => {
                if let Err(e) = programs::open_as(How::Folder, &path.display().to_string()) {
                    log::line(&e);
                }
            }
            Act::Copy => {
                let post = self.post();
                let pose = self.seen.as_ref().filter(|p| p.path == path).map(|p| p.pose);
                copy::copy(path, pose, move |ok| post(News::Copied(ok)));
            }
            Act::Choose => self.start(Job::Choose, self.dir.clone()),
            Act::With => self.start(Job::With, path),
            Act::Print => self.start(Job::Print, path),
            Act::Wallpaper => self.start(Job::Wallpaper, path),
            Act::Delete => {
                // Hasta saber si se ha podido.
                if let Some(p) = self.seen.as_mut().filter(|p| p.path == path) {
                    p.light.go(DIM, now, FADE * self.pace);
                }
                self.start(Job::Delete, path);
            }
        }
    }

    /// Por donde cuentan algo los demás hilos.
    fn post(&self) -> impl Fn(News) + Send + 'static {
        let (mail, waker) = (self.mail.clone(), self.waker);
        move |news| {
            mail.lock().unwrap_or_else(|e| e.into_inner()).push(news);
            waker.wake();
        }
    }

    fn start(&mut self, job: Job, target: PathBuf) {
        let what = (job, target.clone());
        // Dos veces seguidas la misma tecla es una sola.
        if !self.doing.contains(&what) {
            self.doing.push(what);
            let post = self.post();
            act::start(job, target, move |done| post(News::Done(done)));
        }
    }

    fn finished(&mut self, d: Done, now: f64) {
        self.doing.retain(|(job, target)| (*job, target) != (d.job, &d.target));
        match (d.job, d.ok) {
            (Job::Choose, _) => {
                if let Some(path) = d.chosen {
                    self.open_other(path, now);
                }
            }
            (Job::Delete, true) => {
                if d.gone {
                    self.say("Borrada", "Deleted", now);
                } else {
                    self.say("En la Papelera", "In the Recycle Bin", now);
                }
                if d.target.parent() == Some(&self.dir) {
                    self.album.lose(&name(&d.target));
                    if d.target == self.asked.path {
                        self.heading = Some(Go::Next);
                        self.open_current(now);
                    }
                }
            }
            (Job::Delete, false) => {
                self.say("No se ha borrado", "It wasn’t deleted", now);
                if let Some(p) = self.seen.as_mut().filter(|p| p.path == d.target) {
                    p.light.go(1.0, now, FADE * self.pace);
                }
            }
            (Job::Wallpaper, true) => self.say("Puesta de fondo de escritorio", "Set as wallpaper", now),
            (Job::Wallpaper, false) => self.say("Windows no ha podido ponerla", "Windows couldn’t set it", now),
            (Job::Print, false) => self.say("Windows no ha podido imprimirla", "Windows couldn’t print it", now),
            (Job::Print, true) | (Job::With, _) => {}
        }
    }

    fn say(&mut self, es: &str, en: &str, now: f64) {
        self.note = Some((if self.shown.spanish { es } else { en }.into(), now + NOTE));
    }

    fn open_menu(&mut self, at: (i32, i32), w: &mut Window) {
        let (items, acts) = photo_view::menu(&self.shown);
        self.menu = acts;
        w.menu(items, at);
    }

    fn show_bar(&mut self, now: f64) {
        self.bar_until = now + BAR;
    }

    /// El puntero está encima de los botones.
    fn on_bar(&self, w: &Window) -> bool {
        let bar = self.acts.iter().position(|a| *a == Act::Nothing).and_then(|i| w.place_of(&Command::Pick(i)));
        let at = self.pointer.map(|(x, y)| (x + self.origin.0, y + self.origin.1));
        bar.zip(at).is_some_and(|(bar, (x, y))| bar.contains(x, y))
    }

    /// Lo que toca hacer a una hora, y cuándo es la próxima. Devuelve lo que hay que enseñar.
    fn clock(&mut self, w: &mut Window, now: f64) -> Shown {
        let late = self.asked.since.is_some_and(|t| now >= t + SLOW);
        if late {
            if !std::mem::replace(&mut self.slow, true) {
                self.trouble = None;
                self.let_go(0.0, now);
            }
            // Si sigue con una anterior, que otro se encargue de esta.
            self.reader.hurry();
        }
        self.note.take_if(|n| now >= n.1);
        if self.rest_at.is_some_and(|t| now >= t) && self.asked.since.is_none() {
            (self.rest_at, self.heading) = (None, None);
            self.reader.rest();
        }

        // Los botones se quedan mientras haya algo encima de la foto: así se va todo a la vez.
        let pinned = self.trouble.is_some() || w.has_menu() || self.on_bar(w);
        if pinned {
            self.show_bar(now);
        }
        let says = self.trouble.is_some() || self.slow || self.note.is_some();
        let bar = now < self.bar_until || (says && self.shown.bar);
        let (to, seconds) = if bar || says { (1.0, 0.12) } else { (0.0, 0.28) };
        self.veil.go(to, now, seconds * self.pace);
        w.veil(self.veil.at(now));
        w.pointer(if w.is_full() && !bar && !says { Pointer::Hidden } else { Pointer::Arrow });

        let next = [
            self.asked.since.map(|t| t + SLOW).filter(|_| !late),
            (late && self.reader.is_waiting()).then_some(now + 0.5),
            self.note.as_ref().map(|n| n.1),
            self.rest_at.filter(|_| self.asked.since.is_none()),
            Some(self.bar_until).filter(|t| !pinned && *t > now),
        ];
        if let Some(t) = next.into_iter().flatten().reduce(f64::min) {
            w.wake_in(((t - now).max(0.0) * 1000.0) as u32 + 1);
        }

        // Al irse, el dibujo se queda como estaba hasta que deja de verse.
        let fading = to == 0.0 && self.veil.moves(now);
        let note = self.note.as_ref().map(|n| n.0.clone());
        Shown {
            name: name(&self.asked.path),
            place: self.album.place().filter(|_| self.listed),
            zoom: self.seen.as_ref().map(|p| p.camera.goal().zoom),
            fits: self.seen.as_ref().is_some_and(|p| p.fits),
            full: w.is_full(),
            bar: bar || (fading && self.shown.bar),
            slow: self.slow,
            trouble: self.trouble,
            note: note.or(fading.then(|| self.shown.note.clone())).unwrap_or_default(),
            spanish: w.settings().spanish,
        }
    }

    fn key(&mut self, k: VIRTUAL_KEY, m: Mods, w: &mut Window, now: f64) {
        let act = match k {
            VK_RIGHT | VK_NEXT | VK_SPACE | VK_BROWSER_FORWARD => Act::Go(Go::Next),
            VK_LEFT | VK_PRIOR | VK_BACK | VK_BROWSER_BACK => Act::Go(Go::Previous),
            VK_HOME => Act::Go(Go::First),
            VK_END => Act::Go(Go::Last),
            VK_ADD | VK_OEM_PLUS | VK_UP => Act::Larger,
            VK_SUBTRACT | VK_OEM_MINUS | VK_DOWN => Act::Smaller,
            VK_0 | VK_NUMPAD0 => Act::Fit,
            VK_1 | VK_NUMPAD1 => Act::Actual,
            VK_R => {
                if m.shift {
                    Act::Left
                } else {
                    Act::Right
                }
            }
            VK_F11 => Act::Full,
            VK_ESCAPE if w.is_full() => Act::Full,
            VK_ESCAPE => return w.close(),
            VK_RETURN if m.alt => Act::Folder,
            VK_DELETE => Act::Delete,
            VK_C if m.ctrl => Act::Copy,
            VK_P if m.ctrl => Act::Print,
            VK_O if m.ctrl => Act::Choose,
            _ => return,
        };
        // Lo que se hace con el archivo, solo si el menú también lo ofrece ahora.
        let file = matches!(act, Act::Folder | Act::Delete | Act::Copy | Act::Print);
        if !file || photo_view::menu(&self.shown).1.contains(&act) {
            self.act(act, w, now);
        }
    }

    fn grab(&mut self, now: f64) {
        if let (Some(at), Some(p)) = (self.pointer, self.seen.as_mut().filter(|p| !p.fits)) {
            // Si iba sola, se para donde está.
            p.camera = Camera::new(p.camera.at(now));
            self.drag = Some(Drag { last: at, trail: [(now, at)].into() });
        }
    }

    fn drag_to(&mut self, at: (i32, i32), now: f64) {
        let room = self.space();
        let (Some(d), Some(p)) = (&mut self.drag, &mut self.seen) else { return };
        let by = ((at.0 - d.last.0) as f32, (at.1 - d.last.1) as f32);
        d.last = at;
        d.trail.push_back((now, at));
        while d.trail.front().is_some_and(|(t, _)| now - t > 0.08) {
            d.trail.pop_front();
        }
        p.camera = Camera::new(p.camera.goal().moved(by, p.size(), room));
        self.touch(now);
    }

    fn drop_it(&mut self, now: f64) {
        let room = self.space();
        let (Some(d), Some(p)) = (self.drag.take(), &mut self.seen) else { return };
        // Si se ha quedado quieta antes de soltarla, no sigue.
        let Some((t, from)) = d.trail.front().filter(|(t, _)| now - t < 0.12) else { return };
        let seconds = (now - t).max(0.008) as f32;
        let speed = ((d.last.0 - from.0) as f32 / seconds, (d.last.1 - from.1) as f32 / seconds);
        if self.pace > 0.0 && speed.0.hypot(speed.1) > 120.0 {
            p.camera.toss(speed, p.size(), room, now);
        }
    }

    fn lay(&mut self, w: &mut Window, now: f64) -> Result<()> {
        let Some(mut b) = w.board() else { return Ok(()) };
        for p in self.leaving.extract_if(.., |p| !p.light.moves(now)) {
            p.sheets().for_each(|id| b.remove(id));
        }
        for p in &self.leaving {
            // Se queda entera hasta que la otra la tapa a medias: si no, entre las dos se vería el
            // fondo.
            p.lay(&mut b, 2.0 * p.light.at(now), now)?;
        }
        let Some(p) = &self.seen else { return Ok(()) };
        if let Some(m) = &p.film {
            let mut filled = Ok(());
            m.show(|picture, zone| filled = b.fill(p.whole.0, picture, Some(zone)));
            filled?;
        }
        p.lay(&mut b, p.light.at(now), now)
    }
}

impl Program for Viewer {
    fn draw(&mut self, room: (f32, f32), _: f32, look: &Look, r: &Renderer) -> Scene {
        let (scene, acts) = photo_view::draw(&self.shown, room, look, r);
        self.acts = acts;
        scene
    }

    fn on(&mut self, e: Input, w: &mut Window) {
        let now = w.now();
        match e {
            Input::Seen(on) => {
                self.reader.play(on);
                if on {
                    self.look();
                } else {
                    self.reader.rest();
                }
            }
            Input::Front(true) => self.look(),
            Input::Pointer(at) => {
                // Windows también avisa cuando lo que se mueve es lo de debajo.
                let moved = at.is_some() && at != self.pointer;
                self.pointer = at;
                match at {
                    Some(at) if self.drag.is_some() => self.drag_to(at, now),
                    Some(_) if moved => self.show_bar(now),
                    Some(_) => {}
                    None => self.bar_until = self.bar_until.min(now + 0.3),
                }
            }
            Input::Press { on: None, right: false } => self.grab(now),
            Input::Release => self.drop_it(now),
            Input::Double(None) => {
                self.drag = None;
                self.zoom(other, self.pointer, MOVE, now);
            }
            Input::Wheel { turns, at, .. } => self.turn_wheel(turns, Some(at), WHEEL, now),
            Input::Click(Command::Pick(n)) => {
                if let Some(a) = self.acts.get(n).copied() {
                    self.act(a, w, now);
                }
            }
            Input::Menu(at) => self.open_menu(at, w),
            Input::Chosen(n) => {
                if let Some(a) = self.menu.get(n).copied() {
                    self.act(a, w, now);
                }
            }
            Input::Key(k, m) => self.key(k, m, w, now),
            Input::Dropped(files) => {
                if let Some(path) = files.into_iter().next() {
                    self.open_other(path, now);
                }
            }
            _ => {}
        }
    }

    fn step(&mut self, w: &mut Window, now: f64) -> bool {
        self.pace = if w.settings().animations.enabled { 1.0 } else { 0.0 };
        if self.room != w.size() || self.jumped {
            self.resized(w.size(), w.origin(), now);
        }
        self.origin = w.origin();
        self.hear(w, now);
        let start = Instant::now();
        while self.first && self.asked.since.is_some() && start.elapsed() < FIRST {
            self.reader.wait(FIRST.saturating_sub(start.elapsed()));
            self.hear(w, now);
        }
        self.first = false;
        self.ask(w, now);
        let shown = self.clock(w, now);
        let laid = self.lay(w, now);
        if let Err(e) = laid.as_ref()
            && !self.told
        {
            log::line(&format!("tablero: {}", e.message()));
        }
        self.told = laid.is_err();
        if shown != self.shown {
            w.set_title(&photo_view::title(&shown));
            self.shown = shown;
            w.refresh();
        }
        self.veil.moves(now) || self.leaving.iter().chain(&self.seen).any(|p| p.moves(now))
    }

    fn keep(&self) -> Value {
        Value::Null
    }

    fn describe(&self, w: &Window) -> Value {
        let now = w.now();
        let photo = self.seen.as_ref().map(|p| {
            let v = p.camera.at(now);
            let r = v.place(p.size());
            json!({
                "raw": p.raw, "turns": p.pose.turns, "mirror": p.pose.mirror, "zoom": v.zoom,
                "x": r.x, "y": r.y, "w": r.w, "h": r.h, "level": p.whole.1, "fits": p.fits,
                "part": p.part.as_ref().map(|(_, w)| (w.level, w.part.x, w.part.y, w.part.w, w.part.h)),
                "asked": p.asked.is_some(), "moves": p.moves(now), "film": p.film.is_some(),
            })
        });
        json!({
            "name": self.shown.name, "place": self.shown.place, "photo": photo,
            "trouble": self.trouble.map(|t| format!("{t:?}")), "slow": self.slow, "note": self.shown.note,
            "bar": self.veil.at(now), "full": self.shown.full, "leaving": self.leaving.len(),
            "waiting": self.asked.since.is_some(), "origin": self.origin, "room": self.room,
            "held": self.drag.is_some(),
            "buttons": self.acts.iter().enumerate()
                .map(|(i, a)| json!({"act": format!("{a:?}"), "rect": w.place_of(&Command::Pick(i))}))
                .collect::<Vec<_>>(),
        })
    }
}
