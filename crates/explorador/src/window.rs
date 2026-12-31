//! La ventana del explorador: le pasa a [`Browse`] lo que se teclea y lo que hace el ratón, dibuja lo que haya
//! cambiado y les pide a Windows y a otros programas lo que haga falta.

use crate::apart;
use crate::doer::Order;
use crate::errands::{Done, Errands};
use crate::here;
use crate::pictures::Pictures;
use crate::reader::{News, Reader};
use crate::recents::{self, Files};
use crate::shell::Task;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};
use tessera_app::copies::{self, Door, NEW};
use tessera_app::drag::{self, End, Loose, Sign};
use tessera_app::frame::{self, Input, Mods, Pointer, Program, Waker, Window};
use tessera_app::surface::Renderer;
use tessera_app::{clipboard, log, paths, region, win};
use tessera_core::browse::{Art, Ask, Browse, Focus, Here, Kit, Picture, Piece};
use tessera_core::browse_apart;
use tessera_core::browse_hand::Hover;
use tessera_core::browse_menu::{Act, Menu};
use tessera_core::browse_peek_view;
use tessera_core::browse_prefs::{COLUMNS, Prefs};
use tessera_core::browse_view;
use tessera_core::command::Command;
use tessera_core::deeds::Job;
use tessera_core::drag::{Fate, Held, Load};
use tessera_core::folder::Clock;
use tessera_core::geom::{Rect, Spot};
use tessera_core::menu::{self, Item};
use tessera_core::panels::Look;
use tessera_core::tab::{Luggage, Place, Tab};
use tessera_core::text::Text;
use tessera_core::ui::{RectF, Scene};
use tessera_core::visit::{self, Visit};
use windows::Win32::System::Threading::INFINITE;
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, w};

pub const CLASS: PCWSTR = w!("TesseraExplorador");
/// Lo que se le pide a la que ya está abierta cuando se abre el programa sin decirle qué.
const BLANK: usize = 1;
/// Lo que se elige una vez y se recuerda, que es lo mismo para todas las ventanas.
const PREFS: &str = "explorador-ajustes.json";
/// Los segundos que pasan hasta guardarlo, que suelen cambiarse varias cosas seguidas. Si no se puede, los
/// que pasan hasta volver a intentarlo.
const PAUSE: f64 = 0.5;
const AGAIN: f64 = 10.0;
/// Lo más que se espera a lo que se va a ver antes de enseñar la ventana.
const FIRST: Duration = Duration::from_millis(100);
/// Y a saber qué se puede crear, antes de enseñar la primera vez el menú que lo lleva: es peor que crezca a la vista.
const FRESH: Duration = Duration::from_millis(60);
/// Lo más largo que se pega en un campo.
const LONGEST: usize = 1 << 16;
/// Dónde va el puntero respecto a la tarjeta de lo que se lleva, en puntos: desde su izquierda, y por debajo de
/// ella. Al otro lado escribe Windows lo que pasaría al soltarlo.
const HAND: (f32, f32) = (24.0, 6.0);
/// Los segundos sin saber nada de lo que otro programa trae por encima para darlo por perdido, si el ratón vuelve a
/// ser de la ventana. Lo normal es que se sepa varias veces por segundo.
const LOST: f64 = 1.0;

/// Cómo está la ventana en este instante.
#[derive(Clone, Copy, Default)]
struct Moment {
    scale: f32,
    now: f64,
    moves: bool,
    /// Por qué día empieza la semana. Domingo es 0.
    monday: u32,
}

/// Sin imágenes, que solo hacen falta para dibujar.
struct Bare;

impl Art for Bare {
    fn of(&self, _: &Piece) -> Option<Picture> {
        None
    }
}

pub struct Desk {
    b: Browse,
    reader: Reader,
    errands: Errands,
    pictures: Pictures,
    /// Hasta que se vea la ventana, nadie más decide si abre otra.
    door: Option<Door>,
    /// Con qué se empieza. Después, nada.
    first: Option<Vec<Visit>>,
    /// Con qué número se ha pedido el inicio, si es lo que se ve, y si ya se sabe qué unidades hay.
    home: Option<u64>,
    has_drives: bool,
    /// Los archivos del inicio, como estaban la última vez que se miraron, y los que está quitando Windows de sus
    /// recientes o de sus favoritos.
    files: Option<Files>,
    going_away: Vec<(Vec<String>, bool)>,
    m: Moment,
    /// Lo que hace cada cosa que se puede pulsar, como se dibujó, y lo del menú abierto.
    acts: Vec<Act>,
    items: Vec<Act>,
    open: Option<Menu>,
    /// Dónde ha salido, en la pantalla.
    opened: Option<(i32, i32)>,
    /// Ya se sabe qué se puede crear.
    has_fresh: bool,
    /// De qué extensiones se sabe con qué se abren, desde que se está en esta ventana.
    known: HashSet<String>,
    /// Algo de eso se ha sabido después de abrirlo.
    is_late: bool,
    /// Qué se ha pulsado, para poner su menú al lado.
    clicked: Option<usize>,
    /// Qué menú sale al soltar el botón derecho, si se ha apretado sobre algo.
    aimed: Option<Option<Menu>>,
    /// Por dónde va el puntero, en píxeles de la ventana, y si falta tenerlo en cuenta.
    at: Option<(i32, i32)>,
    moved: bool,
    /// Hay un botón apretado, y si lo que se ha pulsado se arrastra.
    pressed: bool,
    grabbed: bool,
    /// Se está escribiendo, y el puntero estorba.
    hidden: bool,
    /// Hay que volver a dibujar.
    is_new: bool,
    /// Lo último que se sabe de lo que cambia solo: si algo se mueve, si el cursor está encendido y cuándo hay
    /// que volver a mirar.
    going: bool,
    lit: bool,
    due: Option<f64>,
    /// Dónde está el cursor, en puntos.
    caret: Option<RectF>,
    /// Se ha estado en otra ventana, y desde entonces pueden haber cambiado cosas.
    away: bool,
    /// Por dónde iba el portapapeles la última vez que se miró.
    clip: u32,
    /// El encargo que se lleva lo que se había cortado, y por dónde iba el portapapeles al pegarlo.
    cut: Option<(u64, u32)>,
    /// Ya se le pueden soltar archivos encima.
    receives: bool,
    /// Lo que hay debajo de los que se llevan por encima, lo que pasaría al soltarlos, y cuándo se supo.
    under: Option<(Option<Act>, Option<Fate>)>,
    under_at: f64,
    /// Dónde se acaban de soltar, para sacar ahí el menú, y lo que se ha soltado si aún no son archivos, hasta que se
    /// sepa qué hacer con ello.
    landed: Option<(i32, i32)>,
    gift: Option<Loose>,
    /// La pestaña que se ha sacado con el ratón y, cuando se suelta, en qué ha quedado.
    torn: Option<Torn>,
    end: Rc<Cell<Option<End>>>,
    /// Cuándo hay que guardar los ajustes, y cuándo se guardaron los que se están usando.
    save_at: Option<f64>,
    saved: Option<SystemTime>,
}

