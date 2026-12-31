//! Las imágenes que enseña la ventana. Las que faltan se las pide a [`portraits`](crate::portraits), que es otro
//! proceso, y los iconos que valen para otra vez se guardan en un archivo.

use crate::portraits::{self, Made, ORDER, Reply};
use std::cell::RefCell;
use std::fs::File;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};
use tessera_app::frame::Waker;
use tessera_app::side::Side;
use tessera_app::surface::Renderer;
use tessera_app::{log, paths};
use tessera_core::album::{Album, Kept, Shelf, pack};
use tessera_core::browse::{Art, Large, Pages, Picture, Piece};
use tessera_core::browse_facts::Fact;
use tessera_core::paint::Source;

const FILE: &str = "explorador-iconos";

pub struct Pictures {
    album: RefCell<Album>,
    kept: RefCell<Option<Kept<File>>>,
    /// Quien las hace, mientras hace falta.
    maker: Option<Side<Reply>>,
    /// Sin ventana no se pide ninguna.
    waker: Option<Waker>,
}

fn path() -> PathBuf {
    paths::state_dir().join(FILE)
}

fn kept() -> Option<Kept<File>> {
    File::open(path()).ok().map(Kept::new)
}

fn clock() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Pictures {
    pub fn new(photos: bool) -> Self {
        Self { album: RefCell::new(Album::new(photos)), kept: RefCell::new(kept()), maker: None, waker: None }
    }

    /// Desde ahora hay ventana, a la que se despierta cuando llega alguna.
    pub fn tell(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }

    /// Dibuja con las que haya, y pide las que falten de lo que se ve.
    pub fn draw<T>(&mut self, scale: f32, now: f64, r: &Renderer, f: impl FnOnce(&dyn Art) -> T) -> T {
        self.album.get_mut().begin(clock());
        let out = f(&Wall { album: &self.album, kept: &self.kept, r, scale });
        let album = self.album.get_mut();
        if album.trim() {
            let kept = album.images();
            r.keep_images(|image| kept.contains(&image));
        }
        self.ask(now);
        out
    }

    /// Dibuja algo suelto con las que haya, sin que cuente como lo que se ve.
    pub fn sketch<T>(&self, scale: f32, r: &Renderer, f: impl FnOnce(&dyn Art) -> T) -> T {
        f(&Wall { album: &self.album, kept: &self.kept, r, scale })
    }

    fn ask(&mut self, now: f64) {
        let Some(waker) = self.waker else { return };
        let asks = self.album.get_mut().asks(now);
        if asks.is_empty() {
            return;
        }
        let maker = self.maker.get_or_insert_with(|| {
            let exe = std::env::current_exe().unwrap_or_default();
            Side::open_with(exe, ORDER, move || waker.wake(), |from| Reply::read(from).map(Some))
        });
        // Si se ha caído se sabrá al ir a recogerlas.
        asks.iter().for_each(|w| _ = maker.say(w));
        // Para que la ventana mire hasta cuándo le espera.
        waker.wake();
    }

    /// Recoge las que hayan llegado. Dice si hay que volver a dibujar.
    pub fn hear(&mut self, now: f64, r: &Renderer) -> bool {
        let Some(maker) = &self.maker else { return false };
        // Lo que haya hecho antes de caerse también vale.
        let (over, album, mut is_new) = (maker.over(), self.album.get_mut(), false);
        for Reply { id, made } in maker.heard() {
            if album.answer(id, made.got(), now) {
                is_new = true;
                if let (Made::Picture(p, _) | Made::Large(p), Some(image)) = (made, album.image(id)) {
                    r.add_image(image, p);
                }
            }
        }
        let is_late = now >= album.until();
        if over || is_late && album.is_waiting() {
            album.lost(now);
            (self.maker, is_new) = (None, true);
        } else if is_late {
            self.maker.take().into_iter().for_each(Side::finish);
            self.save(r);
        }
        self.ask(now);
        is_new
    }

    /// Cuándo hay que volver a mirar aunque no llegue ninguna.
    pub fn due(&self) -> Option<f64> {
        self.maker.is_some().then(|| self.album.borrow().until())
    }

    /// Guarda los iconos que valen para otra vez, junto con los que haya guardado otra ventana.
    pub fn save(&mut self, r: &Renderer) {
        let album = self.album.get_mut();
        if !std::mem::take(&mut album.is_unsaved) {
            return;
        }
        let own = album.general().filter_map(|(id, image, made)| Some((id, made, r.image(image)?)));
        let mut all: Vec<_> = own.collect();
        all.extend(kept().map_or(vec![], |mut k| k.all()));
        // En algunos discos no se puede cambiar por otro uno que está abierto.
        *self.kept.get_mut() = None;
        if let Err(e) = paths::write_atomic(&path(), &pack(all, clock())) {
            log::line(&format!("explorador: no se pudieron guardar los iconos: {e}"));
        }
        *self.kept.get_mut() = kept();
    }

    /// La ventana se cierra. Quien las hace acaba lo que tenga a medias y termina.
    pub fn leave(&mut self, r: &Renderer) {
        self.waker = None;
        self.maker.take().into_iter().for_each(Side::finish);
        self.save(r);
    }

    /// Lo que hay dentro de los archivos se enseña, o no.
    pub fn show_photos(&mut self, on: bool) {
        self.album.get_mut().photos = on;
    }

    /// La vista rápida está abierta, o no.
    pub fn peeks(&mut self, on: bool) {
        self.album.get_mut().is_open = on;
    }

    /// Hay que volver a hacerlas, que pueden haber cambiado.
    pub fn renew(&mut self) {
        self.album.get_mut().renew();
    }

    /// Para las pruebas: cuántas se ven, cuántas son fotos, cuántas faltan y qué proceso las hace.
    pub fn tally(&self) -> ([usize; 3], Option<u32>) {
        (self.album.borrow().tally(), self.maker.as_ref().and_then(Side::pid))
    }
}

/// Lo que hay mientras se dibuja.
struct Wall<'a> {
    album: &'a RefCell<Album>,
    kept: &'a RefCell<Option<Kept<File>>>,
    r: &'a Renderer,
    scale: f32,
}

impl Art for Wall<'_> {
    fn of(&self, p: &Piece) -> Option<Picture> {
        let mut shelf = self;
        self.album.borrow_mut().of(p, self.scale, &mut shelf)
    }

    fn shows(&self, p: &Piece) -> bool {
        let mut shelf = self;
        self.album.borrow_mut().shows(p, &mut shelf)
    }

    fn facts(&self, p: &Piece, asks: bool) -> Option<Rc<[Fact]>> {
        self.album.borrow_mut().facts(p, asks)
    }

    fn large(&self, p: &Piece, room: (u32, u32), asks: bool) -> Large {
        self.album.borrow_mut().large(p, room, asks)
    }

    fn pages(&self, p: &Piece) -> Pages {
        self.album.borrow_mut().pages(p)
    }

    fn page(&self, p: &Piece, n: u32, size: (u32, u32), asks: bool) -> Option<u64> {
        self.album.borrow_mut().page(p, n, size, asks)
    }
}

impl Shelf for &Wall<'_> {
    fn take(&mut self, id: u64, image: u64) -> Option<u64> {
        let (made, p) = self.kept.borrow_mut().as_mut()?.read(id)?;
        self.r.add_image(image, p);
        Some(made)
    }

    fn has_inside(&mut self, ext: &str) -> bool {
        !ext.is_empty() && portraits::has_inside(ext)
    }
}
