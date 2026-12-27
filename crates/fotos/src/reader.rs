//! Lee las fotos en un hilo aparte: así la ventana no se para nunca. De lo que se pide solo cuenta
//! lo último, porque al pasar fotos deprisa las de en medio ya no las espera nadie.

use crate::album::photos;
use crate::decode::{Codecs, Source, sheer};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime};
use tessera_app::board::Picture;
use tessera_core::geom::Rect;
use tessera_core::photo::{Film, Pose, Want, base};
use tessera_core::photo_view::Trouble;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::core::PCWSTR;

/// Lo que puede ocupar en memoria una foto que se mira de cerca.
const HELD: i64 = 256 << 20;
/// Los hilos que puede haber a la vez, contando los que se han quedado atascados.
const MOST: u32 = 3;

/// Lo que contesta el hilo.
pub struct Reply {
    /// A qué petición: el número que dio [`Reader::open`].
    pub n: u32,
    pub what: What,
}

pub enum What {
    Opened(Opened),
    Failed(Trouble),
    /// Lo que se pidió con [`Reader::want`].
    Read(Want, Picture),
    /// Lo que se pidió con [`Reader::look`].
    Folder(Folder),
    /// El archivo ya no es el que se abrió, o ya no está.
    Changed,
}

pub struct Opened {
    pub raw: (i32, i32),
    pub pose: Pose,
    /// A qué tamaño se ha leído, entera.
    pub level: (i32, i32),
    pub image: Image,
    /// Deja ver lo que haya detrás.
    pub sheer: bool,
    pub stamp: Stamp,
}

/// Lo que se sabe de una foto y de la carpeta en la que está, para notar si cambian.
#[derive(Clone, Debug, Default)]
pub struct Known {
    pub path: PathBuf,
    pub file: Stamp,
    /// Nada si aún no se ha mirado qué hay en ella.
    pub folder: Stamp,
}

pub struct Folder {
    pub dir: PathBuf,
    /// Nada si no se deja leer.
    pub stamp: Stamp,
    /// Sus fotos, en orden, si no son las de la vez anterior.
    pub files: Option<Vec<String>>,
}

pub enum Image {
    Still(Picture),
    Moving(Arc<Moving>),
}

/// Un GIF que se mueve: el hilo pone cada cuadro y la ventana lo recoge.
pub struct Moving(Mutex<(Picture, Option<Rect>)>);

impl Moving {
    /// Si hay algo nuevo, da la imagen y la zona que ha cambiado.
    pub fn show(&self, f: impl FnOnce(&Picture, Rect)) {
        let mut now = lock(&self.0);
        if let Some(zone) = now.1.take() {
            f(&now.0, zone);
        }
    }

    fn put(&self, film: &Film, zone: Rect) {
        let mut now = lock(&self.0);
        let (picture, waiting) = &mut *now;
        let row = picture.stride();
        let (from, long) = (zone.x as usize * 4, zone.w as usize * 4);
        let to = picture.pixels();
        for y in zone.y..zone.bottom() {
            let at = y as usize * row + from;
            to[at..at + long].copy_from_slice(&film.pixels[at..at + long]);
        }
        *waiting = Some(waiting.map_or(zone, |w| w.join(&zone)));
    }
}

/// Si un hilo se cae con esto en la mano, lo que dejó sigue valiendo.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Lo que se le pide al hilo. Cada cosa nueva pisa a la anterior.
#[derive(Default)]
struct Orders {
    /// A qué hilo le toca. Los demás, si salen de donde están atascados, se van.
    turn: u32,
    alive: u32,
    /// La última foto pedida.
    n: u32,
    /// Ella, mientras no la coja nadie.
    photo: Option<PathBuf>,
    /// Lo que mide la ventana, si ya se sabe.
    room: Option<(i32, i32)>,
    want: Option<(u32, Want)>,
    ahead: Option<PathBuf>,
    plays: bool,
    rest: bool,
    /// La carpeta que hay que mirar, y cuántos hilos están en ello.
    look: Option<(u32, Known)>,
    lookers: u32,
}