/// Una pestaña que se lleva con el ratón fuera de su ventana.
struct Torn {
    all: Box<Luggage>,
    /// A cuánto de su esquina se ha cogido.
    hold: (f32, f32),
    /// No hay más en su ventana.
    alone: bool,
}

/// Quien la lleva. Cuando acaba, y también si no llega a empezar, lo cuenta y despierta a la ventana.
struct Porter {
    end: End,
    tells: Rc<Cell<Option<End>>>,
    waker: Waker,
}

impl Porter {
    fn go(mut self, h: isize, all: &[u8], sign: Option<Sign>, goes_anywhere: bool) {
        self.end = drag::tug(h, all, sign, goes_anywhere);
    }
}

impl Drop for Porter {
    fn drop(&mut self) {
        self.tells.set(Some(self.end));
        self.waker.wake();
    }
}

/// Cuándo se guardaron los ajustes.
fn saved() -> Option<SystemTime> {
    std::fs::metadata(paths::state_dir().join(PREFS)).and_then(|m| m.modified()).ok()
}

/// Los guardados, o los de siempre.
fn prefs() -> Prefs {
    paths::load(PREFS).unwrap_or_default()
}

/// Cómo está todo en este equipo.
fn around() -> Here {
    let spanish = frame::settings().spanish;
    let (usual, blink) = (here::usual(spanish), unsafe { GetCaretBlinkTime() });
    Here {
        spanish,
        group: region::marks().group,
        double: f64::from(unsafe { GetDoubleClickTime() }) / 1000.0,
        blink: (blink != 0 && blink != INFINITE).then_some(f64::from(blink) / 1000.0),
        show: here::show(),
        pins: recents::pins().unwrap_or_else(|| usual.iter().map(|u| u.path.clone()).collect()),
        recent: here::recent(),
        usual,
        cloud: here::cloud(),
        var: here::var,
    }
}

/// Hace algo sabiendo con qué se mide, cómo se escriben las fechas y qué hora es.
fn with<T>(
    b: &mut Browse,
    m: Moment,
    room: (f32, f32),
    look: &Look,
    r: &Renderer,
    art: &dyn Art,
    f: impl FnOnce(&mut Browse, &Kit) -> T,
) -> T {
    let (font, own) = (browse_view::field_font(look), browse_peek_view::page_font());
    let (field, page) = (r.setter(&font, m.scale), r.setter(&own, m.scale));
    let local = |at| region::local(at).unwrap_or_default();
    let date = |at, day: bool| match region::at(at) {
        Some([hour, date]) if day => format!("{date} {hour}"),
        Some([hour, _]) => hour,
        None => String::new(),
    };
    let kit = Kit {
        field: &field,
        page: &page,
        measure: r,
        look,
        art,
        clock: Clock { today: region::today(), monday: m.monday, local: &local },
        date: &date,
        scale: m.scale,
        room,
        now: m.now,
        moves: m.moves,
    };
    f(b, &kit)
}

/// Un sitio de la ventana, en puntos.
fn points(at: (i32, i32), w: &Window) -> (f32, f32) {
    (at.0 as f32 / w.scale(), at.1 as f32 / w.scale())
}

/// Al revés, y en la pantalla.
fn pixels(r: RectF, w: &Window) -> Rect {
    let ((x, y), px) = (w.origin(), |v: f32| (v * w.scale()).round() as i32);
    Rect::new(x + px(r.x), y + px(r.y), px(r.w), px(r.h))
}

/// Donde sale un menú junto a algo.
fn below(r: Rect) -> (i32, i32) {
    (r.x, r.bottom())
}

/// Windows quita de en medio el puntero mientras se escribe, salvo que se le diga que no.
fn hides_pointer() -> bool {
    let mut on = BOOL(0);
    let to = Some(&raw mut on as _);
    unsafe { SystemParametersInfoW(SPI_GETMOUSEVANISH, 0, to, Default::default()) }.is_ok() && on.as_bool()
}

impl Desk {
    /// Lo que se va a ver, que se empieza a leer antes de que haya ventana. Con `fresh`, en una nueva. Si ya hay
    /// otra y se encarga ella, nada.
    pub fn new(paths: Vec<String>, fresh: bool) -> Option<Self> {
        let door = if fresh { None } else { Door::take("explorador", &paths::state_dir()) };
        let files: Vec<_> = paths.iter().map(PathBuf::from).collect();
        let pass = |h| if files.is_empty() { frame::summon(h, BLANK) } else { frame::hand(h, &files) };
        if !fresh && copies::other(CLASS).is_some_and(pass) {
            return None;
        }
        let first = visit::visits(&paths);
        let places = first.iter().map(|v| v.place.clone()).collect();
        Some(Self::reading(Browse::new(prefs(), around(), places, 0.0), door, first))
    }

