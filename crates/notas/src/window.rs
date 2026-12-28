//! La ventana del bloc de notas: le pasa a [`Notes`] lo que se teclea y lo que hace el ratón, dibuja lo
//! que haya cambiado y le pide a Windows lo que haga falta.

use crate::dialogs::{self, Answer, Face};
use crate::disk::Disk;
use crate::nest::{Door, Nest};
use crate::print::Job;
use crate::spell::{self, Speller};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tessera_app::frame::{self, Input, Mods, Pointer, Program, Waker, Window};
use tessera_app::surface::Renderer;
use tessera_app::{clipboard, log, paths, programs, region, win};
use tessera_core::command::Command;
use tessera_core::docs::Doc;
use tessera_core::geom::Rect;
use tessera_core::menu::{self, Item};
use tessera_core::notes::{Ask, Here, Kit, Notes, Prefs};
use tessera_core::notes_menu::{Act, Menu};
use tessera_core::notes_view;
use tessera_core::panels::Look;
use tessera_core::text::Text;
use tessera_core::ui::{RectF, Scene};
use windows::Win32::Foundation::HWND;
use windows::Win32::Globalization::GetACP;
use windows::Win32::Storage::FileSystem::GetLongPathNameW;
use windows::Win32::System::Threading::INFINITE;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetDoubleClickTime, IsWindowEnabled};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, w};

pub const CLASS: PCWSTR = w!("TesseraNotas");
/// Con esta orden se abre otra ventana, sin nada de lo que haya en las demás.
pub const NEW: &str = "--ventana";
/// Lo que se le pide a la que ya está abierta cuando se abre el programa otra vez.
const BLANK: usize = 1;
/// Lo que se elige una vez y se recuerda, que es lo mismo para todas las ventanas.
const PREFS: &str = "notas-ajustes.json";
/// Los segundos que pasan hasta guardarlo, que suelen cambiarse varias cosas seguidas. Si no se puede, los
/// que pasan hasta volver a intentarlo.
const PAUSE: f64 = 0.5;
const AGAIN: f64 = 10.0;
/// Lo más larga que puede ser una ruta en Windows.
const LONGEST: usize = 0x8000;
/// Lo más que se espera a lo que se va a ver antes de enseñar la ventana.
const FIRST: Duration = Duration::from_millis(100);
/// Lo que se usa cuando Windows se apaga, que a los cinco segundos deja de esperar.
const LAST: Duration = Duration::from_secs(4);
/// Los segundos que puede tardar en salir una ventana de Windows. Mientras tanto no se atiende al teclado:
/// lo que se teclee es para ella.
const COMING: f64 = 2.0;
/// Lo que puede tardar en salir el menú de una palabra mal escrita por esperar a sus sugerencias.
const IDEAS: Duration = Duration::from_millis(300);
/// Donde se ponen los idiomas de Windows, que traen los diccionarios.
const TONGUES: &str = "ms-settings:regionlanguage";

/// Cómo está la ventana en este instante.
#[derive(Clone, Copy, Default)]
struct Moment {
    scale: f32,
    now: f64,
    moves: bool,
}

/// Algo que se pregunta con una ventana de Windows.
struct Errand {
    ask: dialogs::Ask,
    /// El documento al que se le da nombre.
    id: u64,
    /// Lo que se imprime.
    text: Text,
}

pub struct Desk {
    n: Notes,
    disk: Disk,
    speller: Speller,
    /// Hasta que se vea la ventana, nadie más decide si abre otra.
    door: Option<Door>,
    /// Ya se ha esperado a lo primero que se ve.
    begun: bool,
    m: Moment,
    /// Lo que hace cada cosa que se puede pulsar, como se dibujó, y lo del menú abierto.
    acts: Vec<Act>,
    items: Vec<Act>,
    open: Option<Menu>,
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
    /// Lo último que se sabe de lo que cambia solo: si algo se mueve, si el cursor está encendido y si ya
    /// se nota que se está abriendo algo.
    going: bool,
    lit: (bool, bool),
    /// Dónde está el cursor, en puntos.
    caret: Option<RectF>,
    /// Cuándo hay que guardar los ajustes, y cuándo se guardaron los que se están usando.
    save_at: Option<f64>,
    saved: Option<SystemTime>,
    /// Lo que se pregunta con las ventanas de Windows. La primera es la que se ve.
    errands: VecDeque<Errand>,
    /// Hasta cuándo se espera a que salga.
    coming: f64,
    answers: (Sender<Option<Answer>>, Receiver<Option<Answer>>),
    waker: Option<Waker>,
}