/// Una señal de Windows: a diferencia de las de Rust, se puede esperar junto con un reloj.
struct Signal(HANDLE);

// SAFETY: los manejadores de Windows son del proceso, no de un hilo.
unsafe impl Send for Signal {}
unsafe impl Sync for Signal {}

impl Signal {
    fn new() -> Self {
        Self(unsafe { CreateEventW(None, false, false, None) }.unwrap_or_default())
    }
    fn raise(&self) {
        let _ = unsafe { SetEvent(self.0) };
    }
}

impl Drop for Signal {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

struct Shared {
    orders: Mutex<Orders>,
    /// Hay algo nuevo en `orders`.
    news: Signal,
    replies: Mutex<Vec<Reply>>,
    /// Hay algo nuevo en `replies`.
    done: Signal,
    wake: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl Shared {
    fn new() -> Arc<Self> {
        let orders = Mutex::new(Orders { turn: 1, alive: 1, ..Default::default() });
        let (news, done) = (Signal::new(), Signal::new());
        Arc::new(Self { orders, news, replies: Mutex::default(), done, wake: OnceLock::new() })
    }
    fn orders(&self) -> MutexGuard<'_, Orders> {
        lock(&self.orders)
    }
    fn replies(&self) -> MutexGuard<'_, Vec<Reply>> {
        lock(&self.replies)
    }
    fn tell(&self) {
        self.done.raise();
        if let Some(wake) = self.wake.get() {
            wake();
        }
    }

    /// El trabajo del hilo que mira carpetas.
    fn look(&self) {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        loop {
            let mut o = self.orders();
            let Some((n, known)) = o.look.take() else {
                o.lookers -= 1;
                return;
            };
            drop(o);
            let dir = known.path.parent().unwrap_or(Path::new("")).to_path_buf();
            let (now, file) = (stamp(&dir), stamp(&known.path));
            let files = now.filter(|_| now != known.folder).map(|_| {
                let kinds = Codecs::new().map(|c| c.extensions()).unwrap_or_default();
                let name = known.path.file_name().and_then(|n| n.to_str());
                photos(&dir, &kinds, name.filter(|_| file.is_some()))
            });
            // Primero la carpeta: si la foto ya no está, se pasa a otra y no se la echa en falta.
            let mut all = self.replies();
            all.push(Reply { n, what: What::Folder(Folder { dir, stamp: now, files }) });
            if known.file.is_some() && file != known.file {
                all.push(Reply { n, what: What::Changed });
            }
            drop(all);
            self.tell();
        }
    }
}

pub struct Reader {
    shared: Arc<Shared>,
}

impl Reader {
    pub fn new() -> Self {
        let r = Self { shared: Shared::new() };
        r.spawn(1);
        r
    }