    /// Una ventana para una pestaña que llega de otra. Si no se entiende, sale en el inicio.
    pub fn carried(all: Luggage) -> Self {
        let b = Browse::carried(prefs(), around(), all, 0.0);
        Self::reading(b.unwrap_or_else(|| Browse::new(prefs(), around(), vec![], 0.0)), None, vec![])
    }

    fn reading(b: Browse, door: Option<Door>, first: Vec<Visit>) -> Self {
        let spanish = b.here.spanish;
        let mut d = Self {
            b,
            reader: Reader::new(),
            errands: Errands::new(),
            pictures: Pictures::new(here::photos()),
            door,
            first: Some(first),
            home: None,
            has_drives: false,
            files: None,
            going_away: vec![],
            m: Moment { monday: region::first_day(), ..Moment::default() },
            acts: vec![],
            items: vec![],
            open: None,
            opened: None,
            has_fresh: false,
            known: HashSet::new(),
            is_late: false,
            clicked: None,
            aimed: None,
            at: None,
            moved: false,
            pressed: false,
            grabbed: false,
            hidden: false,
            is_new: true,
            going: false,
            lit: false,
            due: None,
            caret: None,
            away: false,
            clip: 0,
            cut: None,
            receives: false,
            under: None,
            under_at: 0.0,
            landed: None,
            gift: None,
            torn: None,
            end: Rc::default(),
            save_at: None,
            saved: saved(),
        };
        // Las unidades salen siempre en el panel de al lado.
        d.reader.drives(spanish);
        for a in std::mem::take(&mut d.b.asks) {
            if let Ask::Read { turn, place, fresh } = a {
                d.look(turn, &place, fresh);
            }
        }
        d
    }

    /// Desde ahora hay ventana, y quien acabe algo la despierta.
    pub fn begin(mut self, waker: Waker) -> Self {
        self.reader.tell(move || waker.wake());
        self.errands.tell(waker);
        self.pictures.tell(waker);
        self
    }

    fn with<T>(&mut self, w: &Window, f: impl FnOnce(&mut Browse, &Kit) -> T) -> T {
        self.m = Moment { scale: w.scale(), now: w.now(), moves: w.settings().animations.enabled, ..self.m };
        with(&mut self.b, self.m, w.room(), w.look(), w.renderer(), &Bare, f)
    }

    fn act_of(&self, on: &Command) -> Option<Act> {
        if let Command::Pick(n) = on { self.acts.get(*n).cloned() } else { None }
    }

    fn act(&mut self, a: Act, w: &Window) {
        self.with(w, |b, kit| b.act(a, kit));
    }

    // ---------------------------------------------------------------- leer

    /// Empieza a leer un sitio. El inicio no está en ningún disco: es de [`Desk::fill_home`].
    fn look(&mut self, turn: u64, place: &Place, fresh: bool) {
        match place.path() {
            Some(path) => {
                self.home = None;
                self.reader.look(turn, path, fresh, self.b.here.spanish);
            }
            None => {
                self.home = Some(turn);
                self.reader.leave();
                if fresh {
                    self.look_at_pins();
                }
                self.reader.drives(self.b.here.spanish);
                self.look_at_files();
            }
        }
    }

    /// Lo que hay en el inicio, si es lo que se ve. Hasta que se sabe qué unidades hay no se enseña. Los archivos, que van
    /// al final, salen cuando llegan.
    fn fill_home(&mut self, w: &Window) {
        let Some(turn) = self.home.filter(|_| self.has_drives) else { return };
        let (names, spanish) = (self.reader.names(), self.b.here.spanish);
        let [stars, recent] = self.files.as_ref().map(Files::raws).unwrap_or_default();
        let all = self.b.home(&stars, &recent, &names.folder(spanish), |ext| names.kind(ext, spanish));
        self.with(w, |b, kit| b.read(turn, Ok(all), kit));
    }

    /// Lo anclado en el explorador de Windows, y si ahí se ven los recientes. Si no se sabe qué hay anclado, sigue lo que
    /// había.
    fn look_at_pins(&mut self) {
        if let Some(pins) = recents::pins() {
            self.b.here.pins = pins;
        }
        self.b.here.recent = here::recent();
    }

    /// Vuelve a mirar los archivos del inicio, si es lo que se ve.
    fn look_at_files(&self) {
        if self.home.is_some() {
            self.reader.files(self.b.here.spanish);
        }
    }