/// Cuándo se guardaron los ajustes.
fn saved() -> Option<SystemTime> {
    std::fs::metadata(paths::state_dir().join(PREFS)).and_then(|m| m.modified()).ok()
}

fn names(files: Vec<PathBuf>) -> Vec<String> {
    files.into_iter().map(|f| f.to_string_lossy().into_owned()).collect()
}

/// Los archivos de una orden, con su ruta entera.
pub fn files_of(args: &[impl AsRef<OsStr>]) -> Vec<PathBuf> {
    args.iter().filter_map(|a| std::path::absolute(a.as_ref()).ok()).map(long).collect()
}

/// Con los nombres de verdad y no con los cortos de Windows, como «ARCHIV~1.TXT», que por ellos el mismo
/// archivo parecería otro. Así llega la carpeta temporal de quien tiene un nombre largo.
fn long(path: PathBuf) -> PathBuf {
    if !path.to_string_lossy().contains('~') {
        return path;
    }
    let ask = |path: &Path| {
        let (from, mut to) = (HSTRING::from(path), vec![0; LONGEST]);
        let n = unsafe { GetLongPathNameW(&from, Some(&mut to)) } as usize;
        (0 < n && n < to.len()).then(|| PathBuf::from(OsString::from_wide(&to[..n])))
    };
    // El que aún no está no tiene otro nombre, pero su carpeta sí.
    let in_folder = || Some(ask(path.parent()?)?.join(path.file_name()?));
    ask(&path).or_else(in_folder).unwrap_or(path)
}

/// La carpeta en la que está.
fn folder(path: &Option<String>) -> Option<String> {
    Some(PathBuf::from(path.as_ref()?).parent()?.to_string_lossy().into_owned())
}

/// Se abre a sí mismo otra vez.
fn again(args: Vec<String>) {
    let own = std::env::current_exe().map(|p| p.to_string_lossy().into_owned());
    let done = own.map_err(|e| e.to_string()).and_then(|own| {
        let argv: Vec<_> = std::iter::once(own).chain(args).collect();
        programs::launch(&argv)
    });
    if let Err(e) = done {
        log::line(&format!("bloc de notas: {e}"));
    }
}

/// La ventana a la que pasarle lo que se quiere abrir: la última que se ha usado, si está a la vista en
/// este escritorio. Lo que se abre como administrador es para tener esos permisos, y va siempre aparte.
fn other() -> Option<HWND> {
    let class = unsafe { CLASS.to_string() }.unwrap_or_default();
    let is_one = |h: &HWND| win::class(*h) == class && unsafe { IsWindowVisible(*h) }.as_bool() && !win::is_cloaked(*h);
    win::top_level().into_iter().find(is_one).filter(|_| !win::elevated())
}