    fn spawn(&self, me: u32) {
        let shared = self.shared.clone();
        let body = move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if let Some(mut w) = Worker::new(shared.clone(), me) {
                while w.step() {}
            }
            let last = {
                let mut o = shared.orders();
                o.alive -= 1;
                o.turn != me
            };
            // La señal que le ha despertado quizá era para el que le sustituye.
            if last {
                shared.news.raise();
            }
        };
        let _ = std::thread::Builder::new().name("fotos".into()).spawn(body);
    }

    /// A quién se avisa cuando hay algo en [`Reader::take_one`].
    pub fn tell(&self, wake: impl Fn() + Send + Sync + 'static) {
        let _ = self.shared.wake.set(Box::new(wake));
    }

    fn order<T>(&self, f: impl FnOnce(&mut Orders) -> T) -> T {
        let done = f(&mut self.shared.orders());
        self.shared.news.raise();
        done
    }

    /// Abre otra foto y olvida lo que se hubiera pedido de la anterior.
    pub fn open(&mut self, path: PathBuf) -> u32 {
        self.order(|o| {
            o.n += 1;
            (o.photo, o.want, o.ahead) = (Some(path), None, None);
            o.n
        })
    }

    /// Lo que mide la ventana: a ese tamaño se leen las que se abran.
    pub fn set_room(&self, room: (i32, i32)) {
        self.order(|o| o.room = Some(room));
    }

    /// Lee la foto `n` con otro detalle, entera o un trozo.
    pub fn want(&self, n: u32, want: Want) {
        self.order(|o| o.want = Some((n, want)));
    }

    /// La que seguramente se pedirá después: así ya estará leída.
    pub fn ahead(&self, path: PathBuf) {
        self.order(|o| o.ahead = Some(path));
    }

    /// Si lo que se mueve se tiene que mover.
    pub fn play(&self, on: bool) {
        self.order(|o| o.plays = on);
    }

    /// Suelta la memoria que solo sirve para ir más deprisa.
    pub fn rest(&self) {
        self.order(|o| (o.want, o.ahead, o.rest) = (None, None, true));
    }

    /// La foto pedida no la ha cogido nadie todavía: el hilo sigue con otra cosa.
    pub fn is_waiting(&self) -> bool {
        self.shared.orders().photo.is_some()
    }

    /// Mira en otro hilo qué fotos hay en la carpeta de una, y si ella o la carpeta han cambiado.
    /// Contesta siempre con [`What::Folder`].
    pub fn look(&self, n: u32, known: Known) {
        let mut o = self.shared.orders();
        o.look = Some((n, known));
        if o.lookers < MOST {
            o.lookers += 1;
            let shared = self.shared.clone();
            let _ = std::thread::Builder::new().name("carpeta".into()).spawn(move || shared.look());
        }
    }

    /// Se cansa de esperar al hilo y pone otro en su lugar.
    pub fn hurry(&self) {
        let mut o = self.shared.orders();
        if o.photo.is_some() && o.alive < MOST {
            (o.turn, o.alive) = (o.turn + 1, o.alive + 1);
            self.spawn(o.turn);
        }
    }

    pub fn take_one(&self) -> Option<Reply> {
        let mut all = self.shared.replies();
        (!all.is_empty()).then(|| all.remove(0))
    }

    /// Espera a que haya respuesta, como mucho ese tiempo.
    pub fn wait(&self, most: Duration) {
        if self.shared.replies().is_empty() {
            unsafe { WaitForSingleObject(self.shared.done.0, most.as_millis() as u32) };
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.order(|o| o.turn = u32::MAX);
    }
}

/// La foto que se está viendo.
struct Now {
    n: u32,
    path: PathBuf,
    raw: (i32, i32),
    pose: Pose,
    /// De donde se lee. Solo mientras hace falta, porque ocupa lo que el archivo o más.
    source: Option<Source>,
    film: Option<Playing>,
}

struct Playing {
    film: Film,
    /// El cuadro que se ve, y cuándo le toca al siguiente.
    cell: u32,
    due: Instant,
    out: Arc<Moving>,
}

/// Una ya leída que aún no se ha pedido.
struct Ahead {
    path: PathBuf,
    opened: Opened,
}

/// Cuándo se guardó un archivo y cuánto ocupa. Si es otro, el archivo también. El de una carpeta
/// cambia cuando se añade, se borra o se renombra algo en ella.
pub type Stamp = Option<(SystemTime, u64)>;