    /// Lo que cuentan los demás, esperando como mucho `most` a que haya algo de lo que se lee.
    fn hear(&mut self, w: &Window, most: Duration) {
        for n in self.reader.news(most) {
            self.is_new = true;
            match n {
                News::Read(turn, got) => self.with(w, |b, kit| b.read(turn, got, kit)),
                News::Deep(turn, got, stage) => self.with(w, |b, kit| b.found(turn, got, stage, kit)),
                News::Found(turn, paths) => self.b.completed(turn, paths),
                News::Drives(all) => {
                    self.b.set_drives(all);
                    self.has_drives = true;
                    self.fill_home(w);
                }
                News::Files(mut all) => {
                    self.going_away.iter().for_each(|(paths, stars)| all.forget(paths, *stars));
                    self.files = Some(all);
                    self.fill_home(w);
                }
                News::Fresh(all) => {
                    self.b.offer(all);
                    (self.has_fresh, self.is_late) = (true, true);
                }
                News::Apps(ext, all) => {
                    self.b.know(ext.clone(), all);
                    self.known.insert(ext);
                    self.is_late = true;
                }
                News::Peek(turn, got) => self.b.peeked(turn, got),
                News::Bin(many, bytes) => {
                    self.b.set_bin(many, bytes);
                    self.is_late = true;
                }
            }
        }
        while let Some(done) = self.errands.done() {
            self.is_new = true;
            match done {
                Done::Folders(from, all) => {
                    let t = self.b.tab();
                    let is_there = from == (t.id, t.place.clone());
                    for (i, folder) in all.into_iter().enumerate() {
                        let place = Place::Folder(folder);
                        // Se sigue en la misma pestaña, si no se ha ido ya a otro sitio.
                        self.act(if i == 0 && is_there { Act::To(place) } else { Act::Beside(place) }, w);
                    }
                }
                Done::Taken(id) => self.b.taken(id),
                Done::Did(id, out, why) => {
                    self.with(w, |b, kit| b.ended(id, &out, why, kit));
                    self.reader.changed();
                    self.look_at_files();
                    // Ya está en su sitio, y si se volviera a pegar no se encontraría.
                    if self.cut.take_if(|c| c.0 == id).is_some_and(|c| c.1 == clipboard::number()) {
                        clipboard::empty(w.hwnd());
                        self.look_at_clip();
                    }
                }
                Done::Chosen(v, folder, paths) => self.with(w, |b, kit| b.chosen(v, &folder, &paths, kit)),
                Done::Forgot(paths, stars) => {
                    let own = self.going_away.iter().position(|(all, of)| *all == paths && *of == stars);
                    own.map(|i| self.going_away.remove(i));
                    self.reader.changed();
                    self.look_at_files();
                }
                Done::Failed(es, en, why) => {
                    let (text, why) = (self.b.say(es, en), why.trim());
                    let text = if why.is_empty() { text.into() } else { format!("{text}: {why}") };
                    self.b.tell(text, None, w.now());
                }
            }
        }
    }

    /// Espera un poco a que esté lo que se va a ver, para no enseñar antes una ventana en blanco.
    fn wait_for_first(&mut self, w: &mut Window) {
        for v in self.first.take().unwrap_or_default() {
            if !v.names.is_empty() {
                self.with(w, |b, kit| b.open(v.place, v.names, kit));
            }
        }
        let end = Instant::now() + FIRST;
        loop {
            self.serve(w);
            let left = end.saturating_duration_since(Instant::now());
            let has_all = !self.b.tab().is_stale() && (self.home.is_none() || self.files.is_some());
            if has_all || left.is_zero() {
                return;
            }
            self.hear(w, left);
        }
    }

    /// Lo que puede haber cambiado mientras se estaba en otra ventana.
    fn look_around(&mut self, w: &Window) {
        let when = saved();
        let own = if self.save_at.is_none() && when != self.saved { paths::load(PREFS) } else { None };
        self.saved = when;
        self.b.here.usual = here::usual(self.b.here.spanish);
        self.look_at_pins();
        self.known.clear();
        self.m.monday = region::first_day();
        self.pictures.show_photos(here::photos());
        let show = here::show();
        if std::mem::replace(&mut self.b.here.show, show) != show || own.is_some() {
            let prefs = own.unwrap_or_else(|| self.b.prefs.clone());
            self.with(w, |b, kit| b.adjust(prefs, kit));
        }
        self.reader.drives(self.b.here.spanish);
        self.reader.front();
        self.fill_home(w);
        self.look_at_files();
    }

    fn save_prefs(&mut self, now: f64) {
        if self.save_at.take().is_none() {
            return;
        }
        if let Err(e) = paths::save(PREFS, &self.b.prefs) {
            log::line(&format!("explorador: {e}"));
            self.save_at = Some(now + AGAIN);
        }
        self.saved = saved();
    }

    // ---------------------------------------------------------------- el portapapeles

    /// Si ha cambiado lo que hay, se vuelve a ver si se puede pegar, y lo que se había cortado aquí deja de estarlo.
    fn look_at_clip(&mut self) {
        let now = clipboard::number();
        if std::mem::replace(&mut self.clip, now) != now {
            self.b.set_copied(&[], clipboard::has_files());
        }
    }

    fn copy(&mut self, paths: &[String], cut: bool, w: &Window) {
        if !clipboard::copy_files(w.hwnd(), paths, cut) {
            return self.clip_is_busy(w);
        }
        self.clip = clipboard::number();
        self.b.set_copied(if cut { paths } else { &[] }, true);
    }

    /// Lleva a una carpeta los archivos que haya copiados o cortados.
    fn paste(&mut self, to: String, w: &Window) {
        let Some((paths, cut)) = clipboard::paste_files(w.hwnd()) else { return self.clip_is_busy(w) };
        let number = clipboard::number();
        let paths: Vec<_> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let id = self.with(w, |b, kit| match paths.is_empty() {
            true => b.bring_in(to, cut, Some(number), kit),
            false => b.drop_in(to, paths, cut, kit),
        });
        match id {
            Some(id) if cut => self.cut = Some((id, number)),
            // Ya estaban ahí.
            None if cut => {
                clipboard::empty(w.hwnd());
                self.look_at_clip();
            }
            _ => {}
        }
    }

    fn clip_is_busy(&mut self, w: &Window) {
        let text = self.b.say("Otro programa está usando el portapapeles", "Another program is using the clipboard");
        self.b.tell(text.into(), None, w.now());
    }

    // ---------------------------------------------------------------- lo que se pide

    /// Hace lo que se haya pedido, hasta que no se pide nada más.
    fn serve(&mut self, w: &mut Window) {
        loop {
            let asks = std::mem::take(&mut self.b.asks);
            if asks.is_empty() {
                return;
            }
            asks.into_iter().for_each(|a| self.ask(a, w));
        }
    }