/// Hace algo con los documentos, sabiendo con qué se mide y qué hora es.
fn with<T>(
    n: &mut Notes,
    m: Moment,
    room: (f32, f32),
    look: &Look,
    r: &Renderer,
    f: impl FnOnce(&mut Notes, &Kit) -> T,
) -> T {
    let [page, field] = n.fonts(look);
    let (page, field) = (r.setter(&page, m.scale), r.setter(&field, m.scale));
    let kit = Kit { page: &page, field: &field, measure: r, look, scale: m.scale, room, now: m.now, moves: m.moves };
    f(n, &kit)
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

/// Windows quita de en medio el puntero mientras se escribe, salvo que se le diga que no.
fn hides_pointer() -> bool {
    let mut on = BOOL(0);
    let to = Some(&raw mut on as _);
    unsafe { SystemParametersInfoW(SPI_GETMOUSEVANISH, 0, to, Default::default()) }.is_ok() && on.as_bool()
}

impl Desk {
    /// Lo que se va a ver, que se empieza a leer antes de que haya ventana. Con `fresh`, sin nada de lo de
    /// antes. Si ya hay otra ventana que se encargue de esos archivos, nada.
    pub fn new(files: Vec<PathBuf>, fresh: bool) -> Option<Self> {
        let dir = paths::state_dir().join("notas");
        let door = if fresh { None } else { Door::take(&dir) };
        let pass = |h| if files.is_empty() { frame::summon(h, BLANK) } else { frame::hand(h, &files) };
        if !fresh && other().is_some_and(pass) {
            return None;
        }
        // Sin la puerta, lo de antes puede estar recogiéndolo otra.
        let mut nest = Nest::new(dir, door.is_none());
        let blink = unsafe { GetCaretBlinkTime() };
        let here = Here {
            spanish: true,
            ansi: unsafe { GetACP() } as u16,
            group: region::marks().group,
            date: region::moment,
            double: f64::from(unsafe { GetDoubleClickTime() }) / 1000.0,
            blink: (blink != 0 && blink != INFINITE).then_some(f64::from(blink) / 1000.0),
        };
        let seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_nanos() as u64);
        let mut n = Notes::new(paths::load::<Prefs>(PREFS).unwrap_or_default().tidy(), here, seed);
        if let Some(d) = &door {
            nest.adopt(d).into_iter().for_each(|s| n.docs.adopt(s));
        }
        if !files.is_empty() {
            n.open(names(files));
        }
        let mut disk = Disk::new(nest);
        disk.send(&mut n);
        Some(Self {
            n,
            disk,
            speller: Speller::new(region::tongues(), spell::REST),
            door,
            begun: false,
            m: Moment::default(),
            acts: vec![],
            items: vec![],
            open: None,
            clicked: None,
            aimed: None,
            at: None,
            moved: false,
            pressed: false,
            grabbed: false,
            hidden: false,
            is_new: true,
            going: false,
            lit: (false, false),
            caret: None,
            save_at: None,
            saved: saved(),
            errands: VecDeque::new(),
            coming: 0.0,
            answers: channel(),
            waker: None,
        })
    }

    /// Desde ahora hay ventana, y quien acabe algo la despierta.
    pub fn begin(mut self, waker: Waker) -> Self {
        self.disk.tell(move || waker.wake());
        self.speller.tell(move || waker.wake());
        self.waker = Some(waker);
        self
    }

    fn with<T>(&mut self, w: &Window, f: impl FnOnce(&mut Notes, &Kit) -> T) -> T {
        self.m = Moment { scale: w.scale(), now: w.now(), moves: w.settings().animations.enabled };
        with(&mut self.n, self.m, w.room(), w.look(), w.renderer(), f)
    }

    fn act_of(&self, on: &Command) -> Option<Act> {
        if let Command::Pick(n) = on { self.acts.get(*n).cloned() } else { None }
    }

    fn act(&mut self, a: Act, w: &Window) {
        self.with(w, |n, kit| n.act(a, kit));
    }

    /// Hace lo que hayan pedido los documentos, hasta que no piden nada más.
    fn serve(&mut self, w: &mut Window) {
        loop {
            self.disk.send(&mut self.n);
            for (id, name) in std::mem::take(&mut self.disk.names) {
                let Some(d) = self.n.docs.get(id) else { continue };
                let (dir, code) = (folder(&d.path), d.code);
                // Se propone entero, para que se vea cómo se va a llamar.
                let name = if d.path.is_some() || name.is_empty() { name } else { name + ".txt" };
                let ask = dialogs::Ask::Save { name, dir, code, ansi: self.n.here.ansi };
                self.ask_windows(Errand { ask, id, text: Text::default() }, w);
            }
            let asks = std::mem::take(&mut self.n.asks);
            if asks.is_empty() {
                return;
            }
            asks.into_iter().for_each(|a| self.ask(a, w));
        }
    }

    fn ask(&mut self, a: Ask, w: &mut Window) {
        match a {
            Ask::Copy(text) => {
                clipboard::copy(w.hwnd(), &text);
            }
            // Lo que no se ha podido copiar no se borra.
            Ask::Cut(text) => {
                if clipboard::copy(w.hwnd(), &text) {
                    self.with(w, Notes::cut);
                }
            }
            Ask::Paste => {
                let text = clipboard::paste(w.hwnd(), usize::MAX);
                self.with(w, |n, kit| n.paste(&text, kit));
            }
            Ask::Menu(m) => self.menu(m, w),
            Ask::Window => again(vec![NEW.into()]),
            Ask::Folder(path) => {
                if programs::open_as(programs::How::Folder, &path).is_err() {
                    log::line("bloc de notas: no se pudo enseñar un archivo en su carpeta");
                }
            }
            Ask::Check(all) => self.speller.ask(spell::Task::Check(all)),
            Ask::Suggest(word) => self.speller.ask(spell::Task::Suggest(word)),
            Ask::Learn(word) => self.speller.ask(spell::Task::Learn(word)),
            Ask::Tongues => {
                if let Err(e) = programs::open(TONGUES) {
                    log::line(&format!("bloc de notas: {e}"));
                }
            }
            Ask::Prefs => self.save_at = self.save_at.or(Some(w.now() + PAUSE)),
            Ask::Keep => self.disk.keep(&mut self.n),
            Ask::Open => self.ask_of(dialogs::Ask::Open { dir: folder(&self.n.doc().path) }, w),
            Ask::Font => self.ask_of(dialogs::Ask::Font(self.face()), w),
            Ask::Setup => self.ask_of(dialogs::Ask::Paper(self.n.prefs.paper.clone()), w),
            Ask::Print => {
                let (d, paper) = (self.n.doc(), self.n.prefs.paper.clone());
                let picked = Some(d.pad.writer.picked()).filter(|r| !r.is_empty());
                let (name, text) = (d.name(), d.pad.writer.text().clone());
                let ask = dialogs::Ask::Print(Job { name, face: self.face(), paper, picked });
                self.ask_windows(Errand { ask, id: 0, text }, w);
            }
        }
    }

    fn face(&self) -> Face {
        let p = &self.n.prefs;
        Face { family: p.family.clone(), size: p.size, weight: p.weight, italic: p.italic }
    }

    /// Pregunta algo que no es de ningún documento.
    fn ask_of(&mut self, ask: dialogs::Ask, w: &Window) {
        self.ask_windows(Errand { ask, id: 0, text: Text::default() }, w);
    }

    /// Pregunta algo con una ventana de Windows, cuando no haya otra.
    fn ask_windows(&mut self, e: Errand, w: &Window) {
        self.errands.push_back(e);
        if self.errands.len() == 1 {
            self.next_errand(w);
        }
    }

    fn next_errand(&mut self, w: &Window) {
        let (Some(e), Some(waker)) = (self.errands.front_mut(), self.waker) else { return };
        let to = self.answers.0.clone();
        dialogs::start(&e.ask, std::mem::take(&mut e.text), w.hwnd(), move |a| {
            let _ = to.send(a);
            waker.wake();
        });
        self.coming = w.now() + COMING;
    }

    /// Lo que se ha contestado en las ventanas de Windows.
    fn hear(&mut self, w: &Window) {
        while let Ok(answer) = self.answers.1.try_recv() {
            // La que preguntaba la dejó sin poder usarse y, si se ha caído, así sigue.
            let _ = unsafe { EnableWindow(w.hwnd(), true) };
            let Some(Errand { ask, id, .. }) = self.errands.pop_front() else { return };
            match (ask, answer) {
                (dialogs::Ask::Save { .. }, Some(Answer::Save(path, code))) => {
                    self.n.docs.named(id, Some((path, code)))
                }
                (dialogs::Ask::Save { .. }, _) => self.n.docs.named(id, None),
                (_, Some(Answer::Open(paths))) => self.n.open(paths),
                (_, Some(Answer::Font(Face { family, size, weight, italic }))) => {
                    self.n.adjust(Prefs { family, size, weight, italic, ..self.n.prefs.clone() });
                    self.save_at = Some(w.now());
                }
                (_, Some(Answer::Paper(paper))) => {
                    self.n.adjust(Prefs { paper, ..self.n.prefs.clone() });
                    self.save_at = Some(w.now());
                }
                _ => {}
            }
            self.coming = 0.0;
            self.is_new = true;
            self.next_errand(w);
        }
    }

    /// Abre un menú al lado de su botón.
    fn menu(&mut self, m: Menu, w: &mut Window) {
        let is_its = |n: &usize| self.acts.get(*n) == Some(&Act::Menu(m));
        let button = self.clicked.filter(is_its).or_else(|| (0..self.acts.len()).find(is_its));
        let Some(r) = button.and_then(|n| w.place_of(&Command::Pick(n))) else { return };
        // Los de abajo salen hacia arriba, para no tapar otras ventanas.
        let is_low = r.center().1 > w.origin().1 + w.size().1 / 2;
        let items = self.items_of(m);
        w.menu_by(items, r, is_low);
    }

    fn items_of(&mut self, m: Menu) -> Vec<Item<usize>> {
        let (items, acts) = menu::numbered(self.n.menu(m));
        (self.items, self.open) = (acts, Some(m));
        items
    }

    /// Lo que se ha sabido de cómo están escritas las palabras. Si no hay nada, espera un poco a que lo
    /// haya. Devuelve si había algo.
    fn listen(&mut self, most: Duration) -> bool {
        let all = self.speller.done(most);
        let is_any = !all.is_empty();
        for d in all {
            match d {
                spell::Done::Checked(Some(all)) => self.n.spell.answer(all),
                spell::Done::Checked(None) => self.n.spell.lose(),
                spell::Done::Suggested(word, ideas) => self.n.suggested(&word, ideas),
            }
        }
        is_any
    }

    /// Lo que lleva el menú del botón derecho. Casi siempre se sabe ya: se pregunta al apretarlo.
    fn items_there(&mut self, m: Menu, w: &mut Window) -> Vec<Item<usize>> {
        self.serve(w);
        let end = Instant::now() + IDEAS;
        while self.n.is_thinking() && Instant::now() < end {
            self.is_new |= self.listen(end.saturating_duration_since(Instant::now()));
        }
        self.items_of(m)
    }

    /// El que saca la tecla del menú: junto al cursor o, si no se ve, donde empieza la hoja.
    fn menu_here(&mut self, w: &mut Window) {
        let Some(m) = self.with(w, Notes::aim_here) else { return };
        let sheet = self.acts.iter().position(|a| *a == Act::Sheet).and_then(|n| w.place_of(&Command::Pick(n)));
        let caret = self.with(w, |n, kit| n.caret(kit)).map(|r| pixels(r, w));
        let Some(r) = caret.or(sheet.map(|s| Rect::new(s.x, s.y, 0, 0))) else { return };
        let items = self.items_there(m, w);
        w.menu_by(items, r, false);
    }

    /// Con un menú de arriba abierto, al pasar por el botón de otro se abre ese.
    fn slide(&mut self, w: &mut Window) {
        let on = self.at.filter(|_| w.has_menu()).and_then(|at| w.at(at)).and_then(|c| self.act_of(c));
        if let (Some(Act::Menu(m)), Some(was)) = (on, self.open)
            && m != was
            && was.beside(true).is_some()
            && m.beside(true).is_some()
        {
            self.menu(m, w);
        }
    }

    /// Lee los ajustes otra vez si los ha cambiado otra ventana.
    fn reload(&mut self) {
        let when = saved();
        if self.save_at.is_none() && when != self.saved {
            self.saved = when;
            if let Some(p) = paths::load(PREFS) {
                self.n.adjust(p);
            }
        }
    }

    fn save_prefs(&mut self, now: f64) {
        if self.save_at.take().is_none() {
            return;
        }
        if let Err(e) = paths::save(PREFS, &self.n.prefs) {
            log::line(&format!("bloc de notas: {e}"));
            self.save_at = Some(now + AGAIN);
        }
        self.saved = saved();
    }

    /// El puntero, según por dónde vaya.
    fn point(&mut self, w: &Window) {
        let Some(at) = self.at else { return w.pointer(Pointer::Arrow) };
        let on = w.at(at).and_then(|c| self.act_of(c));
        let is_text = self.with(w, |n, kit| n.is_text(on.as_ref(), points(at, w), kit));
        w.pointer(match is_text {
            _ if self.hidden => Pointer::Hidden,
            true => Pointer::Text,
            false => Pointer::Arrow,
        });
    }

    /// Lo que haya hecho el puntero con el botón apretado desde la última vez.
    fn drag(&mut self, w: &Window) {
        if std::mem::take(&mut self.moved)
            && self.grabbed
            && let Some(at) = self.at
        {
            self.with(w, |n, kit| n.moved(points(at, w), kit));
            self.is_new = true;
        }
    }

    /// Se abren unos archivos. Si la ventana ya se había cerrado, en otra.
    fn open_files(&mut self, files: Vec<PathBuf>) {
        self.disk.stay();
        if self.disk.is_over() {
            again(names(files));
        } else if !files.is_empty() {
            self.n.open(names(files));
        }
    }

    /// Espera un poco a que esté lo que se va a ver, para no enseñar antes una hoja en blanco.
    fn wait_for_first(&mut self, now: f64) {
        let end = Instant::now() + FIRST;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if self.n.doc().is_ready() || self.n.docs.question().is_some() || left.is_zero() {
                return;
            }
            self.disk.take(&mut self.n, now, left);
            self.disk.send(&mut self.n);
        }
    }
}