pub fn stamp(path: &Path) -> Stamp {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// Está entero en el equipo. Los de OneDrive pueden no estarlo, y leerlos los descarga.
fn is_here(path: &Path) -> bool {
    let away = FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_OFFLINE;
    std::fs::metadata(path).is_ok_and(|m| m.file_attributes() & away.0 == 0)
}

/// El trabajo del hilo.
struct Worker {
    shared: Arc<Shared>,
    me: u32,
    codecs: Codecs,
    timer: Signal,
    now: Option<Now>,
    ahead: Option<Ahead>,
}

impl Worker {
    fn new(shared: Arc<Shared>, me: u32) -> Option<Self> {
        let codecs = Codecs::new().ok()?;
        // Sin precisión, los cuadros irían a saltos de 15 milésimas.
        let precise = CREATE_WAITABLE_TIMER_HIGH_RESOLUTION;
        let make = |how| unsafe { CreateWaitableTimerExW(None, PCWSTR::null(), how, TIMER_ALL_ACCESS.0) };
        let timer = make(precise).or_else(|_| make(0)).ok()?;
        Some(Self { shared, me, codecs, timer: Signal(timer), now: None, ahead: None })
    }

    /// Hace lo que toque, o espera a que haya algo. Devuelve si debe seguir.
    fn step(&mut self) -> bool {
        let due = {
            let mut o = self.shared.orders();
            if o.turn != self.me {
                return false;
            }
            if let Some(path) = o.photo.take() {
                let n = o.n;
                drop(o);
                self.open(n, path);
                return true;
            }
            if std::mem::take(&mut o.rest) {
                drop(o);
                self.rest();
                return true;
            }
            if let Some((n, want)) = o.want.take() {
                drop(o);
                self.want(n, want);
                return true;
            }
            let due = self.now.as_ref().and_then(|w| w.film.as_ref()).filter(|_| o.plays).map(|f| f.due);
            if due.is_none_or(|d| d > Instant::now())
                && let Some(path) = o.ahead.take()
            {
                drop(o);
                self.read_ahead(path);
                return true;
            }
            due
        };
        match due {
            Some(d) if d <= Instant::now() => self.next_cell(),
            _ => self.pause(due),
        }
        true
    }

    /// Hasta que haya algo nuevo o llegue la hora.
    fn pause(&self, until: Option<Instant>) {
        unsafe {
            let news = self.shared.news.0;
            let Some(left) = until.map(|t| t.saturating_duration_since(Instant::now())) else {
                WaitForSingleObject(news, INFINITE);
                return;
            };
            // En centésimas de microsegundo y en negativo: desde ahora.
            let from_now = -(left.as_micros() as i64 * 10).max(1);
            let _ = SetWaitableTimer(self.timer.0, &from_now, 0, None, None, false);
            WaitForMultipleObjects(&[news, self.timer.0], false, INFINITE);
        }
    }

    /// Mientras leía, han pedido otra foto o han puesto a otro en su lugar.
    fn is_late(&self) -> bool {
        let o = self.shared.orders();
        o.turn != self.me || o.photo.is_some()
    }

    fn reply(&self, n: u32, what: What) {
        {
            // Con las órdenes en la mano, para que no contesten dos hilos a la vez.
            let o = self.shared.orders();
            if o.turn != self.me || o.n != n {
                return;
            }
            self.shared.replies().push(Reply { n, what });
        }
        self.shared.tell();
    }

    /// Lo que mide la ventana. Si aún no se sabe, espera.
    fn room(&self) -> Option<(i32, i32)> {
        while !self.is_late() {
            let room = self.shared.orders().room;
            if room.is_some() {
                return room;
            }
            self.pause(None);
        }
        None
    }

    fn open(&mut self, n: u32, path: PathBuf) {
        // Primero se suelta la que se veía.
        self.now = None;
        let same = |a: &Ahead| a.path == path && a.opened.stamp.is_some() && a.opened.stamp == stamp(&path);
        let ready = self.ahead.take().filter(same);
        let read = match ready {
            Some(a) => Some(Ok((a.opened, None))),
            None => self.read(&path),
        };
        match read {
            Some(Ok((opened, kept))) => {
                let (source, film) = kept.map_or((None, None), |(s, f)| (Some(s), Some(f)));
                self.now = Some(Now { n, path, raw: opened.raw, pose: opened.pose, source, film });
                self.reply(n, What::Opened(opened));
            }
            Some(Err(t)) => self.reply(n, What::Failed(t)),
            None => {}
        }
    }

    /// Nada si ya no hace falta.
    #[expect(clippy::type_complexity)]
    fn read(&self, path: &Path) -> Option<Result<(Opened, Option<(Source, Playing)>), Trouble>> {
        // Antes de leerla: si la cambian mientras tanto, se notará.
        let stamp = stamp(path);
        let source = match self.codecs.open(path) {
            Ok(s) => s,
            Err(t) => return Some(Err(t)),
        };
        let room = self.room()?;
        let (raw, pose) = (source.raw, source.pose);
        if source.cells > 1
            && let Ok((film, picture_is_sheer)) = begin(&source)
        {
            let image = Image::Moving(film.out.clone());
            let opened = Opened { raw, pose, level: raw, image, sheer: picture_is_sheer, stamp };
            return Some(Ok((opened, Some((source, film)))));
        }
        let level = base(raw, pose, room);
        Some(source.read(Want::whole(level)).map(|mut p| {
            let sheer = sheer(&mut p);
            (Opened { raw, pose, level, image: Image::Still(p), sheer, stamp }, None)
        }))
    }

    fn read_ahead(&mut self, path: PathBuf) {
        if self.ahead.as_ref().is_some_and(|a| a.path == path) || !is_here(&path) {
            return;
        }
        self.ahead = None;
        if let Some(Ok((opened, None))) = self.read(&path) {
            self.ahead = Some(Ahead { path, opened });
        }
    }

    fn want(&mut self, n: u32, want: Want) {
        let Some(now) = self.now.as_mut().filter(|w| w.n == n) else { return };
        // La que está en la memoria puede tener menos detalle del que hace falta ahora.
        if now.source.as_ref().is_none_or(|s| !s.has(want.level)) {
            now.source = None;
            match self.codecs.open(&now.path) {
                Ok(s) if (s.raw, s.pose) == (now.raw, now.pose) => now.source = Some(s),
                Ok(_) => return self.reply(n, What::Changed),
                // Se sigue viendo la que hay.
                Err(_) => return,
            }
        }
        let Some(source) = now.source.as_mut() else { return };
        if !want.is_whole() && want.level.0 as i64 * want.level.1 as i64 * 4 <= HELD {
            let _ = source.hold(want.level);
        }
        let read = source.read(want);
        if want.is_whole() {
            now.source = None;
        }
        if let Ok(p) = read {
            self.reply(n, What::Read(want, p));
        }
    }

    fn rest(&mut self) {
        self.ahead = None;
        if let Some(now) = self.now.as_mut().filter(|n| n.film.is_none()) {
            now.source = None;
        }
        tessera_app::surface::give_back();
    }

    fn next_cell(&mut self) {
        let Some(Now { source: Some(source), film, .. }) = &mut self.now else { return };
        let Some(p) = film else { return };
        let start = Instant::now();
        p.cell = (p.cell + 1) % source.cells;
        if p.cell == 0 {
            p.film.rewind();
        }
        let Ok(c) = source.cell(p.cell) else {
            // Dañado a medias: se queda en el último que se ve bien.
            *film = None;
            return;
        };
        let zone = p.film.show(c.at, &c.bgra, c.leaves);
        p.out.put(&p.film, zone);
        // A su hora, no «tanto después del anterior»: así no se retrasa poco a poco. Y si cuesta
        // más hacerlo que lo que dura, descansa lo mismo que ha trabajado.
        let now = Instant::now();
        p.due = (p.due + Duration::from_millis(c.lasts as u64)).max(now + (now - start));
        self.shared.tell();
    }
}

/// Pone el primer cuadro.
fn begin(source: &Source) -> Result<(Playing, bool), Trouble> {
    let first = source.cell(0)?;
    let mut film = Film::new(source.raw);
    film.show(first.at, &first.bgra, first.leaves);
    let mut picture = Picture::new(source.raw.0, source.raw.1).map_err(|_| Trouble::Huge)?;
    picture.pixels().copy_from_slice(&film.pixels);
    let sheer = sheer(&mut picture);
    let all = Rect::new(0, 0, source.raw.0, source.raw.1);
    let out = Arc::new(Moving(Mutex::new((picture, Some(all)))));
    let due = Instant::now() + Duration::from_millis(first.lasts as u64);
    Ok((Playing { film, cell: 0, due, out }, sheer))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::muestras::*;
    use std::time::Duration;

    fn plain(w: usize, h: usize) -> Vec<u8> {
        png(w, h, 8, 2, &quarters(w, h), &[])
    }
    /// Lo que contesta, de uno en uno.
    fn next(r: &Reader, what: &str) -> Reply {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            if let Some(reply) = r.take_one() {
                return reply;
            }
            r.wait(Duration::from_millis(100));
        }
        panic!("{what}: no contesta");
    }
    fn opened(r: &Reader, n: u32, what: &str) -> Opened {
        let reply = next(r, what);
        assert_eq!(reply.n, n, "{what}");
        match reply.what {
            What::Opened(o) => o,
            What::Failed(t) => panic!("{what}: {t:?}"),
            _ => panic!("{what}: contesta a otra cosa"),
        }
    }
    fn still(o: Opened) -> Picture {
        match o.image {
            Image::Still(p) => p,
            Image::Moving(_) => panic!("se mueve"),
        }
    }
    fn quiet(r: &Reader) {
        r.wait(Duration::from_millis(300));
        assert!(r.take_one().is_none());
    }

    #[test]
    fn empieza_antes_de_saber_lo_que_mide_la_ventana() {
        let dir = Place::new("abrir");
        let mut r = Reader::new();
        let n = r.open(dir.put("foto.png", &plain(64, 48)));
        quiet(&r);
        r.set_room((32, 100));
        let o = opened(&r, n, "abrir");
        assert_eq!((o.raw, o.pose, o.level, o.sheer), ((64, 48), Pose::default(), (32, 24), false));
        let mut p = still(o);
        assert_eq!(p.size, (32, 24));
        check(&mut p, COLORS, 2, "abrir");
        // Y avisa a la ventana cuando ya la hay.
        let (tx, rx) = std::sync::mpsc::channel();
        r.tell(move || tx.send(()).unwrap_or_default());
        let n = r.open(dir.at("no-esta.png"));
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let reply = next(&r, "no está");
        assert!(reply.n == n && matches!(reply.what, What::Failed(Trouble::Gone)));
    }

    #[test]
    fn al_pasarlas_deprisa_solo_cuenta_la_ultima() {
        let dir = Place::new("deprisa");
        let mut r = Reader::new();
        // Sin saber lo que mide la ventana no puede terminar ninguna, por rápido que sea el equipo.
        let open = |i| r.open(dir.put(&format!("{i}.png"), &plain(16 * i, 16 * i)));
        let last = (1..=12usize).map(open).last().unwrap();
        r.set_room((800, 600));
        assert_eq!(opened(&r, last, "la última").raw, (192, 192));
        quiet(&r);
    }

    #[test]
    fn de_cerca_lee_solo_el_trozo() {
        let dir = Place::new("cerca");
        let shades = points(640, 480, |x, y| vec![(x / 3) as u8, (y / 2) as u8, (x ^ y) as u8]);
        let path = dir.put("degradado.png", &png(640, 480, 8, 2, &shades, &[]));
        let mut r = Reader::new();
        r.set_room((64, 48));
        let n = r.open(path.clone());
        assert_eq!(still(opened(&r, n, "abrir")).size, (64, 48));
        let read = |want: Want| {
            r.want(n, want);
            match next(&r, "el trozo").what {
                What::Read(w, p) => {
                    assert_eq!(w, want);
                    p
                }
                _ => panic!("contesta a otra cosa"),
            }
        };
        let want = |level, x, y| Want { level, part: Rect::new(x, y, 50, 40) };
        let check = |mut p: Picture, x0: i32, y0: i32| {
            for (x, y) in [(0, 0), (49, 39), (20, 7)] {
                let (a, b) = (x + x0, y + y0);
                assert_eq!(at(&mut p, x, y), [(a ^ b) as u8, (b / 2) as u8, (a / 3) as u8, 255], "{a},{b}");
            }
        };
        read(want((320, 240), 0, 0));
        // Con más detalle que la vez anterior vuelve al archivo.
        check(read(want((640, 480), 100, 200)), 100, 200);
        // Ya no hace falta: la tiene en la memoria.
        std::fs::remove_file(&path).unwrap();
        check(read(want((640, 480), 590, 440)), 590, 440);
        // Al soltarla, no hay de dónde leer, y lo que se ve se queda como está.
        r.rest();
        r.want(n, want((640, 480), 0, 0));
        quiet(&r);
    }

    #[test]
    fn si_la_ventana_cambia_la_lee_otra_vez_entera() {
        let dir = Place::new("entera");
        let mut r = Reader::new();
        r.set_room((64, 48));
        let path = dir.put("foto.png", &plain(640, 480));
        let n = r.open(path.clone());
        opened(&r, n, "abrir");
        r.want(n, Want::whole((320, 240)));
        let What::Read(_, mut p) = next(&r, "entera").what else { panic!() };
        assert_eq!(p.size, (320, 240));
        check(&mut p, COLORS, 1, "entera");
        // La que se pidió para una anterior no es de esta.
        let n = r.open(path.clone());
        opened(&r, n, "otra vez");
        r.want(n - 1, Want::whole((160, 120)));
        quiet(&r);
        // La han cambiado mientras se veía.
        dir.put("foto.png", &plain(64, 64));
        r.want(n, Want::whole((160, 120)));
        assert!(matches!(next(&r, "cambiada").what, What::Changed));
    }

    #[test]
    fn un_gif_va_a_su_paso_y_se_para() {
        let dir = Place::new("pelicula");
        let film = [1, 2, 3].map(|c| gif_cell((0, 0, 20, 10), 4, 1, c));
        let mut r = Reader::new();
        r.set_room((800, 600));
        let n = r.open(dir.put("pelicula.gif", &gif((20, 10), &film)));
        let o = opened(&r, n, "gif");
        assert_eq!((o.raw, o.level, o.sheer), ((20, 10), (20, 10), true));
        let Image::Moving(m) = o.image else { panic!("no se mueve") };
        let color = |m: &Moving| {
            let mut seen = None;
            m.show(|p, zone| seen = Some((p.size, zone)));
            seen
        };
        // Lo primero, entero; y quieto mientras no se le diga.
        assert_eq!(color(&m), Some(((20, 10), Rect::new(0, 0, 20, 10))));
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(color(&m), None);
        r.play(true);
        let (start, mut cells) = (Instant::now(), 0);
        while start.elapsed() < Duration::from_secs(1) {
            cells += color(&m).is_some() as u32;
            std::thread::sleep(Duration::from_millis(2));
        }
        // Cada 40 milésimas, uno.
        println!("{cells} cuadros en un segundo");
        assert!((20..=27).contains(&cells), "{cells}");
        r.play(false);
        std::thread::sleep(Duration::from_millis(100));
        color(&m);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(color(&m), None);
    }

    #[test]
    fn la_que_viene_ya_esta_leida() {
        let dir = Place::new("siguiente");
        let mut w = Worker::new(Shared::new(), 1).unwrap();
        w.shared.orders().room = Some((32, 32));
        let open = |w: &mut Worker, n, path| {
            w.shared.orders().n = n;
            w.open(n, path);
        };
        let path = dir.put("dos.png", &plain(64, 48));
        w.read_ahead(path.clone());
        assert!(w.ahead.is_some());
        // Cambiada después de leerla, no vale.
        std::thread::sleep(Duration::from_millis(20));
        dir.put("dos.png", &plain(80, 48));
        open(&mut w, 2, path.clone());
        assert!(w.ahead.is_none());
        let raw = |w: &Worker| match w.shared.replies().pop().unwrap().what {
            What::Opened(o) => o.raw,
            _ => panic!(),
        };
        assert_eq!(raw(&w), (80, 48));
        // Si no ha cambiado, no se vuelve a leer: esta trampa se nota en los colores.
        let turned = points(64, 48, |x, y| quarter(63 - x, y, 64, 48).to_vec());
        let path = dir.put("tres.png", &plain(64, 48));
        w.read_ahead(path.clone());
        let when = std::fs::metadata(&path).unwrap().modified().unwrap();
        dir.put("tres.png", &png(64, 48, 8, 2, &turned, &[]));
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(when).unwrap();
        open(&mut w, 3, path);
        let What::Opened(o) = w.shared.replies().pop().unwrap().what else { panic!() };
        check(&mut still(o), COLORS, 2, "la que ya estaba leída");
    }

    #[test]
    fn dice_que_hay_en_la_carpeta_y_si_algo_cambia() {
        let dir = Place::new("mirar");
        let path = dir.put("b.png", &plain(16, 16));
        dir.put("a.png", b"");
        dir.put("carta.txt", b"");
        let mut r = Reader::new();
        r.set_room((64, 64));
        let n = r.open(path.clone());
        let file = opened(&r, n, "abrir").stamp;
        assert!(file.is_some());
        let mut known = Known { path, file, folder: None };
        let look = |known: &mut Known| {
            r.look(n, known.clone());
            let What::Folder(f) = next(&r, "la carpeta").what else { panic!("contesta a otra cosa") };
            assert_eq!(f.dir, dir.0);
            known.folder = f.stamp;
            f.files
        };
        assert_eq!(look(&mut known).unwrap(), ["a.png", "b.png"]);
        // Si nada ha cambiado, también contesta.
        assert_eq!(look(&mut known), None);
        quiet(&r);
        std::thread::sleep(Duration::from_millis(20));
        dir.put("c.png", b"");
        assert_eq!(look(&mut known).unwrap(), ["a.png", "b.png", "c.png"]);
        quiet(&r);
        // Guardada otra vez con el mismo nombre.
        dir.put("b.png", &plain(20, 20));
        look(&mut known);
        assert!(matches!(next(&r, "la foto").what, What::Changed));
        // Borrada, se dice primero lo de la carpeta: el visor pasa a otra y no la echa en falta.
        std::fs::remove_file(&known.path).unwrap();
        assert_eq!(look(&mut known).unwrap(), ["a.png", "c.png"]);
        assert!(matches!(next(&r, "la foto").what, What::Changed));
        // No se deja leer: no es que esté vacía.
        known.path = dir.at("no está").join("x.png");
        r.look(n, known.clone());
        let What::Folder(f) = next(&r, "sin carpeta").what else { panic!() };
        assert_eq!((f.stamp, f.files), (None, None));
    }

    /// El primer hilo no llega a hacer nada: como si leyera de un disco de red que se ha caído.
    #[test]
    fn uno_atascado_no_para_a_los_demas() {
        let dir = Place::new("atascado");
        let mut r = Reader { shared: Shared::new() };
        let mut stuck = Worker::new(r.shared.clone(), 1).unwrap();
        r.set_room((64, 48));
        let n = r.open(dir.put("buena.png", &plain(64, 48)));
        quiet(&r);
        assert!(r.is_waiting());
        r.hurry();
        opened(&r, n, "la buena");
        // Cuando por fin se suelta, se va sin decir nada.
        stuck.reply(n, What::Failed(Trouble::Gone));
        assert!(r.take_one().is_none() && !stuck.step());
        // No se crean hilos si nadie espera.
        r.hurry();
        assert_eq!(r.shared.orders().alive, 2);
    }
}