    fn ask(&mut self, a: Ask, w: &mut Window) {
        match a {
            Ask::Read { turn, place, fresh } => {
                if fresh {
                    self.pictures.renew();
                }
                self.look(turn, &place, fresh);
                self.fill_home(w);
            }
            Ask::Search(what) => self.reader.search(what, self.b.here.spanish),
            Ask::Complete { turn, folder, start } => self.reader.complete(turn, &folder, &start),
            Ask::Open(files) => {
                let t = self.b.tab();
                self.errands.open(files, (t.id, t.place.clone()));
            }
            Ask::Window(place) => copies::again([NEW.into()].into_iter().chain(place.path().map(String::from))),
            Ask::Console { kind, folder } => self.errands.console(kind, folder),
            Ask::Windows(what) => self.errands.windows(&what),
            Ask::Weigh(folder) => self.errands.weigh(folder),
            Ask::Empty => self.errands.shell(Task::Empty, w.hwnd()),
            Ask::Eject(path) => self.errands.shell(Task::Eject(path), w.hwnd()),
            Ask::Do(id, job) => {
                let is_gift = matches!(job, Job::Take { clip: None, .. });
                let gift = if is_gift { self.gift.take().and_then(|g| g.pack()) } else { None };
                let order = Order { job, gift, owner: win::id(w.hwnd()), spanish: self.b.here.spanish };
                self.errands.carry(id, order, self.b.here.cloud.clone());
            }
            Ask::Files { paths, cut } => self.copy(&paths, cut, w),
            Ask::Paste(to) => self.paste(to, w),
            Ask::Text(text) => {
                clipboard::copy(w.hwnd(), &text);
            }
            // Lo que no se ha podido copiar no se borra.
            Ask::CutText(text) => {
                if clipboard::copy(w.hwnd(), &text) {
                    self.with(w, Browse::cut);
                }
            }
            Ask::PasteText => {
                let text = clipboard::paste(w.hwnd(), LONGEST);
                self.with(w, |b, kit| b.paste(&text, kit));
            }
            Ask::Menu(m) => self.menu(m, w),
            Ask::OpenWith(paths, app) => self.errands.shell(Task::With { paths, app }, w.hwnd()),
            Ask::Peek(what) => self.reader.peek(what),
            Ask::Properties(paths) => self.errands.shell(Task::Properties(paths), w.hwnd()),
            Ask::Share { paths, title } => self.errands.shell(Task::Share { paths, title }, w.hwnd()),
            Ask::Forget { paths, stars } => {
                if let Some(files) = &mut self.files {
                    files.forget(&paths, stars);
                }
                self.fill_home(w);
                self.going_away.push((paths.clone(), stars));
                self.errands.shell(Task::Forget { paths, stars }, w.hwnd());
            }
            Ask::More { folder, paths } => {
                let at = self.opened.take().unwrap_or_else(|| below(self.focused(w)));
                let (more, renames) = (Mods::held().shift, self.b.can(&Act::Rename));
                self.errands.shell(Task::Menu { folder, paths, at, more, renames }, w.hwnd());
            }
            Ask::Drag { paths, moves } => self.carry(paths, moves, w),
            Ask::Tear { all, hold, alone } => self.tear(Torn { all, hold, alone }, w),
            Ask::Pull(all) => self.part(*all, None, w),
            Ask::Prefs => self.save_at = self.save_at.or(Some(w.now() + PAUSE)),
            Ask::Full => w.set_full(!w.is_full()),
            Ask::Close => self.quit(w),
        }
    }

    fn quit(&mut self, w: &mut Window) {
        self.errands.settle();
        self.save_prefs(w.now());
        self.pictures.leave(w.renderer());
        w.close();
    }

    // ---------------------------------------------------------------- menús

    /// Abre un menú al lado de su botón o, si no se ve, de donde se esté.
    fn menu(&mut self, m: Menu, w: &mut Window) {
        if let Some((x, y)) = self.landed.take_if(|_| m == Menu::Land) {
            let ((left, top), items) = (w.origin(), self.items_of(m, w));
            return w.menu(items, (left + x, top + y));
        }
        let own = Act::Menu(m.clone());
        let is_its = |n: &usize| self.acts.get(*n) == Some(&own);
        let button = self.clicked.filter(is_its).or_else(|| (0..self.acts.len()).find(is_its));
        let Some(r) = button.and_then(|n| w.place_of(&Command::Pick(n))) else { return self.menu_at_focus(m, w) };
        // Los de abajo salen hacia arriba, para no tapar otras ventanas.
        let is_low = r.center().1 > w.origin().1 + w.size().1 / 2;
        self.menu_by(m, r, is_low, w);
    }

    fn menu_at_focus(&mut self, m: Menu, w: &mut Window) {
        let r = self.focused(w);
        self.menu_by(m, r, false, w);
    }

    fn menu_by(&mut self, m: Menu, r: Rect, up: bool, w: &mut Window) {
        let items = self.items_of(m, w);
        self.opened = Some(below(r));
        w.menu_by(items, r, up);
    }

    /// Donde se está, en la pantalla.
    fn focused(&mut self, w: &Window) -> Rect {
        pixels(self.with(w, browse_view::focused), w)
    }

    /// Lo que lleva un menú que se va a abrir.
    fn items_of(&mut self, m: Menu, w: &Window) -> Vec<Item<usize>> {
        self.prepare(&m);
        let end = Instant::now() + FRESH;
        while m == Menu::New && !self.has_fresh && Instant::now() < end {
            self.hear(w, end.saturating_duration_since(Instant::now()));
        }
        self.list(m, w)
    }

    /// Pregunta lo que lleva un menú y no se sabe aquí: qué se puede crear y lo que hay en la Papelera, que se miran
    /// siempre, y con qué se abre lo elegido, que cuesta más.
    fn prepare(&self, m: &Menu) {
        if self.b.offers(m) {
            self.reader.fresh();
        }
        if *m == Menu::Bin {
            self.reader.bin();
        }
        if let Some(ext) = self.b.ext_of(m).filter(|ext| !self.known.contains(ext)) {
            self.reader.apps(ext);
        }
    }