impl Program for Desk {
    fn draw(&mut self, room: (f32, f32), _: f32, look: &Look, r: &Renderer) -> Scene {
        let (scene, acts) = with(&mut self.n, self.m, room, look, r, notes_view::draw);
        self.acts = acts;
        scene
    }

    fn on(&mut self, e: Input, w: &mut Window) {
        let is_ours = matches!(
            e,
            Input::Press { .. }
                | Input::Click(_)
                | Input::Middle(_)
                | Input::Menu(_)
                | Input::Beside(_)
                | Input::Chosen(_)
                | Input::Key(..)
                | Input::Text(_)
                | Input::Wheel { .. }
                | Input::Sideways { .. }
        );
        // Lo que se escriba mientras se cierra ya no se apuntaría.
        if is_ours && (self.disk.is_closing() || w.now() < self.coming) {
            return;
        }
        self.is_new |= is_ours;
        match e {
            Input::Pointer(at) => {
                self.hidden &= at == self.at;
                self.moved |= at != self.at;
                self.at = at;
                return self.slide(w);
            }
            Input::Press { on, right } => {
                self.pressed = true;
                let on = on.and_then(|c| self.act_of(&c)).zip(self.at.map(|at| points(at, w)));
                let press = |(a, at): (Act, _), s: &mut Self| {
                    s.with(w, |n, kit| {
                        if right { Err(n.aim(&a, at, kit)) } else { Ok(n.press(&a, at, Mods::held().shift, kit)) }
                    })
                };
                match on.map(|on| press(on, self)) {
                    Some(Ok(true)) => {
                        self.grabbed = true;
                        w.grab();
                    }
                    Some(Err(m)) => self.aimed = Some(m),
                    None if right => self.aimed = Some(None),
                    _ => {}
                }
            }
            Input::Release => {
                self.is_new = true;
                self.drag(w);
                (self.pressed, self.grabbed) = (false, false);
                self.with(w, |n, kit| n.release(Mods::held().ctrl, kit));
            }
            Input::Click(on) => {
                self.clicked = if let Command::Pick(n) = on { Some(n) } else { None };
                if let Some(a) = self.act_of(&on) {
                    self.act(a, w);
                }
            }
            Input::Middle(on) => {
                if let Some(a) = self.act_of(&on) {
                    self.with(w, |n, kit| n.middle(&a, kit));
                }
            }
            Input::Menu(at) => match self.aimed.take() {
                Some(Some(m)) => {
                    let items = self.items_there(m, w);
                    w.menu(items, at);
                }
                Some(None) => {}
                None => self.menu_here(w),
            },
            Input::Beside(right) => {
                if let Some(m) = self.open.and_then(|m| m.beside(right)) {
                    self.menu(m, w);
                }
            }
            Input::Chosen(n) => {
                if let Some(a) = self.items.get(n).cloned() {
                    self.act(a, w);
                }
            }
            Input::Key(k, m) => {
                self.clicked = None;
                self.with(w, |n, kit| n.key(k.0, m.ctrl, m.shift, m.alt, kit));
            }
            Input::Text(text) => {
                self.hidden = hides_pointer();
                self.with(w, |n, kit| n.write(&text, kit));
            }
            Input::Wheel { turns, at, mods } => {
                self.moved = true;
                let (at, lines) = (points(at, w), win::wheel_lines());
                self.with(w, |n, kit| n.wheel(turns, lines, mods.ctrl, mods.shift, at, kit));
            }
            // Hacia la derecha es como hacia abajo.
            Input::Sideways { turns, at } => {
                self.moved = true;
                let (at, lines) = (points(at, w), win::wheel_lines());
                self.with(w, |n, kit| n.wheel(-turns, lines, false, true, at, kit));
            }
            Input::Seen(true) => {
                self.n.here.spanish = w.settings().spanish;
                self.is_new = true;
                if !std::mem::replace(&mut self.begun, true) {
                    self.wait_for_first(w.now());
                }
            }
            Input::Front(on) => {
                self.n.here.spanish = w.settings().spanish;
                self.n.front = on;
                self.is_new = true;
                if on {
                    self.reload();
                    self.disk.look(&self.n);
                    // Puede que se vuelva de poner un idioma.
                    if self.speller.speak(region::tongues()) || self.n.spell.is_lost() {
                        self.n.spell.forget(w.now());
                    }
                } else {
                    self.save_prefs(w.now());
                    if self.n.docs.unkept().is_some() {
                        self.disk.keep(&mut self.n);
                    }
                }
            }
            Input::Dropped(files) => {
                self.is_new = true;
                self.open_files(files);
            }
            // Se ha abierto el programa otra vez.
            Input::Asked(BLANK) => {
                self.is_new = true;
                self.disk.stay();
                self.n.docs.blank();
                self.disk.adopt();
            }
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
        if self.door.is_some() && unsafe { IsWindowVisible(w.hwnd()) }.as_bool() {
            self.door = None;
        }
        // El botón derecho se ha soltado en otro sitio, y no ha salido ningún menú.
        self.aimed = self.aimed.filter(|_| self.pressed);
        let was = self.n.is_thinking();
        self.is_new |= self.disk.take(&mut self.n, now, Duration::ZERO) | self.listen(Duration::ZERO);
        // El menú de una palabra salió sin sus sugerencias, y ya están.
        if was && !self.n.is_thinking() && w.has_menu() && self.open == Some(Menu::Text) {
            let items = self.items_of(Menu::Text);
            w.change_menu(items);
        }
        self.hear(w);
        self.serve(w);
        let moved = self.moved;
        self.drag(w);
        let going = self.with(w, |n, kit| n.step(kit));
        self.serve(w);
        let lit = (self.n.is_lit(now), self.n.is_slow(now));
        self.is_new |= going || self.going || lit != self.lit;
        (self.going, self.lit) = (going, lit);
        if self.is_new || moved {
            self.point(w);
        }
        if std::mem::take(&mut self.is_new) {
            w.set_title(&self.n.title());
            self.caret = self.with(w, |n, kit| n.caret(kit));
            w.caret(self.caret);
            w.refresh();
        }
        if self.save_at.is_some_and(|t| now >= t) || self.disk.is_over() {
            self.save_prefs(now);
        }
        if self.disk.is_over() {
            w.close();
        } else if let Some(t) = self.n.due(now).into_iter().chain(self.save_at).min_by(f64::total_cmp) {
            w.wake_in(((t - now) * 1000.0).ceil().max(1.0) as u32);
        }
        going || moved
    }

    fn close(&mut self, w: &mut Window) {
        // Una ventana de Windows espera respuesta delante de esta.
        if !unsafe { IsWindowEnabled(w.hwnd()) }.as_bool() {
            return w.to_front();
        }
        self.is_new = true;
        self.act(Act::Quit, w);
        self.serve(w);
    }

    fn ending(&mut self, w: &mut Window) -> Option<String> {
        let now = w.now();
        self.save_prefs(now);
        let is_kept = self.disk.finish(&mut self.n, now, LAST) && self.n.docs.keeps;
        if is_kept || self.n.docs.all().iter().all(Doc::is_clean) {
            return None;
        }
        self.is_new = true;
        self.n.docs.quit(false);
        Some(self.n.say("Hay textos sin guardar.", "There is unsaved text.").into())
    }

    fn keep(&self) -> Value {
        Value::Null
    }

    fn describe(&self, w: &Window) -> Value {
        let n = &self.n;
        let button = |(i, a): (usize, &Act)| json!({"act": format!("{a:?}"), "rect": w.place_of(&Command::Pick(i))});
        let tab = |d: &Doc| {
            let t = d.pad.writer.text();
            json!({
                "id": d.id, "name": d.name(), "path": d.path, "clean": d.is_clean(), "ready": d.is_ready(),
                "code": format!("{:?}", d.code), "eol": format!("{:?}", d.pad.writer.eol()), "long": t.len(),
                "notice": d.notice.map(|n| format!("{n:?}")),
                "text": (t.len() < 4096).then(|| t.read(0..t.len())),
            })
        };
        let picked = n.pad().writer.picked();
        json!({
            "title": n.title(), "at": n.docs.at(), "tabs": n.docs.all().iter().map(tab).collect::<Vec<_>>(),
            "picked": [picked.start, picked.end], "focus": n.seek.focus,
            "tool": n.seek.tool.map(|t| format!("{t:?}")),
            "question": n.asked().map(|(q, i)| json!({"doubt": format!("{:?}", q.doubt), "mark": i})),
            "zoom": n.prefs.zoom, "wrap": n.prefs.wrap, "recent": n.prefs.recent, "front": n.front,
            "paper": n.prefs.paper, "spelled": n.is_spelled(), "wrong": n.spell.all(),
            "caret": self.caret.map(|r| pixels(r, w)), "menu_of": self.open.map(|m| format!("{m:?}")),
            "errands": self.errands.len(), "closing": self.disk.is_closing(), "going": self.going,
            "buttons": self.acts.iter().enumerate().map(button).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Storage::FileSystem::GetShortPathNameW;

    /// Por el nombre corto que le da Windows se llega al mismo archivo, y no ha de salir dos veces.
    #[test]
    fn con_el_nombre_corto_es_el_mismo_archivo() {
        let dir = std::env::temp_dir().join(format!("notas con un nombre largo {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let real = std::fs::canonicalize(&dir).unwrap();
        let real = PathBuf::from(real.to_string_lossy().trim_start_matches(r"\\?\"));
        let own = real.join("Un archivo cualquiera.txt");
        std::fs::write(&own, "hola").unwrap();
        let mut short = [0; 500];
        let n = unsafe { GetShortPathNameW(&HSTRING::from(own.as_path()), Some(&mut short)) } as usize;
        let short = PathBuf::from(OsString::from_wide(&short[..n]));
        println!("{} es {}", short.display(), own.display());
        // El que aún no está se quedaría en la misma carpeta. Y hay nombres que llevan ese signo.
        let (new, odd) = (short.with_file_name("nuevo~1.txt"), real.join("copia.txt~"));
        std::fs::write(&odd, "").unwrap();
        let got = files_of(&[&short, &own, &new, &odd]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(got, [own.clone(), own, real.join("nuevo~1.txt"), odd]);
        // Lo que no hay se deja como está.
        let none = PathBuf::from(r"C:\no~1\esta~2.txt");
        assert_eq!(files_of(&[&none]), [none]);
    }
}