    /// Lo que lleva ahora mismo.
    fn list(&mut self, m: Menu, w: &Window) -> Vec<Item<usize>> {
        let items = self.pictures.sketch(w.scale(), w.renderer(), |art| self.b.menu(&m, art));
        let (items, acts) = menu::numbered(items);
        (self.items, self.open, self.is_late) = (acts, Some(m), false);
        items
    }

    // ---------------------------------------------------------------- el puntero

    /// El que toca, según por dónde vaya.
    fn point(&mut self, w: &Window) {
        let Some(at) = self.at else { return w.pointer(Pointer::Arrow) };
        let on = w.at(at).and_then(|c| self.act_of(c));
        let hover = self.with(w, |b, kit| b.hover(on.as_ref(), points(at, w), kit));
        w.pointer(match hover {
            _ if self.hidden => Pointer::Hidden,
            Hover::Text => Pointer::Text,
            Hover::Sides => Pointer::Sides,
            Hover::Arrow => Pointer::Arrow,
        });
    }

    /// Lo que haya hecho con el botón apretado desde la última vez.
    fn drag(&mut self, w: &Window) {
        if std::mem::take(&mut self.moved)
            && self.pressed
            && let Some(at) = self.at
        {
            self.with(w, |b, kit| b.moved(points(at, w), kit));
            self.is_new |= self.grabbed;
        }
    }

    // ---------------------------------------------------------------- lo que se lleva con el ratón

    /// La tarjeta que va con el puntero. `at` dice dónde queda él, contando desde su esquina, según lo alta que sea.
    fn sign(
        &mut self,
        w: &Window,
        draw: impl FnOnce(&Browse, &Kit) -> (Scene, (f32, f32)),
        at: impl FnOnce(f32) -> (f32, f32),
    ) -> Option<Sign> {
        let (b, m, r) = (&mut self.b, self.m, w.renderer());
        // Fuera de la ventana no hay vidrio.
        let look = &w.settings().look;
        let draw = |art: &dyn Art| with(b, m, w.room(), look, r, art, |b, kit| draw(b, kit));
        let (scene, (wide, high)) = self.pictures.sketch(m.scale, r, draw);
        let px = |v: f32| (v * m.scale).ceil() as i32;
        let picture =
            if wide > 0.0 { r.picture(&scene.ops, (px(wide), px(high)), m.scale).ok()? } else { return None };
        let (x, y) = at(high);
        Some(Sign { picture, at: (px(x), px(y)) })
    }

    /// Saca de la ventana lo elegido, con una tarjeta junto al puntero que dice qué es.
    fn carry(&mut self, paths: Vec<String>, moves: bool, w: &mut Window) {
        let (own, many) = (win::id(w.hwnd()), paths.len());
        let sign = self.sign(w, |b, kit| browse_view::parcel(b, many, kit), |high| (HAND.0, high + HAND.1));
        w.outside(move || drag::carry(own, paths, moves, sign));
    }

    fn leave(&mut self, w: &Window) {
        self.under = None;
        self.is_new = true;
        self.with(w, |b, kit| {
            b.off(kit);
            b.pass(None, kit);
        });
    }

    // ---------------------------------------------------------------- las pestañas que cambian de ventana

    /// Saca una de la ventana, con el puntero por donde se la ha cogido.
    fn tear(&mut self, t: Torn, w: &mut Window) {
        let (own, goes_anywhere) = (win::id(w.hwnd()), !t.alone);
        let sign = self.sign(w, browse_view::ticket, |_| t.hold);
        let all = serde_json::to_vec(&t.all).unwrap_or_default();
        let porter = Porter { end: End::Cancelled, tells: self.end.clone(), waker: w.waker() };
        self.torn = Some(t);
        w.outside(move || porter.go(own, &all, sign, goes_anywhere));
    }

    /// Ya no la lleva nadie.
    fn set_down(&mut self, end: End, w: &Window) {
        let Some(t) = self.torn.take() else { return };
        self.is_new = true;
        match end {
            End::Dropped(at) if !t.alone => {
                self.part(*t.all, Some(browse_apart::spot(at, t.hold, w.usual())), w);
            }
            _ => self.with(w, |b, kit| b.torn(end == End::Taken, kit)),
        }
    }

    /// Le abre una ventana. Si no se puede, se queda en esta.
    fn part(&mut self, all: Luggage, spot: Option<Spot>, w: &Window) {
        let got = apart::open(&apart::Order { all, spot });
        if let Err(e) = &got {
            log::line(&format!("explorador: no se pudo abrir otra ventana: {e}"));
            let text = self.b.say("No se ha podido abrir otra ventana", "Another window could not be opened");
            self.b.tell(text.into(), None, w.now());
        }
        self.with(w, |b, kit| b.torn(got.is_ok(), kit));
    }
}

impl Program for Desk {
    fn draw(&mut self, room: (f32, f32), _: f32, look: &Look, r: &Renderer) -> Scene {
        self.pictures.peeks(self.b.seen().is_some());
        let (b, m, open) = (&mut self.b, self.m, &self.open);
        let draw = |art: &dyn Art| {
            // Los dibujos del menú abierto también se ven, y los que falten se piden.
            open.iter().filter(|m| b.awaits(m)).for_each(|m| _ = b.menu(m, art));
            with(b, m, room, look, r, art, browse_view::draw)
        };
        let (scene, acts) = self.pictures.draw(m.scale, m.now, r, draw);
        self.acts = acts;
        scene
    }

    fn has_own_f10(&self) -> bool {
        true
    }

    fn on(&mut self, e: Input, w: &mut Window) {
        if let Input::Pointer(at) = e {
            if at.is_some() && self.under.is_some() && w.now() > self.under_at + LOST {
                // Quien lo traía ya no está.
                self.leave(w);
            }
            self.hidden &= at == self.at;
            self.moved |= at != self.at;
            self.at = at;
            return;
        }
        self.is_new |= !matches!(e, Input::Woken);
        self.look_at_clip();
        match e {
            Input::Press { on, right } => {
                self.pressed = true;
                let on = on.and_then(|c| self.act_of(&c)).zip(self.at.map(|at| points(at, w)));
                match on {
                    Some((a, at)) if right => {
                        let m = self.with(w, |b, kit| b.aim(&a, at, kit));
                        // Así suele estar todo cuando se suelta y sale el menú.
                        m.iter().for_each(|m| self.prepare(m));
                        self.aimed = Some(m);
                    }
                    None if right => self.aimed = Some(None),
                    Some((a, at)) => {
                        let m = Mods::held();
                        if self.with(w, |b, kit| b.press(&a, at, m.ctrl, m.shift, kit)) {
                            self.grabbed = true;
                            w.grab();
                        }
                    }
                    None => {}
                }
            }
            Input::Release => {
                self.drag(w);
                (self.pressed, self.grabbed) = (false, false);
                self.with(w, |b, kit| b.release(Mods::held().ctrl, kit));
            }
            Input::Click(on) => {
                self.clicked = if let Command::Pick(n) = on { Some(n) } else { None };
                if let Some(a) = self.act_of(&on) {
                    self.act(a, w);
                }
            }
            Input::Middle(on) => {
                if let Some(a) = self.act_of(&on) {
                    self.with(w, |b, kit| b.middle(&a, kit));
                }
            }
            Input::Menu(at) => match self.aimed.take() {
                Some(Some(m)) => {
                    self.opened = Some(at);
                    // Con Mayús, el de Windows sin pasar por el corto.
                    if Mods::held().shift && matches!(m, Menu::Items | Menu::Folder) {
                        self.act(Act::More, w);
                    } else {
                        let items = self.list(m, w);
                        w.menu(items, at);
                    }
                }
                Some(None) => {}
                None => {
                    if let Some(m) = self.b.aim_here() {
                        self.menu_at_focus(m, w);
                    }
                }
            },
            Input::Chosen(n) => {
                if let Some(a) = self.items.get(n).cloned() {
                    self.act(a, w);
                }
            }
            Input::Key(k, m) => {
                (self.clicked, self.opened) = (None, None);
                self.with(w, |b, kit| b.key(k.0, m.ctrl, m.shift, m.alt, kit));
            }
            Input::Text(text) => {
                self.hidden = matches!(self.b.focus, Focus::Field(_)) && hides_pointer();
                self.with(w, |b, kit| b.write(&text, kit));
            }
            Input::Wheel { turns, at, mods } => {
                self.moved = true;
                let (at, lines) = (points(at, w), win::wheel_lines());
                self.with(w, |b, kit| b.wheel(turns, lines, mods.ctrl, at, kit));
            }
            Input::Seen(on) => {
                self.b.here.spanish = w.settings().spanish;
                match self.first.is_some() {
                    true => self.wait_for_first(w),
                    false if on => self.reader.front(),
                    false => self.reader.rest(),
                }
            }
            Input::Front(on) => {
                self.b.here.spanish = w.settings().spanish;
                self.b.front = on;
                match std::mem::replace(&mut self.away, !on) {
                    _ if !on => self.save_prefs(w.now()),
                    true => self.look_around(w),
                    false => {}
                }
            }
            Input::Drives => self.reader.drives(self.b.here.spanish),
            // Lo que se ha pedido abrir con otra copia del programa.
            Input::Dropped(files) => {
                let paths: Vec<_> = files.iter().map(|f| f.to_string_lossy().into_owned()).collect();
                for v in visit::visits(&paths) {
                    self.with(w, |b, kit| b.open(v.place, v.names, kit));
                }
            }
            Input::Asked(BLANK) => self.with(w, |b, kit| b.open(Place::Home, vec![], kit)),
            // Cuando no se ve no hay cuadros, y lo que llegue se atiende aquí.
            Input::Woken if !w.is_seen() => {
                let now = w.now();
                self.step(w, now);
            }
            _ => {}
        }
        self.serve(w);
    }

    /// Lo que pide el puntero se hace una vez por cuadro, aunque el ratón avise más veces.
    fn step(&mut self, w: &mut Window, now: f64) -> bool {
        if !self.receives && unsafe { IsWindowVisible(w.hwnd()) }.as_bool() {
            (self.door, self.receives) = (None, true);
            drag::receive(w.hwnd());
        }
        // Se ha cerrado sin elegir nada, o ya se ha hecho lo elegido.
        if !w.has_menu() && self.open.take() == Some(Menu::Land) {
            self.b.forget();
        }
        self.gift = self.gift.take().filter(|_| self.open == Some(Menu::Land));
        if let Some(end) = self.end.take() {
            self.set_down(end, w);
        }
        // El botón derecho se ha soltado en otro sitio, y no ha salido ningún menú.
        self.aimed = self.aimed.take().filter(|_| self.pressed);
        self.hear(w, Duration::ZERO);
        let has_pictures = self.pictures.hear(now, w.renderer());
        self.is_new |= has_pictures;
        if (has_pictures || self.is_late)
            && let Some(m) = self.open.clone().filter(|m| self.b.awaits(m))
        {
            let items = self.list(m, w);
            w.change_menu(items);
        }
        self.serve(w);
        let moved = self.moved;
        self.drag(w);
        let going = self.with(w, |b, kit| b.step(kit));
        w.slides(self.b.slides());
        self.serve(w);
        let lit = self.b.is_lit(now);
        self.is_new |= going || self.going || lit != self.lit || self.due.is_some_and(|t| now >= t);
        (self.going, self.lit, self.due) = (going, lit, self.b.due(now));
        if self.is_new || moved {
            self.point(w);
        }
        if std::mem::take(&mut self.is_new) {
            w.set_title(&self.b.title());
            self.caret = self.with(w, browse_view::caret);
            w.caret(self.caret);
            w.refresh();
        }
        if self.save_at.is_some_and(|t| now >= t) {
            self.save_prefs(now);
        }
        if let Some(t) = [self.due, self.save_at, self.pictures.due()].into_iter().flatten().min_by(f64::total_cmp) {
            w.wake_in(((t - now) * 1000.0).ceil().max(1.0) as u32);
        }
        going || moved
    }

    /// Como con Alt+F4: si se está escribiendo un nombre, se cambia antes de irse.
    fn close(&mut self, w: &mut Window) {
        self.act(Act::Quit, w);
        self.serve(w);
    }

    fn ending(&mut self, w: &mut Window) -> Option<String> {
        self.errands.settle();
        self.save_prefs(w.now());
        self.pictures.save(w.renderer());
        None
    }

    fn enter(&mut self, load: Load, w: &mut Window) {
        (self.under, self.under_at) = (Some((None, None)), w.now());
        self.b.enter(load);
    }

    fn over(&mut self, at: (i32, i32), held: Held, w: &mut Window) -> Option<Fate> {
        let on = w.at(at).and_then(|c| self.act_of(c));
        let fate = self.with(w, |b, kit| b.over(on.as_ref(), points(at, w), held, kit));
        let now = Some((on, fate.clone()));
        self.is_new |= now != self.under;
        (self.under, self.under_at) = (now, w.now());
        self.serve(w);
        fate
    }

    fn off(&mut self, w: &mut Window) {
        self.leave(w);
        self.serve(w);
    }

    fn land(
        &mut self,
        paths: Vec<String>,
        loose: Option<Loose>,
        at: (i32, i32),
        held: Held,
        w: &mut Window,
    ) -> Option<u64> {
        let on = w.at(at).and_then(|c| self.act_of(c));
        (self.under, self.landed, self.gift, self.is_new) = (None, Some(at), loose, true);
        let n = self.with(w, |b, kit| b.land(paths, on.as_ref(), points(at, w), held, kit));
        self.serve(w);
        n
    }

    fn is_landing(&self, n: u64) -> bool {
        self.b.is_landing(n)
    }

    fn pass(&mut self, at: Option<(i32, i32)>, w: &mut Window) -> bool {
        (self.under, self.under_at, self.is_new) = (at.map(|_| (None, None)), w.now(), true);
        self.with(w, |b, kit| b.pass(at.map(|at| points(at, w)), kit))
    }

    fn adopt(&mut self, all: &[u8], at: (i32, i32), w: &mut Window) -> bool {
        (self.under, self.is_new) = (None, true);
        let all = serde_json::from_slice(all).ok();
        let stays = self.with(w, |b, kit| match all {
            Some(all) => b.adopt(all, points(at, w), kit),
            None => b.pass(None, kit),
        });
        self.serve(w);
        stays
    }

    fn keep(&self) -> Value {
        Value::Null
    }

    fn describe(&self, w: &Window) -> Value {
        let (b, t) = (&self.b, self.b.tab());
        let button = |(i, a): (usize, &Act)| json!({"act": format!("{a:?}"), "rect": w.place_of(&Command::Pick(i))});
        let tab = |t: &Tab| json!({"id": t.id, "name": b.called(&t.place), "path": t.place.path()});
        // De una carpeta enorme basta con el principio.
        let some = || 0..t.shown.all.len().min(200);
        let names: Vec<_> = some().map(|i| t.name(i)).collect();
        let faded: Vec<_> = some().filter(|i| b.is_cut(*i)).map(|i| t.name(i)).collect();
        let field = |f| b.pad(f).map(|p| p.writer.text()).map(|t| t.read(0..t.len()).into_owned());
        let focus = if let Focus::Field(f) = b.focus { field(f) } else { None };
        let ([images, photos, missing], maker) = self.pictures.tally();
        let start = |text: &Text| text.read(0..text.near(200.min(text.len()))).into_owned();
        let sheet = b.sheet().map(|p| start(p.writer.text()));
        let (inside, page) = (format!("{:?}", b.seen_inside()), b.seen_page(self.m.now));
        let peek = |i| json!({"path": t.path(i), "inside": inside, "text": sheet, "page": page});
        // El panel de detalles va desde su orilla hasta la de la ventana.
        let edge = self.acts.iter().position(|a| *a == Act::FactsEdge).and_then(|i| w.place_of(&Command::Pick(i)));
        let facts = edge.map(|r| w.reads(Rect { w: r.w + i32::from(i16::MAX), ..r }));
        let over = self.under.as_ref().map(|(_, fate)| fate.as_ref().map(|f| f.says.replace("%1", &f.name)));
        json!({
            "title": b.title(), "at": b.at(), "tabs": b.tabs().iter().map(tab).collect::<Vec<_>>(),
            "path": t.place.path(), "reading": t.is_stale(), "trouble": t.trouble.as_ref().map(|t| format!("{t:?}")),
            "many": t.shown.all.len(), "names": names, "picked": t.pick.all().map(|i| t.name(i)).collect::<Vec<_>>(),
            "faded": faded, "note": b.told(),
            "groups": t.shown.groups.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(),
            "seeking": format!("{:?}", t.stage(self.m.now)),
            "form": format!("{:?}", t.form), "focus": format!("{:?}", b.focus), "field": focus, "front": b.front,
            "caret": self.caret.map(|r| pixels(r, w)), "menu_of": self.open.as_ref().map(|m| format!("{m:?}")),
            "columns": COLUMNS.map(|by| b.prefs.columns.get(by).map(|c| c.wide)), "going": self.going,
            "drawn": !self.is_new, "images": images, "photos": photos, "missing": missing, "maker": maker,
            "over": over.map(Option::unwrap_or_default), "peek": b.seen().map(peek), "facts": facts,
            "buttons": self.acts.iter().enumerate().map(button).collect::<Vec<_>>(),
        })
    }
}
